use crate::store::*;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
pub fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
impl App {
    pub(crate) async fn guild_channel(&self, g: &str, ch: &str) -> Result<Value> {
        let ch = id(ch)?;
        let v = self.rest("GET", &format!("channels/{ch}"), None).await?;
        ensure!(s(&v, "guild_id") == g, "Salon extérieur au serveur");
        Ok(v)
    }
    pub async fn rest(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        let mut req = self
            .http
            .request(
                method.parse()?,
                self.endpoint("https://discord.com/api/v10",path),
            )
            .header("Authorization", format!("Bot {}", self.key("discord")));
        if let Some(v) = body {
            req = req.json(&v)
        }
        let resp = req
            .send()
            .await
            .map_err(|_| anyhow::anyhow!("Discord inaccessible"))?;
        let status = resp.status();
        let data = resp.bytes().await?;
        let v = serde_json::from_slice(&data).unwrap_or(Value::Null);
        if status.as_u16()==429 {
            let delay=v["retry_after"].as_f64().unwrap_or(30.).ceil().max(1.) as u64;
            bail!("Discord 429 · Réessayer dans {delay} s");
        }
        ensure!(
            status.is_success(),
            "Discord {} · {}",
            status.as_u16(),
            s(&v, "message")
        );
        Ok(v)
    }
    pub async fn post(&self, ch: &str, body: Value) -> Result<Value> {
        self.rest("POST", &format!("channels/{ch}/messages"), Some(body))
            .await
    }
    pub async fn upload(&self, ch: &str, body: Value, bytes: Vec<u8>) -> Result<Value> {
        self.upload_message(ch, None, body, bytes).await
    }
    pub async fn upload_message(
        &self,
        ch: &str,
        message: Option<&str>,
        body: Value,
        bytes: Vec<u8>,
    ) -> Result<Value> {
        let url = self.endpoint("https://discord.com/api/v10",&format!("channels/{ch}/messages"));
        let request = match message {
            Some(id) => self.http.patch(format!("{url}/{id}")),
            None => self.http.post(url),
        };
        let form = reqwest::multipart::Form::new()
            .text("payload_json", body.to_string())
            .part(
                "files[0]",
                reqwest::multipart::Part::bytes(bytes)
                    .file_name("pandora.png")
                    .mime_str("image/png")?,
            );
        let r = request
            .header("Authorization", format!("Bot {}", self.key("discord")))
            .multipart(form)
            .send()
            .await?
            .error_for_status()?;
        Ok(r.json().await?)
    }
    pub async fn ranks(
        &self,
        g: &str,
        u: &str,
        c: &Config,
        gain: i64,
        channel: &str,
    ) -> Result<()> {
        if c.ranks.is_empty() {
            return Ok(());
        }
        let xp = self.points(g, u)?;
        let best = c.ranks.iter().filter(|r| r.xp <= xp).map(|r| r.xp).max();
        let mem = self
            .rest("GET", &format!("guilds/{g}/members/{u}"), None)
            .await?;
        let mut promoted = Vec::new();
        for r in &c.ranks {
            let need = r.xp <= xp && (c.cumulative || Some(r.xp) == best);
            let has = mem["roles"]
                .as_array()
                .is_some_and(|a| a.contains(&json!(r.role)));
            if need != has {
                self.rest(
                    if need { "PUT" } else { "DELETE" },
                    &format!("guilds/{g}/members/{u}/roles/{}", r.role),
                    None,
                )
                .await?;
                if need && Some(r.xp) == best && xp.saturating_sub(gain) < r.xp {
                    promoted.push(format!("<@&{}>", r.role));
                }
            }
        }
        if !promoted.is_empty() && !channel.is_empty() {
            let sent = self.post(channel, json!({
                "content":format!("🎉 <@{u}>, tu passes au rang {} avec **{xp} XP** !", promoted.join(" · ")),
                "allowed_mentions":{"parse":[],"users":[u]}
            })).await?;
            let png = crate::cards::profile(self, g, c, &mem["user"], &mem["roles"], xp).await?;
            self.upload_message(channel, Some(s(&sent, "id")), json!({}), png)
                .await?;
        }
        Ok(())
    }
    pub async fn action(&self, a: &Value, local: bool) -> Result<Value> {
        let op = s(a, "action");
        match op {
            "update_status" if local => return Ok(crate::updates::status(self,a["refresh"]==true).await),
            "update_install" if local => return crate::updates::install(self,s(a,"tag")).await,
            "restart" => return crate::restart::request(self),
            "status" => {
                return Ok(
                    json!({"instance":self.instance.to_string(),"version":env!("CARGO_PKG_VERSION"),"discord":!self.key("discord").is_empty(),"image":!self.key("image").is_empty(),"gateway":self.gateway.borrow().clone()}),
                );
            }
            "bot_identity" | "set_bot_identity" | "guild_identity" | "set_guild_identity" if local => {
                let scoped = matches!(op,"guild_identity"|"set_guild_identity");
                let guild = if scoped {id(s(a,"guild"))?} else {""};
                let profile = if scoped {format!("guilds/{guild}/members/@me")}else{"users/@me".to_owned()};
                let result = if op == "guild_identity" {
                    let me=self.rest("GET","users/@me",None).await?;
                    self.rest("GET",&format!("guilds/{guild}/members/{}",id(s(&me,"id"))?),None).await?
                } else if op == "bot_identity" {
                    self.rest("GET","users/@me",None).await?
                } else {
                    let mut patch=json!({});
                    if let Some(name)=a.get("username") {
                        let name=name.as_str().unwrap_or("").trim();
                        ensure!(((if scoped {1}else{2})..=32).contains(&name.chars().count()),"Longueur du nom Discord invalide");
                        patch[if scoped {"nick"}else{"username"}]=json!(name);
                    }
                    if let Some(avatar)=a.get("avatar") {
                        use base64::Engine;
                        let data=avatar.as_str().context("Image PNG attendue")?;
                        ensure!(data.len()<=2_800_000,"Image trop volumineuse");
                        let bytes=base64::engine::general_purpose::STANDARD.decode(data)?;
                        ensure!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"),"Image PNG attendue");
                        patch["avatar"]=json!(format!("data:image/png;base64,{data}"));
                    }
                    if scoped && a["reset"]==true {patch=json!({"nick":null,"avatar":null});}
                    ensure!(patch!=json!({}),"Aucune modification");
                    self.rest("PATCH",&profile,Some(patch)).await?
                };
                let user=if scoped {&result["user"]}else{&result};
                return Ok(json!({"id":user["id"],"username":user["username"],"avatar":user["avatar"],
                    "nick":if scoped {result.get("nick")}else{None},"guild_avatar":if scoped {result.get("avatar")}else{None}}));
            }
            "credentials" if local => {
                for k in ["discord", "image"] {
                    if let Some(v) = a[k].as_str().filter(|x| !x.trim().is_empty()) {
                        if k == "discord" {
                            self.http
                                .get("https://discord.com/api/v10/users/@me")
                                .header("Authorization", format!("Bot {}", v.trim()))
                                .send()
                                .await?
                                .error_for_status()
                                .context("Token Discord refusé")?;
                        }
                        self.put(k, v.trim())?;
                    }
                }
                return Ok(json!(true));
            }
            "guilds" => {
                let mut all = Vec::new();
                let mut path = String::from("users/@me/guilds?limit=200&with_counts=true");
                loop {
                    let page = self.rest("GET", &path, None).await?;
                    let rows = page.as_array().context("Liste de serveurs invalide")?;
                    all.extend(rows.iter().cloned());
                    if rows.len() < 200 {
                        break;
                    }
                    let last = id(s(rows.last().unwrap(), "id"))?;
                    path = format!("users/@me/guilds?limit=200&with_counts=true&after={last}");
                }
                return Ok(json!(all));
            }
            "invite" => {
                let user = self.rest("GET", "users/@me", None).await?;
                return Ok(json!(format!(
                    "https://discord.com/oauth2/authorize?client_id={}&scope=bot%20applications.commands&permissions=2816158784924690",
                    s(&user, "id")
                )));
            }
            _ => {}
        }
        let g = id(s(a, "guild"))?;
        if local && op.starts_with("twitch_") {
            return crate::twitch::action(self, g, a).await;
        }
        if local && op == "xp_freeze" {
            let member = id(s(a, "user"))?;
            if let Some(lock) = a.get("frozen").and_then(Value::as_bool) {
                if lock {
                    self.db.lock().unwrap().execute(
                        "INSERT OR IGNORE INTO xp_exclusions VALUES(?,?)",
                        [g, member],
                    )?;
                } else {
                    self.db
                        .lock()
                        .unwrap()
                        .execute("DELETE FROM xp_exclusions WHERE g=? AND u=?", [g, member])?;
                }
            }
            let frozen: bool = self.db.lock().unwrap().query_row(
                "SELECT EXISTS(SELECT 1 FROM xp_exclusions WHERE g=? AND u=?)",
                [g, member],
                |r| r.get(0),
            )?;
            return Ok(json!(frozen));
        }
        if local && op == "image_server_key" {
            self.put(
                &format!("image/{g}"),
                a["key"].as_str().context("Clé requise")?.trim(),
            )?;
            return Ok(json!(true));
        }
        if local && matches!(op,"visual_upload" | "visual_preset") {
            let _permit=self.render.acquire().await?;
            let (app,g,request)=(self.clone(),g.to_owned(),a.clone());
            return tokio::task::spawn_blocking(move || crate::cards::visual::action(&app,&g,&request)).await?;
        }
        if local && op.starts_with("visual_") {
            return crate::cards::visual::action(self, g, a);
        }
        let c = self.config(g)?;
        match op {
            "welcome_test_owner" | "welcome_test" | "anniversary_test" if local => {
                let preview = op != "welcome_test_owner";
                let user = if preview {
                    id(s(a, "member"))?.to_owned()
                } else {
                    let guild = self.rest("GET", &format!("guilds/{g}"), None).await?;
                    id(s(&guild, "owner_id"))?.to_owned()
                };
                let mut raw = self
                    .rest("GET", &format!("guilds/{g}/members/{user}"), None)
                    .await?;
                if !preview {
                    return Ok(json!({"user":raw["user"], "nick":raw["nick"]}));
                }
                let ch = id(s(a, "channel"))?;
                let channel = self.guild_channel(g, ch).await?;
                ensure!(
                    matches!(channel["type"].as_u64(), Some(0 | 5)),
                    "Sélectionne un salon texte"
                );
                if op == "anniversary_test" {
                    let years = a["years"]
                        .as_i64()
                        .filter(|n| (1..=100).contains(n))
                        .context("Ancienneté de test invalide")?;
                    let posted = crate::anniversary::send(self, g, ch, &raw, years, None).await?;
                    return Ok(
                        json!({"link":format!("https://discord.com/channels/{g}/{ch}/{}",s(&posted,"id"))}),
                    );
                }
                raw["guild_id"] = json!(g);
                let member = serde_json::from_value(raw)?;
                let msg = self.send_welcome(g, ch, c, member).await?;
                Ok(
                    json!({"link":format!("https://discord.com/channels/{g}/{ch}/{}",s(&msg,"id")),"image":msg["attachments"].as_array().is_some_and(|a| !a.is_empty())}),
                )
            }
            "config" => {
                let mut v = serde_json::to_value(&c)?;
                v["commands"] = json!(c.command_rules());
                v["background"] = json!(self.background(g)?);
                Ok(v)
            }
            "save" => {
                let _write = self.settings_write.lock().await;
                let c = self.config(g)?;
                let cfg: Config = serde_json::from_value(a["config"].clone())?;
                cfg.validate()?;
                ensure!(
                    cfg.revision == c.revision,
                    "Réglages modifiés ailleurs. Recharge le module."
                );
                let channels = self
                    .rest("GET", &format!("guilds/{g}/channels"), None)
                    .await?;
                let present = |channel: &str| channels.as_array()
                    .is_some_and(|rows| rows.iter().any(|r| s(r, "id") == channel));
                for (field, channel, previous) in [
                    ("Image Gen", &cfg.images, &c.images),
                    ("Commandes XP", &cfg.bot_channel, &c.bot_channel),
                    ("Bienvenue", &cfg.welcome, &c.welcome),
                    ("Anniversaires", &cfg.anniversary_channel, &c.anniversary_channel),
                    ("Alertes staff", &cfg.moderation.alert_channel, &c.moderation.alert_channel),
                ]
                {
                    ensure!(channel.is_empty() || channel == previous || present(channel),
                        "{field} : salon {channel} absent de ce serveur");
                }
                for (field, current, previous) in [
                    ("Exceptions du filtre", &cfg.moderation.excluded_channels, &c.moderation.excluded_channels),
                    ("Exceptions anti-raid", &cfg.moderation.raid.exempt_channels, &c.moderation.raid.exempt_channels),
                    ("Salons des commandes", &cfg.command_channels, &c.command_channels),
                ] {
                    for channel in current.iter().filter(|ch| !previous.contains(ch)) {
                        ensure!(present(channel), "{field} : salon {channel} absent de ce serveur");
                    }
                }
                for channel in cfg.xp.keys().filter(|ch| cfg.xp.get(*ch) != c.xp.get(*ch)) {
                    ensure!(present(channel), "XP : salon {channel} absent de ce serveur");
                }
                let mut synced_app = None;
                if c.command_rules() != cfg.command_rules() {
                    let me = self.rest("GET", "users/@me", None).await?;
                    let app_id = id(s(&me, "id"))?.to_owned();
                    self.sync_commands(g, &app_id, &cfg).await?;
                    synced_app = Some(app_id);
                }
                if let Err(error) = self.save(g, &cfg) {
                    if let Some(app_id) = synced_app {
                        self.sync_commands(g, &app_id, &c).await.context("Échec de restauration des commandes Discord")?;
                    }
                    return Err(error);
                }
                if !cfg.disabled.iter().any(|m| m == "xp")
                    && !cfg.rule_channels().is_empty()
                    && (c.rule_channels() != cfg.rule_channels()
                        || rules(&c) != rules(&cfg)
                        || c.disabled.iter().any(|m| m == "xp"))
                {
                    self.publish_rules(g, &cfg).await.context("Réglages enregistrés mais publication des règles en échec. Vérifie les permissions et republie les règles.")?;
                }
                Ok(json!(true))
            }
            "channels" | "roles" => self.rest("GET", &format!("guilds/{g}/{op}"), None).await,
            "inspect_channel" | "clone_channel" | "configure_channel" => {
                let ch = id(s(a, "channel"))?;
                let source = self.guild_channel(g, ch).await?;
                if op == "inspect_channel" {
                    let parent = match source["parent_id"].as_str() {
                        Some(p) => self.guild_channel(g, p).await?,
                        None => Value::Null,
                    };
                    let roles = self.rest("GET", &format!("guilds/{g}/roles"), None).await?;
                    return Ok(json!({"channel":source,"category":parent,"roles":roles}));
                }
                let fields = [
                    "topic",
                    "nsfw",
                    "rate_limit_per_user",
                    "bitrate",
                    "user_limit",
                    "rtc_region",
                    "video_quality_mode",
                    "default_auto_archive_duration",
                    "default_thread_rate_limit_per_user",
                    "available_tags",
                    "default_reaction_emoji",
                    "default_sort_order",
                    "default_forum_layout",
                    "permission_overwrites",
                    "parent_id",
                    "position",
                ];
                let clone = op == "clone_channel";
                let mut body = if clone {
                    ensure!(
                        matches!(source["type"].as_i64(), Some(0 | 2 | 4 | 5 | 13 | 15 | 16)),
                        "Type de salon non duplicable"
                    );
                    ensure!(
                        source["permission_overwrites"].is_array(),
                        "Permissions source indisponibles"
                    );
                    let name = s(a, "name").trim();
                    ensure!(
                        (1..=100).contains(&name.chars().count()),
                        "Nom du nouveau salon requis"
                    );
                    let mut v = json!({"type":source["type"],"name":name});
                    for k in fields {
                        if let Some(x) = source.get(k).filter(|x| !x.is_null()) {
                            v[k] = x.clone()
                        }
                    }
                    if let Some(tags) = v["available_tags"].as_array_mut() {
                        for tag in tags {
                            if let Some(obj) = tag.as_object_mut() {
                                obj.remove("id");
                            }
                        }
                    }
                    v
                } else {
                    json!({})
                };
                if let Some(settings) = a.get("settings") {
                    for (k, v) in settings.as_object().context("Réglages invalides")? {
                        ensure!(
                            fields.contains(&k.as_str()) || k == "name" || k == "flags",
                            "Champ de salon inconnu"
                        );
                        body[k] = v.clone();
                    }
                }
                if let Some(p) = body["parent_id"].as_str() {
                    ensure!(
                        self.guild_channel(g, p).await?["type"] == 4,
                        "Catégorie invalide"
                    );
                }
                let route = if clone {
                    format!("guilds/{g}/channels")
                } else {
                    format!("channels/{ch}")
                };
                let result = self
                    .rest(
                        if clone { "POST" } else { "PATCH" },
                        &route,
                        Some(body.clone()),
                    )
                    .await?;
                let new_id = id(s(&result, "id"))?;
                let mut follow = json!({});
                if clone {
                    for k in ["default_forum_layout", "flags"] {
                        if let Some(v) = body
                            .get(k)
                            .or_else(|| source.get(k))
                            .filter(|v| !v.is_null() && **v != 0)
                        {
                            follow[k] = v.clone();
                        }
                    }
                }
                if follow != json!({}) {
                    self.rest("PATCH", &format!("channels/{new_id}"), Some(follow))
                        .await
                        .with_context(|| {
                            format!("Salon {new_id} créé, réglages complémentaires à vérifier")
                        })?;
                }
                let actual = self.guild_channel(g, new_id).await.with_context(|| {
                    format!("Écriture effectuée sur {new_id}, relecture impossible")
                })?;
                if let Some(expected) = body["permission_overwrites"].as_array() {
                    let got = actual["permission_overwrites"]
                        .as_array()
                        .context("Permissions illisibles après écriture")?;
                    ensure!(
                        expected.len() == got.len() && expected.iter().all(|x| got.contains(x)),
                        "Permissions différentes après écriture sur {new_id}"
                    );
                }
                Ok(
                    json!({"channel":actual,"link":format!("https://discord.com/channels/{g}/{new_id}")}),
                )
            }
            "create_channel" => {
                let name = s(a, "name").trim();
                ensure!(
                    (1..=100).contains(&name.chars().count()),
                    "Nom de salon requis (100 caractères maximum)"
                );
                let kind = match a.get("kind").and_then(Value::as_str).unwrap_or("text") {
                    "text" => 0,
                    "voice" => 2,
                    "category" => 4,
                    "forum" => 15,
                    _ => bail!("Type de salon inconnu"),
                };
                let mut body = json!({"name":name,"type":kind});
                if let Some(parent) = a.get("parent").and_then(Value::as_str) {
                    let parent = id(parent)?;
                    let category = self
                        .rest("GET", &format!("channels/{parent}"), None)
                        .await?;
                    ensure!(
                        kind != 4 && category["type"] == 4 && s(&category, "guild_id") == g,
                        "Catégorie invalide pour ce serveur"
                    );
                    body["parent_id"] = json!(parent);
                }
                let created = self
                    .rest("POST", &format!("guilds/{g}/channels"), Some(body))
                    .await?;
                Ok(
                    json!({"id":created["id"],"name":created["name"],"link":format!("https://discord.com/channels/{g}/{}",s(&created,"id"))}),
                )
            }
            "purge_members" if local => crate::membership::search(self, g, s(a,"query")),
            "moderation_history" if local => crate::moderation::history(self,g,"","",a["before"].as_i64().unwrap_or(i64::MAX),30),
            "purge_preview" if local => self.purge_preview(g, a).await,
            "purge_messages" if local => self.purge_messages(g, a).await,
            "delete_message" => {
                let ch = id(s(a, "channel"))?;
                let message = id(s(a, "message"))?;
                let source=if local {"Console locale"}else{"Connecteur Baguette"};
                self.delete_moderated_message(g,ch,message,source).await
            }
            "read_message" | "list_messages" | "reply_message" => {
                let ch = id(s(a, "channel"))?;
                self.guild_channel(g, ch).await?;
                let path = format!("channels/{ch}/messages");
                let summarize = |msg: &Value| {
                    json!({
                        "id":msg["id"], "author":msg["author"]["username"], "user":msg["author"]["id"],
                        "name":msg["author"]["global_name"], "content":msg["content"], "timestamp":msg["timestamp"],
                        "attachments":msg["attachments"], "embeds":msg["embeds"], "reference":msg["message_reference"],
                        "link":format!("https://discord.com/channels/{g}/{ch}/{}",s(msg,"id"))
                    })
                };
                if op == "list_messages" {
                    let limit = a["limit"].as_u64().unwrap_or(25);
                    ensure!((1..=100).contains(&limit), "Limite entre 1 et 100");
                    let mut url = format!("{path}?limit={limit}");
                    if let Some(before) = a["before"].as_str() {
                        url.push_str(&format!("&before={}", id(before)?));
                    }
                    let page = self.rest("GET", &url, None).await?;
                    let rows = page.as_array().context("Historique Discord illisible")?;
                    return Ok(
                        json!({"messages":rows.iter().rev().map(summarize).collect::<Vec<_>>(),
                        "next_before":if rows.len()==limit as usize {rows.last().map(|m| &m["id"])} else {None}}),
                    );
                }
                let m = id(s(a, "message"))?;
                if op == "read_message" {
                    return Ok(summarize(
                        &self.rest("GET", &format!("{path}/{m}"), None).await?,
                    ));
                }
                let sent = self.post(ch,json!({"content":a["content"],
                    "message_reference":{"message_id":m,"channel_id":ch,"guild_id":g,"fail_if_not_exists":true},
                    "allowed_mentions":{"parse":[],"replied_user":false}})).await?;
                Ok(summarize(&sent))
            }
            "set_post_tags" | "pin_post" | "unpin_post" => {
                let ch = id(s(a, "channel"))?;
                let post = self.guild_channel(g, ch).await?;
                ensure!(
                    post["type"] == 11,
                    "Utiliser l’identifiant du post de forum"
                );
                let parent = self.guild_channel(g, id(s(&post, "parent_id"))?).await?;
                ensure!(
                    matches!(parent["type"].as_u64(), Some(15 | 16)),
                    "Ce fil ne dépend pas d’un forum ou salon média"
                );
                let body = if op == "set_post_tags" {
                    let tags = a["tags"].as_array().context("Liste des tags requise")?;
                    ensure!(tags.len() <= 5, "Maximum cinq tags par post");
                    for tag in tags {
                        let tag_id = id(tag.as_str().context("Identifiant de tag attendu")?)?;
                        ensure!(
                            parent["available_tags"]
                                .as_array()
                                .is_some_and(|list| list.iter().any(|t| s(t, "id") == tag_id)),
                            "Tag absent de ce forum"
                        );
                    }
                    json!({"applied_tags":tags})
                } else {
                    const PINNED: u64 = 1 << 1;
                    let flags = post["flags"].as_u64().unwrap_or(0);
                    json!({"flags":if op == "pin_post" {flags | PINNED} else {flags & !PINNED}})
                };
                let updated = self
                    .rest("PATCH", &format!("channels/{ch}"), Some(body))
                    .await?;
                Ok(
                    json!({"id":ch,"tags":updated["applied_tags"],"pinned":updated["flags"].as_u64().unwrap_or(0) & 2 != 0,"link":format!("https://discord.com/channels/{g}/{ch}")}),
                )
            }
            "active_threads" => {
                self.rest("GET", &format!("guilds/{g}/threads/active"), None)
                    .await
            }
            "find_member" => {
                let name = s(a, "name").trim();
                ensure!(!name.is_empty(), "Nom requis");
                let mut url = reqwest::Url::parse("https://discord.com")?;
                url.query_pairs_mut()
                    .append_pair("query", name)
                    .append_pair("limit", "25");
                self.rest(
                    "GET",
                    &format!("guilds/{g}/members/search?{}", url.query().unwrap_or("")),
                    None,
                )
                .await
            }
            "ban" | "unban" | "kick" => {
                let user = id(s(a, "user"))?;
                let source=if local {"Console locale"}else{"Connecteur Baguette"};
                crate::moderation::member_action(self,g,user,op,source,s(a,"reason")).await
            }
            "image_dashboard" if local => self.image_dashboard(g),
            "image_history_page" if local => {
                let before=a["before"].as_str().map(str::parse::<i64>).transpose()?;
                Self::history_page(&self.db.lock().unwrap(),g,before,s(a,"user"),s(a,"day"))
            }
            "history" => self.history(g),
            "overview" if local => {
                let db = self.db.lock().unwrap();
                let (spent, reserved) = image_spending(&db, g, None)?;
                Ok(json!({"spent": dollars(spent), "reserved": dollars(reserved),
                    "budget": c.budget, "ranks": c.ranks}))
            }
            "stats" => {
                let days = a["days"].as_u64().unwrap_or(0).min(36500);
                let db = self.db.lock().unwrap();
                let mut stmt=db.prepare("SELECT u,MAX(name),SUM(CASE WHEN status IN ('publié','généré, envoi en attente') THEN 1 ELSE 0 END),SUM(CASE WHEN status!='réservé' THEN cost ELSE 0 END),SUM(CASE WHEN status='réservé' THEN cost ELSE 0 END) FROM jobs WHERE g=? AND (?=0 OR day>=date('now',?)) GROUP BY u ORDER BY 4 DESC")?;
                let rows=stmt.query_map(rusqlite::params![g,days,format!("-{} days",days.saturating_sub(1))],|r|Ok(json!({"user":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"images":r.get::<_,i64>(2)?,"spent":dollars(r.get(3)?),"reserved":dollars(r.get(4)?)})))?.collect::<Result<Vec<_>,_>>()?;
                Ok(json!({"members":rows,"budget":c.budget,"days":days}))
            }
            "audit" => {
                let db = self.db.lock().unwrap();
                let mut stmt = db.prepare(
                    "SELECT u,delta,reason,at FROM audit WHERE g=? ORDER BY rowid DESC LIMIT 100",
                )?;
                let rows=stmt.query_map([g],|r|Ok(json!({"user":r.get::<_,String>(0)?,"delta":r.get::<_,i64>(1)?,"reason":r.get::<_,String>(2)?,"at":r.get::<_,String>(3)?})))?.collect::<Result<Vec<_>,_>>()?;
                Ok(json!(rows))
            }
            "xp" => Ok(json!({"xp":self.points(g,id(s(a,"user"))?)?})),
            "adjust" => {
                let u = id(s(a, "user"))?;
                let delta = a["delta"].as_i64().context("Variation XP requise")?;
                ensure!(
                    delta.unsigned_abs() <= 1000000 && !s(a, "reason").trim().is_empty(),
                    "Motif ou montant invalide"
                );
                self.award(
                    g,
                    u,
                    &uuid::Uuid::new_v4().to_string(),
                    delta,
                    0,
                    Some(&format!(
                        "{} · {}",
                        if local {
                            "Administration locale"
                        } else {
                            "Pandora"
                        },
                        s(a, "reason")
                    )),
                )?;
                self.ranks(g, u, &c, delta, &c.bot_channel).await?;
                Ok(json!({"xp":self.points(g,u)?}))
            }
            "preview" => {
                let c = serde_json::from_value::<Config>(a["config"].clone()).unwrap_or(c);
                let bytes = crate::cards::card(
                    self,
                    g,
                    &c,
                    "Bienvenue",
                    "Aperçu du profil",
                    "Panda Family",
                    None,
                    0.65,
                    &c.color,
                )
                .await?;
                use base64::Engine;
                Ok(json!(format!(
                    "data:image/png;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(bytes)
                )))
            }
            "rules" => {
                self.publish_rules(g, &c).await?;
                Ok(json!(true))
            }
            "create_poll" | "channel" | "forum" | "publish" | "reply" | "pin" | "unpin" | "edit" | "attachment" => {
                let ch = id(s(a, "channel"))?;
                let channel = self.rest("GET", &format!("channels/{ch}"), None).await?;
                ensure!(s(&channel, "guild_id") == g, "Salon extérieur au serveur");
                let no_ping = json!({"parse":[]});
                let result = match op {
                    "create_poll" => {
                        let question=s(a,"question").trim();
                        ensure!(!question.is_empty() && question.chars().count()<=300,"Question de 1 à 300 caractères requise");
                        let choices=a["answers"].as_array().context("Liste de choix requise")?;
                        ensure!((2..=10).contains(&choices.len()),"Prévois 2 à 10 choix");
                        let mut answers=Vec::new();
                        let mut seen=std::collections::HashSet::new();
                        for choice in choices {
                            let text=choice.as_str().unwrap_or_default().trim();
                            ensure!(!text.is_empty() && text.chars().count()<=55 && seen.insert(text.to_lowercase()),"Chaque choix doit être distinct et faire 1 à 55 caractères");
                            answers.push(json!({"poll_media":{"text":text}}));
                        }
                        let hours=a.get("hours").map_or(Some(24),Value::as_u64).context("Durée entière requise")?;
                        ensure!((1..=768).contains(&hours),"Durée de 1 à 768 heures requise");
                        let multiple=a.get("multiple").map_or(Some(false),Value::as_bool).context("Option multiple invalide")?;
                        self.post(ch,json!({"poll":{"question":{"text":question},"answers":answers,"duration":hours,"allow_multiselect":multiple,"layout_type":1}})).await?
                    }
                    "channel" => {
                        let mut fields = json!({});
                        for k in ["name", "topic"] {
                            if let Some(v) = a[k].as_str() {
                                fields[k] = json!(v)
                            }
                        }
                        self.rest("PATCH", &format!("channels/{ch}"), Some(fields))
                            .await?
                    }
                    "forum" => {
                        ensure!(channel["type"] == 15, "Un forum est requis");
                        self.rest("POST",&format!("channels/{ch}/threads"),Some(json!({"name":a["name"],"applied_tags":a.get("tags").cloned().unwrap_or(json!([])),"message":{"content":a["content"],"allowed_mentions":no_ping}}))).await?
                    }
                    "pin" | "unpin" => {
                        let m = id(s(a, "message"))?;
                        self.rest(
                            if op == "pin" { "PUT" } else { "DELETE" },
                            &format!("channels/{ch}/messages/pins/{m}"),
                            None,
                        )
                        .await?;
                        return Ok(
                            json!({"id":m,"pinned":op == "pin","link":format!("https://discord.com/channels/{g}/{ch}/{m}")}),
                        );
                    }
                    "publish" | "reply" => {
                        self.post(
                            ch,
                            json!({"content":a["content"],"allowed_mentions":no_ping}),
                        )
                        .await?
                    }
                    "edit" => {
                        let m = id(s(a, "message"))?;
                        self.rest(
                            "PATCH",
                            &format!("channels/{ch}/messages/{m}"),
                            Some(json!({"content":a["content"],"allowed_mentions":no_ping})),
                        )
                        .await?
                    }
                    _ => {
                        let m = id(s(a, "message"))?;
                        let msg = self
                            .rest("GET", &format!("channels/{ch}/messages/{m}"), None)
                            .await?;
                        return Ok(msg["attachments"][0]["url"].clone());
                    }
                };
                Ok(
                    json!({"id":result["id"],"link":if op=="forum" || op=="channel"{format!("https://discord.com/channels/{g}/{}",s(&result,"id"))}else{format!("https://discord.com/channels/{g}/{ch}/{}",s(&result,"id"))}}),
                )
            }
            _ => bail!("Action inconnue"),
        }
    }
    pub async fn publish_rules(&self, g: &str, c: &Config) -> Result<()> {
        for channel in c.rule_channels() {
            self.publish_rules_in(g, c, id(&channel)?).await?;
        }
        Ok(())
    }
    async fn publish_rules_in(&self, g: &str, c: &Config, ch: &str) -> Result<()> {
        let channel = self.rest("GET", &format!("channels/{ch}"), None).await?;
        ensure!(s(&channel, "guild_id") == g, "Mauvais serveur");
        let key = format!("rules/{g}/{ch}");
        let old = self.key(&key);
        let body = json!({"content":rules(c),"allowed_mentions":{"parse":[]}});
        let m = if old.is_empty() {
            let msg = self.post(ch, body).await?;
            let m = s(&msg, "id").to_owned();
            self.put(&key, &m)?;
            m
        } else {
            self.rest(
                "PATCH",
                &format!("channels/{ch}/messages/{old}"),
                Some(body),
            )
            .await?;
            old
        };
        self.rest("PUT", &format!("channels/{ch}/messages/pins/{m}"), None)
            .await?;
        Ok(())
    }
}
pub fn rules(c: &Config) -> String {
    let mut lines = vec!["**Où gagner de l’XP ?**".to_owned()];
    for (channel, amount) in c.xp.iter().filter(|(_, amount)| **amount > 0) {
        lines.push(format!(
            "• <#{channel}> et ses fils : **{amount} XP** par message."
        ));
    }
    if lines.len() == 1 {
        lines.push("Aucun salon ne rapporte d’XP pour le moment.".into());
    } else {
        match c.cooldown {
            0 => (),
            3600 => lines.push(
                "Tu peux gagner de l’XP **une fois par heure**, tous salons confondus.".into(),
            ),
            n => lines.push(format!(
                "Attends {n} s entre deux gains, tous salons confondus."
            )),
        }
        lines.push(if c.post_bonus == 0 {
            "Créer un post ne donne pas d’XP en plus : son premier message compte comme les autres."
                .into()
        } else {
            format!(
                "Dans un forum éligible, le premier message d’un post rapporte {} XP de plus.",
                c.post_bonus
            )
        });
    }
    if !c.ranks.is_empty() {
        lines.push("\n**Rangs à débloquer**".into());
        let mut ranks: Vec<_> = c.ranks.iter().collect();
        ranks.sort_by_key(|r| r.xp);
        lines.extend(
            ranks
                .into_iter()
                .map(|r| format!("• {} XP → <@&{}>", r.xp, r.role)),
        );
    }
    let names: Vec<_> = c.command_rules().iter().filter(|(_,r)|r.action=="profil").map(|(n,_)|format!("`/{n}`")).collect();
    if !names.is_empty() {
        lines.push("\n**Comment afficher un profil ?**".into());
        lines.push(format!("Utilise {} pour afficher ta carte. Pour voir celle de quelqu’un d’autre, choisis la personne dans l’option `membre`. La carte est visible par tout le salon.",names.join(" ou ")));
    }
    lines.join("\n")
}
