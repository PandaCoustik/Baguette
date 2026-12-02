mod ending;
use crate::{
    cards::live,
    discord::s,
    store::{App, id},
};
use anyhow::{Context, Result, bail, ensure};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{collections::HashMap, time::Duration};
use tokio_tungstenite::{connect_async, tungstenite::Message};

const OAUTH: &str = "https://id.twitch.tv/oauth2";
const HELIX: &str = "https://api.twitch.tv/helix";
fn key(g: &str, field: &str) -> String {
    format!("twitch/{g}/{field}")
}
fn read(app: &App, g: &str, field: &str) -> Value {
    serde_json::from_str(&app.key(&key(g, field))).unwrap_or(Value::Null)
}
fn save(app: &App, g: &str, field: &str, v: Value) -> Result<()> {
    app.put(&key(g, field), &v.to_string())
}
fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
async fn checked(req: reqwest::RequestBuilder) -> Result<Value> {
    let resp = req
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .context("Twitch inaccessible")?;
    let status = resp.status();
    let v: Value = resp.json().await?;
    ensure!(
        status.is_success(),
        "Twitch {} : {}",
        status.as_u16(),
        s(&v, "message")
    );
    Ok(v)
}
fn helix(app: &App, auth: &Value, path: &str) -> reqwest::RequestBuilder {
    app.http
        .get(app.endpoint(HELIX,path))
        .header("Client-Id", s(auth, "client"))
        .bearer_auth(s(auth, "access"))
}
const DEFAULT_MESSAGE: &str = "Le Panda est en live, viens faire un petit coucou ! ❤️";

fn announcement_text(app: &App, guild: &str) -> String {
    let saved = app.key(&key(guild, "message"));
    if saved.is_empty() {
        DEFAULT_MESSAGE.to_owned()
    } else {
        saved
    }
}

