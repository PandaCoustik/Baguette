use super::{RANK_SCENES, SPECIAL, festive, live, picture, welcome};
use crate::store::{App, Config, id};
use anyhow::{Context, Result, bail, ensure};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use base64::Engine;
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};

const GROUPS: &[(&str, &[&str])] = &[
    (
        "live",
        &["Gaming", "Développement", "Le dimanche en roux libre"],
    ),
    (
        "tag",
        &[
            "Le panda débranche !",
            "Plié pour ce soir !",
            "AAAAAAAAAAHH",
            "Qui a tiré sur le câble ?",
            "Et hop, au lit.",
        ],
    ),
    (
        "welcome",
        &[
            "Chariot",
            "Haltérophile",
            "Football",
            "Serveur",
            "Brouette",
            "Magicien",
            "Pêche",
            "Neige",
            "Colis",
            "Monocycle",
        ],
    ),
    (
        "anniversary",
        &[
            "Gâteau",
            "Disco",
            "Ballon",
            "Cadeau",
            "Fanfare",
            "Lampions",
            "Confettis",
            "Bal",
            "Feu",
            "Toast",
        ],
    ),
    (
        "rank",
        &[
            "Curieux",
            "Bavard",
            "Fidèle",
            "Vétéran",
            "Maître des pandas",
            "Staff",
            "Booster",
            "Panda d’honneur",
            "Mascotte Débutant",
        ],
    ),
];
pub fn base(group: &str, i: usize) -> Option<&'static [u8]> {
    match group {
        "welcome" => welcome::SCENES
            .get(i)
            .or_else(|| welcome::SCENES.first())
            .map(|s| s.0),
        "anniversary" => festive::SCENES
            .get(i)
            .or_else(|| festive::SCENES.first())
            .map(|s| s.0),
        "live" => [live::Theme::Gaming, live::Theme::Dev, live::Theme::Sunday]
            .get(i)
            .or(Some(&live::Theme::Gaming))
            .map(|s| s.art()),
        "tag" => live::TAGS.get(i).map(|s| s.0),
        "role" => Some(RANK_SCENES[0]),
        "rank" if i < 4 => RANK_SCENES.get(i).copied(),
        "rank" if i == 8 => Some(include_bytes!("../../assets/ranks/debutant.png")),
        "rank" => SPECIAL.get(i.checked_sub(4)?).map(|s| s.1),
        _ => None,
    }
}

