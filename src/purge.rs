use crate::{discord::s, store::{App, id}};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use rusqlite::OptionalExtension;
use std::collections::BTreeMap;

impl App {
    pub(crate) async fn delete_moderated_message(&self, guild: &str, room: &str, mid: &str, source: &str) -> Result<Value> {
        let path=format!("channels/{room}/messages/{mid}");
        let mut author=String::new();
        let result:Result<Value>=async {
            self.guild_channel(guild,room).await?;
            if let Ok(message)=self.rest("GET",&path,None).await {
                author=s(&message["author"],"id").to_owned();
            }
            self.rest("DELETE",&path,None).await
        }.await;
        let status=match &result {Ok(_)=>"OK".into(),Err(e)=>format!("Échec : {e}")};
        crate::moderation::log(self,guild,&author,"Suppression d’un message",source,&format!("Message {mid} dans <#{room}>"),&status)?;
        result?;
        Ok(json!({"channel":room,"message":mid,"deleted":true}))
    }

    async fn purge_request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        for _ in 0..2 {
            match self.rest(method,path,body.clone()).await {
                Err(error) => {
                    let message=error.to_string();
                    let delay=message.strip_prefix("Discord 429").and_then(|s|s.split_whitespace().rev().nth(1))
                        .and_then(|s|s.parse::<u64>().ok());
                    let Some(seconds)=delay.filter(|n|*n<=15) else {return Err(error)};
                    tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
                }
                result=>return result,
            }
        }
        self.rest(method,path,body).await
    }

    pub(crate) async fn purge_preview(&self, guild: &str, args: &Value) -> Result<Value> {
        let duration = args["seconds"].as_i64().filter(|n| *n > 0).context("Durée invalide")?;
        let end = chrono::Utc::now().timestamp_millis();
        let start = end.saturating_sub(duration.saturating_mul(1000));
        let snowflake = |ms: i64| ((ms - 1_420_070_400_000).max(0) as u64) << 22;
        let lower = snowflake(start.max(0));
        let upper = snowflake(end);
        let user = args["user"].as_str().context("Auteur invalide")?;
        if !user.is_empty() { id(user)?; }
        let selected = args["channel"].as_str().context("Salon invalide")?;
        let mut rooms = BTreeMap::new();
        let mut errors = Vec::new();
        let mut parents = Vec::new();
        if selected.is_empty() {
            let channels = self.rest("GET", &format!("guilds/{guild}/channels"), None).await?;
            for room in channels.as_array().context("Salons Discord illisibles")? {
                if matches!(room["type"].as_u64(), Some(0 | 2 | 5 | 13)) {
                    rooms.insert(id(s(room, "id"))?.to_owned(), s(room, "name").to_owned());
                }
                if matches!(room["type"].as_u64(), Some(0 | 5 | 15 | 16)) {
                    parents.push((id(s(room, "id"))?.to_owned(), room["type"] == 0, s(room, "name").to_owned()));
                }
            }
            match self.rest("GET", &format!("guilds/{guild}/threads/active"), None).await {
                Ok(threads) => {
                    for thread in threads["threads"].as_array().context("Fils Discord illisibles")? {
                        rooms.insert(id(s(thread, "id"))?.to_owned(), s(thread, "name").to_owned());
                    }
                }
                Err(error) => errors.push(format!("Fils actifs : {error}")),
            }
        } else {
            let room = self.guild_channel(guild, selected).await?;
            ensure!(matches!(room["type"].as_u64(), Some(0 | 2 | 5 | 10 | 11 | 12 | 13)), "Ce salon ne contient pas directement de messages");
            rooms.insert(selected.to_owned(), s(&room, "name").to_owned());
        }
        for (parent, supports_private, name) in parents {
            for &kind in if supports_private { &["public", "private"][..] } else { &["public"][..] } {
                let path = format!("channels/{parent}/threads/archived/{kind}");
                let mut query = format!("{path}?limit=100");
                loop {
                    let page = match self.purge_request("GET", &query, None).await {
                        Ok(page) => page,
                        Err(error) => {
                            let archive = if kind == "private" { "privés" } else { "publics" };
                            errors.push(format!("#{name} · Fils {archive} archivés : {error}"));
                            break;
                        }
                    };
                    let threads = page["threads"].as_array().context("Archives Discord illisibles")?;
                    let mut before = "";
                    for thread in threads {
                        before = s(&thread["thread_metadata"], "archive_timestamp");
                        if chrono::DateTime::parse_from_rfc3339(before)
                            .is_ok_and(|date| date.timestamp_millis() < start) {
                            break;
                        }
                        rooms.insert(id(s(thread, "id"))?.to_owned(), s(thread, "name").to_owned());
                    }
                    if page["has_more"] != true || before.is_empty()
                        || chrono::DateTime::parse_from_rfc3339(before)
                            .is_ok_and(|date| date.timestamp_millis() < start) {
                        break;
                    }
                    let next = format!("{path}?limit=100&before={}", before.replace('+', "%2B"));
                    if next == query { break; }
                    query = next;
                }
            }
        }
        let mut messages = Vec::new();
        let mut capped = false;
        'rooms: for (room, name) in rooms {
            let mut cursor = upper;
            let path = format!("channels/{room}/messages");
            loop {
                let page = match self.purge_request("GET", &format!("{path}?limit=100&before={cursor}"), None).await {
                    Ok(page) => page,
                    Err(error) => {
                        errors.push(format!("#{name} : {error}"));
                        break;
                    }
                };
                let Some(rows) = page.as_array() else {
                    errors.push(format!("#{name} : historique illisible"));
                    break;
                };
                let mut next = cursor;
                for message in rows {
                    let Ok(mid) = s(message, "id").parse::<u64>() else { continue };
                    next = next.min(mid);
                    if mid < lower || mid >= cursor || (!user.is_empty() && s(&message["author"], "id") != user) {
                        continue;
                    }
                    if messages.len() == 200 {
                        capped = true;
                        break 'rooms;
                    }
                    let author = &message["author"];
                    let author_id = s(author, "id");
                    let nick = s(&message["member"], "nick");
                    let saved_nick: Option<String> = if nick.is_empty() && !author_id.is_empty() {
                        self.db.lock().unwrap().query_row(
                            "SELECT nick FROM member_directory WHERE g=? AND u=?",
                            [guild, author_id], |row| row.get(0),
                        ).optional()?
                    } else { None };
                    let author_name = [nick, saved_nick.as_deref().unwrap_or(""), s(author, "global_name"), s(author, "username"), author_id]
                        .into_iter().find(|value| !value.is_empty()).unwrap_or("Auteur inconnu");
                    messages.push(json!({"id":mid.to_string(),"channel":room,"name":name,"author":author_name,
                        "timestamp":message["timestamp"],"content":s(message,"content"),
                        "attachments":message["attachments"].as_array().into_iter().flatten().map(|a|s(a,"filename")).collect::<Vec<_>>(),
                        "embeds":message["embeds"].as_array().map_or(0,Vec::len)}));
                }
                if rows.len() < 100 || next >= cursor || next <= lower { break; }
                cursor = next;
            }
        }
        let token = uuid::Uuid::new_v4().to_string();
        {
            let db = self.db.lock().unwrap();
            db.execute("DELETE FROM purge_previews WHERE expires <= unixepoch()", [])?;
            db.execute("INSERT INTO purge_previews VALUES(?,?,unixepoch()+600,?)",
                rusqlite::params![token,guild,json!({"user":user,"messages":messages.iter().map(|m|json!({"id":m["id"],"channel":m["channel"],"name":m["name"]})).collect::<Vec<_>>()}).to_string()])?;
        }
        Ok(json!({"token":token,"messages":messages,"errors":errors,"capped":capped}))
    }

    pub(crate) async fn purge_messages(&self, guild: &str, args: &Value) -> Result<Value> {
        ensure!(args["confirmed"] == true, "Confirmation requise");
        let token = uuid::Uuid::parse_str(s(args,"token"))?.to_string();
        let data:String = self.db.lock().unwrap().query_row(
            "DELETE FROM purge_previews WHERE token=? AND g=? AND expires>unixepoch() RETURNING v",
            rusqlite::params![token,guild], |row| row.get(0),
        ).context("Aperçu expiré ou déjà utilisé")?;
        let snapshot:Value = serde_json::from_str(&data)?;
        let rows = snapshot["messages"].as_array().context("Aperçu illisible")?;
        let mut groups: BTreeMap<(&str,&str),Vec<&str>> = BTreeMap::new();
        for row in rows {
            groups.entry((s(row,"channel"),s(row,"name"))).or_default().push(s(row,"id"));
        }
        let mut deleted=0;
        let mut errors=Vec::new();
        for ((room,name), ids) in groups {
            let path=format!("channels/{room}/messages");
            let cutoff=chrono::Utc::now().timestamp_millis()-13*86_400_000;
            let (recent,mut individual):(Vec<_>,Vec<_>)=ids.into_iter().partition(|id| {
                id.parse::<u64>().is_ok_and(|n| ((n>>22) as i64)+1_420_070_400_000>=cutoff)
            });
            for chunk in recent.chunks(100) {
                if chunk.len()>1 && self.purge_request("POST",&format!("{path}/bulk-delete"),Some(json!({"messages":chunk}))).await.is_ok(){
                    deleted+=chunk.len();
                } else {
                    individual.extend_from_slice(chunk);
                }
            }
            for mid in individual {
                match self.purge_request("DELETE",&format!("{path}/{mid}"),None).await {
                    Ok(_)=>deleted+=1,
                    Err(error)=>errors.push(format!("#{name} · Message {mid} : {error}")),
                }
            }
        }
        let user=s(&snapshot,"user");
        let reason=format!("Suppression de {} messages présentés dans l’aperçu",rows.len());
        let outcome=format!("{deleted} supprimés, {} échecs",errors.len());
        crate::moderation::log(self,guild,user,"Suppression de masse","Console locale",&reason,&outcome)?;
        let alert=self.config(guild)?.moderation.alert_channel;
        if !alert.is_empty() {
            let target=if user.is_empty() {"Tous les auteurs".to_owned()}else{format!("<@{user}>")};
            if let Err(error)=self.post(&alert,json!({"content":format!("**Suppression de masse** · {target}\n{outcome}"),"allowed_mentions":{"parse":[]}})).await {
                crate::moderation::log(self,guild,user,"Alerte staff","Console locale",&reason,&error.to_string())?;
                errors.push(format!("Alerte staff : {error}"));
            }
        }
        Ok(json!({"deleted":deleted,"errors":errors}))
    }
}

