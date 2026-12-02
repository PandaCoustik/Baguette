use crate::{discord::s, store::App};
use anyhow::{Context, Result, ensure};
use rusqlite::{OptionalExtension, Transaction, params};
use serenity::all::{Member, Timestamp};
use std::collections::HashMap;

const GRACE: i64 = 14 * 86400;
pub fn remember(app: &App, m: &Member) -> Result<()> {
    let row = serde_json::to_value(m)?;
    remember_row(&app.db.lock().unwrap(), &m.guild_id.to_string(), &row, chrono::Utc::now().timestamp_millis())
}
pub fn remember_update(app: &App, event: &serenity::all::GuildMemberUpdateEvent) -> Result<()> {
    let row = serde_json::json!({"user":event.user,"nick":event.nick});
    remember_row(&app.db.lock().unwrap(), &event.guild_id.to_string(), &row, chrono::Utc::now().timestamp_millis())
}

fn remember_row(db: &rusqlite::Connection, g: &str, row: &serde_json::Value, at: i64) -> Result<()> {
    let user = &row["user"];
    db.execute(
        "INSERT INTO member_directory(g,u,username,display,nick,touched) VALUES(?,?,?,?,?,?)
         ON CONFLICT(g,u) DO UPDATE SET username=excluded.username,display=excluded.display,nick=excluded.nick,touched=excluded.touched
         WHERE excluded.touched >= member_directory.touched",
        params![g, crate::store::id(s(user,"id"))?, s(user,"username"), s(user,"global_name"), s(row,"nick"), at],
    )?;
    Ok(())
}

pub fn search(app: &App, g: &str, query: &str) -> Result<serde_json::Value> {
    let query = query.trim().to_lowercase();
    ensure!(!query.is_empty() && query.len() <= 256, "Pseudo invalide");
    let db = app.db.lock().unwrap();
    let mut statement = db.prepare("SELECT u,username,display,nick FROM member_directory WHERE g=? ORDER BY username COLLATE NOCASE,u")?;
    let mut rows = statement.query([g])?;
    let mut matches = Vec::new();
    while let Some(row) = rows.next()? {
        let username: String = row.get(1)?;
        let display: String = row.get(2)?;
        let nick: String = row.get(3)?;
        if [&username,&display,&nick].iter().any(|name| name.to_lowercase().starts_with(&query)) {
            let id: String = row.get(0)?;
            let name = [&nick,&display,&username].into_iter().find(|name| !name.is_empty()).unwrap_or(&username);
            matches.push(serde_json::json!({"id":id,"name":name,"username":username}));
            if matches.len() == 25 { break; }
        }
    }
    Ok(serde_json::json!(matches))
}

fn now() -> i64 {
    Timestamp::now().unix_timestamp()
}

