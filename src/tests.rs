use super::*;
use crate::store::{Config, Rank};
use std::path::Path;

#[tokio::test]
async fn overview_uses_the_selected_guilds_budget_reservations_and_ranks() {
    let app = App::init(Path::new(":memory:")).unwrap();
    let config = Config {
        budget: 10.0,
        ranks: vec![Rank { xp: 20, role: "99".into(), color: "#bbaaff".into() }],
        ..Config::default()
    };
    app.save("1", &config).unwrap();
    app.save("2", &config).unwrap();
    app.reserve("1", "a", "3", "A", "image", 500_000).unwrap();
    app.put_cost("a", 47_000, "publié").unwrap();
    app.reserve("1", "b", "4", "B", "image", 250_000).unwrap();
    app.reserve("2", "c", "3", "A", "image", 500_000).unwrap();
    let view = app.action(&json!({"action":"overview","guild":"1"}), true).await.unwrap();
    assert_eq!(view, json!({"budget":10.0,"spent":0.047,"reserved":0.25,"ranks":config.ranks}));
}

#[test]
fn concurrent_reservations_and_restarts_preserve_limits() {
    let file = std::env::temp_dir().join(format!("discord-test-{}.db", uuid::Uuid::new_v4()));
    {
        let app = App::init(&file).unwrap();
        let mut c = Config {
            budget: 0.2,
            ..Config::default()
        };
        c.user_limits.insert("3".into(), 0.1);
        app.save("1", &c).unwrap();
        let handles: Vec<_> = (0..12)
            .map(|i| {
                let a = app.clone();
                std::thread::spawn(move || {
                    a.reserve("1", &i.to_string(), "3", "A", "prompt", 100000)
                        .is_ok()
                })
            })
            .collect();
        assert_eq!(
            handles
                .into_iter()
                .map(|h| h.join().unwrap() as u8)
                .sum::<u8>(),
            1
        );
        assert!(app.reserve("1", "B", "4", "B", "b", 100000).is_ok());
    }
    let app = App::init(&file).unwrap();
    assert!(app.reserve("1", "C", "5", "C", "c", 100000).is_err());
    assert_eq!(app.history("1").unwrap().as_array().unwrap().len(), 2);
    drop(app);
    std::fs::remove_file(file).unwrap();
}
#[test]
fn xp_cooldown_deduplication_server_isolation_and_corrections() {
    let a = App::init(Path::new(":memory:")).unwrap();
    assert!(a.award("1", "2", "100", 20, 60, None).unwrap());
    assert!(!a.award("1", "2", "100", 20, 0, None).unwrap());
    assert!(!a.award("1", "2", "101", 20, 60, None).unwrap());
    assert!(a.award("3", "2", "102", 10, 60, None).unwrap());
    assert!(
        a.award("1", "2", "103", -99, 0, Some("Correction"))
            .unwrap()
    );
    assert_eq!(a.points("1", "2").unwrap(), 0);
    assert_eq!(a.points("3", "2").unwrap(), 10);
    a.db.lock()
        .unwrap()
        .execute("INSERT INTO xp_exclusions VALUES('1','2')", [])
        .unwrap();
    assert!(!a.award("1", "2", "104", 10, 0, None).unwrap());
    assert!(
        a.award("1", "2", "105", 1_000_000, 0, Some("Correction"))
            .unwrap()
    );
    assert!(!a.award("1", "2", "106", 50, 0, None).unwrap());
    assert_eq!(a.points("1", "2").unwrap(), 1_000_000);
    assert!(a.award("1", "4", "107", 10, 0, None).unwrap());
    assert!(a.award("3", "2", "108", 10, 0, None).unwrap());
}
#[tokio::test]
async fn settings_preview_and_conflicts() {
    let a = App::init(Path::new(":memory:")).unwrap();
    let cfg = Config::default();
    a.save("1", &cfg).unwrap();
    assert!(a.save("1", &cfg).is_err());
    let v = a
        .action(&json!({"action":"preview","guild":"1"}), true)
        .await
        .unwrap();
    assert!(
        v.as_str()
            .unwrap()
            .starts_with("data:image/png;base64,iVBOR")
    );
    assert!(
        a.action(&json!({"action":"credentials","discord":"private"}), false)
            .await
            .is_err()
    );
}

#[test]
fn latest_image_is_scoped_to_published_images_in_this_thread() {
    let a = App::init(Path::new(":memory:")).unwrap();
    for (m, g, ch, status) in [
        ("1", "a", "t", "publié"),
        ("2", "a", "t", "publié"),
        ("3", "a", "t", "refusé"),
        ("4", "a", "x", "publié"),
        ("5", "b", "t", "publié"),
    ] {
        a.db.lock()
            .unwrap()
            .execute(
                "INSERT INTO jobs(m,g,channel,status,message) VALUES(?,?,?,?,?)",
                [m, g, ch, status, m],
            )
            .unwrap();
    }
    assert_eq!(a.latest_image("a", "t").unwrap().as_deref(), Some("2"));
    assert_eq!(a.latest_image("a", "fresh").unwrap(), None);
}