pub async fn action(app: &App, g: &str, a: &Value) -> Result<Value> {
    match s(a, "action") {
        "twitch_status" => Ok(
            json!({"message":announcement_text(app,g),"connected":!read(app,g,"auth").is_null(),"target":read(app,g,"target"),"state":app.key(&key(g,"state"))}),
        ),
        "twitch_message" => {
            let text = s(a, "message").trim();
            ensure!(!text.is_empty(), "Écris un message avant de l’enregistrer.");
            ensure!(
                text.encode_utf16().count() <= 1975,
                "Le message dépasse 1 975 caractères."
            );
            app.put(&key(g, "message"), text)?;
            Ok(json!({"message":text}))
        }
        "twitch_target" => {
            let ch = id(s(a, "channel"))?;
            let role = s(a, "role");
            let login = s(a, "login").trim().to_ascii_lowercase();
            ensure!(
                !login.is_empty()
                    && login.len() <= 25
                    && login
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_'),
                "Identifiant de chaîne Twitch invalide"
            );
            let channel = app.rest("GET", &format!("channels/{ch}"), None).await?;
            ensure!(
                s(&channel, "guild_id") == g && matches!(channel["type"].as_u64(), Some(0 | 5)),
                "Salon texte du serveur requis"
            );
            if !role.is_empty() {
                id(role)?;
                let roles = app.rest("GET", &format!("guilds/{g}/roles"), None).await?;
                ensure!(
                    role != g
                        && roles
                            .as_array()
                            .is_some_and(|rs| rs.iter().any(|r| s(r, "id") == role)),
                    "Rôle absent"
                );
            }
            let channels = target_ids(a, "channels", ch)?;
            ensure!(!channels.is_empty(), "Choisis un salon d’annonce");
            let roles = target_ids(a, "roles", role)?;
            role_suffix(&roles)?;
            for extra in channels.iter().filter(|v| v.as_str() != ch) {
                let c = app.rest("GET", &format!("channels/{extra}"), None).await?;
                ensure!(
                    s(&c, "guild_id") == g && matches!(c["type"].as_u64(), Some(0 | 5)),
                    "Salon extérieur au serveur"
                );
            }
            if roles.iter().any(|v| v != role) {
                let all = app.rest("GET", &format!("guilds/{g}/roles"), None).await?;
                ensure!(
                    roles.iter().all(|v| v != g
                        && all
                            .as_array()
                            .is_some_and(|rs| rs.iter().any(|r| s(r, "id") == v))),
                    "Rôle absent"
                );
            }
            save(
                app,
                g,
                "target",
                json!({"login":login,"channel":ch,"role":role,"channels":channels,"roles":roles}),
            )?;
            Ok(json!(true))
        }
        "twitch_preview" => {
            use base64::Engine;
            let theme = match s(a, "theme") {
                "gaming" => live::Theme::Gaming,
                "dev" => live::Theme::Dev,
                "sunday" => live::Theme::Sunday,
                _ => bail!("Choisis une affiche"),
            };
            let cfg = app.config(g)?;
            let slot = a["slot"]
                .as_u64()
                .map(|v| v as usize)
                .unwrap_or(theme as usize);
            let heading = a["heading"]
                .as_str()
                .unwrap_or(&cfg.live_headings[theme as usize])
                .to_owned();
            let tag =
                if a["ended"] == true && a["image"].as_str().unwrap_or(&cfg.end_image) == "tag" {
                    crate::cards::visual::pick(&cfg, "tag", 5)
                } else {
                    None
                };
            let bg = crate::cards::visual::file(app, g, "live", slot)?;
            let overlay = tag
                .map(|i| crate::cards::visual::file(app, g, "tag", i))
                .transpose()?
                .flatten();
            let title = s(a, "title").to_owned();
            let category = s(a, "category").to_owned();
            ensure!(
                title.chars().count() <= 140 && category.chars().count() <= 120,
                "Titre ou catégorie trop long"
            );
            let _permit = app.render.acquire().await?;
            let bytes = tokio::task::spawn_blocking(move || {
                live::render_custom(
                    &title,
                    &category,
                    theme,
                    tag,
                    bg.as_deref(),
                    overlay.as_deref(),
                    Some(&heading),
                )
            })
            .await??;
            Ok(json!(format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            )))
        }
        "twitch_test" => {
            let channel = id(s(a, "channel"))?;
            let ch = app
                .rest("GET", &format!("channels/{channel}"), None)
                .await?;
            ensure!(
                s(&ch, "guild_id") == g && matches!(ch["type"].as_u64(), Some(0 | 5)),
                "Salon de test invalide"
            );
            let target = read(app, g, "target");
            let login = s(&target, "login");
            ensure!(
                !login.is_empty(),
                "Enregistre d’abord la chaîne et la destination"
            );
            let (theme, title, cat) = match s(a, "theme") {
                "gaming" => (
                    live::Theme::Gaming,
                    "On repart explorer les Terres voilées",
                    "Enshrouded",
                ),
                "dev" => (
                    live::Theme::Dev,
                    "On crée les alertes Twitch de Pandora",
                    "Software and Game Development",
                ),
                "sunday" => (
                    live::Theme::Sunday,
                    "Quelqu’un a lu les commandes ?",
                    "Untitled Goose Game",
                ),
                _ => bail!("Affiche de test inconnue"),
            };
            let body = announcement(login, &announcement_text(app, g), None);
            let cfg = app.config(g)?;
            let slot = a["slot"]
                .as_u64()
                .map(|v| v as usize)
                .unwrap_or(theme as usize);
            let img = render_image(
                app,
                g,
                a["title"].as_str().unwrap_or(title),
                a["category"].as_str().unwrap_or(cat),
                theme,
                slot,
                a["heading"]
                    .as_str()
                    .unwrap_or(&cfg.live_headings[theme as usize]),
            )
            .await?;
            let msg = app.upload(channel, body, img).await?;
            Ok(json!({"message":s(&msg,"id")}))
        }
        "twitch_connect" => {
            let client = s(a, "client").trim();
            ensure!(
                !client.is_empty() && client.len() <= 100,
                "Client ID Twitch requis"
            );
            let v = checked(
                app.http
                    .post(app.endpoint(OAUTH,"device"))
                    .form(&[("client_id", client), ("scopes", "")]),
            )
            .await?;
            let device = s(&v, "device_code").to_owned();
            ensure!(!device.is_empty(), "Code Twitch manquant");
            let flow = uuid::Uuid::new_v4().to_string();
            app.put(&key(g, "flow"), &flow)?;
            let app = app.clone();
            let guild = g.to_owned();
            let client = client.to_owned();
            let mut interval = v["interval"].as_u64().unwrap_or(5).max(5);
            let until = now() + v["expires_in"].as_i64().unwrap_or(600);
            tokio::spawn(async move {
                while now() < until && app.key(&key(&guild, "flow")) == flow {
                    tokio::time::sleep(Duration::from_secs(interval)).await;
                    let Ok(r) = app
                        .http
                        .post(app.endpoint(OAUTH,"token"))
                        .form(&[
                            ("client_id", client.as_str()),
                            ("device_code", &device),
                            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                        ])
                        .send()
                        .await
                    else {
                        continue;
                    };
                    let Ok(t) = r.json::<Value>().await else {
                        continue;
                    };
                    if app.key(&key(&guild, "flow")) != flow {
                        return;
                    }
                    if !s(&t, "access_token").is_empty() {
                        if save(&app,&guild,"auth",json!({"client":client,"access":t["access_token"],"refresh":t["refresh_token"]})).is_ok(){let _=app.put(&key(&guild,"state"),"Autorisation reçue");}
                        return;
                    }
                    let err = s(&t, "message");
                    if err.contains("slow_down") {
                        interval += 5;
                    } else if !err.contains("pending") {
                        break;
                    }
                }
                if app.key(&key(&guild, "flow")) == flow {
                    let _ = app.put(&key(&guild, "state"), "Autorisation expirée ou refusée");
                }
            });
            Ok(json!({"code":v["user_code"],"url":v["verification_uri"]}))
        }
        _ => bail!("Action Twitch inconnue"),
    }
}

