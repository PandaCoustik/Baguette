use super::*;
use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use std::sync::Arc;
type Calls = Arc<Mutex<Vec<(Method, String, Value)>>>;
async fn fixture(State(calls): State<Calls>, method: Method, uri: Uri, bytes: Bytes) -> Response {
    let path = uri.path().trim_start_matches('/');
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    calls
        .lock()
        .unwrap()
        .push((method.clone(), path.to_owned(), body));
    let msg = json!({"id":"42","attachments":[{"filename":"pandora.png","url":"https://cdn.discordapp.com/attachments/reference","width":640,"height":480}]});
    match path {
        "guilds/1/bans/11"=>StatusCode::NO_CONTENT.into_response(),
        "users/@me/channels"=>Json(json!({"id":"99"})).into_response(),
        "guilds/1" => Json(json!({"id":"1","name":"Test","owner_id":"11"})).into_response(),
        "guilds/1/members/11" => Json(json!({"guild_id":"1","roles":[],"deaf":false,"mute":false,"flags":0,"joined_at":"2025-05-02T09:00:00Z","user":{"id":"11","username":"Essai","discriminator":"0","avatar":null}})).into_response(),
        "channels/50"=>Json(json!({"id":"50","type":0,"parent_id":"52"})).into_response(),
        "channels/51"=>Json(json!({"id":"51","type":11,"parent_id":"50"})).into_response(),
        "channels/20"|"channels/21" => Json(json!({"id":"20","type":0,"guild_id":"1"})).into_response(),
        "attachments/reference"|"embed/avatars/0.png" => crate::cards::visual::base("welcome",0).unwrap().into_response(),
        "images/generations"|"images/edits" => {
            let event=if path.ends_with("edits"){"image_edit.completed"}else{"image_generation.completed"};
            format!("data: {}\n\n",json!({"type":event,"b64_json":"ZmFrZQ==","usage":{"input_tokens":10,"output_tokens":20}})).into_response()
        },
        "responses"=> (StatusCode::TOO_MANY_REQUESTS,"temporarily limited").into_response(),
        "channels/30/messages" => StatusCode::TOO_MANY_REQUESTS.into_response(),
        _ if path.ends_with("/threads") => Json(json!({"id":"21"})).into_response(),
        _ if path.contains("/messages") || path.ends_with("/callback") => Json(msg).into_response(),
        _=>StatusCode::NOT_FOUND.into_response(),
    }
}
#[tokio::test]
async fn member_commands_arrivals_images_and_provider_refusal() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut app = App::init(std::path::Path::new(":memory:")).unwrap();
    app.fixture_url = Some(format!("http://{}", listener.local_addr().unwrap()));
    let calls = Calls::default();
    let router = Router::new().fallback(fixture).with_state(calls.clone());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let mut cfg = Config::default();
    cfg.images = "20".into();
    cfg.bot_channel = "20".into();
    cfg.open = true;
    cfg.assistant = false;
    app.save("1", &cfg).unwrap();
    app.put("image", "fixture").unwrap();
    let handler = Handler {
        raid: Mutex::default(),
        app: app.clone(),
        parents: Mutex::default(),
        active_threads: Mutex::default(),
        images: tokio::sync::Semaphore::new(2),
        registered: Mutex::default(),
    };
    let mut v = json!({"id":"1","application_id":"99","token":"test","guild_id":"1","channel_id":"20","member":{"roles":[],"user":{"id":"11","username":"Essai"}},"data":{}});
    for name in ["profil", "xp", "xp-regles", "budget", "moi"] {
        v["data"] = json!({"name":name});
        calls.lock().unwrap().clear();
        handler.interact(v.clone()).await.unwrap();
        let log = calls.lock().unwrap();
        assert!(
            log.iter()
                .any(|(_, p, b)| p.ends_with("/callback") && b["type"].as_u64().is_some()),
            "{name}"
        );
        assert!(
            !log.iter()
                .any(|(_, _, b)| b.to_string().contains("réservée aux")
                    || b.to_string().contains("indisponible pour toi"))
        );
        if name == "profil" {
            assert!(
                log.iter()
                    .any(|(m, p, _)| m == Method::PATCH && p.ends_with("@original"))
            );
        }
    }
    v["data"] = json!({"custom_id":"wave"});
    v["message"] = json!({"id":"44","components":[{"components":[{"label":"Faire coucou"}]}]});
    for _ in 0..2 {
        handler.interact(v.clone()).await.unwrap();
    }
    assert_eq!(
        calls.lock().unwrap().last().unwrap().2["data"]["components"][0]["components"][0]["label"],
        "Faire coucou 👋 · 1"
    );
    for action in ["welcome_test_owner", "welcome_test", "anniversary_test"] {
        let result = app
            .action(
                &json!({"action":action,"guild":"1","channel":"20","member":"11","years":2}),
                true,
            )
            .await
            .unwrap();
        if action == "welcome_test_owner" {
            assert_eq!(result["user"]["id"], "11")
        } else {
            assert!(result["link"].is_string());
        }
    }
    handler
        .generate("1", "20", "31", "11", "Essai", "Image 🐼", true, &[])
        .await
        .unwrap();
    assert_eq!(app.latest_image("1", "21").unwrap().as_deref(), Some("42"));
    handler
        .generate("1", "21", "32", "11", "Essai", "Retouche", false, &[])
        .await
        .unwrap();
    assert!(
        calls
            .lock()
            .unwrap()
            .iter()
            .any(|(_, p, _)| p == "images/edits")
    );
    let rows = app.history("1").unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 2);
    assert!(
        rows.as_array()
            .unwrap()
            .iter()
            .all(|r| r["status"] == "publié")
    );
    let plan = crate::planner::analyze(
        &app,
        "fixture",
        "1",
        "33",
        "11",
        "Essai",
        "Dessin",
        &[],
        &json!([]),
    )
    .await;
    assert!(plan.is_err());
    let rows = app.history("1").unwrap();
    assert_eq!(rows[0]["status"], "analyse refusée");
    assert_eq!(rows[0]["usd"], 0.0);
    app.db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO tenure(g,u,joined,touched) VALUES('1','11',100,100)",
            [],
        )
        .unwrap();
    let member = json!({"user":{"id":"11","username":"Test"}});
    assert!(
        crate::anniversary::send(&app, "1", "30", &member, 1, Some(100))
            .await
            .is_err()
    );
    assert_eq!(
        crate::anniversary::send(&app, "1", "20", &member, 1, Some(100))
            .await
            .unwrap()["id"],
        "42"
    );
    let requests = calls.lock().unwrap().len();
    assert_eq!(
        crate::anniversary::send(&app, "1", "20", &member, 1, Some(100))
            .await
            .unwrap(),
        Value::Null
    );
    assert_eq!(requests, calls.lock().unwrap().len());
    server.abort();
}

