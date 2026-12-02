use crate::{
    cards::card,
    discord::{rules, s},
    store::*,
};
use anyhow::{Context as _, Result, ensure};
use base64::Engine;
use rusqlite::params;
use serde_json::{Value, json};
use serenity::{
    all::{Client, Context, EventHandler, GatewayIntents, Interaction, Member, Message, Ready},
    async_trait,
};
use std::{collections::HashMap, sync::Mutex};
struct Handler {
    app: App,
    parents: Mutex<HashMap<String, String>>,
    active_threads: Mutex<std::collections::HashSet<String>>,
    images: tokio::sync::Semaphore,
    registered: Mutex<std::collections::HashSet<String>>,
    raid: Mutex<crate::moderation::RaidTracker>,
}
fn report(r: Result<()>) {
    if let Err(e) = r {
        eprintln!(
            "Événement Discord : {}",
            e.to_string()
                .split("https://")
                .next()
                .unwrap_or("échec réseau")
        );
    }
}
pub async fn run(app: App) {
    let mut token = String::new();
    loop {
        let next = app.key("discord");
        if next.is_empty() {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            continue;
        }
        token.clone_from(&next);
        let filter_enabled = || app.moderation_intent.load(std::sync::atomic::Ordering::Relaxed);
        let filtering = filter_enabled();
        let mut intents =
            GatewayIntents::GUILDS | GatewayIntents::GUILD_MEMBERS | GatewayIntents::GUILD_MESSAGES;
        if filtering { intents |= GatewayIntents::MESSAGE_CONTENT; }
        let handler = Handler {
            app: app.clone(),
            parents: Mutex::default(),
            active_threads: Mutex::default(),
            images: tokio::sync::Semaphore::new(2),
            registered: Mutex::default(),
            raid: Mutex::default(),
        };
        match Client::builder(&token, intents)
            .event_handler(handler)
            .await
        {
            Ok(mut cli) => {
                let shards = cli.shard_manager.clone();
                let task = tokio::spawn(async move { cli.start().await });
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    if task.is_finished() || app.key("discord") != token || filtering != filter_enabled() {
                        shards.shutdown_all().await;
                        break;
                    }
                }
                let _ = task.await;
            }
            Err(_) => {}
        }
        app.gateway
            .send_replace("Déconnecté · vérifier le token et Server Members Intent et Message Content Intent".into());
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
}
#[async_trait]
impl EventHandler for Handler {
    async fn ready(&self, _: Context, r: Ready) {
        self.app
            .gateway
            .send_replace(format!("Connecté · {}", r.user.name));
        let app_id = r.application.id.to_string();
        let mut synced = true;
        for guild in &r.guilds {
            if let Err(error) = self.register_commands(&guild.id.to_string(), &app_id).await {
                report(Err(error));
                synced = false;
            }
        }
        if synced {
            report(
                self.app
                    .rest(
                        "PUT",
                        &format!("applications/{app_id}/commands"),
                        Some(json!([])),
                    )
                    .await
                    .map(|_| ()),
            );
        }
    }
    async fn guild_create(&self, ctx: Context, guild: serenity::all::Guild, _is_new: Option<bool>) {
        if let Some(app_id) = ctx.http.application_id() {
            report(
                self.register_commands(&guild.id.to_string(), &app_id.to_string())
                    .await,
            );
        }
    }
    async fn guild_delete(
        &self,
        _: Context,
        group: serenity::all::UnavailableGuild,
        _: Option<serenity::all::Guild>,
    ) {
        if !group.unavailable {
            self.registered
                .lock()
                .unwrap()
                .remove(&group.id.to_string());
        }
    }
    async fn message(&self, ctx: Context, m: Message) {
        if let Some(g)=m.guild_id {
            let result:Result<()> = async {
                if m.webhook_id.is_some() || (m.author.bot && ctx.http.application_id().is_none_or(|id| id.get()==m.author.id.get())) {return Ok(())}
                let guild=g.to_string();
                let policy=self.app.config(&guild)?.moderation;
                let rule=&policy.raid;
                let user=m.author.id.to_string();
                let channel=m.channel_id.to_string();
                if !rule.enabled || rule.exempt_users.contains(&user) || rule.exempt_channels.contains(&channel)
                    || (!rule.exempt_roles.is_empty() && m.member.as_ref().is_none_or(|member| member.roles.iter().any(|id|rule.exempt_roles.contains(&id.to_string())))) {
                    return Ok(())
                }
                let sent=((m.id.get() >> 22) as i64)+1_420_070_400_000;
                let detected=self.raid.lock().unwrap().hit(&guild,&user,&channel,sent,chrono::Utc::now().timestamp_millis(),rule);
                if detected {crate::moderation::raid_response(&self.app,&guild,&user,&policy).await?;}
                Ok(())
            }.await;
            report(result);
        }
        if m.author.bot {
            return;
        }
        if let Some(g) = m.guild_id {
            report(self.message_event(&g.to_string(), &ctx, &m).await)
        }
    }
    async fn message_update(&self, _: Context, _: Option<Message>, _: Option<Message>, e: serenity::all::MessageUpdateEvent) {
        if let (Some(g),Some(content))=(e.guild_id,e.content) {
            let result:Result<()> = async {
                let policy=self.app.config(&g.to_string())?.moderation;
                if !policy.enabled || policy.matched(&content).is_none() {return Ok(())}
                let ch=e.channel_id.to_string();
                let mid=e.id.to_string();
                let author=if let Some(user)=e.author {if user.bot{return Ok(())} user.id.to_string()}else{
                    let msg=self.app.rest("GET",&format!("channels/{ch}/messages/{mid}"),None).await?;
                    if msg["author"]["bot"]==true || msg["content"].as_str()!=Some(content.as_str()){return Ok(())}
                    crate::store::id(s(&msg["author"],"id"))?.to_owned()
                };
                crate::moderation::apply(&self.app,&policy,&g.to_string(),&ch,&author,&mid,&content).await?;
                Ok(())
            }.await;
            report(result);
        }
    }
    async fn guild_member_addition(&self, _: Context, m: Member) {
        report(crate::membership::remember(&self.app, &m));
        if !m.user.bot {
            report(crate::membership::arrival(&self.app, &m));
        }
        report(self.welcome(m).await)
    }
    async fn guild_member_update(&self, _: Context, _: Option<Member>, _: Option<Member>, event: serenity::all::GuildMemberUpdateEvent) {
        report(crate::membership::remember_update(&self.app, &event));
    }
    async fn guild_member_removal(
        &self,
        _: Context,
        guild: serenity::all::GuildId,
        user: serenity::all::User,
        _: Option<Member>,
    ) {
        if !user.bot {
            report(crate::membership::departure(
                &self.app,
                &guild.to_string(),
                &user.id.to_string(),
            ));
        }
    }
    async fn interaction_create(&self, _: Context, i: Interaction) {
        let v = match i {
            Interaction::Command(c) => serde_json::to_value(c),
            Interaction::Component(c) => serde_json::to_value(c),
            _ => return,
        };
        if let Ok(v) = v {
            report(self.interact(v).await)
        }
    }
}
impl Handler {
    async fn register_commands(&self, g: &str, app_id: &str) -> Result<()> {
        let _guard = self.app.settings_write.lock().await;
        if self.registered.lock().unwrap().contains(g) {
            return Ok(());
        }
        self.app
            .sync_commands(g, app_id, &self.app.config(g)?)
            .await?;
        self.registered.lock().unwrap().insert(g.to_owned());
        Ok(())
    }