async fn session(app: &App, g: &str, websocket_url: &str) -> Result<()> {
    let target = read(app, g, "target");
    let login = s(&target, "login");
    ensure!(!login.is_empty(), "Destination à configurer");
    let mut auth = read(app, g, "auth");
    let validation = app
        .http
        .get(app.endpoint(OAUTH,"validate"))
        .bearer_auth(s(&auth, "access"))
        .send()
        .await?;
    if validation.status().as_u16() == 401 {
        let t = checked(app.http.post(app.endpoint(OAUTH,"token")).form(&[
            ("grant_type", "refresh_token"),
            ("client_id", s(&auth, "client")),
            ("refresh_token", s(&auth, "refresh")),
        ]))
        .await?;
        auth["access"] = t["access_token"].clone();
        auth["refresh"] = t["refresh_token"].clone();
        save(app, g, "auth", auth.clone())?;
    } else {
        validation.error_for_status()?;
    }
    let broadcaster = checked(helix(app, &auth, "users").query(&[("login", login)])).await?;
    let uid = id(s(&broadcaster["data"][0], "id"))?;
    let (mut ws, _) = connect_async(websocket_url).await?;
    let started = tokio::time::Instant::now();
    let mut timeout = 15;
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(timeout), ws.next())
            .await?
            .context("Twitch déconnecté")??;
        let text = match frame {
            Message::Text(t) => t,
            Message::Ping(p) => {
                ws.send(Message::Pong(p)).await?;
                continue;
            }
            Message::Close(_) => break,
            _ => continue,
        };
        let v: Value = serde_json::from_str(&text)?;
        match s(&v["metadata"], "message_type") {
            "session_welcome" => {
                let ss = &v["payload"]["session"];
                timeout = ss["keepalive_timeout_seconds"].as_u64().unwrap_or(10) + 6;
                for kind in ["stream.online", "stream.offline"] {
                    checked(app.http.post(app.endpoint(HELIX,"eventsub/subscriptions")).header("Client-Id",s(&auth,"client")).bearer_auth(s(&auth,"access")).json(&json!({"type":kind,"version":"1","condition":{"broadcaster_user_id":uid},"transport":{"method":"websocket","session_id":ss["id"]}}))).await?;
                }
                announce(app, g, &target, &auth, uid, None).await?;
                app.put(&key(g, "state"), "En écoute sur Twitch")?;
            }
            "notification" if s(&v["metadata"], "subscription_type") == "stream.offline" => {
                let at =
                    chrono::DateTime::parse_from_rfc3339(s(&v["metadata"], "message_timestamp"))?
                        .timestamp();
                ending::close_older(app, g, uid, "", at)?;
            }
            "notification" => {
                announce(
                    app,
                    g,
                    &target,
                    &auth,
                    uid,
                    Some(s(&v["payload"]["event"], "id")),
                )
                .await?;
            }
            "session_reconnect" | "revocation" => break,
            _ => {}
        }
        if app.config(g)?.disabled.iter().any(|m| m == "twitch")
            || started.elapsed() >= Duration::from_secs(3550)
            || read(app, g, "target") != target
            || read(app, g, "auth") != auth
        {
            break;
        }
    }
    Ok(())
}

fn role_suffix(roles: &[String]) -> Result<String> {
    let suffix: String = roles.iter().map(|id| format!(" <@&{id}>")).collect();
    ensure!(roles.len() <= 100 && suffix.len() < 2000, "Trop de rôles de notification pour un message Discord");
    Ok(suffix)
}