#[tokio::test]
async fn keyword_threshold_and_native_poll() {
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut app=App::init(std::path::Path::new(":memory:")).unwrap();
    app.fixture_url=Some(format!("http://{}",listener.local_addr().unwrap()));
    let calls=Calls::default();
    let router=Router::new().fallback(fixture).with_state(calls.clone());
    let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
    let mut cfg=Config::default();
    cfg.moderation.ban_after=Some(1);cfg.moderation.enabled=true;cfg.moderation.alert_channel="21".into();
    cfg.moderation.rules.push(crate::moderation::Rule{term:"chat noir".into(),response:None});
    app.save("1",&cfg).unwrap();
    let policy=app.config("1").unwrap().moderation;
    for (mid,text,hit) in [("40","achat noir",false),("41","CHAT  NOIR !",true),("41","chat noir",true),("42","chat noir",true),("43","chat noir",true)] {
        assert_eq!(crate::moderation::apply(&app,&policy,"1","20","11",mid,text).await.unwrap(),hit);
    }
    let mut excluded=policy.clone();
    excluded.excluded_channels=vec!["52".into(),"53".into()];
    let before=calls.lock().unwrap().len();
    for room in ["50","51","53"] {
        assert!(!crate::moderation::apply(&app,&excluded,"1",room,"11","44","chat noir").await.unwrap());
    }
    assert!(calls.lock().unwrap()[before..].iter().all(|(method,_,_)|method==Method::GET));
    let args=json!({"action":"create_poll","guild":"1","channel":"20","question":"Ce soir ?","answers":["Dev","Jeu"],"multiple":true});
    let mut invalid=args.clone();
    invalid["answers"]=json!(["Dev","DEV"]);
    assert!(app.action(&invalid,false).await.is_err());
    app.action(&args,false).await.unwrap();
    let log=calls.lock().unwrap();
    assert_eq!(log.iter().filter(|(m,p,_)|m==Method::DELETE && p.contains("/messages/")).count(),3);
    assert_eq!(log.iter().filter(|(_,p,_)|p=="channels/99/messages").count(),3);
    assert_eq!(log.iter().filter(|(_,p,_)|p=="channels/21/messages").count(),3);
    assert!(crate::moderation::report_counts(&app,"1","11",&policy).unwrap().contains("actives : 0 · Total conservé : 3"));
    assert_eq!(log.iter().filter(|(m,p,b)|m==Method::DELETE && p=="guilds/1/members/11" && b.is_null()).count(),1);
    assert!(crate::moderation::report_counts(&app,"1","11",&policy).unwrap().contains("Sanctions appliquées : 1"));
    assert_eq!(log.iter().filter(|(m,p,_)|m==Method::PUT && p=="guilds/1/bans/11").count(),1);
    for dest in ["channels/99/messages","channels/21/messages"] {
        let body=&log.iter().find(|(_,path,_)|path==dest).unwrap().2;
        if dest=="channels/99/messages"{assert_eq!(body["embeds"][0]["description"],"**__CHAT  NOIR__** !");}
        else {assert!(body["content"].as_str().unwrap().ends_with(">>> **__CHAT  NOIR__** !"));}
    }
    let poll=&log.last().unwrap().2["poll"];
    assert_eq!(poll["answers"][1]["poll_media"]["text"],"Jeu");
    assert_eq!(poll["allow_multiselect"],true);
    assert_eq!(poll["duration"],24);
    drop(log);
    let mut fifteen=policy.clone();
    fifteen.ban_after=Some(5);
    // A fresh member and guild counter with five complete cycles.
    app.db.lock().unwrap().execute("DELETE FROM keyword_counts WHERE g='1' AND u='11'",[]).unwrap();
    calls.lock().unwrap().clear();
    for i in 1..=15{
        crate::moderation::apply(&app,&fifteen,"1","20","11",&format!("cycle{i}"),"chat noir").await.unwrap();
        let bans=calls.lock().unwrap().iter().filter(|(m,p,_)|m==Method::PUT && p=="guilds/1/bans/11").count();
        assert_eq!(bans,usize::from(i==15));
    }
    for i in 1..=3{
        let result=crate::moderation::apply(&app,&fifteen,"1","20","12",&format!("refus{i}"),"chat noir").await;
        assert_eq!(result.is_err(),i==3);
    }
    assert!(crate::moderation::report_counts(&app,"1","12",&fifteen).unwrap().contains("Sanctions appliquées : 0"));
    let mut staged=policy.clone();
    use crate::moderation::{Action,Response};
    staged.tiers=Some(vec![
        Response{threshold:1,action:Action::Warn,minutes:10},
        Response{threshold:3,action:Action::Timeout,minutes:10},
        Response{threshold:2,action:Action::Timeout,minutes:1440},
        Response{threshold:1,action:Action::Ban,minutes:10}
    ]);
    app.db.lock().unwrap().execute("DELETE FROM keyword_counts WHERE g='1' AND u='11'",[]).unwrap();
    calls.lock().unwrap().clear();
    for i in 1..=8{
        crate::moderation::apply(&app,&staged,"1","20","11",&format!("stage{i}"),"chat noir").await.unwrap();
        let log=calls.lock().unwrap();
        let timeouts=log.iter().filter(|(m,p,_)|m==Method::PATCH && p=="guilds/1/members/11").count();
        let bans=log.iter().filter(|(m,p,_)|m==Method::PUT && p=="guilds/1/bans/11").count();
        assert_eq!(timeouts,usize::from(i>=4)+usize::from(i>=6));
        assert_eq!(bans,usize::from(i>=7)+usize::from(i>=8));
    }
    assert!(crate::moderation::report_counts(&app,"1","11",&staged).unwrap().contains("Sanctions appliquées : 4"));
    server.abort();
}
