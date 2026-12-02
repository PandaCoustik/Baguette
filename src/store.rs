use anyhow::{Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
#[derive(Clone)]
pub struct App {
    pub db: Arc<Mutex<Connection>>,
    pub db_path: std::path::PathBuf,
    pub update: Arc<tokio::sync::Mutex<crate::updates::UpdateStatus>>,
    pub maintenance: Arc<tokio::sync::Semaphore>,
    pub http: reqwest::Client,
    #[cfg(test)]
    pub fixture_url: Option<String>,
    pub settings_write: Arc<tokio::sync::Mutex<()>>,
    pub render: Arc<tokio::sync::Semaphore>,
    pub restart: tokio::sync::watch::Sender<bool>,
    pub moderation_intent: Arc<std::sync::atomic::AtomicBool>,
    pub instance: uuid::Uuid,
    pub gateway: tokio::sync::watch::Sender<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub moderation: crate::moderation::Policy,
    pub live_weekday: i32,
    pub live_dev_category: String,
    pub live_headings: [String; 3],
    pub disabled: Vec<String>,
    pub command_channels: Vec<String>,
    pub separate_command_channels: bool,
    pub commands: Option<BTreeMap<String, crate::commands::Rule>>,
    pub aliases: BTreeMap<String, String>,
    pub xp_default: i64,
    pub cyclic: Vec<String>,
    pub extra_scenes: BTreeMap<String, Vec<usize>>,
    pub avatar_bounds: BTreeMap<String, [u32; 4]>,
    pub common_profiles: bool,
    pub welcome_gallery: bool,
    pub live_rules: Option<Vec<PosterRule>>,
    pub end_mode: String,
    pub end_image: String,
    pub end_button: bool,
    pub visual_hidden: Vec<String>,
    pub visual_roles: BTreeMap<String, String>,
    pub visual_tiers: BTreeMap<String, usize>,
    pub anniversary_text: String,
    pub end_text: String,
    pub replay_text: String,
    pub images: String,
    pub roles: Vec<String>,
    pub users: Vec<String>,
    pub open: bool,
    pub assistant: bool,
    pub budget: f64,
    pub user_limits: BTreeMap<String, f64>,
    pub revision: u64,
    pub welcome: String,
    pub greeting: String,
    pub anniversary_channel: String,
    pub background: String,
    pub color: String,
    pub wave: bool,
    pub bot_channel: String,
    pub xp: BTreeMap<String, i64>,
    pub post_bonus: i64,
    pub cooldown: i64,
    pub ranks: Vec<Rank>,
    pub cumulative: bool,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct PosterRule {
    pub slot: usize,
    pub title: String,
    pub weekday: Option<u32>,
    pub category: String,
    pub date: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Rank {
    pub xp: i64,
    pub role: String,
    pub color: String,
}
impl Config {
    pub fn validate(&self) -> Result<()> {
        self.moderation.validate()?;
        ensure!(
            self.budget >= 0.
                && self.budget <= 100000.
                && self.cooldown >= 0
                && (0..=1_000_000).contains(&self.post_bonus)
                && self
                    .user_limits
                    .values()
                    .all(|v| (0.0..=100000.).contains(v))
                && self.xp.values().all(|x| *x >= 0 && *x <= 1000000),
            "Réglages hors limites"
        );
        for i in [
            &self.images,
            &self.welcome,
            &self.bot_channel,
            &self.anniversary_channel,
        ]
        .into_iter()
        .filter(|x| !x.is_empty())
        .chain(self.roles.iter())
        .chain(self.users.iter())
        .chain(self.user_limits.keys())
        .chain(self.xp.keys())
        {
            id(i)?;
        }
        for r in &self.ranks {
            id(&r.role)?;
            ensure!(r.xp >= 0, "Seuil négatif");
        }
        ensure!(
            (-1..=6).contains(&self.live_weekday)
                && self
                    .live_headings
                    .iter()
                    .all(|v| !v.trim().is_empty() && v.chars().count() <= 40),
            "Réglage d’affiche Twitch invalide"
        );
        ensure!(
            matches!(self.end_mode.as_str(), "edit" | "new")
                && matches!(self.end_image.as_str(), "tag" | "none" | "plain"),
            "Mode de fin de live invalide"
        );
        for channel in &self.command_channels {
            id(channel)?;
        }
        ensure!(
            self.xp_default > 0 && self.xp_default <= 1000000,
            "Gain XP invalide"
        );
        for bounds in self.avatar_bounds.values() {
            let [x, y, w, h] = *bounds;
            ensure!(
                w > 0 && h > 0 && x.saturating_add(w) <= 640 && y.saturating_add(h) <= 480,
                "Position de l’avatar hors cadre"
            );
        }
        if let Some(rules) = &self.live_rules {
            for r in rules {
                ensure!(
                    r.title.chars().count() <= 40
                        && !r.title.trim().is_empty()
                        && r.weekday.is_none_or(|d| d < 7)
                        && (r.date.is_empty()
                            || chrono::NaiveDate::parse_from_str(&r.date, "%Y-%m-%d").is_ok()),
                    "Critère d’affiche invalide"
                );
            }
        }
        for group in ["welcome", "anniversary"] {
            ensure!(
                (0..10)
                    .chain(self.extra_scenes.get(group).into_iter().flatten().copied())
                    .any(|i| !self.visual_hidden.contains(&format!("{group}-{i}"))),
                "Sélectionne au moins une scène par collection."
            );
        }
        for role in self
            .visual_roles
            .values()
            .filter(|s| !s.is_empty())
            .chain(self.visual_tiers.keys())
        {
            id(role)?;
        }
        ensure!(
            self.visual_tiers.values().all(|v| *v < 8),
            "Bannière inconnue"
        );
        ensure!(
            self.end_text.encode_utf16().count() + self.replay_text.encode_utf16().count() < 2000
                && !self.end_text.trim().is_empty(),
            "Texte de fin invalide"
        );
        Ok(())
    }

    pub fn rule_channels(&self) -> Vec<String> {
        let mut channels = self.command_channels.clone();
        if !self.separate_command_channels
            && !self.bot_channel.is_empty()
            && !channels.contains(&self.bot_channel)
        {
            channels.push(self.bot_channel.clone());
        }
        channels.sort();
        channels.dedup();
        channels
    }
}
impl Default for Config {
    fn default() -> Self {
        Self {
            moderation:Default::default(),live_weekday:6,live_dev_category:"Software and Game Development".into(),
            live_headings:["GAMING".into(),"DÉVELOPPEMENT".into(),"LE DIMANCHE EN ROUX LIBRE".into()],
            disabled:vec![],command_channels:vec![],separate_command_channels:false,aliases:BTreeMap::new(),commands:None,xp_default:10,cyclic:vec![],extra_scenes:BTreeMap::new(),avatar_bounds:BTreeMap::new(),common_profiles:false,welcome_gallery:false,live_rules:None,end_mode:"edit".into(),end_image:"tag".into(),end_button:true,
            visual_hidden: vec![], visual_roles:BTreeMap::new(), visual_tiers:BTreeMap::new(),
            anniversary_text:"🎉 Joyeux anniversaire de serveur, {membre} ! Ça fait **{ancienneté}** que tu as rejoint {serveur}. 🥳".into(),
            end_text:"Le stream est terminé !!".into(), replay_text:"Si t’as envie de regarder la rediff, c’est par là 👇".into(),
            images: String::new(),
            roles: vec![],
            users: vec![],
            open: false,
            assistant: true,
            budget: 95.,
            user_limits: BTreeMap::new(),
            revision: 0,
            welcome: String::new(),
            anniversary_channel: String::new(),
            greeting: "Bienvenue sur {serveur}, {membre} ! Comment tu vas ? 👋".into(),
            background: String::new(),
            color: "#68dfc1".into(),
            wave: true,
            bot_channel: String::new(),
            xp: BTreeMap::new(),
            post_bonus: 0,
            cooldown: 60,
            ranks: vec![],
            cumulative: false,
        }
    }
}
pub fn id(s: &str) -> Result<&str> {
    ensure!(
        !s.is_empty() && s.len() <= 20 && s.bytes().all(|c| c.is_ascii_digit()),
        "Identifiant Discord invalide"
    );
    Ok(s)
}
pub fn dollars(n: i64) -> f64 {
    n as f64 / 1_000_000.
}
pub(crate) fn image_spending(db: &Connection, guild: &str, user: Option<&str>) -> rusqlite::Result<(i64, i64)> {
    db.query_row(
        "SELECT COALESCE(SUM(CASE WHEN status!='réservé' THEN cost ELSE 0 END),0),
                COALESCE(SUM(CASE WHEN status='réservé' THEN cost ELSE 0 END),0)
         FROM jobs WHERE g=?1 AND (?2 IS NULL OR u=?2)",
        params![guild, user],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}
impl App {
    pub(crate) fn endpoint(&self, base: &str, path: &str) -> String {
        #[cfg(test)]
        let base = self.fixture_url.as_deref().unwrap_or(base);
        format!("{base}/{path}")
    }

    pub fn init(path: &Path) -> Result<Self> {
        Self::from_connection(path,Connection::open(path)?)
    }
    pub(crate) fn from_connection(path:&Path,db:Connection) -> Result<Self> {
        db.execute_batch("PRAGMA journal_mode=WAL;
CREATE TABLE IF NOT EXISTS secrets(k TEXT PRIMARY KEY,v TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS analysis_rate(g TEXT,u TEXT,at INTEGER,PRIMARY KEY(g,u));
CREATE TABLE IF NOT EXISTS visual_files(g TEXT,slot TEXT,image BLOB NOT NULL,PRIMARY KEY(g,slot));
CREATE TABLE IF NOT EXISTS visual_previews(g TEXT,slot TEXT,etag TEXT NOT NULL,image BLOB NOT NULL,PRIMARY KEY(g,slot));
CREATE TABLE IF NOT EXISTS artwork(g TEXT PRIMARY KEY,v TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS configs(g TEXT PRIMARY KEY,v TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS jobs(m TEXT PRIMARY KEY,g TEXT,u TEXT,name TEXT,prompt TEXT,day TEXT DEFAULT CURRENT_DATE,status TEXT,cost INTEGER,channel TEXT DEFAULT '',message TEXT DEFAULT '');
CREATE INDEX IF NOT EXISTS jobs_g ON jobs(g);
CREATE INDEX IF NOT EXISTS jobs_published_thread ON jobs(g,channel) WHERE status='publié';
CREATE TABLE IF NOT EXISTS members(g TEXT,u TEXT,xp INTEGER,last INTEGER,PRIMARY KEY(g,u));
CREATE TABLE IF NOT EXISTS tenure(g TEXT,u TEXT,joined INTEGER,departed INTEGER,touched INTEGER NOT NULL,PRIMARY KEY(g,u));
CREATE TABLE IF NOT EXISTS member_directory(g TEXT,u TEXT,username TEXT NOT NULL,display TEXT NOT NULL,nick TEXT NOT NULL,touched INTEGER NOT NULL,PRIMARY KEY(g,u));
CREATE TABLE IF NOT EXISTS anniversary_runs(g TEXT PRIMARY KEY,day TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS anniversaries(g TEXT,u TEXT,joined INTEGER,years INTEGER,channel TEXT,message TEXT,PRIMARY KEY(g,u,joined,years));
CREATE TABLE IF NOT EXISTS xp_exclusions(g TEXT,u TEXT,PRIMARY KEY(g,u));
CREATE TABLE IF NOT EXISTS keyword_hits(m TEXT PRIMARY KEY, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS moderation_log(id INTEGER PRIMARY KEY,g TEXT NOT NULL,u TEXT NOT NULL,at INTEGER NOT NULL DEFAULT (unixepoch()),action TEXT NOT NULL,source TEXT NOT NULL,reason TEXT NOT NULL,result TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS moderation_log_guild ON moderation_log(g,id);
CREATE TABLE IF NOT EXISTS purge_previews(token TEXT PRIMARY KEY,g TEXT NOT NULL,expires INTEGER NOT NULL,v TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS keyword_expiry ON keyword_hits(at);
CREATE TABLE IF NOT EXISTS keyword_counts(g TEXT,u TEXT,n INTEGER,at INTEGER,PRIMARY KEY(g,u));
CREATE TABLE IF NOT EXISTS awards(g TEXT,m TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS audit(g TEXT,u TEXT,delta INTEGER,reason TEXT,at TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS live_posts(g TEXT, sid TEXT, uid TEXT, channel TEXT, message TEXT, title TEXT, category TEXT, theme TEXT, tag INTEGER, started INTEGER, ended INTEGER DEFAULT 0, painted INTEGER DEFAULT 0, due INTEGER, PRIMARY KEY(g,sid));
CREATE INDEX IF NOT EXISTS live_due ON live_posts(due) WHERE due IS NOT NULL;
CREATE TABLE IF NOT EXISTS waves(m TEXT,u TEXT,PRIMARY KEY(m,u));")?;
        if db.query_row(
            "SELECT pk FROM pragma_table_info('live_posts') WHERE name='channel'",
            [],
            |r| r.get::<_, i32>(0),
        )? == 0
        {
            db.execute_batch("BEGIN IMMEDIATE; ALTER TABLE live_posts RENAME TO live_old;
            CREATE TABLE live_posts(g TEXT,sid TEXT,uid TEXT,channel TEXT,message TEXT,title TEXT,category TEXT,theme TEXT,tag INTEGER,started INTEGER,ended INTEGER DEFAULT 0,painted INTEGER DEFAULT 0,due INTEGER,PRIMARY KEY(g,sid,channel));
            INSERT INTO live_posts SELECT * FROM live_old; DROP TABLE live_old;
            CREATE INDEX live_due ON live_posts(due) WHERE due IS NOT NULL; COMMIT;")?;
        }
        if !db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('keyword_counts') WHERE name='total')",[],|r|r.get::<_,bool>(0))? {
            db.execute_batch("BEGIN IMMEDIATE; ALTER TABLE keyword_counts ADD COLUMN total INTEGER NOT NULL DEFAULT 0; UPDATE keyword_counts SET total=n; COMMIT;")?;
        }
        if !db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('keyword_counts') WHERE name='sanctions')",[],|r|r.get::<_,bool>(0))? {
            db.execute_batch("BEGIN IMMEDIATE; ALTER TABLE keyword_counts ADD COLUMN sanctions INTEGER NOT NULL DEFAULT 0; ALTER TABLE keyword_counts ADD COLUMN since_ban INTEGER NOT NULL DEFAULT 0; COMMIT;")?;
        }
        if !db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('keyword_counts') WHERE name='completed_steps')",[],|r|r.get::<_,bool>(0))? {
            db.execute_batch("BEGIN IMMEDIATE; ALTER TABLE keyword_counts ADD COLUMN completed_steps INTEGER NOT NULL DEFAULT 0; UPDATE keyword_counts SET completed_steps=since_ban; COMMIT;")?;
        }
        let (gateway, _) = tokio::sync::watch::channel(String::new());
        let moderation_intent = Arc::new(std::sync::atomic::AtomicBool::new(db.query_row("SELECT EXISTS(SELECT 1 FROM configs WHERE json_extract(v,'$.moderation.enabled')=1)", [], |r| r.get(0))?));
        Ok(Self {
            db_path:path.to_owned(),
            update: Default::default(),
            maintenance: Arc::new(tokio::sync::Semaphore::new(1)),
            moderation_intent,
            db: Arc::new(Mutex::new(db)),
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(150))
                .build()?,
            settings_write: Arc::new(tokio::sync::Mutex::new(())),
            render: Arc::new(tokio::sync::Semaphore::new(1)),
            restart: tokio::sync::watch::channel(false).0,
            instance: uuid::Uuid::new_v4(),
            #[cfg(test)]
            fixture_url: None,
            gateway,
        })
    }
    pub fn key(&self, k: &str) -> String {
        self.db
            .lock()
            .unwrap()
            .query_row("SELECT v FROM secrets WHERE k=?", [k], |r| r.get(0))
            .optional()
            .expect("lecture SQLite")
            .unwrap_or_default()
    }
    pub fn put(&self, k: &str, v: &str) -> Result<()> {
        self.db
            .lock()
            .unwrap()
            .execute("INSERT OR REPLACE INTO secrets VALUES(?,?)", [k, v])?;
        Ok(())
    }
    pub fn config(&self, g: &str) -> Result<Config> {
        let s: Option<String> = self
            .db
            .lock()
            .unwrap()
            .query_row("SELECT v FROM configs WHERE g=?", [g], |r| r.get(0))
            .optional()?;
        Ok(match s {
            Some(x) => serde_json::from_str(&x)?,
            None => Config::default(),
        })
    }
    pub fn background(&self, g: &str) -> Result<String> {
        Ok(self
            .db
            .lock()
            .unwrap()
            .query_row("SELECT v FROM artwork WHERE g=?", [g], |r| r.get(0))
            .optional()?
            .unwrap_or_default())
    }
    pub fn save(&self, g: &str, c: &Config) -> Result<()> {
        c.validate()?;
        let mut settings = c.clone();
        let background = std::mem::take(&mut settings.background);
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let prev: Option<String> = tx
            .query_row("SELECT v FROM configs WHERE g=?", [g], |r| r.get(0))
            .optional()?;
        let revision = prev
            .map(|v| serde_json::from_str::<Config>(&v))
            .transpose()?
            .unwrap_or_default()
            .revision;
        ensure!(
            revision == settings.revision,
            "Réglages modifiés ailleurs. Recharge le module."
        );
        settings.revision += 1;
        tx.execute(
            "INSERT OR REPLACE INTO configs VALUES(?,?)",
            params![g, serde_json::to_string(&settings)?],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO artwork VALUES(?,?)",
            params![g, background],
        )?;
        let enabled = tx.query_row("SELECT EXISTS(SELECT 1 FROM configs WHERE json_extract(v,'$.moderation.enabled')=1)", [], |r| r.get(0))?;
        tx.commit()?;
        self.moderation_intent.store(enabled, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }
    pub fn put_cost(&self, m: &str, cost: i64, status: &str) -> Result<()> {
        self.db.lock().unwrap().execute(
            "UPDATE jobs SET cost=?,status=? WHERE m=?",
            params![cost, status, m],
        )?;
        Ok(())
    }
    pub fn reserve(
        &self,
        g: &str,
        m: &str,
        u: &str,
        name: &str,
        prompt: &str,
        max: i64,
    ) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        if m.starts_with("terra:") || m.starts_with("luna:") {
            let accepted=tx.execute("INSERT INTO analysis_rate VALUES(?,?,unixepoch()) ON CONFLICT(g,u) DO UPDATE SET at=excluded.at WHERE at<=unixepoch()-3",params![g,u])?;
            ensure!(
                accepted == 1,
                "Patiente trois secondes entre deux demandes."
            );
        }
        let raw: String = tx.query_row("SELECT v FROM configs WHERE g=?", [g], |r| r.get(0))?;
        let cfg: Config = serde_json::from_str(&raw)?;
        let used: i64 = tx.query_row(
            "SELECT COALESCE(SUM(cost),0) FROM jobs WHERE g=?",
            [g],
            |r| r.get(0),
        )?;
        if let Some(limit) = cfg.user_limits.get(u) {
            let own: i64 = tx.query_row(
                "SELECT COALESCE(SUM(cost),0) FROM jobs WHERE g=? AND u=?",
                params![g, u],
                |r| r.get(0),
            )?;
            ensure!(
                own + max <= (*limit * 1e6).round() as i64,
                "Budget individuel insuffisant"
            );
        }
        if used + max > (cfg.budget * 1e6).round() as i64 {
            bail!("Budget disponible insuffisant");
        }
        tx.execute(
            "INSERT INTO jobs(g,m,u,name,prompt,status,cost) VALUES(?,?,?,?,?,'réservé',?)",
            params![g, m, u, name, prompt, max],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn latest_image(&self, g: &str, ch: &str) -> Result<Option<String>> {
        Ok(self.db.lock().unwrap().query_row("SELECT message FROM jobs WHERE g=? AND channel=? AND status='publié' AND message!='' ORDER BY rowid DESC LIMIT 1",params![g,ch],|r|r.get(0)).optional()?)
    }
    pub fn image_budget_text(&self, g: &str, user: Option<&str>, cfg: &Config) -> Result<String> {
        let db = self.db.lock().unwrap();
        let (spent, held) = image_spending(&db, g, user)?;
        let money = |n: f64| format!("{n:.3} $").replace('.', ",");
        let assistant:i64=db.query_row("SELECT COALESCE(SUM(cost),0) FROM jobs WHERE g=?1 AND (?2 IS NULL OR u=?2) AND (m LIKE 'luna:%' OR m LIKE 'terra:%') AND status!='réservé'",params![g,user],|r|r.get(0))?;
        let breakdown = format!(
            "Assistant : {} · images : {}",
            money(dollars(assistant)),
            money(dollars(spent - assistant))
        );
        let spent = dollars(spent);
        let held = dollars(held);
        if let Some(uid) = user {
            let (total,edits):(i64,i64)=db.query_row("SELECT COUNT(*),COALESCE(SUM(EXISTS(SELECT 1 FROM jobs prev WHERE prev.g=j.g AND prev.channel=j.channel AND prev.status='publié' AND prev.rowid<j.rowid)),0) FROM jobs j WHERE j.g=? AND j.u=? AND j.status='publié'",params![g,uid],|r|Ok((r.get(0)?,r.get(1)?)))?;
            let limit = cfg
                .user_limits
                .get(uid)
                .map(|v| {
                    format!(
                        "Plafond personnel : {} · reste {}.",
                        money(*v),
                        money((v - spent - held).max(0.))
                    )
                })
                .unwrap_or_else(|| "Tu utilises le budget commun du serveur.".into());
            return Ok(format!(
                "**Ma consommation Image Gen**\n{} consommés · {} réservés\n{} images publiées, dont {} versions suivantes dans le même fil.\n{breakdown}\n{limit}",
                money(spent),
                money(held),
                total,
                edits
            ));
        }
        Ok(format!(
            "**Budget Image Gen : {}**\n{} consommés · {} réservés · **{} disponibles**\n{breakdown}",
            money(cfg.budget),
            money(spent),
            money(held),
            money((cfg.budget - spent - held).max(0.))
        ))
    }
    pub fn image_dashboard(&self,g:&str)->Result<Value>{
        let db=self.db.lock().unwrap();
        let (spent,pending)=image_spending(&db,g,None)?;
        let groups=|column:&str|->Result<Vec<Value>> {
            // MAX(rowid) selects the name from the latest request for each member.
            let sql=format!("SELECT {column},name,MAX(rowid),SUM(status LIKE 'généré%' OR status='publié'),SUM(CASE WHEN status!='réservé' THEN cost ELSE 0 END) FROM jobs WHERE g=? GROUP BY {column} ORDER BY {column}");
            let mut q=db.prepare(&sql)?;
            Ok(q.query_map([g],|r|Ok(json!([r.get::<_,String>(0)?,{"name":r.get::<_,String>(1)?,"count":r.get::<_,i64>(3)?,"cost":dollars(r.get(4)?)}])))?.collect::<rusqlite::Result<Vec<_>>>()?)
        };
        Ok(json!({"spent":dollars(spent),"pending":dollars(pending),"days":groups("day")?,"people":groups("u")?,"first":Self::history_page(&db,g,None,"","")?}))
    }
    pub fn history_page(db:&Connection,g:&str,before:Option<i64>,user:&str,day:&str)->Result<Value>{
        let mut q=db.prepare("SELECT rowid,u,name,day,status,cost,channel,message,prompt FROM jobs WHERE g=?1 AND rowid<?2 AND (?3='' OR u=?3) AND (?4='' OR day=?4) ORDER BY rowid DESC LIMIT 41")?;
        let mut rows=q.query_map(params![g,before.unwrap_or(i64::MAX),user,day],|r|Ok(json!({
            "cursor":r.get::<_,i64>(0)?.to_string(),"user":r.get::<_,String>(1)?,"name":r.get::<_,String>(2)?,
            "day":r.get::<_,String>(3)?,"status":r.get::<_,String>(4)?,"usd":dollars(r.get(5)?),"channel":r.get::<_,String>(6)?,
            "message":r.get::<_,String>(7)?,"prompt":r.get::<_,String>(8)?
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut next=Value::Null;
        if rows.len()>40 {rows.pop();next=rows[39]["cursor"].clone();}
        Ok(json!({"rows":rows,"next":next}))
    }
    pub fn history(&self, g: &str) -> Result<Value> {
        let db = self.db.lock().unwrap();
        let mut q=db.prepare("SELECT m,u,name,day,status,cost,channel,message,prompt FROM jobs WHERE g=? ORDER BY rowid DESC")?;
        let rows=q.query_map([g],|r|Ok(json!({"id":r.get::<_,String>(0)?,"user":r.get::<_,String>(1)?,"name":r.get::<_,String>(2)?,"day":r.get::<_,String>(3)?,"status":r.get::<_,String>(4)?,"usd":dollars(r.get(5)?),"channel":r.get::<_,String>(6)?,"message":r.get::<_,String>(7)?,"prompt":r.get::<_,String>(8)?})))?.collect::<Result<Vec<_>,_>>()?;
        Ok(json!(rows))
    }
    pub fn points(&self, g: &str, u: &str) -> Result<i64> {
        Ok(self
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT xp FROM members WHERE g=? AND u=?",
                params![g, u],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0))
    }
    pub fn award(
        &self,
        g: &str,
        u: &str,
        m: &str,
        delta: i64,
        delay: i64,
        reason: Option<&str>,
    ) -> Result<bool> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        if reason.is_none()
            && tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM xp_exclusions WHERE g=? AND u=?)",
                [g, u],
                |row| row.get::<_, bool>(0),
            )?
        {
            return Ok(false);
        }
        if tx.execute("INSERT OR IGNORE INTO awards VALUES(?,?)", [g, m])? == 0 {
            return Ok(false);
        }
        let changed = if let Some(reason) = reason {
            tx.execute("INSERT INTO members VALUES(?,?,MAX(0,?),0) ON CONFLICT(g,u) DO UPDATE SET xp=MAX(0,xp+?)",params![g,u,delta,delta])?;
            tx.execute(
                "INSERT INTO audit(g,u,delta,reason) VALUES(?,?,?,?)",
                params![g, u, delta, reason],
            )?
        } else {
            tx.execute("INSERT INTO members VALUES(?,?,?,unixepoch()) ON CONFLICT(g,u) DO UPDATE SET xp=xp+excluded.xp,last=excluded.last WHERE last<=unixepoch()-?",params![g,u,delta,delay])?
        };
        if changed > 0 {
            tx.commit()?
        }
        Ok(changed > 0)
    }
}