fn present(tx: &Transaction, g: &str, u: &str, joined: i64, at: i64) -> Result<()> {
    let departed: Option<i64> = tx
        .query_row(
            "SELECT departed FROM tenure WHERE g=? AND u=?",
            [g, u],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    if departed.is_some_and(|left| joined - left > GRACE) {
        forget(tx, g, u)?;
    }
    tx.execute("INSERT INTO tenure(g,u,joined,touched) VALUES(?,?,?,?) ON CONFLICT(g,u) DO UPDATE SET joined=coalesce(tenure.joined,excluded.joined),departed=NULL,touched=excluded.touched",params![g,u,joined,at])?;
    Ok(())
}

fn forget(tx: &Transaction, g: &str, u: &str) -> Result<()> {
    tx.execute("DELETE FROM keyword_counts WHERE g=? AND u=?", [g, u])?;
    tx.execute("DELETE FROM members WHERE g=? AND u=?", [g, u])?;
    tx.execute("DELETE FROM tenure WHERE g=? AND u=?", [g, u])?;
    Ok(())
}

pub fn arrival(app: &App, m: &Member) -> Result<()> {
    let mut db = app.db.lock().unwrap();
    let tx = db.transaction()?;
    present(
        &tx,
        &m.guild_id.to_string(),
        &m.user.id.to_string(),
        m.joined_at
            .context("Date d’arrivée absente")?
            .unix_timestamp(),
        now(),
    )?;
    tx.commit()?;
    Ok(())
}
pub fn departure(app: &App, g: &str, u: &str) -> Result<()> {
    app.db.lock().unwrap().execute("INSERT INTO tenure(g,u,departed,touched) VALUES(?1,?2,?3,?3) ON CONFLICT(g,u) DO UPDATE SET departed=coalesce(tenure.departed,excluded.departed), touched=excluded.touched",params![g,u,now()])?;
    Ok(())
}

async fn reconcile(app: &App, g: &str) -> Result<()> {
    let at = now();
    let snapshot = chrono::Utc::now().timestamp_millis();
    let mut after = String::from("0");
    let mut roster = HashMap::new();
    loop {
        let page = app
            .rest(
                "GET",
                &format!("guilds/{g}/members?limit=1000&after={after}"),
                None,
            )
            .await?;
        let rows = page.as_array().context("Liste de membres invalide")?;
        {
            let mut db = app.db.lock().unwrap();
            let tx = db.transaction()?;
            for row in rows { remember_row(&tx, g, row, snapshot)?; }
            tx.commit()?;
        }
        for row in rows {
            let user = &row["user"];
            if user["bot"].as_bool() != Some(true) {
                roster.insert(
                    crate::store::id(s(user, "id"))?.to_owned(),
                    Timestamp::parse(s(row, "joined_at"))?.unix_timestamp(),
                );
            }
        }
        if rows.len() < 1000 {
            break;
        }
        let next = crate::store::id(s(&rows.last().unwrap()["user"], "id"))?;
        ensure!(next != after, "Pagination des membres bloquée");
        after = next.to_owned();
    }
    let mut db = app.db.lock().unwrap();
    let tx = db.transaction()?;
    let known = tx
        .prepare("SELECT u FROM tenure WHERE g=?1 UNION SELECT u FROM members WHERE g=?1")?
        .query_map([g], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for u in known {
        let state = tx
            .query_row(
                "SELECT touched,departed FROM tenure WHERE g=? AND u=?",
                [g, &u],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?)),
            )
            .optional()?;
        let member = roster.remove(&u);
        if state.is_some_and(|(t, _)| t >= at) {
            continue;
        }
        if let Some(joined) = member {
            if state.is_none() || state.is_some_and(|(_, d)| d.is_some()) {
                present(&tx, g, &u, joined, at)?;
            }
        } else if let Some(left) = state.and_then(|(_, d)| d) {
            if at - left > GRACE {
                forget(&tx, g, &u)?;
            }
        } else {
            tx.execute("INSERT INTO tenure(g,u,departed,touched) VALUES(?1,?2,?3,?3) ON CONFLICT(g,u) DO UPDATE SET departed=excluded.departed,touched=excluded.touched",params![g,u,at])?;
        }
    }
    for (u, joined) in roster {
        present(&tx, g, &u, joined, at)?;
    }
    tx.commit()?;
    Ok(())
}
pub async fn monitor(app: App) {
    loop {
        let guilds = (|| -> rusqlite::Result<Vec<String>> {
            let db = app.db.lock().unwrap();
            db.prepare(
                "SELECT g FROM configs UNION SELECT g FROM tenure UNION SELECT g FROM members",
            )?
            .query_map([], |r| r.get(0))?
            .collect()
        })();
        let mut retry = guilds.is_err();
        if let Ok(gs) = guilds {
            for g in gs {
                if let Err(e) = reconcile(&app, &g).await {
                    retry = true;
                    eprintln!("Suivi ancienneté {g} : {e}");
                } else if let Err(e) = crate::anniversary::daily(&app, &g).await {
                    retry = true;
                    eprintln!("Anniversaires {g} : {e}");
                }
            }
        }
        let wait = crate::anniversary::until_next(chrono::Utc::now());
        tokio::time::sleep(if retry {
            wait.min(std::time::Duration::from_secs(900))
        } else {
            wait
        })
        .await;
    }
}

#[test]
fn grace_boundary_and_late_return() {
    use std::path::Path;
    let app = App::init(Path::new(":memory:")).unwrap();
    let mut db = app.db.lock().unwrap();
    let tx = db.transaction().unwrap();
    for (user, delay, xp, start) in [("1", GRACE, 500, 1), ("2", GRACE + 1, 0, 100 + GRACE + 1)] {
        tx.execute("INSERT INTO members VALUES('g',?,500,0)", [user])
            .unwrap();
        tx.execute("INSERT INTO tenure VALUES('g',?,1,100,100)", [user])
            .unwrap();
        present(&tx, "g", user, 100 + delay, 200 + delay).unwrap();
        assert_eq!(
            tx.query_row(
                "SELECT coalesce((SELECT xp FROM members WHERE u=?),0)",
                [user],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            xp
        );
        assert_eq!(
            tx.query_row(
                "SELECT joined FROM tenure WHERE u=? AND departed IS NULL",
                [user],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            start
        );
    }
}
