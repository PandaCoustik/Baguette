pub(crate) mod visual;
use crate::store::{App, Config};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use anyhow::{Context, Result};
use base64::Engine;
use image::{ImageReader, Rgba, RgbaImage};
use std::io::Cursor;
mod festive;
mod welcome;
pub(crate) async fn anniversary_card(
    app: &App,
    g: &str,
    avatar: Option<String>,
    name: String,
) -> Result<Vec<u8>> {
    let _permit = app.render.acquire().await?;
    let avatar = avatar_bytes(app, avatar).await;
    let cfg = app.config(g)?;
    let index = visual::scene_index(app, g, &cfg, "anniversary")?;
    let original = *festive::SCENES.get(index).unwrap_or(&festive::SCENES[0]);
    let overlay = cfg
        .avatar_bounds
        .contains_key(&format!("anniversary-{index}"));
    let bounds = cfg
        .avatar_bounds
        .get(&format!("anniversary-{index}"))
        .copied()
        .map(Into::into)
        .unwrap_or(original.1);
    let custom = visual::file(app, g, "anniversary", index)?;
    tokio::task::spawn_blocking(move || {
        welcome::composite_at(
            (custom.as_deref().unwrap_or(original.0), bounds),
            avatar.as_deref(),
            &name,
            overlay,
        )
    })
    .await?
}
const RANK_SCENES: [&[u8]; 4] = [
    include_bytes!("../assets/ranks/curieux.jpg"),
    include_bytes!("../assets/ranks/bavard.jpg"),
    include_bytes!("../assets/ranks/fidele.jpg"),
    include_bytes!("../assets/ranks/veteran.jpg"),
];
fn picture(bytes: &[u8]) -> Option<image::DynamicImage> {
    let mut r = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut l = image::Limits::default();
    l.max_image_width = Some(4096);
    l.max_image_height = Some(4096);
    l.max_alloc = Some(64 << 20);
    r.limits(l);
    r.decode().ok()
}
fn tint(s: &str) -> [u8; 3] {
    u32::from_str_radix(s.trim_start_matches('#'), 16)
        .ok()
        .map(|n| [(n >> 16) as u8, (n >> 8) as u8, n as u8])
        .unwrap_or([92, 221, 187])
}
#[cfg(test)]
#[tokio::test]
async fn profile_keeps_scene_edges_and_colors_only_avatar_ring() {
    let app = App::init(std::path::Path::new(":memory:")).unwrap();
    let config = Config::default();
    let mut backgrounds = Vec::new();
    for (scene, color) in RANK_SCENES
        .iter()
        .zip(["#72BF9E", "#62A8D8", "#AB8ED0", "#D9AB58"])
    {
        let png = render_card(
            &app,
            &config,
            "Rang",
            "PandaCoustik",
            "20 XP",
            None,
            0.,
            color,
            true,
            Some(scene.to_vec()),
            None,
        )
        .await
        .unwrap();
        let image = picture(&png).unwrap().to_rgba8();
        assert_eq!(image.dimensions(), (640, 224));
        assert_eq!(
            image.get_pixel(0, 0),
            picture(scene).unwrap().to_rgba8().get_pixel(0, 0)
        );
        assert_eq!(image.get_pixel(23, 109).0[..3], tint(color));
        assert_ne!(image.get_pixel(25, 109).0[..3], tint(color));
        backgrounds.push(*image.get_pixel(530, 90));
    }
    assert_ne!(backgrounds[0], backgrounds[1]);
}
fn label(
    im: &mut RgbaImage,
    font: &FontArc,
    text: &str,
    x: u32,
    y: u32,
    size: f32,
    color: [u8; 3],
    right: f32,
) {
    let scale = PxScale::from(size);
    let f = font.as_scaled(scale);
    let mut left = x as f32;
    for c in text.chars().take(80) {
        let id = font.glyph_id(c);
        if left + f.h_advance(id) > right {
            break;
        }
        let gl = id.with_scale_and_position(scale, point(left, y as f32));
        left += f.h_advance(id);
        if let Some(g) = font.outline_glyph(gl) {
            let b = g.px_bounds();
            g.draw(|x, y, a| {
                let xx = b.min.x as i32 + x as i32;
                let yy = b.min.y as i32 + y as i32;
                if xx >= 0 && yy >= 0 {
                    if let Some(p) = im.get_pixel_mut_checked(xx as u32, yy as u32) {
                        for k in 0..3 {
                            p[k] = (p[k] as f32 * (1. - a) + color[k] as f32 * a) as u8
                        }
                    }
                }
            })
        }
    }
}
const SPECIAL: [(&str, &[u8]); 4] = [
    (
        "1419317543461458021",
        include_bytes!("../assets/ranks/pandacoustik.jpg"),
    ),
    (
        "1551963059226935300",
        include_bytes!("../assets/ranks/staff.jpg"),
    ),
    (
        "1541799629677404221",
        include_bytes!("../assets/ranks/booster.jpg"),
    ),
    (
        "1551963061441659033",
        include_bytes!("../assets/ranks/honneur.jpg"),
    ),
];
pub fn special_role<'a>(
    guild: &str,
    cfg: &'a Config,
    roles: &serde_json::Value,
) -> Option<(&'a str, usize)> {
    for (i, (default, _)) in SPECIAL.iter().enumerate() {
        let role = cfg
            .visual_roles
            .get(&format!("rank-{}", i + 4))
            .map(String::as_str)
            .unwrap_or(if guild == "1419297745839194294" {
                default
            } else {
                ""
            });
        if roles.as_array()?.iter().any(|r| r.as_str() == Some(role)) {
            return Some((role, i + 4));
        }
    }
    None
}
pub async fn profile(
    app: &App,
    g: &str,
    cfg: &Config,
    target: &serde_json::Value,
    roles: &serde_json::Value,
    xp: i64,
) -> Result<Vec<u8>> {
    use crate::discord::s;
    let mut c = cfg.clone();
    c.background = app.background(g)?;
    let current = c.ranks.iter().filter(|r| r.xp <= xp).max_by_key(|r| r.xp);
    let next = c.ranks.iter().filter(|r| r.xp > xp).min_by_key(|r| r.xp);
    let detail = next.map_or_else(
        || format!("{xp} XP"),
        |r| format!("{xp} XP · encore {} XP", r.xp - xp),
    );
    let uid = s(target, "id");
    let name = target["global_name"]
        .as_str()
        .unwrap_or(s(target, "username"));
    let special = special_role(g, &c, roles);
    let mut accent = current.map_or(&c.color, |r| &r.color).clone();
    let role_name = if let Some(id) = special
        .map(|(id, _)| id)
        .or_else(|| current.map(|r| r.role.as_str()))
    {
        let roles = app.rest("GET", &format!("guilds/{g}/roles"), None).await?;
        let role = roles
            .as_array()
            .and_then(|a| a.iter().find(|x| s(x, "id") == id));
        if special.is_some() {
            if let Some(color) = role.and_then(|r| r["color"].as_u64()).filter(|n| *n != 0) {
                accent = format!("#{color:06X}");
            }
        }
        role.map(|x| s(x, "name")).unwrap_or("Membre").to_owned()
    } else {
        "Débutant".into()
    };
    let start = current.map(|r| r.xp).unwrap_or(0);
    let scene = current.map(|r| {
        let tier = c
            .ranks
            .iter()
            .filter(|other| other.xp < r.xp)
            .map(|other| other.xp)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        c.visual_tiers.get(&r.role).copied().unwrap_or(tier.min(3))
    });
    let index = special.map(|(_, i)| i).or(scene).unwrap_or(8);
    let image = visual::file(app, g, "rank", index)?;
    let scene = if index == 8 {
        None
    } else {
        Some(image.unwrap_or_else(|| visual::base("rank", index).unwrap().to_vec()))
    };
    let role = special
        .map(|(id, _)| id)
        .or_else(|| current.map(|r| r.role.as_str()));
    let specific = role
        .and_then(|v| v.parse::<usize>().ok())
        .map(|id| visual::file(app, g, "role", id))
        .transpose()?
        .flatten();
    let scene = if c.common_profiles && !c.background.is_empty() {
        None
    } else {
        specific.or(scene)
    };
    let mascot = if index == 8 {
        visual::file(app, g, "rank", 8)?
    } else {
        None
    };
    let fraction = next
        .map(|r| (xp - start) as f32 / (r.xp - start) as f32)
        .unwrap_or(1.);
    let avatar = target["avatar"]
        .as_str()
        .map(|h| format!("https://cdn.discordapp.com/avatars/{uid}/{h}.png?size=128"));
    render_card(
        app, &c, &role_name, name, &detail, avatar, fraction, &accent, true, scene, mascot,
    )
    .await
}
pub async fn card(
    app: &App,
    guild: &str,
    c: &Config,
    title: &str,
    name: &str,
    detail: &str,
    avatar: Option<String>,
    fraction: f32,
    color: &str,
) -> Result<Vec<u8>> {
    if c.background.is_empty() {
        let variant = visual::scene_index(app, guild, c, "welcome")?;
        let original = *welcome::SCENES.get(variant).unwrap_or(&welcome::SCENES[0]);
        let overlay = c.avatar_bounds.contains_key(&format!("welcome-{variant}"));
        let bounds = c
            .avatar_bounds
            .get(&format!("welcome-{variant}"))
            .copied()
            .map(Into::into)
            .unwrap_or(original.1);
        let custom = visual::file(app, guild, "welcome", variant)?;
        let _permit = app.render.acquire().await?;
        let avatar = avatar_bytes(app, avatar).await;
        let name = name.to_owned();
        return tokio::task::spawn_blocking(move || {
            welcome::composite_at(
                (custom.as_deref().unwrap_or(original.0), bounds),
                avatar.as_deref(),
                &name,
                overlay,
            )
        })
        .await?;
    }
    render_card(
        app, c, title, name, detail, avatar, fraction, color, false, None, None,
    )
    .await
}
async fn avatar_bytes(app: &App, url: Option<String>) -> Option<Vec<u8>> {
    let url = url.filter(|s| s.starts_with("https://cdn.discordapp.com/"))?;
    let response = app
        .http
        .get(app.endpoint("https://cdn.discordapp.com",url.trim_start_matches("https://cdn.discordapp.com/")))
        .timeout(std::time::Duration::from_secs(3))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    Some(response.bytes().await.ok()?.to_vec())
}
async fn render_card(
    app: &App,
    c: &Config,
    title: &str,
    name: &str,
    detail: &str,
    avatar: Option<String>,
    fraction: f32,
    color: &str,
    profile: bool,
    scene: Option<Vec<u8>>,
    mascot: Option<Vec<u8>>,
) -> Result<Vec<u8>> {
    let _permit = app.render.acquire().await?;
    let avatar = avatar_bytes(app, avatar).await;
    let bg = c.background.clone();
    let (title, name, detail) = (title.to_owned(), name.to_owned(), detail.to_owned());
    let accent = tint(color);
    tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        let bytes = [
            "C:/Windows/Fonts/segoeui.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
        ]
        .iter()
        .find_map(|p| std::fs::read(p).ok())
        .context("Police système indisponible")?;
        let font = FontArc::try_from_vec(bytes)?;
        let mut im = RgbaImage::from_pixel(640, 224, Rgba([22, 29, 42, 255]));
        if let Some(img) = bg
            .split_once(',')
            .and_then(|(_, b)| base64::engine::general_purpose::STANDARD.decode(b).ok())
            .and_then(|v| picture(&v))
        {
            im = img
                .resize_to_fill(640, 224, image::imageops::FilterType::Triangle)
                .to_rgba8();
            for p in im.pixels_mut() {
                for k in 0..3 {
                    p[k] = p[k] / 2;
                }
                p[3] = 255;
            }
        }
        if let Some(ref bytes) = scene {
            im = picture(bytes).context("Fond de rang illisible")?.to_rgba8();
        }
        let beginner = profile && scene.is_none() && bg.is_empty();
        if beginner {
            for (x, y, pixel) in im.enumerate_pixels_mut() {
                let glow = (0.32 - x as f32 / 2300. - y as f32 / 1800.).max(0.04);
                for k in 0..3 {
                    pixel[k] = (pixel[k] as f32 * (1. - glow) + accent[k] as f32 * glow) as u8;
                }
            }
            let mascot = picture(
                mascot
                    .as_deref()
                    .unwrap_or(include_bytes!("../assets/ranks/debutant.png")),
            )
            .context("Mascotte Débutant illisible")?;
            image::imageops::overlay(&mut im, &mascot.to_rgba8(), 530, 5);
        }
        let radius = if profile { 54 } else { 51 };
        let size = if profile { 108 } else { 104 };
        let offset = 56 - size as i32 / 2;
        let portrait = avatar
            .and_then(|b| picture(&b))
            .map(|img| img.thumbnail_exact(size, size).to_rgba8());
        for y in 0..112i32 {
            for x in 0..112i32 {
                let d = (x - 56).pow(2) + (y - 56).pow(2);
                if d < 56 * 56 {
                    let mut p = Rgba([accent[0], accent[1], accent[2], 255]);
                    if d < radius * radius {
                        p = portrait
                            .as_ref()
                            .map(|i| *i.get_pixel((x - offset) as u32, (y - offset) as u32))
                            .unwrap_or(Rgba([43, 57, 73, 255]))
                    }
                    im.put_pixel(22 + x as u32, 53 + y as u32, p)
                }
            }
        }
        let right = if beginner { 530. } else { 620. };
        if profile {
            label(&mut im, &font, &title, 159, 68, 38., [12, 15, 21], right);
            label(&mut im, &font, &title, 158, 66, 38., accent, right);
        } else {
            label(&mut im, &font, &title, 158, 66, 22., accent, right);
        }
        label(&mut im, &font, &name, 158, 112, 40., [255, 255, 255], right);
        label(
            &mut im,
            &font,
            &detail,
            158,
            149,
            20.,
            [220, 229, 238],
            620.,
        );
        for y in 170..178 {
            for x in 158..610 {
                im.put_pixel(
                    x,
                    y,
                    if ((x - 158) as f32) < 452. * fraction.clamp(0., 1.) {
                        Rgba([accent[0], accent[1], accent[2], 255])
                    } else {
                        Rgba([64, 72, 84, 255])
                    },
                )
            }
        }
        let mut out = Cursor::new(Vec::new());
        im.write_to(&mut out, image::ImageFormat::Png)?;
        Ok(out.into_inner())
    })
    .await?
}
pub(crate) mod live;