pub fn file(app: &App, g: &str, group: &str, i: usize) -> Result<Option<Vec<u8>>> {
    Ok(app
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT image FROM visual_files WHERE g=? AND slot=?",
            params![g, format!("{group}-{i}")],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn scene_index(app: &App, g: &str, c: &Config, group: &str) -> Result<usize> {
    let choices: Vec<_> = (0..10)
        .chain(c.extra_scenes.get(group).into_iter().flatten().copied())
        .filter(|i| !c.visual_hidden.contains(&format!("{group}-{i}")))
        .collect();
    ensure!(!choices.is_empty(), "Aucune scène sélectionnée");
    let counter = if c.cyclic.iter().any(|v| v == group) {
        app.db.lock().unwrap().query_row("INSERT INTO secrets(k,v) VALUES(?,1) ON CONFLICT(k) DO UPDATE SET v=CAST(v AS INTEGER)+1 RETURNING CAST(v AS INTEGER)-1",[format!("cycle/{g}/{group}")],|r|r.get::<_,usize>(0))?
    } else {
        uuid::Uuid::new_v4().as_u128() as usize
    };
    Ok(choices[counter % choices.len()])
}
pub fn pick(cfg: &Config, group: &str, count: usize) -> Option<usize> {
    let eligible: Vec<_> = (0..count)
        .filter(|i| !cfg.visual_hidden.contains(&format!("{group}-{i}")))
        .collect();
    if eligible.is_empty() {
        None
    } else {
        Some(eligible[uuid::Uuid::new_v4().as_u128() as usize % eligible.len()])
    }
}

// Compact built-in gallery images. Discord renders with the original transparent PNGs.
fn thumbnail(group: &str, index: usize) -> Option<&'static [u8]> {
    let scenes: &[&[u8]] = match group {
        "welcome" => &[
            include_bytes!("../../assets/previews/welcome-chariot.webp"),
            include_bytes!("../../assets/previews/welcome-halterophile.webp"),
            include_bytes!("../../assets/previews/welcome-football.webp"),
            include_bytes!("../../assets/previews/welcome-serveur.webp"),
            include_bytes!("../../assets/previews/welcome-brouette.webp"),
            include_bytes!("../../assets/previews/welcome-magicien.webp"),
            include_bytes!("../../assets/previews/welcome-peche.webp"),
            include_bytes!("../../assets/previews/welcome-neige.webp"),
            include_bytes!("../../assets/previews/welcome-colis.webp"),
            include_bytes!("../../assets/previews/welcome-monocycle.webp"),
        ],
        "anniversary" => &[
            include_bytes!("../../assets/previews/anniversaires-gateau.webp"),
            include_bytes!("../../assets/previews/anniversaires-disco.webp"),
            include_bytes!("../../assets/previews/anniversaires-ballon.webp"),
            include_bytes!("../../assets/previews/anniversaires-cadeau.webp"),
            include_bytes!("../../assets/previews/anniversaires-fanfare.webp"),
            include_bytes!("../../assets/previews/anniversaires-lampions.webp"),
            include_bytes!("../../assets/previews/anniversaires-confettis.webp"),
            include_bytes!("../../assets/previews/anniversaires-bal.webp"),
            include_bytes!("../../assets/previews/anniversaires-feu.webp"),
            include_bytes!("../../assets/previews/anniversaires-toast.webp"),
        ],
        _ => return None,
    };
    scenes.get(index).copied()
}

pub async fn serve_thumbnail(
    State(app): State<App>,
    Path((version, group, index)): Path<(String, String, usize)>,
) -> Response {
    if version != app.instance.to_string() {
        return StatusCode::NOT_FOUND.into_response();
    }
    match thumbnail(&group, index) {
        Some(bytes) => (
            [
                ("Content-Type", "image/webp"),
                ("Cache-Control", "private, max-age=31536000, immutable"),
            ],
            bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

fn encode_preview(image: &image::DynamicImage) -> Result<Vec<u8>> {
    // Match the gallery matte while keeping transparency in the Discord original.
    let reduced = image
        .thumbnail(image.width().min(384), image.height().min(288))
        .to_rgba8();
    let matte = [20u32, 33, 39];
    let rgb = image::RgbImage::from_fn(reduced.width(), reduced.height(), |x, y| {
        let pixel = reduced.get_pixel(x, y);
        let alpha = u32::from(pixel[3]);
        image::Rgb(std::array::from_fn(|i| {
            ((u32::from(pixel[i]) * alpha + matte[i] * (255 - alpha) + 127) / 255) as u8
        }))
    });
    let mut encoded = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, 78).encode_image(&rgb)?;
    Ok(encoded)
}

fn store_file(
    app: &App,
    g: &str,
    slot: &str,
    original: &[u8],
    image: &image::DynamicImage,
) -> Result<()> {
    let preview = encode_preview(image)?;
    let mut db = app.db.lock().unwrap();
    let tx = db.transaction()?;
    tx.execute(
        "INSERT OR REPLACE INTO visual_files VALUES(?,?,?)",
        params![g, slot, original],
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO visual_previews VALUES(?,?,?,?)",
        params![g, slot, etag(), preview],
    )?;
    tx.commit()?;
    Ok(())
}

fn etag() -> String {
    format!("\"{}\"", uuid::Uuid::new_v4())
}

fn cached_preview(app: &App, g: &str, slot: &str, tag: &str) -> Result<Option<Response>> {
    let cached = app.db.lock().unwrap().query_row(
        "SELECT etag, CASE WHEN etag != ?3 THEN image END FROM visual_previews WHERE g=?1 AND slot=?2",params![g,slot,tag],
        |r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<Vec<u8>>>(1)?)))
        .optional()?;
    Ok(cached.map(|(etag, body)| {
        let status = if body.is_some() {
            StatusCode::OK
        } else {
            StatusCode::NOT_MODIFIED
        };
        (
            status,
            [
                ("ETag", etag.as_str()),
                ("Cache-Control", "private, no-cache"),
                ("Content-Type", "image/jpeg"),
                ("Cross-Origin-Resource-Policy", "same-origin"),
            ],
            body.unwrap_or_default(),
        )
            .into_response()
    }))
}

pub async fn custom_thumbnail(
    State(app): State<App>,
    Path((g, group, index)): Path<(String, String, usize)>,
    headers: HeaderMap,
) -> Response {
    if headers.get("host").and_then(|v| v.to_str().ok()) != Some(crate::host()) || id(&g).is_err() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let slot = format!("{group}-{index}");
    let tag = headers
        .get("if-none-match")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let result:Result<Response>=async {
        if let Some(response)=cached_preview(&app,&g,&slot,tag)? {return Ok(response)}
        // Older installations contain only originals. Convert just the visible item once.
        let _permit=app.render.acquire().await?;
        if let Some(response)=cached_preview(&app,&g,&slot,tag)? {return Ok(response)}
        let Some(original)=file(&app,&g,&group,index)? else{return Ok(StatusCode::NOT_FOUND.into_response())};
        let (original,preview)=tokio::task::spawn_blocking(move || ->Result<_>{
            let preview=encode_preview(&picture(&original).context("Image illisible")?)?;
            Ok((original,preview))
        }).await??;
        app.db.lock().unwrap().execute(
            "INSERT OR IGNORE INTO visual_previews SELECT ?1,?2,?3,?4 WHERE EXISTS(SELECT 1 FROM visual_files WHERE g=?1 AND slot=?2 AND image=?5)",
            params![g,slot,etag(),preview,original])?;
        Ok(cached_preview(&app,&g,&slot,tag)?.unwrap_or_else(||StatusCode::NOT_FOUND.into_response()))
    }.await;
    result.unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub async fn serve(
    State(app): State<App>,
    Path((g, group, i)): Path<(String, String, usize)>,
    headers: HeaderMap,
) -> Response {
    if headers.get("host").and_then(|v| v.to_str().ok()) != Some(crate::host()) || id(&g).is_err() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(original) = base(&group, i) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let bytes = match file(&app, &g, &group, i) {
        Ok(Some(v)) => axum::body::Bytes::from(v),
        Ok(None) => axum::body::Bytes::from_static(original),
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let mime = if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else {
        "image/jpeg"
    };
    (
        [
            ("Content-Type", mime),
            ("Cache-Control", "private, no-cache"),
            ("Cross-Origin-Resource-Policy", "same-origin"),
        ],
        bytes,
    )
        .into_response()
}

pub fn action(app: &App, g: &str, a: &Value) -> Result<Value> {
    if a["action"] == "visual_catalog" {
        let db = app.db.lock().unwrap();
        let mut stmt = db.prepare("SELECT slot FROM visual_files WHERE g=?")?;
        let custom = stmt
            .query_map([g], |r| r.get(0))?
            .collect::<rusqlite::Result<std::collections::BTreeSet<String>>>()?;
        let mut items = vec![];
        for &(group, names) in GROUPS {
            for (i, name) in names.iter().enumerate() {
                let bounds = match group {
                    "welcome" => Some(welcome::SCENES[i].1),
                    "anniversary" => Some(festive::SCENES[i].1),
                    _ => None,
                };
                let size = match group {
                    "welcome" | "anniversary" => (640, 480),
                    "role" => (640, 224),
                    "rank" if i < 8 => (640, 224),
                    "rank" => (110, 110),
                    _ => (960, 320),
                };
                let slot = format!("{group}-{i}");
                let role = if group == "rank" && (4..8).contains(&i) && g == "1419297745839194294" {
                    SPECIAL[i - 4].0
                } else {
                    ""
                };
                let preview =
                    thumbnail(group, i).map(|_| format!("/previews/{}/{group}/{i}", app.instance));
                items.push(json!({"preview":preview,"group":group,"i":i,"slot":slot,"name":name,"size":size,"bounds":bounds,"custom":custom.contains(&slot),"default_role":role}));
            }
        }
        for slot in &custom {
            if let Some((group, key)) = slot.split_once('-') {
                if !GROUPS.iter().any(|(kind, names)| {
                    *kind == group && key.parse::<usize>().is_ok_and(|i| i < names.len())
                }) {
                    items.push(json!({"group":group,"slot":slot,"i":key,"custom":true,"size":match group {"role"=>[640,224],"live"=>[960,320],_=>[640,480]}}));
                }
            }
        }
        return Ok(json!(items));
    }
    let group = a["group"].as_str().context("Collection requise")?;
    let i = a["index"]
        .as_u64()
        .or_else(|| a["index"].as_str()?.parse().ok())
        .context("Visuel requis")? as usize;
    ensure!(base(group, i).is_some(), "Visuel inconnu");
    let slot = format!("{group}-{i}");
    match a["action"].as_str() {
        Some("visual_preset") => {
            ensure!(group == "live", "Collection incompatible");
            let source = a["source"].as_u64().context("Affiche requise")? as usize;
            ensure!(source < 3, "Affiche inconnue");
            let bytes = base(group, source).context("Affiche inconnue")?;
            store_file(
                app,
                g,
                &slot,
                bytes,
                &picture(bytes).context("Affiche illisible")?,
            )?;
        }
        Some("visual_reset") => {
            let mut db = app.db.lock().unwrap();
            let tx = db.transaction()?;
            tx.execute(
                "DELETE FROM visual_files WHERE g=? AND slot=?",
                params![g, slot],
            )?;
            tx.execute(
                "DELETE FROM visual_previews WHERE g=? AND slot=?",
                params![g, slot],
            )?;
            tx.commit()?;
        }
        Some("visual_upload") => {
            use image::GenericImageView;
            let encoded = a["png"].as_str().context("Image requise")?;
            let bytes = base64::engine::general_purpose::STANDARD.decode(encoded)?;
            ensure!(bytes.starts_with(b"\x89PNG"), "PNG requis");
            let im = picture(&bytes).context("Image illisible")?;
            let dims = match group {
                "role" => (640, 224),
                "rank" if i < 8 => (640, 224),
                "rank" => (110, 110),
                "live" | "tag" => (960, 320),
                _ => (640, 480),
            };
            ensure!(im.dimensions() == dims, "Dimensions incorrectes");
            store_file(app, g, &slot, &bytes, &im)?;
        }
        _ => bail!("Action inconnue"),
    }
    Ok(json!(true))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn thumbnails_import_replace_reset_and_lazy_upgrade() {
        let app = App::init(std::path::Path::new(":memory:")).unwrap();
        let request = |guild: &str, index, etag: Option<&str>| {
            let mut headers = HeaderMap::new();
            headers.insert("host", crate::host().parse().unwrap());
            if let Some(tag) = etag {
                headers.insert("if-none-match", tag.parse().unwrap());
            }
            custom_thumbnail(
                State(app.clone()),
                Path((guild.to_owned(), "welcome".to_owned(), index)),
                headers,
            )
        };
        let png = base("welcome", 1).unwrap();
        // An existing collection with no previews: no work until a thumbnail is requested.
        {
            let db = app.db.lock().unwrap();
            for slot in 100..300 {
                db.execute(
                    "INSERT INTO visual_files VALUES('7',?,?)",
                    params![format!("welcome-{slot}"), png],
                )
                .unwrap();
            }
        }
        let count = || {
            app.db
                .lock()
                .unwrap()
                .query_row("SELECT count(*) FROM visual_previews", [], |r| {
                    r.get::<_, u32>(0)
                })
                .unwrap()
        };
        assert_eq!(count(), 0);
        let (first, second) = tokio::join!(request("7", 100, None), request("7", 100, None));
        assert_eq!(count(), 1);
        assert_eq!(first.headers()["etag"], second.headers()["etag"]);
        let tag = first.headers()["etag"].to_str().unwrap().to_owned();
        let data = axum::body::to_bytes(first.into_body(), 1 << 20)
            .await
            .unwrap();
        assert!(data.len() < png.len() / 3);
        use image::GenericImageView;
        assert_eq!(picture(&data).unwrap().dimensions(), (384, 288));
        assert_eq!(
            request("7", 100, Some(&tag)).await.status(),
            StatusCode::NOT_MODIFIED
        );
        assert_eq!(
            request("8", 100, None).await.status(),
            StatusCode::NOT_FOUND
        );
        let upload = |bytes: &[u8]| {
            action(
                &app,
                "7",
                &json!({"action":"visual_upload","group":"welcome","index":100,"png":base64::engine::general_purpose::STANDARD.encode(bytes)}),
            )
        };
        assert!(upload(b"broken").is_err());
        assert_eq!(
            request("7", 100, Some(&tag)).await.status(),
            StatusCode::NOT_MODIFIED
        );
        let replacement = base("welcome", 2).unwrap();
        upload(replacement).unwrap();
        assert_eq!(
            file(&app, "7", "welcome", 100).unwrap().as_deref(),
            Some(replacement)
        );
        let fresh = request("7", 100, Some(&tag)).await;
        assert_eq!(fresh.status(), StatusCode::OK);
        assert_ne!(fresh.headers()["etag"].to_str().unwrap(), tag);
        action(
            &app,
            "7",
            &json!({"action":"visual_reset","group":"welcome","index":100}),
        )
        .unwrap();
        assert_eq!(count(), 0);
        assert_eq!(
            request("7", 100, None).await.status(),
            StatusCode::NOT_FOUND
        );
    }
    #[test]
    fn cycle_respects_selection_and_server() {
        let app = App::init(std::path::Path::new(":memory:")).unwrap();
        let mut c = Config::default();
        c.cyclic.push("welcome".into());
        c.extra_scenes.insert("welcome".into(), vec![51]);
        c.visual_hidden = (0..10)
            .filter(|i| *i != 3)
            .map(|i| format!("welcome-{i}"))
            .collect();
        for (guild, index) in [("1", 3), ("1", 51), ("2", 3), ("1", 3)] {
            assert_eq!(scene_index(&app, guild, &c, "welcome").unwrap(), index);
        }
    }
    #[test]
    fn artwork_is_scoped_and_restorable() {
        let app = App::init(std::path::Path::new(":memory:")).unwrap();
        let catalog = action(&app, "1", &json!({"action":"visual_catalog"})).unwrap();
        assert_eq!(catalog.as_array().unwrap().len(), 37);
        action(
            &app,
            "1",
            &json!({"action":"visual_preset","group":"live","index":0,"source":1}),
        )
        .unwrap();
        assert_eq!(
            file(&app, "1", "live", 0).unwrap().unwrap(),
            base("live", 1).unwrap()
        );
        assert!(file(&app, "2", "live", 0).unwrap().is_none());
        action(
            &app,
            "1",
            &json!({"action":"visual_reset","group":"live","index":0}),
        )
        .unwrap();
        assert!(file(&app, "1", "live", 0).unwrap().is_none());
        let mut cfg = Config::default();
        cfg.visual_hidden = (0..5).map(|i| format!("tag-{i}")).collect();
        assert_eq!(pick(&cfg, "tag", 5), None);
        cfg.visual_hidden.pop();
        assert_eq!(pick(&cfg, "tag", 5), Some(4));
    }
}