    async fn message_event(&self, g: &str, ctx: &Context, m: &Message) -> Result<()> {
        let c = self.app.config(g)?;
        let ch = m.channel_id.to_string();
        let u = m.author.id.to_string();
        let mid = m.id.to_string();
        if crate::moderation::apply(&self.app,&c.moderation,g,&ch,&u,&mid,&m.content).await? {return Ok(())}
        let me = ctx
            .http
            .application_id()
            .map(|x| x.to_string())
            .unwrap_or_default();
        let mentioned = !c.disabled.iter().any(|m| m == "image")
            && !c.images.is_empty()
            && m.mentions.iter().any(|x| x.id.to_string() == me);
        let image_channel = if !mentioned || ch == c.images {
            mentioned
        } else {
            let actual = self
                .app
                .rest("GET", &format!("channels/{ch}"), None)
                .await?;
            actual["type"] == 11 && s(&actual, "parent_id") == c.images
        };
        if image_channel {
            let permitted = c.open
                || c.users.contains(&u)
                || m.member
                    .as_ref()
                    .is_some_and(|p| p.roles.iter().any(|r| c.roles.contains(&r.to_string())));
            if permitted {
                let prompt = m
                    .content
                    .replace(&format!("<@{me}>"), "")
                    .replace(&format!("<@!{me}>"), "");
                let r = self
                    .generate(
                        g,
                        &ch,
                        &mid,
                        &u,
                        &m.author.name,
                        prompt.trim(),
                        ch == c.images,
                        &m.attachments,
                    )
                    .await;
                if let Err(e) = r {
                    let msg = e.to_string();
                    self.app.post(&ch,json!({"content":if msg.contains("http"){ "Échec de la génération ou de l’envoi." }else{&msg},"allowed_mentions":{"parse":[]}})).await?;
                }
            }
        }
        if c.disabled.iter().any(|m| m == "xp")
            || c.xp.is_empty()
            || (ch == c.bot_channel && !c.xp.contains_key(&ch))
        {
            return Ok(());
        }
        let parent = if c.xp.contains_key(&ch) {
            ch.clone()
        } else {
            let cached = self.parents.lock().unwrap().get(&ch).cloned();
            match cached {
                Some(p) => p,
                None => {
                    let info = self
                        .app
                        .rest("GET", &format!("channels/{ch}"), None)
                        .await?;
                    let p = if [10, 11, 12].contains(&info["type"].as_i64().unwrap_or(0)) {
                        s(&info, "parent_id")
                    } else {
                        ""
                    }
                    .to_string();
                    let mut cache = self.parents.lock().unwrap();
                    if cache.len() >= 512 {
                        cache.clear()
                    }
                    cache.insert(ch.clone(), p.clone());
                    p
                }
            }
        };
        if let Some(&amount) = c.xp.get(&parent).filter(|x| **x > 0) {
            let gain = amount + if ch == mid { c.post_bonus } else { 0 };
            if self.app.award(g, &u, &mid, gain, c.cooldown, None)? {
                self.app.ranks(g, &u, &c, gain, &c.bot_channel).await?
            }
        }
        Ok(())
    }
    async fn welcome(&self, m: Member) -> Result<()> {
        let g = m.guild_id.to_string();
        let config = self.app.config(&g)?;
        let channel = config.welcome.clone();
        if !channel.is_empty() && !config.disabled.iter().any(|m| m == "welcome") {
            self.app.send_welcome(&g, &channel, config, m).await?;
        }
        Ok(())
    }
    async fn interact(&self, v: Value) -> Result<()> {
        let g = s(&v, "guild_id");
        if g.is_empty() {
            return Ok(());
        }
        let c = self.app.config(g)?;
        let cb = format!("interactions/{}/{}/callback", s(&v, "id"), s(&v, "token"));
        let data = &v["data"];
        if !data["name"].is_string() && s(data, "custom_id") != "wave" {
            return Ok(());
        }
        let ruleset = c.command_rules();
        let rule = ruleset.get(s(data, "name"));
        if data["name"].is_string() && !rule.is_some_and(|r| r.permitted(&v)) {
            self.app.rest("POST",&cb,Some(json!({"type":4,"data":{"content":"Commande indisponible pour toi dans ce salon.","flags":64}}))).await?;
            return Ok(());
        }
        let command = rule.map(|r| r.action.as_str()).unwrap_or("");
        if let Some(r) = rule.filter(|r| r.management()) {
            self.app
                .rest("POST", &cb, Some(json!({"type":5,"data":{"flags":64}})))
                .await?;
            let text = self
                .app
                .slash_action(g, &v, r)
                .await
                .unwrap_or_else(|e| format!("Action refusée : {e}"));
            self.app.slash_result(&v,text).await?;
            return Ok(());
        }
        let module_scope = rule.is_none_or(|r| r.scope == "module");
        let user = &v["member"]["user"];
        if matches!(command, "budget" | "moi") {
            self.app
                .rest("POST", &cb, Some(json!({"type":5,"data":{"flags":64}})))
                .await?;
            let uid = user
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or(s(&v["user"], "id"));
            let ch = s(&v, "channel_id");
            let permitted = c.open
                || c.users.iter().any(|id| id == uid)
                || v["member"]["roles"].as_array().is_some_and(|rs| {
                    rs.iter()
                        .any(|r| r.as_str().is_some_and(|id| c.roles.iter().any(|x| x == id)))
                });
            let inside = if c.disabled.iter().any(|m| m == "image")
                || !permitted
                || (module_scope && c.images.is_empty())
                || uid.is_empty()
            {
                false
            } else if !module_scope || ch == c.images {
                true
            } else {
                let channel = self
                    .app
                    .rest("GET", &format!("channels/{ch}"), None)
                    .await
                    .unwrap_or(Value::Null);
                channel["type"] == 11 && s(&channel, "parent_id") == c.images
            };
            let text = if inside {
                self.app.image_budget_text(
                    g,
                    if command == "moi" { Some(uid) } else { None },
                    &c,
                )?
            } else {
                "Commande réservée aux membres autorisés dans le salon Image Gen et ses fils."
                    .into()
            };
            self.app
                .rest(
                    "PATCH",
                    &format!(
                        "webhooks/{}/{}/messages/@original",
                        s(&v, "application_id"),
                        s(&v, "token")
                    ),
                    Some(json!({"content":text,"allowed_mentions":{"parse":[]}})),
                )
                .await?;
            return Ok(());
        }
        if s(data, "custom_id") == "wave" {
            let m = s(&v["message"], "id");
            let u = s(user, "id");
            let (count, names) = {
                let db = self.app.db.lock().unwrap();
                db.execute("INSERT OR IGNORE INTO waves VALUES(?,?)", [m, u])?;
                let count: i64 =
                    db.query_row("SELECT COUNT(*) FROM waves WHERE m=?", [m], |r| r.get(0))?;
                let mut q = db.prepare("SELECT u FROM waves WHERE m=? ORDER BY rowid LIMIT 18")?;
                let names = q
                    .query_map([m], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                (count, names)
            };
            let mut buttons = v["message"]["components"].clone();
            buttons[0]["components"][0]["label"] = json!(format!("Faire coucou 👋 · {count}"));
            self.app
                .rest(
                    "POST",
                    &cb,
                    Some(json!({"type":7,"data":{"components":buttons,"embeds":[{"description":format!("👋 {}",names.iter().map(|id|format!("<@{id}>")).collect::<Vec<_>>().join(" · "))}],"allowed_mentions":{"parse":[]}}})),
                )
                .await?;
            return Ok(());
        }
        if c.disabled.iter().any(|m| m == "xp")
            || (module_scope && !c.rule_channels().iter().any(|ch| ch == s(&v, "channel_id")))
        {
            self.app.rest("POST",&cb,Some(json!({"type":4,"data":{"content":"Utilise le salon de commandes XP configuré.","flags":64}}))).await?;
            return Ok(());
        }
        if command == "xp-regles" {
            self.app.rest("POST",&cb,Some(json!({"type":4,"data":{"content":rules(&c),"allowed_mentions":{"parse":[]}}}))).await?;
            return Ok(());
        }
        let uid = data["options"][0]["value"]
            .as_str()
            .unwrap_or(s(user, "id"));
        let target = data["resolved"]["users"].get(uid).unwrap_or(user);
        let name = target["global_name"]
            .as_str()
            .unwrap_or(s(target, "username"));
        let xp = self.app.points(g, uid)?;
        let current = c.ranks.iter().filter(|r| r.xp <= xp).max_by_key(|r| r.xp);
        let next = c.ranks.iter().filter(|r| r.xp > xp).min_by_key(|r| r.xp);
        let detail = match next {
            Some(r) if command == "profil" => format!(
                "{xp} XP · encore {} XP pour atteindre <@&{}>",
                r.xp - xp,
                r.role
            ),
            Some(r) => format!("{xp} XP · encore {} XP", r.xp - xp),
            None => format!("{xp} XP"),
        };
        let rank = current
            .map(|r| format!("<@&{}>", r.role))
            .unwrap_or("Débutant".into());
        let member_roles = if uid == s(user, "id") {
            &v["member"]["roles"]
        } else {
            &data["resolved"]["members"][uid]["roles"]
        };
        let rank = if command == "profil" {
            crate::cards::special_role(g, &c, member_roles)
                .map(|(id, _)| format!("<@&{id}>"))
                .unwrap_or(rank)
        } else {
            rank
        };
        let summary = format!("{name} · {rank} · {detail}");
        self.app
            .rest(
                "POST",
                &cb,
                Some(json!({"type":4,"data":{"content":summary,"allowed_mentions":{"parse":[]}}})),
            )
            .await?;
        if command == "profil" {
            let png = crate::cards::profile(&self.app, g, &c, target, member_roles, xp).await?;
            let form = reqwest::multipart::Form::new().part(
                "files[0]",
                reqwest::multipart::Part::bytes(png).file_name("profil.png"),
            );
            self.app
                .http
                .patch(self.app.endpoint("https://discord.com/api/v10",&format!(
                    "webhooks/{}/{}/messages/@original",
                    s(&v, "application_id"),
                    s(&v, "token")
                )))
                .multipart(form)
                .send()
                .await?
                .error_for_status()?;
        }
        Ok(())
    }
    async fn generate(
        &self,
        g: &str,
        ch: &str,
        m: &str,
        u: &str,
        name: &str,
        prompt: &str,
        create_thread: bool,
        attachments: &[serenity::all::Attachment],
    ) -> Result<()> {
        let dest = if create_thread {
            let thread=self.app.rest("POST",&format!("channels/{ch}/messages/{m}/threads"),Some(json!({"name":if prompt.is_empty(){"Image Gen".into()}else{prompt.chars().take(80).collect::<String>()},"auto_archive_duration":1440}))).await?;
            s(&thread, "id").to_owned()
        } else {
            ch.to_owned()
        };
        ensure!(
            self.active_threads.lock().unwrap().insert(dest.clone()),
            "Une image est déjà en cours dans ce fil. Attends sa publication."
        );
        let mut message = String::new();
        let result:Result<()> = async {
        let receipt=self.app.post(&dest,json!({"content":"Demande reçue · vérification du budget et envoi au générateur…","allowed_mentions":{"parse":[]}})).await?;
        message = crate::store::id(s(&receipt, "id"))?.to_owned();
        let _slot = self
            .images
            .try_acquire()
            .context("Deux générations sont en cours. Réessaie dans un instant.")?;
        ensure!(
            !prompt.is_empty() && prompt.len() <= 2000,
            "Indique une description de 1 à 2 000 octets."
        );
        let server_key=self.app.key(&format!("image/{g}"));
        let key=if server_key.is_empty(){self.app.key("image")}else{server_key};
        ensure!(!key.is_empty(), "La clé image doit être configurée.");
        use crate::planner::{Reference,Plan,MODEL};
        ensure!(attachments.len()<=4,"Joins quatre images au maximum.");
        let mut refs=Vec::new();
        for photo in attachments{
            ensure!(photo.size as usize<=PHOTO_LIMIT && photo.width.is_some(),"Référence invalide ou supérieure à 24 Mio.");
            refs.push(Reference{url:photo.url.clone(),origin:"pièce jointe actuelle".into(),width:photo.width.unwrap_or(0) as u64,height:photo.height.unwrap_or(0) as u64});
        }
        let current=refs.len();
        let mut history=Vec::new();
        let assistant=self.app.config(g)?.assistant;
        if assistant && !create_thread{
            let recent=self.app.rest("GET",&format!("channels/{dest}/messages?before={m}&limit=12"),None).await?;
            for msg in recent.as_array().into_iter().flatten().rev(){
                let text=s(msg,"content").chars().take(400).collect::<String>();
                history.push(json!({"texte":text,"bot":msg["author"]["bot"]==true,"id":msg["id"]}));
            }
            for msg in recent.as_array().into_iter().flatten().filter(|x|x["author"]["bot"]!=true){
                for attachment in msg["attachments"].as_array().into_iter().flatten(){
                    if refs.len()>=3 || attachment["width"].as_u64().is_none(){continue}
                    refs.push(Reference{url:s(attachment,"url").into(),origin:format!("message précédent {}",s(msg,"id")),width:attachment["width"].as_u64().unwrap_or(0),height:attachment["height"].as_u64().unwrap_or(0)});
                }
            }
        }
        if refs.len()<4 {if let Some(previous)=self.app.latest_image(g,&dest)?{
            let original=self.app.rest("GET",&format!("channels/{dest}/messages/{previous}"),None).await;
            if let Some(pic)=original.as_ref().ok().and_then(|x|x["attachments"].as_array()).and_then(|a|a.iter().find(|x|x["filename"]=="pandora.png")){
                refs.push(Reference{url:s(pic,"url").into(),origin:"dernière image publiée".into(),width:pic["width"].as_u64().unwrap_or(1024),height:pic["height"].as_u64().unwrap_or(1024)});
            }else if refs.is_empty(){anyhow::bail!("La dernière image est inaccessible. Joins une nouvelle référence.")}
        }}
        let plan=if assistant{crate::planner::analyze(&self.app,&key,g,m,u,name,prompt,&refs,&json!(history)).await?}else{
            let n=if current>0{current}else{refs.len()};let size=refs.first().map(|r|if r.width>r.height{"1536x1024"}else if r.width<r.height{"1024x1536"}else{"1024x1024"}).unwrap_or("1024x1024");
            Plan{action:if n>0{"edit"}else{"create"}.into(),text:prompt.into(),size:size.into(),refs:(0..n).collect()}
        };
        if plan.action=="reply"{self.app.rest("PATCH",&format!("channels/{dest}/messages/{message}"),Some(json!({"content":plan.text.chars().take(1900).collect::<String>(),"allowed_mentions":{"parse":[]}}))).await?;return Ok(())}
        let editing=!plan.refs.is_empty();
        let request=if editing{
            let mut form=reqwest::multipart::Form::new().text("model",MODEL).text("size",plan.size.clone()).text("quality","medium").text("stream","true").text("output_format","png").text("prompt",plan.text.clone());
            for idx in &plan.refs{let url=&refs[*idx].url;
            ensure!(url.starts_with("https://cdn.discordapp.com/attachments/"),"Source Discord inattendue.");
            let mut response=self.app.http.get(self.app.endpoint("https://cdn.discordapp.com",url.trim_start_matches("https://cdn.discordapp.com/"))).send().await?.error_for_status()?;
            let mut bytes=Vec::new();
            while let Some(chunk)=response.chunk().await?{
                ensure!(bytes.len()+chunk.len()<=PHOTO_LIMIT,"La photo dépasse 24 Mio.");
                bytes.extend_from_slice(&chunk);
            }
            let (mime,filename)=photo_format(&bytes)?;
            form=form.part("image[]",reqwest::multipart::Part::bytes(bytes).file_name(filename).mime_str(mime)?);
            }
            self.app.http.post(self.app.endpoint("https://api.openai.com/v1","images/edits")).multipart(form)
        }else{
            self.app.http.post(self.app.endpoint("https://api.openai.com/v1","images/generations")).json(&json!({"model":MODEL,"prompt":plan.text,"size":plan.size,"quality":"medium","stream":true,"partial_images":0,"n":1,"output_format":"png"}))
        };
        let reserve=500_000 + 250_000 * plan.refs.len() as i64;
        self.app.reserve(g,m,u,name,prompt,reserve)?;
        let r=request.bearer_auth(key).send().await?;
        if !r.status().is_success() {
            if r.status().is_client_error() {
                self.app
                    .db
                    .lock()
                    .unwrap()
                    .execute("UPDATE jobs SET cost=0,status='refusé' WHERE m=?", [m])?;
            }
            let status=r.status().as_u16(); let body=r.json::<Value>().await.unwrap_or_default(); anyhow::bail!("{}",image_error(&body,status))
        }
        let _=self.app.rest("PATCH",&format!("channels/{dest}/messages/{message}"),Some(json!({"content":"Génération en cours…","allowed_mentions":{"parse":[]}}))).await;
        let v=completed_image(r).await?;
        let cost = match (
            v["usage"]["input_tokens"].as_i64(),
            v["usage"]["output_tokens"].as_i64(),
        ) {
            (Some(i), Some(o)) => i * 5 + o * 30 + 3 * v["usage"]["input_tokens_details"]["image_tokens"].as_i64().unwrap_or(if editing {i} else {0}),
            _ => reserve,
        };
        self.app.db.lock().unwrap().execute(
            "UPDATE jobs SET cost=?,status='généré, envoi en attente' WHERE m=?",
            params![cost, m],
        )?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(v["b64_json"].as_str().context("Image absente")?)?;
        let published=self.app.upload_message(&dest,Some(&message),json!({"content":"","attachments":[{"id":0,"filename":"pandora.png"}],"allowed_mentions":{"parse":[]}}),bytes).await?;
        self.app.db.lock().unwrap().execute(
            "UPDATE jobs SET channel=?,message=?,status='publié' WHERE m=?",
            params![dest, s(&published,"id"), m],
        )?;
        let hint=self.app.post(&dest,json!({"content":"Pour retoucher la dernière image de ce fil, mentionne le bot et décris tes modifications. Chaque retouche utilise le budget Image Gen.","allowed_mentions":{"parse":[]}})).await;
        report(hint.map(|_|()));
        Ok(())
        }.await;
        self.active_threads.lock().unwrap().remove(&dest);
        if let Err(e) = result {
            let error = e.to_string();
            let detail = if error.contains("https://") {
                "Erreur réseau pendant la génération ou la publication."
            } else {
                &error
            };
            let body = json!({"content":format!("Impossible de terminer : {detail}"),"allowed_mentions":{"parse":[]}});
            if message.is_empty() {
                self.app.post(&dest, body).await?;
            } else {
                self.app
                    .rest(
                        "PATCH",
                        &format!("channels/{dest}/messages/{message}"),
                        Some(body),
                    )
                    .await?;
            }
        }
        Ok(())
    }
}

fn image_error(v: &Value, status: u16) -> String {
    let e = v.get("error").unwrap_or(v);
    match s(e, "code") {
        "insufficient_quota" | "billing_hard_limit_reached" => {
            "Crédits API épuisés ou plafond de facturation atteint.".into()
        }
        "invalid_api_key" => "Clé API image refusée.".into(),
        _ if status >= 500 => "Service image temporairement indisponible. Facturation incertaine, réservation conservée.".into(),
        _ if status == 429 => "Limite de requêtes du service image atteinte.".into(),
        _ => format!(
            "Service image ({status}) · {}",
            e["message"]
                .as_str()
                .unwrap_or("Génération indisponible")
                .chars()
                .take(350)
                .collect::<String>()
        ),
    }
}
async fn completed_image(mut response: reqwest::Response) -> Result<Value> {
    let mut line = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        for part in chunk.split_inclusive(|b| *b == 10) {
            line.extend_from_slice(part);
            ensure!(line.len() < 64 * 1024 * 1024, "Image trop volumineuse");
            if line.last() != Some(&10) {
                continue;
            }
            if let Some(raw) = line.strip_prefix(b"data:") {
                if let Ok(v) = serde_json::from_slice::<Value>(raw) {
                    if v["type"] == "error" || v.get("error").is_some() {
                        anyhow::bail!("{}", image_error(&v, 200))
                    }
                    if v["type"] == "image_generation.completed"
                        || v["type"] == "image_edit.completed"
                    {
                        return Ok(v);
                    }
                }
            }
            line.clear();
        }
    }
    anyhow::bail!("Flux interrompu avant la réception de l’image.")
}