fn live_text(text: &str, suffix: &str) -> String {
    let room = 2000 - suffix.len();
    if text.encode_utf16().count() <= room {
        return format!("{text}{suffix}");
    }
    let mut used = 0;
    let prefix: String = text.chars().take_while(|ch| {
        used += ch.len_utf16();
        used < room
    }).collect();
    format!("{prefix}…{suffix}")
}

fn announcement(login: &str, text: &str, live_role: Option<&str>) -> Value {
    let suffix = match live_role {
        None => " Notif Live".to_owned(),
        Some("") => String::new(),
        Some(id) => format!(" <@&{id}>"),
    };
    let roles: Vec<_> = live_role.filter(|id| !id.is_empty()).into_iter().collect();
    json!({
        "content": format!("{text}{suffix}"),
        "allowed_mentions": {"parse": [], "roles": roles},
        "components": [{"type": 1, "components": [{
            "type": 2, "style": 5, "label": "Voir le live sur Twitch",
            "url": format!("https://www.twitch.tv/{login}")
        }]}]
    })
}

async fn render_image(
    app: &App,
    g: &str,
    title: &str,
    cat: &str,
    theme: live::Theme,
    slot: usize,
    heading: &str,
) -> Result<Vec<u8>> {
    let _permit = app.render.acquire().await?;
    let (title, cat) = (title.to_owned(), cat.to_owned());
    let bg = crate::cards::visual::file(app, g, "live", slot)?;
    let heading = heading.to_owned();
    tokio::task::spawn_blocking(move || {
        live::render_custom(
            &title,
            &cat,
            theme,
            None,
            bg.as_deref(),
            None,
            Some(&heading),
        )
    })
    .await?
}
async fn announce(
    app: &App,
    g: &str,
    target: &Value,
    auth: &Value,
    uid: &str,
    expected: Option<&str>,
) -> Result<()> {
    let v = checked(helix(app, auth, "streams").query(&[("user_id", uid)])).await?;
    let stream = &v["data"][0];
    let sid = s(stream, "id");
    ensure!(expected.is_none_or(|event_id| event_id == sid), "Métadonnées du direct en attente");
    ending::close_older(app, g, uid, sid, now())?;
    if sid.is_empty() {
        ensure!(expected.is_none(), "Métadonnées du direct en attente");
        return Ok(());
    }
    id(sid)?;
    let cfg = app.config(g)?;
    if cfg.disabled.iter().any(|m| m == "twitch") {
        return Ok(());
    }
    let destinations = target_ids(target, "channels", s(target, "channel"))?;
    let mut failure = None;
    for channel in destinations {
        if let Err(error) = announce_in(app, g, target, uid, stream, &channel, &cfg).await {
            failure = Some(error);
        }
    }
    failure.map_or(Ok(()), Err)
}
fn target_ids(value: &Value, field: &str, single: &str) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    if let Some(rows) = value[field].as_array() {
        for row in rows {
            let v = id(row.as_str().context("Identifiant invalide")?)?.to_owned();
            if !ids.contains(&v) {
                ids.push(v);
            }
        }
    } else if !single.is_empty() {
        ids.push(id(single)?.to_owned());
    }
    Ok(ids)
}
async fn announce_in(
    app: &App,
    g: &str,
    target: &Value,
    uid: &str,
    stream: &Value,
    channel: &str,
    cfg: &crate::store::Config,
) -> Result<()> {
    let sid = id(s(stream, "id"))?;
    let marker = key(g, &format!("sent/{sid}/{channel}"));
    if !app.key(&marker).is_empty()
        || (channel == s(target, "channel") && !app.key(&key(g, &format!("sent/{sid}"))).is_empty())
    {
        return Ok(());
    }
    let title = s(stream, "title");
    let cat = s(stream, "game_name");
    let theme = live::Theme::configured(
        s(stream, "started_at")
            .parse()
            .context("Date de début Twitch invalide")?,
        s(stream, "game_id"),
        cat,
        cfg,
    );
    let start = chrono::DateTime::parse_from_rfc3339(s(stream, "started_at"))?
        .with_timezone(&chrono_tz::Europe::Paris);
    use chrono::Datelike;
    let rule = cfg.live_rules.as_ref().and_then(|rs| {
        rs.iter().find(|r| {
            r.weekday
                .is_none_or(|d| d == start.weekday().num_days_from_monday())
                && (r.date.is_empty() || r.date == start.date_naive().to_string())
                && (r.category.trim().is_empty() || cat.eq_ignore_ascii_case(r.category.trim()))
        })
    });
    let slot = rule.map(|r| r.slot).unwrap_or(if cfg.live_rules.is_some() {
        0
    } else {
        theme as usize
    });
    let heading = rule
        .map(|r| r.title.clone())
        .unwrap_or_else(|| cfg.live_headings[slot.min(2)].clone());
    let roles = target_ids(target, "roles", s(target, "role"))?;
    let mut body = announcement(s(target, "login"), &announcement_text(app, g), Some(""));
    body["content"] = json!(live_text(s(&body,"content"), &role_suffix(&roles)?));
    body["allowed_mentions"]["roles"] = json!(roles);
    let nonce = (sid.parse::<u64>()? ^ channel.parse::<u64>()?).to_string();
    body["nonce"] = json!(nonce);
    body["enforce_nonce"] = json!(true);
    // After a lost HTTP response, look for our upload before repeating the ping.
    let pending = key(g, &format!("pending/{sid}/{channel}"));
    if !app.key(&pending).is_empty() {
        let recent = app
            .rest(
                "GET",
                &format!("channels/{channel}/messages?limit=100"),
                None,
            )
            .await?;
        let me = app.rest("GET", "users/@me", None).await?;
        if let Some(msg) = recent.as_array().and_then(|rs| {
            rs.iter().find(|m| {
                s(&m["author"], "id") == s(&me, "id")
                    && (s(m, "nonce") == nonce
                        || m["nonce"].as_u64().is_some_and(|n| n.to_string() == nonce))
            })
        }) {
            ending::remember(
                app,
                g,
                uid,
                stream,
                channel,
                s(msg, "id"),
                theme,
                slot,
                &heading,
            )?;
            app.put(&marker, s(msg, "id"))?;
            return Ok(());
        }
        ensure!(
            now() - app.key(&pending).parse::<i64>().unwrap_or(0) < 180,
            "Envoi Discord incertain : vérifier le salon avant de renvoyer"
        );
    }
    let bg = crate::cards::visual::file(app, g, "live", slot)?
        .unwrap_or_else(|| crate::cards::visual::base("live", slot).unwrap().to_vec());
    let img = {
        let _permit = app.render.acquire().await?;
        let (title, cat, heading) = (title.to_owned(), cat.to_owned(), heading.clone());
        tokio::task::spawn_blocking(move || {
            live::render_custom(&title, &cat, theme, None, Some(&bg), None, Some(&heading))
        })
        .await??
    };
    if app.key(&pending).is_empty() {
        app.put(&pending, &now().to_string())?;
    }
    let msg = app.upload(channel, body, img).await?;
    ending::remember(
        app,
        g,
        uid,
        stream,
        channel,
        s(&msg, "id"),
        theme,
        slot,
        &heading,
    )?;
    app.put(&marker, s(&msg, "id"))?;
    Ok(())
}

