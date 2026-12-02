use crate::{
    discord::s,
    store::{App, Config, id},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};

type Action = (String, String, Vec<String>, u64);
static CATALOG: LazyLock<Vec<Action>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../web/command-actions.json"))
        .expect("catalogue de commandes")
});
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rule {
    pub action: String,
    pub scope: String,
    pub audience: String,
    pub channels: Vec<String>,
    pub roles: Vec<String>,
    pub users: Vec<String>,
}
impl Rule {
    fn inherited(action: &str) -> Self {
        Self {
            action: action.into(),
            scope: "module".into(),
            audience: "all".into(),
            channels: vec![],
            roles: vec![],
            users: vec![],
        }
    }
    pub fn management(&self) -> bool {
        !matches!(
            self.action.as_str(),
            "profil" | "xp" | "xp-regles" | "moi" | "budget"
        )
    }
    pub fn permitted(&self, v: &Value) -> bool {
        let member = &v["member"];
        let perms = s(member, "permissions")
            .parse::<u64>()
            .ok()
            .or_else(|| member["permissions"].as_u64())
            .unwrap_or(0);
        let Some((_, _, _, required)) = CATALOG.iter().find(|a| a.0 == self.action) else {
            return false;
        };
        let same_channel = v["data"]["options"].as_array().is_none_or(|opts| {
            opts.iter()
                .all(|opt| s(opt, "name") != "channel" || s(opt, "value") == s(v, "channel_id"))
        });
        (perms & 8 != 0 || (perms & required == *required && same_channel))
            && (self.scope != "selected" || self.channels.iter().any(|ch| ch == s(v, "channel_id")))
            && (self.audience == "all"
                || self.users.iter().any(|u| u == s(&member["user"], "id"))
                || member["roles"].as_array().is_some_and(|rs| {
                    rs.iter()
                        .any(|r| self.roles.iter().any(|id| r.as_str() == Some(id)))
                }))
    }
}
impl Config {
    pub fn command_rules(&self) -> BTreeMap<String, Rule> {
        self.commands.clone().unwrap_or_else(|| {
            let mut rows: BTreeMap<_, _> = ["profil", "xp", "xp-regles", "budget", "moi","infractions"]
                .iter()
                .map(|a| (a.to_string(), Rule::inherited(a)))
                .collect();
            rows.extend(
                self.aliases
                    .iter()
                    .map(|(n, a)| (n.clone(), Rule::inherited(a))),
            );
            rows
        })
    }
}
fn definitions(config: &Config) -> Result<Vec<Value>> {
    let rows = config.command_rules();
    ensure!(rows.len() <= 100, "Maximum 100 commandes par serveur");
    let mut result = Vec::new();
    for (name, r) in rows {
        ensure!(
            !name.is_empty()
                && name.len() <= 32
                && name.bytes().all(|b| b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || matches!(b, b'-' | b'_')),
            "Nom de commande invalide"
        );
        ensure!(
            matches!(r.scope.as_str(), "module" | "all" | "selected")
                && matches!(r.audience.as_str(), "all" | "selected"),
            "Portée de commande invalide"
        );
        for v in r.channels.iter().chain(&r.users).chain(&r.roles) {
            id(v)?;
        }
        let (_, description, fields, required) = CATALOG
            .iter()
            .find(|(a, _, _, _)| a == &r.action)
            .context("Action inconnue")?;
        let mut options = Vec::new();
        for f in fields {
            let key = f.trim_end_matches('?');
            let (kind, label) = match key {
                "channel" => (7, "Salon ou fil concerné"),
                "parent" => (7, "Catégorie parente"),
                "membre" | "user" if r.action != "unban" => (6, "Membre concerné"),
                "user" => (3, "Identifiant du membre banni"),
                "delta" => (4, "Variation en points XP"),
                "nombre" => (4, "Nombre d’infractions récentes (5 par défaut)"),
                "message" => (3, "Identifiant du message"),
                "topic" => (3, "Sujet du salon"),
                "settings" => (3, "Paramètres du salon au format JSON"),
                "tags" => (
                    3,
                    "Identifiants séparés par des virgules (ou [] pour retirer les tags)",
                ),
                "kind" => (3, "Type de salon"),
                "question" => (3,"Question du sondage"),
                "answers" => (3,"Choix séparés par |"),
                "hours" => (4,"Durée en heures, de 1 à 768"),
                "multiple" => (5,"Autoriser plusieurs réponses"),
                "content" => (3, "Texte du message"),
                "reason" => (3, "Motif"),
                _ => (3, "Nom"),
            };
            let mut o =
                json!({"type":kind,"name":key,"description":label,"required":!f.ends_with('?')});
            if key == "kind" {
                o["choices"] = json!(
                    ["text", "voice", "category", "forum"].map(|v| json!({"name":v,"value":v}))
                );
            }
            if key == "nombre" {
                o["min_value"]=json!(1);
                o["max_value"]=json!(10);
            }
            options.push(o);
        }
        let mut cmd = json!({"name":name,"description":description,"options":options});
        if *required != 0 {
            cmd["default_member_permissions"] = json!(required.to_string());
        }
        result.push(cmd);
    }
    Ok(result)
}
impl App {
    pub async fn sync_commands(&self, g: &str, app_id: &str, c: &Config) -> Result<()> {
        self.rest(
            "PUT",
            &format!("applications/{app_id}/guilds/{g}/commands"),
            Some(json!(definitions(c)?)),
        )
        .await?;
        Ok(())
    }
    pub async fn slash_result(&self, interaction: &Value, text: String) -> Result<()> {
        let path = format!(
            "webhooks/{}/{}/messages/@original",
            s(interaction, "application_id"),
            s(interaction, "token")
        );
        let mentions = json!({"parse":[]});
        if text.encode_utf16().count() <= 2000 {
            self.rest(
                "PATCH",
                &path,
                Some(json!({"content":text,"allowed_mentions":mentions})),
            )
            .await?;
        } else {
            let mut bytes = text.into_bytes();
            let truncated = bytes.len() > 8_000_000;
            if truncated {
                let mut end = 8_000_000;
                while bytes[end] & 0xc0 == 0x80 {
                    end -= 1;
                }
                bytes.truncate(end);
            }
            let payload = json!({"content":if truncated {"Résultat limité aux 8 premiers Mo."}else{"Résultat de la commande en pièce jointe."},"allowed_mentions":mentions});
            let file = reqwest::multipart::Part::bytes(bytes).file_name("resultat.txt");
            let form = reqwest::multipart::Form::new()
                .text("payload_json", payload.to_string())
                .part("files[0]", file);
            let response = self
                .http
                .patch(self.endpoint("https://discord.com/api/v10", &path))
                .multipart(form)
                .send()
                .await?;
            ensure!(
                response.status().is_success(),
                "Envoi du résultat refusé par Discord ({})",
                response.status()
            );
        }
        Ok(())
    }
    pub async fn slash_action(&self, g: &str, v: &Value, rule: &Rule) -> Result<String> {
        let (op, title, fields, _) = CATALOG
            .iter()
            .find(|(a, _, _, _)| a == &rule.action)
            .context("Action inconnue")?;
        ensure!(rule.management() && rule.permitted(v), "Accès refusé");
        let mut args = json!({"guild":g,"action":op});
        for f in fields {
            let k = f.trim_end_matches('?');
            let value = v["data"]["options"]
                .as_array()
                .and_then(|options| options.iter().find(|o| s(o, "name") == k))
                .map(|o| &o["value"]);
            let Some(value) = value else {
                ensure!(f.ends_with('?'), "Paramètre requis : {k}");
                continue;
            };
            args[k] = match k {
                "answers" => json!(value.as_str().unwrap_or_default().split("|").map(str::trim).collect::<Vec<_>>()),
                "settings" => serde_json::from_str(value.as_str().context("JSON requis")?)?,
                "tags" => {
                    let raw = value.as_str().context("Tags invalides")?;
                    if raw.trim() == "[]" {
                        json!([])
                    } else {
                        json!(raw.split(',').map(str::trim).collect::<Vec<_>>())
                    }
                }
                _ => value.clone(),
            };
        }
        if matches!(op.as_str(), "ban" | "kick" | "unban") {
            let actor = id(s(&v["member"]["user"], "id"))?;
            let target = id(s(&args, "user"))?;
            let source=format!("Commande Discord · <@{actor}>");
            let check:Result<()> = async {
            if op=="unban" {return Ok(());}
            let server = self.rest("GET", &format!("guilds/{g}"), None).await?;
            let owner = s(&server, "owner_id");
            ensure!(target != owner && target != actor, "Cible non autorisée");
            if actor != owner {
                let member = self
                    .rest("GET", &format!("guilds/{g}/members/{target}"), None)
                    .await?;
                let roles = server["roles"]
                    .as_array()
                    .context("Hiérarchie des rôles indisponible")?;
                let highest = |member: &Value| -> Result<i64> {
                    let mut pos = 0;
                    for role in member["roles"].as_array().context("Rôles indisponibles")? {
                        let rank = roles
                            .iter()
                            .find(|r| r["id"] == *role)
                            .context("Rôle introuvable")?;
                        pos = pos.max(rank["position"].as_i64().context("Position indisponible")?);
                    }
                    Ok(pos)
                };
                ensure!(
                    highest(&v["member"])? > highest(&member)?,
                    "La cible doit avoir un rôle inférieur au tien"
                );
            }
            Ok(())
            }.await;
            if let Err(error)=check {
                crate::moderation::log(self,g,target,title,&source,s(&args,"reason"),&format!("Échec : {error}"))?;
                return Err(error);
            }
            crate::moderation::member_action(self,g,target,op,&source,s(&args,"reason")).await?;
            return Ok(format!("{title} · Effectué"));
        }
        if op=="infractions"{
            let policy=self.config(g)?.moderation;
            ensure!(!policy.alert_channel.is_empty() && s(v,"channel_id")==policy.alert_channel,"Commande réservée au salon des alertes de modération");
            let member=id(s(&args,"membre"))?;
            let limit=args["nombre"].as_i64().unwrap_or(5).clamp(1,10);
            let counts=crate::moderation::report_counts(self,g,member,&policy)?;
            let history=crate::moderation::history(self,g,member,"Infraction",i64::MAX,limit)?;
            let mut answer=format!("{counts}\n**Dernières infractions documentées**");
            let rows=history.as_array().unwrap();
            if rows.is_empty(){answer.push_str("\nAucune infraction détaillée dans le journal.");}
            for row in rows {
                let at=row["at"].as_i64().unwrap_or_default();
                answer.push_str(&format!("\n<t:{at}:f> · {}",s(row,"reason")));
            }
            return Ok(answer);
        }
        let result = if op == "delete_message" {
            let actor=id(s(&v["member"]["user"],"id"))?;
            self.delete_moderated_message(g,id(s(&args,"channel"))?,id(s(&args,"message"))?,&format!("Commande Discord · <@{actor}>")).await?
        } else {
            self.action(&args, false).await?
        };
        if op != "read_message"
            && let Some(link) = result["link"].as_str()
        {
            return Ok(format!("{title} · {link}"));
        }
        let text = if result == true {
            String::from("Effectué")
        } else if let Some(s) = result.as_str() {
            s.into()
        } else {
            serde_json::to_string_pretty(&result)?
        };
        Ok(format!("{title}\n{text}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn management_commands_execute_against_discord_fixture() {
        use axum::{Json, Router, extract::Request, response::IntoResponse};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut app = App::init(std::path::Path::new(":memory:")).unwrap();
        app.fixture_url = Some(format!("http://{}", listener.local_addr().unwrap()));
        let router = Router::new().fallback(|req: Request| async move {
            let parts: Vec<_> = req.uri().path().trim_matches('/').split('/').collect();
            let message = json!({"id":"42","content":"texte du membre","author":{"id":"17","username":"Test"},"attachments":[{"url":"https://example.org/photo.png"}]});
            let data = match (req.method().as_str(),parts.as_slice()) {
                ("GET", ["guilds","1"]) => json!({"owner_id":"10","roles":[]}),
                ("GET", ["guilds","1","roles"|"channels"]) => json!([]),
                ("GET", ["guilds","1","threads","active"]) => json!({"threads":[]}),
                ("GET", ["guilds","1","members","search"]) => json!([]),
                ("POST", ["guilds","1","channels"]) => json!({"id":"20"}),
                ("GET", ["channels",id]) => json!({"id":id,"guild_id":"1","type":match *id {"21"=>15,"22"=>11,_=>0},"parent_id":if *id=="22"{Some("21")}else{None},"permission_overwrites":[],"available_tags":[{"id":"9"}]}),
                ("GET", ["channels",_,"messages"]) => json!([message]),
                ("GET"|"PATCH", ["channels",_,"messages","42"]) => message,
                ("POST", ["channels",_,"messages"|"threads"]) => message,
                ("PATCH", ["channels",id]) => json!({"id":id}),
                ("DELETE", ["channels",_,"messages","42"] | ["guilds","1","members","11"]) |
                ("PUT"|"DELETE", ["channels",_,"messages","pins","42"] | ["guilds","1","bans","11"]) => Value::Null,
                _ => return axum::http::StatusCode::NOT_FOUND.into_response(),
            };
            Json(data).into_response()
        });
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let mut cfg = Config::default();
        cfg.bot_channel = "20".into();
        cfg.moderation.alert_channel="20".into();
        app.save("1", &cfg).unwrap();
        for (action, _, fields, _) in CATALOG.iter().skip(5) {
            let channel = match action.as_str() {
                "forum" => "21",
                "pin_post" | "unpin_post" | "set_post_tags" => "22",
                _ => "20",
            };
            let mut options = Vec::new();
            for field in fields {
                if field.ends_with('?') {
                    continue;
                }
                let value = match field.as_str() {
                    "channel" => json!(channel),
                    "user" | "membre" => json!("11"),
                    "delta" => json!(10),
                    "settings" => json!(r#"{"topic":"Discussion"}"#),
                    "message" => json!("42"),
                    "kind" => json!("text"),
                    "answers" => json!("Oui|Non"),
                    "tags" => json!("9"),
                    _ => json!("Test"),
                };
                options.push(json!({"name":field,"value":value}));
            }
            let interaction = json!({"channel_id":channel,"member":{"user":{"id":"10"},"permissions":"8","roles":[]},"data":{"options":options}});
            let result = app
                .slash_action("1", &interaction, &Rule::inherited(action))
                .await
                .unwrap_or_else(|e| panic!("{action}: {e}"));
            assert!(!result.is_empty(), "{action}");
            if action == "read_message" {
                assert!(result.contains("texte du membre"), "{result}");
            }
        }
        server.abort();
    }
    #[test]
    fn defaults_migrate_once_and_deleted_names_do_not_return() {
        let mut config = Config::default();
        config.aliases.insert("ma-carte".into(), "profil".into());
        config.aliases.insert("moi".into(), "xp".into());
        let mut rules = config.command_rules();
        assert_eq!(rules.len(), 7);
        assert_eq!(rules["moi"].action, "xp");
        rules.remove("profil");
        config.commands = Some(rules);
        assert!(!config.command_rules().contains_key("profil"));
        config.commands = Some(BTreeMap::new());
        let restored: Config = serde_json::from_value(json!(config)).unwrap();
        assert!(definitions(&restored).unwrap().is_empty());
    }
    #[test]
    fn audience_and_location_never_grant_discord_permissions() {
        let mut r = Rule::inherited("ban");
        r.scope = "selected".into();
        r.channels = vec!["12".into()];
        r.audience = "selected".into();
        r.roles = vec!["3".into()];
        let mut v = json!({"channel_id":"12","member":{"permissions":"0","roles":["3"],"user":{"id":"42"}}});
        assert!(!r.permitted(&v));
        v["member"]["permissions"] = json!("4");
        assert!(r.permitted(&v));
        v["channel_id"] = json!("13");
        assert!(!r.permitted(&v));
        v["channel_id"] = json!("12");
        v["member"]["roles"] = json!([]);
        assert!(!r.permitted(&v));
        r.users.push("42".into());
        assert!(r.permitted(&v));
        r.action = "read_message".into();
        v["member"]["permissions"] = json!("66560");
        v["data"] = json!({"options":[{"name":"channel","value":"13"}]});
        assert!(!r.permitted(&v));
        v["data"]["options"][0]["value"] = json!("12");
        assert!(r.permitted(&v));
    }
    #[test]
    fn every_action_has_a_valid_slash_definition() {
        let mut c = Config::default();
        c.commands = Some(
            CATALOG
                .iter()
                .map(|a| (a.0.clone(), Rule::inherited(&a.0)))
                .collect(),
        );
        let commands = definitions(&c).unwrap();
        assert_eq!(commands.len(), CATALOG.len());
        for cmd in commands {
            let mut optional = false;
            for opt in cmd["options"].as_array().unwrap() {
                if opt["required"] == false {
                    optional = true
                } else {
                    assert!(!optional)
                }
            }
            if cmd["name"] == "ban" {
                assert_eq!(cmd["default_member_permissions"], "4")
            }
        }
    }
}
