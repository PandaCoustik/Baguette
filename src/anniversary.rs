use crate::{cards, discord::s, store::App};
use anyhow::{Context, Result};
use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use chrono_tz::Europe::Paris;
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};

pub fn deadline(date: NaiveDate) -> DateTime<Utc> {
    Paris
        .from_local_datetime(&date.and_hms_opt(13, 0, 0).unwrap())
        .single()
        .unwrap()
        .with_timezone(&Utc)
}
pub fn until_next(now: DateTime<Utc>) -> std::time::Duration {
    let day = now.with_timezone(&Paris).date_naive();
    let next = if now < deadline(day) {
        day
    } else {
        day.succ_opt().unwrap()
    };
    (deadline(next) - now).to_std().unwrap_or_default()
}
fn matching_day(joined: NaiveDate, year: i32) -> NaiveDate {
    joined
        .with_year(year)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(year, 2, 28).unwrap())
}

pub async fn send(
    app: &App,
    g: &str,
    ch: &str,
    member: &Value,
    years: i64,
    joined: Option<i64>,
) -> Result<Value> {
    let user = &member["user"];
    let u = crate::store::id(s(user, "id"))?;
    if let Some(j) = joined {
        let recorded: bool = app.db.lock().unwrap().query_row(
            "SELECT EXISTS(SELECT 1 FROM anniversaries WHERE g=? AND u=? AND joined=? AND years=?)",
            params![g, u, j, years],
            |r| r.get(0),
        )?;
        if recorded {
            return Ok(Value::Null);
        }
    }
    let avatar = if let Some(hash) = member["avatar"].as_str() {
        format!("https://cdn.discordapp.com/guilds/{g}/users/{u}/avatars/{hash}.png?size=256")
    } else if let Some(hash) = user["avatar"].as_str() {
        format!("https://cdn.discordapp.com/avatars/{u}/{hash}.png?size=256")
    } else {
        let idx = match user["discriminator"]
            .as_str()
            .and_then(|d| d.parse::<u64>().ok())
        {
            Some(n) if n > 0 => n % 5,
            _ => (u.parse::<u64>()? >> 22) % 6,
        };
        format!("https://cdn.discordapp.com/embed/avatars/{idx}.png")
    };
    let guild = app.rest("GET", &format!("guilds/{g}"), None).await?;
    let server = s(&guild, "name");
    let img = cards::anniversary_card(app, g, Some(avatar), s(user, "username").to_owned()).await?;
    let unit = if years == 1 { "an" } else { "ans" };
    let body = json!({"content":app.config(g)?.anniversary_text.replace("{membre}",&format!("<@{u}>")).replace("{ancienneté}",&format!("{years} {unit}")).replace("{serveur}",server),"allowed_mentions":{"parse":[],"users":[u]}});
    if let Some(j) = joined {
        // Reserve only after rendering, and confirm current membership atomically.
        let changed=app.db.lock().unwrap().execute("INSERT OR IGNORE INTO anniversaries(g,u,joined,years,channel) SELECT g,u,joined,?4,?5 FROM tenure WHERE g=?1 AND u=?2 AND joined=?3 AND departed IS NULL",params![g,u,j,years,ch])?;
        if changed == 0 {
            return Ok(Value::Null);
        }
    }
    let posted = match app.upload(ch, body, img).await {
        Ok(posted) => posted,
        Err(error) => {
            // A definitive rejection can be retried. Keep the reservation when delivery is ambiguous.
            let status = error
                .downcast_ref::<reqwest::Error>()
                .and_then(|e| e.status())
                .map(|s| s.as_u16());
            if let Some(j) = joined
                && matches!(status, Some(400 | 401 | 403 | 404 | 413 | 429))
            {
                app.db.lock().unwrap().execute("DELETE FROM anniversaries WHERE g=? AND u=? AND joined=? AND years=? AND message IS NULL",params![g,u,j,years])?;
            }
            return Err(error);
        }
    };
    if let Some(j) = joined {
        app.db.lock().unwrap().execute(
            "UPDATE anniversaries SET message=?5 WHERE g=?1 AND u=?2 AND joined=?3 AND years=?4",
            params![g, u, j, years, s(&posted, "id")],
        )?;
    }
    Ok(posted)
}

pub async fn daily(app: &App, g: &str) -> Result<()> {
    let now = Utc::now();
    let today = now.with_timezone(&Paris).date_naive();
    let due = if now >= deadline(today) {
        today
    } else {
        today.pred_opt().unwrap()
    };
    let config = app.config(g)?;
    let last: Option<String> = app
        .db
        .lock()
        .unwrap()
        .query_row("SELECT day FROM anniversary_runs WHERE g=?", [g], |r| {
            r.get(0)
        })
        .optional()?;
    let previous = last
        .as_deref()
        .map(|v| NaiveDate::parse_from_str(v, "%Y-%m-%d"))
        .transpose()?;
    if previous.is_some_and(|v| v >= due) {
        return Ok(());
    }
    let first = previous.and_then(|d| d.succ_opt()).unwrap_or(today);
    if !config.disabled.iter().any(|m| m == "anniversary")
        && !config.anniversary_channel.is_empty()
        && first <= due
    {
        let rows = {
            let db = app.db.lock().unwrap();
            db.prepare(
                "SELECT u,joined FROM tenure WHERE g=? AND departed IS NULL AND joined IS NOT NULL",
            )?
            .query_map([g], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (u, stamp) in rows {
            let joined = DateTime::from_timestamp(stamp, 0)
                .context("Date invalide")?
                .with_timezone(&Paris)
                .date_naive();
            for year in first.year()..=due.year() {
                let years = i64::from(year - joined.year());
                let day = matching_day(joined, year);
                if years < 1 || day < first || day > due {
                    continue;
                }
                let member = app
                    .rest("GET", &format!("guilds/{g}/members/{u}"), None)
                    .await?;
                send(
                    app,
                    g,
                    &config.anniversary_channel,
                    &member,
                    years,
                    Some(stamp),
                )
                .await?;
            }
        }
    }
    app.db.lock().unwrap().execute(
        "INSERT INTO anniversary_runs VALUES(?1,?2) ON CONFLICT(g) DO UPDATE SET day=excluded.day",
        params![g, due.to_string()],
    )?;
    Ok(())
}
#[test]
fn paris_clock_and_leap_day() {
    let winter = NaiveDate::from_ymd_opt(2026, 1, 17).unwrap();
    let summer = NaiveDate::from_ymd_opt(2026, 7, 17).unwrap();
    use chrono::Timelike;
    assert_eq!(deadline(winter).hour(), 12);
    assert_eq!(deadline(summer).hour(), 11);
    assert_eq!(
        matching_day(NaiveDate::from_ymd_opt(2024, 2, 29).unwrap(), 2025).day(),
        28
    );
}
