use super::*;
use rusqlite::{OptionalExtension, params};

pub(super) fn remember(
    app: &App,
    g: &str,
    uid: &str,
    stream: &Value,
    channel: &str,
    message: &str,
    theme: live::Theme,
    slot: usize,
    heading: &str,
) -> Result<()> {
    let tag = crate::cards::visual::pick(&app.config(g)?, "tag", 5).unwrap_or(5) as i64;
    let started = chrono::DateTime::parse_from_rfc3339(s(stream, "started_at"))?.timestamp();
    app.db.lock().unwrap().execute("INSERT OR IGNORE INTO live_posts(g,sid,uid,channel,message,title,category,theme,tag,started) VALUES(?,?,?,?,?,?,?,?,?,?)",
        params![g,s(stream,"id"),uid,channel,message,s(stream,"title"),s(stream,"game_name"),serde_json::to_string(&(theme,slot,heading))?,tag,started])?;
    Ok(())
}

pub(super) fn close_older(app: &App, g: &str, uid: &str, current: &str, at: i64) -> Result<()> {
    app.db.lock().unwrap().execute("UPDATE live_posts SET ended=?1,due=?1 WHERE g=?2 AND uid=?3 AND sid!=?4 AND started<=?1 AND ended=0",
        params![at,g,uid,current])?;
    Ok(())
}

struct Post {
    guild: String,
    sid: String,
    uid: String,
    channel: String,
    message: String,
    title: String,
    category: String,
    theme: String,
    tag: usize,
    painted: bool,
    ended: i64,
}

fn next(app: &App) -> Result<Option<Post>> {
    Ok(app.db.lock().unwrap().query_row("SELECT g,sid,uid,channel,message,title,category,theme,tag,painted,ended FROM live_posts WHERE due<=? ORDER BY due LIMIT 1",[now()],|r|Ok(Post{
        guild:r.get(0)?,sid:r.get(1)?,uid:r.get(2)?,channel:r.get(3)?,message:r.get(4)?,title:r.get(5)?,category:r.get(6)?,theme:r.get(7)?,tag:r.get(8)?,painted:r.get(9)?,ended:r.get(10)?
    })).optional()?)
}

fn archive_id<'a>(videos: &'a Value, sid: &str) -> Option<&'a str> {
    videos["data"]
        .as_array()?
        .iter()
        .find(|v| s(v, "stream_id") == sid && s(v, "type") == "archive")
        .and_then(|v| id(s(v, "id")).ok())
}

fn content(video: Option<&str>) -> Value {
    let mut body = json!({"content":"Le stream est terminé !!","allowed_mentions":{"parse":[]},"components":[]});
    if let Some(video) = video {
        body["content"] =
            json!("Le stream est terminé !!\nSi t’as envie de regarder la rediff, c’est par là 👇");
        body["components"] = json!([{"type":1,"components":[{"type":2,"style":5,"label":"Voir la rediff","url":format!("https://www.twitch.tv/videos/{video}")}]}]);
    }
    body
}