const PHOTO_LIMIT: usize = 24 * 1024 * 1024;
fn photo_format(bytes: &[u8]) -> Result<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok(("image/png", "reference.png"))
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Ok(("image/jpeg", "reference.jpg"))
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Ok(("image/webp", "reference.webp"))
    } else {
        anyhow::bail!("Format non pris en charge. Envoie une photo JPEG, PNG ou WebP.")
    }
}
#[test]
fn phone_photo_formats() {
    assert_eq!(photo_format(&[255, 216, 255, 224]).unwrap().0, "image/jpeg");
    assert_eq!(photo_format(b"RIFF1234WEBP").unwrap().0, "image/webp");
    assert!(photo_format(b"ftypheic").is_err());
}

impl App {
    pub(crate) async fn send_welcome(
        &self,
        g: &str,
        channel: &str,
        mut c: Config,
        m: Member,
    ) -> Result<Value> {
        c.background = if c.welcome_gallery || c.common_profiles {
            String::new()
        } else {
            self.background(g)?
        };
        let guild = self.rest("GET", &format!("guilds/{g}"), None).await?;
        let server = s(&guild, "name");
        let mention = format!("<@{}>", m.user.id);
        let mut body = json!({"content":c.greeting.replace("{membre}",&mention).replace("{serveur}",server),"allowed_mentions":{"users":[m.user.id.to_string()]}});
        if c.wave {
            body["components"] = json!([{"type":1,"components":[{"type":2,"style":2,"label":"Faire coucou 👋","custom_id":"wave"}]}])
        }
        match card(
            self,
            g,
            &c,
            "Bienvenue",
            m.display_name(),
            server,
            Some(
                m.user
                    .avatar
                    .map(|h| {
                        format!(
                            "https://cdn.discordapp.com/avatars/{}/{h}.png?size=128",
                            m.user.id
                        )
                    })
                    .unwrap_or_else(|| m.user.default_avatar_url()),
            ),
            1.,
            &c.color,
        )
        .await
        {
            Ok(img) => self.upload(channel, body, img).await,
            Err(_) => self.post(channel, body).await,
        }
    }
}

#[cfg(test)]
mod audit;