pub async fn monitor(app: App) {
    tokio::spawn(ending::worker(app.clone()));
    let mut workers = HashMap::new();
    loop {
        let guilds = (|| -> rusqlite::Result<Vec<String>> {
            let db = app.db.lock().unwrap();
            db.prepare("SELECT k FROM secrets WHERE k LIKE 'twitch/%/auth'")?
                .query_map([], |r| r.get(0))?
                .collect()
        })();
        for k in guilds.unwrap_or_default() {
            let Some(g) = k.split('/').nth(1) else {
                continue;
            };
            if workers.contains_key(g) {
                continue;
            }
            let app = app.clone();
            let guild = g.to_owned();
            workers.insert(
                g.to_owned(),
                tokio::spawn(async move {
                    loop {
                        if app
                            .config(&guild)
                            .is_ok_and(|c| c.disabled.iter().any(|m| m == "twitch"))
                        {
                            tokio::time::sleep(Duration::from_secs(15)).await;
                            continue;
                        }
                        let delay = match session(&app, &guild, "wss://eventsub.wss.twitch.tv/ws").await {
                            Ok(()) => 2,
                            Err(e) => {
                                let msg = format!(
                                    "Connexion à vérifier : {}",
                                    e.to_string().split("https://").next().unwrap_or("Twitch")
                                );
                                let _ = app.put(&key(&guild, "state"), &msg);
                                30
                            }
                        };
                        tokio::time::sleep(Duration::from_secs(delay)).await;
                    }
                }),
            );
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}