async fn update(app: &App, p: &Post) -> Result<bool> {
    let auth = read(app, &p.guild, "auth");
    let cfg = app.config(&p.guild)?;
    if cfg.disabled.iter().any(|m| m == "end" || m == "twitch") {
        return Ok(true);
    }
    let lookup = checked(helix(app, &auth, "videos").query(&[
        ("user_id", p.uid.as_str()),
        ("type", "archive"),
        ("first", "100"),
    ]))
    .await;
    let video = lookup.as_ref().ok().and_then(|v| archive_id(v, &p.sid));
    let mut body = content(video);
    if !cfg.end_button {
        body["components"] = json!([]);
    }
    body["content"] = json!(if video.is_some() {
        if cfg.end_button {
            format!("{}\n{}", cfg.end_text, cfg.replay_text)
        } else {
            format!(
                "{}\n{}\nhttps://www.twitch.tv/videos/{}",
                cfg.end_text,
                cfg.replay_text,
                video.unwrap()
            )
        }
    } else {
        cfg.end_text
    });
    if !p.painted {
        let create = cfg.end_mode == "new";
        if create {
            body["nonce"] = json!(format!("end{}", p.message));
            body["enforce_nonce"] = json!(true);
        }
        let sent = if cfg.end_image == "none" {
            body["attachments"] = json!([]);
            if create {
                app.post(&p.channel, body).await?
            } else {
                app.rest(
                    "PATCH",
                    &format!("channels/{}/messages/{}", p.channel, p.message),
                    Some(body),
                )
                .await?
            }
        } else {
            let (theme, slot, heading) =
                match serde_json::from_str::<(live::Theme, usize, String)>(&p.theme) {
                    Ok(v) => v,
                    Err(_) => {
                        let t: live::Theme = serde_json::from_str(&p.theme)?;
                        (t, t as usize, cfg.live_headings[t as usize].clone())
                    }
                };
            let (title, category, tag) = (p.title.clone(), p.category.clone(), p.tag);
            let bg = crate::cards::visual::file(app, &p.guild, "live", slot)?;
            let graffiti = crate::cards::visual::file(app, &p.guild, "tag", tag)?;
            let _permit = app.render.acquire().await?;
            let draw_tag = tag < 5 && cfg.end_image == "tag";
            let image = tokio::task::spawn_blocking(move || {
                live::render_custom(
                    &title,
                    &category,
                    theme,
                    draw_tag.then_some(tag),
                    bg.as_deref()
                        .or_else(|| crate::cards::visual::base("live", slot)),
                    graffiti.as_deref(),
                    Some(&heading),
                )
            })
            .await??;
            body["attachments"] = json!([{"id":0,"filename":"pandora.png"}]);
            app.upload_message(
                &p.channel,
                if create { None } else { Some(&p.message) },
                body,
                image,
            )
            .await?
        };
        if create {
            let next = id(s(&sent, "id"))?;
            app.db.lock().unwrap().execute(
                "UPDATE live_posts SET message=?,painted=1 WHERE g=? AND sid=? AND channel=?",
                params![next, p.guild, p.sid, p.channel],
            )?;
        }
    } else if video.is_some() {
        app.rest(
            "PATCH",
            &format!("channels/{}/messages/{}", p.channel, p.message),
            Some(body),
        )
        .await?;
    }
    Ok(video.is_some())
}

pub(super) async fn worker(app: App) {
    loop {
        if let Ok(Some(post)) = next(&app) {
            let result = update(&app, &post).await;
            let done = matches!(result, Ok(true));
            let painted = post.painted || result.is_ok();
            let age = now() - post.ended;
            let delay = if age < 600 {
                30
            } else if age < 3600 {
                120
            } else if age < 86400 {
                900
            } else {
                86400
            };
            let due = if done || (painted && age > 60 * 86400) {
                None
            } else {
                Some(now() + delay)
            };
            let _ = app.db.lock().unwrap().execute(
                "UPDATE live_posts SET painted=?,due=? WHERE g=? AND sid=? AND channel=?",
                params![painted, due, post.guild, post.sid, post.channel],
            );
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

#[test]
fn exact_replay_and_no_ping() {
    let list = json!({"data":[{"type":"archive","stream_id":"999","id":"888"},{"type":"archive","stream_id":"123","id":"456"}]});
    assert_eq!(archive_id(&list, "123"), Some("456"));
    assert_eq!(archive_id(&list, "777"), None);
    assert_eq!(content(None)["components"], json!([]));
    assert_eq!(
        content(Some("456"))["components"][0]["components"][0]["url"],
        "https://www.twitch.tv/videos/456"
    );
    assert_eq!(content(Some("456"))["allowed_mentions"]["parse"], json!([]));
}

#[test]
fn all_five_tags_render() {
    for i in 0..5 {
        let bytes = live::render_poster(
            "Fin du live",
            "Software and Game Development",
            live::Theme::Dev,
            Some(i),
        )
        .unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 960);
    }
}

#[cfg(test)]
mod audit;