#[test]
fn planner_rejects_unknown_tools_and_references() {
    use crate::planner::Plan;
    for (action, refs, ok) in [
        ("reply", vec![], true),
        ("edit", vec![0, 1], true),
        ("edit", vec![2], false),
        ("shell", vec![], false),
    ] {
        assert_eq!(
            Plan {
                action: action.into(),
                text: "test".into(),
                size: "1536x1024".into(),
                refs
            }
            .validate(2)
            .is_ok(),
            ok
        );
    }
}
#[tokio::test]
#[ignore = "Appel Terra réel, facturé dans le budget du serveur de test choisi"]
async fn live_planner_only() {
    use crate::planner::{Reference, analyze};
    let app = App::init(
        &std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
            .join("PandoraDiscord/bot.sqlite3"),
    )
    .unwrap();
    let g = std::env::var("DISCORD_CHECK_GUILD").unwrap();
    let key = app.key("image");
    let me = app.rest("GET", "users/@me", None).await.unwrap();
    let mut refs = Vec::new();
    if let Ok(ch) = std::env::var("DISCORD_CHECK_THREAD") {
        let list = app
            .rest("GET", &format!("channels/{ch}/messages?limit=60"), None)
            .await
            .unwrap();
        for msg in list
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .filter(|m| m["author"]["bot"] != true)
        {
            for a in msg["attachments"].as_array().into_iter().flatten() {
                if refs.len() < 2 && a["width"].is_number() {
                    refs.push(Reference {
                        url: a["url"].as_str().unwrap().into(),
                        width: a["width"].as_u64().unwrap(),
                        height: a["height"].as_u64().unwrap(),
                        origin: "pièce jointe actuelle".into(),
                    });
                }
            }
        }
    }
    let followup = std::env::var("DISCORD_CHECK_FOLLOWUP").ok();
    if followup.is_some() {
        let ch = std::env::var("DISCORD_CHECK_THREAD").unwrap();
        let mid = app.latest_image(&g, &ch).unwrap().unwrap();
        let msg = app
            .rest("GET", &format!("channels/{ch}/messages/{mid}"), None)
            .await
            .unwrap();
        let pic = &msg["attachments"][0];
        refs.push(Reference {
            url: pic["url"].as_str().unwrap().into(),
            width: pic["width"].as_u64().unwrap(),
            height: pic["height"].as_u64().unwrap(),
            origin: "dernière image publiée".into(),
        });
    }
    let prompt = if let Some(text) = followup.as_deref() {
        text
    } else if refs.len() == 2 {
        "Sur ce calendrier (image 1), ajoute dans chaque case les jours comme sur l’image 2 avec la bonne police. Garde le format paysage."
    } else {
        "Tu dors ou quoi ?"
    };
    let plan = analyze(
        &app,
        &key,
        &g,
        &uuid::Uuid::new_v4().to_string(),
        me["id"].as_str().unwrap(),
        "Test Terra",
        prompt,
        &refs,
        &json!([]),
    )
    .await
    .unwrap();
    println!(
        "Décision : {}, format {}, références {:?}",
        plan.action, plan.size, plan.refs
    );
    if followup.is_some() {
        assert!(
            plan.action == "edit"
                || (plan.action == "reply"
                    && plan.text.contains("?")
                    && !plan.text.contains("consigne de génération fiable"))
        );
        println!("{}", plan.text);
    } else if refs.len() == 2 {
        assert_eq!(plan.action, "edit");
        assert_eq!(plan.size, "1536x1024");
        assert_eq!(plan.refs, vec![0, 1])
    } else {
        assert_eq!(plan.action, "reply")
    }
}

#[test]
fn separate_xp_command_rooms_preserve_existing_servers() {
    let mut cfg: crate::store::Config =
        serde_json::from_value(serde_json::json!({"bot_channel":"1"})).unwrap();
    assert_eq!(cfg.rule_channels(), vec!["1"]);
    cfg.command_channels = vec!["2".into(), "3".into()];
    cfg.separate_command_channels = true;
    assert_eq!(cfg.rule_channels(), vec!["2", "3"]);
    assert_eq!(cfg.bot_channel, "1");
}

#[tokio::test]
async fn large_image_history_preserves_totals_filters_and_cursor() {
    let app=App::init(Path::new(":memory:")).unwrap();
    {
        let db=app.db.lock().unwrap();
        db.execute_batch("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<10000) INSERT INTO jobs(g,m,u,name,day,status,cost,prompt) SELECT '1',i,CASE WHEN i%2=0 THEN '10' ELSE '12' END,'Essai','2026-10-21','publié',25000,'Un dessin' FROM n;").unwrap();
    }
    app.save("2",&Config::default()).unwrap();
    app.reserve("2","separate","11","Other","Elsewhere",1000).unwrap();
    app.save("1",&Config {budget:500.,..Config::default()}).unwrap();
    app.reserve("1","new","10","Nom récent","Autre",9000).unwrap();
    let dashboard=app.action(&json!({"action":"image_dashboard","guild":"1"}),true).await.unwrap();
    assert_eq!(dashboard["spent"],250.0);assert_eq!(dashboard["pending"],0.009);
    assert_eq!(dashboard["people"][0][1]["name"],"Nom récent");
    assert_eq!(dashboard["first"]["rows"].as_array().unwrap().len(),40);
    assert!(dashboard.to_string().len()<15000);
    let next=dashboard["first"]["next"].clone();
    app.reserve("1","newer","10","Test","",1000).unwrap();
    let page=app.action(&json!({"action":"image_history_page","guild":"1","before":next,"user":"10","day":"2026-10-21"}),true).await.unwrap();
    for row in page["rows"].as_array().unwrap(){assert_eq!(row["user"],"10");assert_eq!(row["day"],"2026-10-21");assert!(row["cursor"].as_str().unwrap().parse::<i64>().unwrap()<next.as_str().unwrap().parse::<i64>().unwrap());}
}
