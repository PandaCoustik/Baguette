use crate::store::App;
use anyhow::{Result, ensure};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Warn,
    Timeout,
    Kick,
    Ban,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Response {
    pub threshold: u32,
    pub action: Action,
    pub minutes: u32,
}
impl Default for Response {
    fn default() -> Self {
        Self {
            threshold: 3,
            action: Action::Kick,
            minutes: 10,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Rule {
    pub term: String,
    pub response: Option<Response>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    pub raid: RaidPolicy,
    pub enabled: bool,
    pub delete: bool,
    pub days: u32,
    pub tiers: Option<Vec<Response>>,
    pub ban_after: Option<u32>,
    pub alert_channel: String,
    pub excluded_channels: Vec<String>,
    pub dm: String,
    pub default: Response,
    pub rules: Vec<Rule>,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RaidPolicy {
    pub enabled: bool,
    pub alert_only: bool,
    pub window_ms: u64,
    pub channels: usize,
    pub exempt_channels: Vec<String>,
    pub exempt_users: Vec<String>,
    pub exempt_roles: Vec<String>,
}

impl Default for RaidPolicy {
    fn default() -> Self {
        Self { enabled:false, alert_only:true, window_ms:1000, channels:3, exempt_channels:vec![], exempt_users:vec![], exempt_roles:vec![] }
    }
}

impl RaidPolicy {
    fn validate(&self) -> Result<()> {
        ensure!((100..=60_000).contains(&self.window_ms) && (2..=30).contains(&self.channels), "Anti-raid : 100 à 60 000 ms et 2 à 30 salons");
        for id in self.exempt_channels.iter().chain(&self.exempt_users).chain(&self.exempt_roles) {
            crate::store::id(id)?;
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct RaidTracker {
    members: std::collections::HashMap<(String,String), (std::collections::HashMap<String,i64>, i64)>,
    cleanup_at: i64,
}

impl RaidTracker {
    pub fn hit(&mut self, g:&str, u:&str, ch:&str, sent:i64, now:i64, rule:&RaidPolicy) -> bool {
        if now >= self.cleanup_at {
            self.members.retain(|_,(rooms,cooldown)| *cooldown > now || rooms.values().any(|t| *t > now-60_000));
            self.cleanup_at=now+60_000;
        }
        if sent <= now-60_000 { return false; }
        let (rooms,cooldown)=self.members.entry((g.into(),u.into())).or_default();
        if now < *cooldown { return false; }
        let latest=rooms.values().copied().max().unwrap_or(sent).max(sent);
        let cutoff=latest-rule.window_ms as i64;
        rooms.retain(|_,timestamp| *timestamp > cutoff);
        if sent <= cutoff { return false; }
        rooms.entry(ch.into()).and_modify(|t| *t=(*t).max(sent)).or_insert(sent);
        if rooms.len() < rule.channels { return false; }
        *cooldown=now+30_000;
        rooms.clear();
        true
    }
}

#[test]
fn raid_uses_distinct_rooms_and_strict_window_per_member() {
    let rule=RaidPolicy::default();
    let mut tracker=RaidTracker::default();
    assert!(!tracker.hit("g","u","a",1000,1000,&rule));
    assert!(!tracker.hit("g","u","a",1001,1001,&rule));
    assert!(!tracker.hit("g","u","b",1050,1050,&rule));
    assert!(!tracker.hit("g","other","c",1200,1200,&rule));
    assert!(!tracker.hit("g","u","c",2001,2001,&rule));
    assert!(tracker.hit("g","u","d",2002,2002,&rule));
    assert!(!tracker.hit("g","u","e",2003,2003,&rule));
}

pub fn log(app:&App,g:&str,u:&str,action:&str,source:&str,reason:&str,result:&str) -> Result<()> {
    app.db.lock().unwrap().execute(
        "INSERT INTO moderation_log(g,u,action,source,reason,result) VALUES(?,?,?,?,?,?)",
        params![g,u,action,source,reason,result],
    )?;
    Ok(())
}

pub fn history(app:&App,g:&str,user:&str,action:&str,before:i64,limit:i64) -> Result<serde_json::Value> {
    let db=app.db.lock().unwrap();
    let mut statement=db.prepare("SELECT l.id,l.u,l.at,l.action,l.source,l.reason,l.result,
        coalesce(nullif(d.nick,''),nullif(d.display,''),nullif(d.username,''),'')
        FROM moderation_log l LEFT JOIN member_directory d ON d.g=l.g AND d.u=l.u
        WHERE l.g=?1 AND (?2='' OR l.u=?2) AND (?3='' OR l.action=?3) AND l.id<?4 ORDER BY l.id DESC LIMIT ?5")?;
    let rows=statement.query_map(params![g,user,action,before,limit], |r| Ok(json!({
        "id":r.get::<_,i64>(0)?,"user":r.get::<_,String>(1)?,"at":r.get::<_,i64>(2)?,
        "action":r.get::<_,String>(3)?,"source":r.get::<_,String>(4)?,"reason":r.get::<_,String>(5)?,"result":r.get::<_,String>(6)?,
        "name":r.get::<_,String>(7)?
    })))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!(rows))
}

pub async fn raid_response(app:&App,g:&str,u:&str,p:&Policy) -> Result<()> {
    let reason=format!("Messages dans {} salons en moins de {} ms",p.raid.channels,p.raid.window_ms);
    let result=if p.raid.alert_only { "Alerte seule".into() } else {
        match app.rest("DELETE",&format!("guilds/{g}/members/{u}"),None).await {
            Ok(_)=>"Expulsé du serveur".into(),
            Err(error)=>format!("Expulsion refusée : {error}"),
        }
    };
    log(app,g,u,"Anti-raid","Règle anti-raid",&reason,&result)?;
    if !p.alert_channel.is_empty() {
        if let Err(error)=app.post(&p.alert_channel,json!({"content":format!("**Anti-raid** · <@{u}>\n{reason}\n{result}"),"allowed_mentions":{"parse":[]}})).await {
            log(app,g,u,"Alerte staff","Règle anti-raid",&reason,&error.to_string())?;
        }
    }
    Ok(())
}

pub async fn member_action(app:&App,g:&str,u:&str,action:&str,source:&str,reason:&str) -> Result<serde_json::Value> {
    let (method,resource,label)=match action {
        "ban"=>("PUT","bans","Bannissement"),
        "unban"=>("DELETE","bans","Levée du bannissement"),
        "kick"=>("DELETE","members","Expulsion"),
        _=>anyhow::bail!("Action de modération inconnue"),
    };
    let operation=app.rest(method,&format!("guilds/{g}/{resource}/{u}"),None).await;
    let result=match &operation {Ok(_)=>"OK".into(),Err(e)=>format!("Échec : {e}")};
    log(app,g,u,label,source,reason,&result)?;
    let alert=app.config(g)?.moderation.alert_channel;
    if !alert.is_empty() {
        let content=format!("**{label}** · <@{u}> · {source}\n{reason}\n{result}");
        if let Err(error)=app.post(&alert,json!({"content":content.chars().take(900).collect::<String>(),"allowed_mentions":{"parse":[]}})).await {
            log(app,g,u,"Alerte staff",source,label,&error.to_string())?;
        }
    }
    operation?;
    Ok(json!({"action":action,"guild":g,"user":u,"ok":true}))
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            raid: RaidPolicy::default(),
            enabled: false,
            delete: true,
            days: 30,
            ban_after:None,
            tiers:None,
            alert_channel:String::new(),
            excluded_channels:Vec::new(),
            dm:"Ton message dans {salon} contient une expression interdite. Infraction {nombre}/{seuil}. Mesure prévue : {sanction}.".into(),
            default: Response::default(),
            rules: vec![],
        }
    }
}
fn normalize(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
impl Policy {
    pub fn validate(&self) -> Result<()> {
        self.raid.validate()?;
        ensure!(!self.raid.enabled || !self.alert_channel.is_empty(), "Choisis le salon des alertes avant d’activer l’anti-raid");
        ensure!(
            self.rules.len() <= 250 && (1..=365).contains(&self.days),
            "Maximum 250 expressions, mémoire des avertissements de 1 à 365 jours"
        );
        ensure!(
            !self.dm.trim().is_empty() && self.dm.chars().count() <= 1500,
            "Message privé requis (1 à 1 500 caractères)"
        );
        if !self.alert_channel.is_empty() {
            crate::store::id(&self.alert_channel)?;
        }
        ensure!(
            self.ban_after.is_none_or(|v| (1..=100).contains(&v)),
            "Seuil de bannissement de 1 à 100 sanctions requis"
        );
        ensure!(
            self.tiers
                .as_ref()
                .is_none_or(|t| (1..=100).contains(&t.len())),
            "Prévois entre 1 et 100 paliers"
        );
        for room in &self.excluded_channels {
            crate::store::id(room)?;
        }
        let mut terms = std::collections::HashSet::new();
        for r in &self.rules {
            let t = normalize(&r.term);
            ensure!(
                !t.is_empty() && t.chars().count() <= 150 && terms.insert(t),
                "Expression vide, trop longue ou en double"
            );
        }
        for r in std::iter::once(&self.default)
            .chain(self.tiers.iter().flatten())
            .chain(self.rules.iter().filter_map(|r| r.response.as_ref()))
        {
            ensure!(
                (1..=100).contains(&r.threshold) && (1..=40320).contains(&r.minutes),
                "Seuil de 1 à 100 et durée de 1 à 40 320 minutes requis"
            );
        }
        Ok(())
    }
    pub fn matched(&self, content: &str) -> Option<&Response> {
        self.match_response(content, &self.default)
    }
    fn match_response<'a>(&'a self, content: &str, general: &'a Response) -> Option<&'a Response> {
        let text = normalize(content);
        self.rules
            .iter()
            .filter(|r| {
                let term = normalize(&r.term);
                occurrences(&text, &term).next().is_some()
            })
            .map(|r| r.response.as_ref().unwrap_or(general))
            .max_by_key(|r| (std::cmp::Reverse(r.threshold), r.action, r.minutes))
    }
}
fn occurrences<'a>(text: &'a str, term: &'a str) -> impl Iterator<Item = (usize, usize)> + 'a {
    text.match_indices(term).filter_map(move |(start, _)| {
        let end = start + term.len();
        let inside = term.chars().next().is_some_and(word)
            && text[..start].chars().next_back().is_some_and(word)
            || term.chars().next_back().is_some_and(word)
                && text[end..].chars().next().is_some_and(word);
        (!inside).then_some((start, end))
    })
}

// Map the normalized byte positions back to original characters, including repeated spaces.
fn highlighted_message(policy: &Policy, source: &str, limit: usize) -> String {
    let chars: Vec<char> = source.chars().collect();
    let normalized = normalize(source);
    let mut offsets = Vec::with_capacity(normalized.len());
    let mut whitespace = None;
    for (i, &c) in chars.iter().enumerate() {
        if c.is_whitespace() {
            whitespace.get_or_insert(i);
            continue;
        }
        if let Some(space) = whitespace.take()
            && !offsets.is_empty()
        {
            offsets.push(space)
        }
        for lower in c.to_lowercase() {
            offsets.extend(std::iter::repeat_n(i, lower.len_utf8()));
        }
    }
    let mut marked = vec![false; chars.len()];
    for rule in &policy.rules {
        for (start, end) in occurrences(&normalized, &normalize(&rule.term)) {
            marked[offsets[start]..=offsets[end - 1]].fill(true);
        }
    }
    let first = marked.iter().position(|v| *v).unwrap_or(0);
    fn render(chars: &[char], marked: &[bool], start: usize, limit: usize) -> (String, usize) {
        let mut out = String::new();
        if start > 0 {
            out.push_str("… ")
        }
        let mut units = out.len();
        let mut active = false;
        for i in start..chars.len() {
            let c = chars[i];
            let escape = r#"\*_~`|<>[]#-"#.contains(c);
            let switch = marked[i] != active;
            let cost = c.len_utf16() + usize::from(escape) + 4 * usize::from(switch);
            if units + cost + 6 > limit {
                if active {
                    out.push_str("__**")
                }
                out.push_str(" …");
                return (out, i);
            }
            if switch {
                out.push_str(if active { "__**" } else { "**__" });
                active = marked[i];
            }
            if escape {
                out.push('\\')
            }
            out.push(c);
            units += cost;
        }
        if active {
            out.push_str("__**")
        }
        (out, chars.len())
    }
    let (whole, end) = render(&chars, &marked, 0, limit);
    let first_end = marked
        .iter()
        .skip(first)
        .position(|v| !*v)
        .map_or(chars.len(), |n| first + n);
    if end >= first_end {
        whole
    } else {
        render(&chars, &marked, first.saturating_sub(100), limit).0
    }
}

// Resolve ancestry only for a matching message and only when there are exclusions.
async fn excluded(app: &App, ids: &[String], channel: &str) -> Result<bool> {
    if ids.is_empty() {
        return Ok(false);
    }
    let contains = |id: &str| ids.iter().any(|entry| entry == id);
    if contains(channel) {
        return Ok(true);
    }
    let room = app
        .rest("GET", &format!("channels/{channel}"), None)
        .await?;
    let parent = crate::discord::s(&room, "parent_id");
    if contains(parent) {
        return Ok(true);
    }
    if !parent.is_empty() && matches!(room["type"].as_u64(), Some(10..=12)) {
        let host = app.rest("GET", &format!("channels/{parent}"), None).await?;
        return Ok(contains(crate::discord::s(&host, "parent_id")));
    }
    Ok(false)
}
pub async fn apply(
    app: &App,
    p: &Policy,
    g: &str,
    ch: &str,
    u: &str,
    m: &str,
    text: &str,
) -> Result<bool> {
    if !p.enabled {
        return Ok(false);
    }
    if p.matched(text).is_none() {
        return Ok(false);
    };
    if excluded(app, &p.excluded_channels, ch).await? {
        return Ok(false);
    }
    // Serialize sanctions for the same member, including the Discord acknowledgement.
    static LANES: std::sync::LazyLock<[tokio::sync::Mutex<()>; 128]> =
        std::sync::LazyLock::new(|| std::array::from_fn(|_| tokio::sync::Mutex::new(())));
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    let hash = BuildHasherDefault::<DefaultHasher>::default().hash_one((g, u));
    let _lane = LANES[(hash % 128) as usize].lock().await;
    let (n, total, r, step) = {
        let mut db = app.db.lock().unwrap();
        let tx = db.transaction()?;
        tx.execute(
            "DELETE FROM keyword_hits WHERE at < unixepoch()-31536000",
            [],
        )?;
        if tx.execute(
            "INSERT OR IGNORE INTO keyword_hits VALUES(?,unixepoch())",
            [m],
        )? == 0
        {
            return Ok(true);
        }
        let completed: usize = tx
            .query_row(
                "SELECT completed_steps FROM keyword_counts WHERE g=? AND u=?",
                [g, u],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let step = p.tiers.as_ref().map(|t| completed.min(t.len() - 1));
        let general = step
            .map(|i| &p.tiers.as_ref().unwrap()[i])
            .unwrap_or(&p.default);
        let r = p
            .match_response(text, general)
            .expect("expression déjà détectée");
        let previous: u32 = tx
            .query_row(
                "SELECT n FROM keyword_counts WHERE g=? AND u=? AND at>=unixepoch()-?",
                params![g, u, 86400 * p.days],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let n = previous + 1;
        let total:i64=tx.query_row(
            "INSERT INTO keyword_counts(g,u,n,at,total) VALUES(?,?,?,unixepoch(),1) ON CONFLICT(g,u) DO UPDATE SET n=excluded.n,at=excluded.at,total=keyword_counts.total+1 RETURNING total",
            params![g, u, if step.is_none() && n >= r.threshold { 0 } else { n }],|row|row.get(0),
        )?;
        tx.commit()?;
        (n, total, r, step)
    };
    let deletion = if p.delete {
        app.rest("DELETE", &format!("channels/{ch}/messages/{m}"), None)
            .await
            .map(|_| ())
    } else {
        Ok(())
    };
    let action = if n >= r.threshold {
        r.action
    } else {
        Action::Warn
    };
    let label = match action {
        Action::Ban => "bannissement du serveur".to_string(),
        Action::Warn => "avertissement".to_string(),
        Action::Timeout => format!("exclusion temporaire de {} min", r.minutes),
        Action::Kick => "expulsion du serveur".to_string(),
    };
    let dm_text =
        p.dm.replace("{salon}", &format!("<#{ch}>"))
            .replace("{nombre}", &n.min(r.threshold).to_string())
            .replace("{total}", &total.to_string())
            .replace("{seuil}", &r.threshold.to_string())
            .replace("{sanction}", &label);
    let evidence = json!({"title":"Contenu du message","description":highlighted_message(p,text,4096),"color":0xe99b59,"footer":{"text":"Expression interdite en gras et soulignée"}});
    let dm_result:Result<()> = async {
        let channel=app.rest("POST","users/@me/channels",Some(json!({"recipient_id":u}))).await?;
        let dest=crate::store::id(crate::discord::s(&channel,"id"))?;
        app.post(dest,json!({"content":dm_text.chars().take(2000).collect::<String>(),"embeds":[&evidence],"allowed_mentions":{"parse":[]}})).await?;
        Ok(())
    }.await;
    let member = format!("guilds/{g}/members/{u}");
    let sanction = match action {
        Action::Warn => Ok(()),
        Action::Ban => app
            .rest(
                "PUT",
                &format!("guilds/{g}/bans/{u}"),
                Some(json!({"delete_message_seconds":0})),
            )
            .await
            .map(|_| ()),
        Action::Kick => app.rest("DELETE", &member, None).await.map(|_| ()),
        Action::Timeout => {
            let until = chrono::Utc::now() + chrono::Duration::minutes(i64::from(r.minutes));
            app.rest(
                "PATCH",
                &member,
                Some(json!({"communication_disabled_until":until.to_rfc3339()})),
            )
            .await
            .map(|_| ())
        }
    };
    // Reserve an escalation in the same transaction as the confirmed sanction.
    let mut escalation = Ok(());
    let mut detail = String::new();
    if let Some(index) = step {
        let applied = sanction.is_ok() && (action != Action::Warn || dm_result.is_ok());
        if n >= r.threshold && applied {
            let count:i64=app.db.lock().unwrap().query_row(
                "UPDATE keyword_counts SET n=0, completed_steps=completed_steps+1, sanctions=sanctions+? WHERE g=? AND u=? RETURNING sanctions",
                params![action!=Action::Warn,g,u],|row|row.get(0))?;
            detail = format!(
                " · Palier {} appliqué · Sanctions appliquées : {count}",
                index + 1
            );
        }
    } else if action != Action::Warn && sanction.is_ok() {
        let (count, ban_due) = {
            let mut db = app.db.lock().unwrap();
            let tx = db.transaction()?;
            let (count,progress):(i64,i64)=tx.query_row(
                "UPDATE keyword_counts SET sanctions=sanctions+1,completed_steps=completed_steps+1,since_ban=since_ban+1 WHERE g=? AND u=? RETURNING sanctions,since_ban",
                [g,u],|row|Ok((row.get(0)?,row.get(1)?)))?;
            let due = p
                .ban_after
                .is_some_and(|limit| progress >= i64::from(limit));
            if due {
                tx.execute(
                    "UPDATE keyword_counts SET since_ban=0 WHERE g=? AND u=?",
                    [g, u],
                )?;
            }
            tx.commit()?;
            (count, due.then_some(progress))
        };
        detail = format!(" · Sanctions appliquées : {count}");
        if let Some(reserved) = ban_due {
            escalation = app
                .rest(
                    "PUT",
                    &format!("guilds/{g}/bans/{u}"),
                    Some(json!({"delete_message_seconds":0})),
                )
                .await
                .map(|_| ());
            if escalation.is_ok() {
                detail.push_str(" · Bannissement appliqué");
            } else {
                app.db.lock().unwrap().execute(
                    "UPDATE keyword_counts SET since_ban=since_ban+? WHERE g=? AND u=?",
                    params![reserved, g, u],
                )?;
                detail.push_str(" · Échec du bannissement");
            }
        }
    }
    let status=|result:&Result<()>| match result {Ok(())=>"OK".into(),Err(e)=>format!("Échec : {e}")};
    let normalized=normalize(text);
    let terms=p.rules.iter().filter(|rule| occurrences(&normalized,&normalize(&rule.term)).next().is_some())
        .map(|rule|rule.term.as_str()).collect::<Vec<_>>().join(", ");
    log(app,g,u,"Infraction","Filtre par mots-clés",&format!("Expression interdite dans <#{ch}> · {} · message {m}",terms.chars().take(100).collect::<String>()),
        &format!("{label} : {} · Suppression : {} · MP : {} · Escalade : {}{detail}",
            status(&sanction),if p.delete {status(&deletion)} else {"désactivée".into()},status(&dm_result),status(&escalation)))?;
    if !p.alert_channel.is_empty() {
        let removed = if !p.delete {
            "conservé"
        } else if deletion.is_ok() {
            "supprimé"
        } else {
            "suppression impossible"
        };
        let private = if dm_result.is_ok() {
            "envoyé"
        } else {
            "non remis"
        };
        let outcome = if sanction.is_ok() {
            label
        } else {
            format!("{label} : échec")
        };
        let stage = step.map(|index|format!("Palier {} · ",index+1)).unwrap_or_default();
        let progress = if n>=r.threshold && sanction.is_err(){
            format!("{stage}Seuil atteint ({} infractions) · Mesure à retenter à la prochaine infraction",r.threshold)
        }else{
            format!("{stage}Infraction {}/{}",n.min(r.threshold),r.threshold)
        };
        let alert = format!(
            "**Modération** · <@{u}> dans <#{ch}>\nMessage {removed} · {progress} · Total : {total}\nMesure : {outcome}{detail} · MP {private}"
        );
        let header = format!("{alert}\n**Contenu du message**\n>>> ");
        let excerpt = highlighted_message(p, text, 2000 - header.encode_utf16().count());
        if let Err(error)=app.post(
            &p.alert_channel,
            json!({"content":format!("{header}{excerpt}"),"allowed_mentions":{"parse":[]},"flags":4}),
        )
        .await {
            log(app,g,u,"Alerte staff","Filtre par mots-clés",&format!("Infraction dans <#{ch}>"),&error.to_string())?;
            return Err(error);
        }
    }
    deletion?;
    sanction?;
    escalation?;
    if p.alert_channel.is_empty() {
        dm_result?;
    }
    Ok(true)
}

pub fn report_counts(app: &App, g: &str, u: &str, p: &Policy) -> Result<String> {
    let counts:Option<(i64,i64,i64)>=app.db.lock().unwrap().query_row(
        "SELECT CASE WHEN at>=unixepoch()-? THEN n ELSE 0 END,total,sanctions FROM keyword_counts WHERE g=? AND u=?",
        params![86400*p.days,g,u],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional()?;
    let (active, total, sanctions) = counts.unwrap_or((0, 0, 0));
    Ok(format!(
        "<@{u}> · Infractions actives : {active} · Total conservé : {total} · Sanctions appliquées : {sanctions}"
    ))
}

#[test]
fn highlights_original_spelling_and_late_matches() {
    let mut p = Policy::default();
    for term in ["vol de mort", "potion"] {
        p.rules.push(Rule {
            term: term.into(),
            response: None,
        });
    }
    let msg = "Une potion, des potions et VOL  de Mort !";
    assert_eq!(
        highlighted_message(&p, msg, 1800),
        "Une **__potion__**, des potions et **__VOL  de Mort__** !"
    );
    let long = format!("{} {}", "🦊".repeat(2000), msg);
    let excerpt = highlighted_message(&p, &long, 1700);
    assert!(excerpt.starts_with("… ") && excerpt.contains("**__VOL  de Mort__**"));
    assert!(excerpt.encode_utf16().count() <= 1700);
}