#[tokio::test]
async fn purge_consumes_only_the_server_snapshot_once() {
    use axum::{Router, extract::Request, response::IntoResponse};
    use std::sync::{Arc,Mutex};
    let mut app=App::init(std::path::Path::new(":memory:")).unwrap();
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    app.fixture_url=Some(format!("http://{}",listener.local_addr().unwrap()));
    let calls=Arc::new(Mutex::new(Vec::new()));
    let capture=calls.clone();
    let mid=(((chrono::Utc::now().timestamp_millis()-1-1_420_070_400_000) as u64)<<22).to_string();
    let router=Router::new().fallback(move |req:Request| {
        let capture=capture.clone();
        let mid=mid.clone();
        async move {
            let path=req.uri().path();
            match (req.method().as_str(),path) {
                ("GET","/channels/10")=>axum::Json(json!({"guild_id":"1","type":0,"name":"test"})).into_response(),
                ("GET","/channels/10/messages")=>axum::Json(json!([
                    {"id":mid,"author":{"id":"20"},"content":"aperçu"},
                    {"id":(mid.parse::<u64>().unwrap()+1).to_string(),"author":{"id":"21"},"content":"hors filtre"}
                ])).into_response(),
                ("DELETE",_)=>{
                    capture.lock().unwrap().push(path.to_owned());
                    axum::http::StatusCode::NO_CONTENT.into_response()
                }
                _=>axum::http::StatusCode::NOT_FOUND.into_response(),
            }
        }
    });
    let server=tokio::spawn(async move{axum::serve(listener,router).await.unwrap()});
    let preview=app.purge_preview("1",&json!({"channel":"10","seconds":60,"user":"20"})).await.unwrap();
    assert_eq!(preview["messages"].as_array().unwrap().len(),1);
    assert!(calls.lock().unwrap().is_empty());
    let mut request=json!({"token":preview["token"],"confirmed":false,"channel":"99"});
    assert!(app.purge_messages("1",&request).await.is_err());
    request["confirmed"]=json!(true);
    assert!(app.purge_messages("2",&request).await.is_err());
    assert_eq!(app.purge_messages("1",&request).await.unwrap()["deleted"],1);
    assert_eq!(*calls.lock().unwrap(),vec![format!("/channels/10/messages/{}",s(&preview["messages"][0],"id"))]);
    assert!(app.purge_messages("1",&request).await.is_err());
    server.abort();
}
