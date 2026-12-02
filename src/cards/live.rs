use super::{label, picture};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use anyhow::{Context, Result};
use image::ImageFormat;
use std::io::Cursor;

pub(crate) fn development(id: &str, category: &str) -> bool {
    id == "1469308723"
        || category
            .trim()
            .eq_ignore_ascii_case("Software and Game Development")
}
#[derive(Copy, Clone, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum Theme {
    Gaming,
    Dev,
    Sunday,
}
impl Theme {
    #[cfg(test)]
    pub fn for_stream(start: chrono::DateTime<chrono::FixedOffset>, id: &str, cat: &str) -> Self {
        Self::configured(start, id, cat, &crate::store::Config::default())
    }
    pub fn configured(
        start: chrono::DateTime<chrono::FixedOffset>,
        id: &str,
        category: &str,
        cfg: &crate::store::Config,
    ) -> Self {
        use chrono::Datelike;
        if start
            .with_timezone(&chrono_tz::Europe::Paris)
            .weekday()
            .num_days_from_monday() as i32
            == cfg.live_weekday
        {
            Self::Sunday
        } else if !cfg.live_dev_category.trim().is_empty()
            && (category
                .trim()
                .eq_ignore_ascii_case(cfg.live_dev_category.trim())
                || (cfg
                    .live_dev_category
                    .eq_ignore_ascii_case("Software and Game Development")
                    && development(id, category)))
        {
            Self::Dev
        } else {
            Self::Gaming
        }
    }
    pub(crate) fn art(self) -> &'static [u8] {
        match self {
            Self::Dev => include_bytes!("../../assets/live-dev.jpg"),
            Self::Gaming => include_bytes!("../../assets/live-gaming.jpg"),
            Self::Sunday => include_bytes!("../../assets/live-dimanche.jpg"),
        }
    }
}
#[cfg(test)]
pub(crate) fn render(title: &str, category: &str, theme: Theme) -> Result<Vec<u8>> {
    render_poster(title, category, theme, None)
}

#[cfg(test)]
pub(crate) fn render_poster(
    title: &str,
    category: &str,
    theme: Theme,
    tag: Option<usize>,
) -> Result<Vec<u8>> {
    render_custom(title, category, theme, tag, None, None, None)
}
pub(crate) fn render_custom(
    title: &str,
    category: &str,
    theme: Theme,
    tag: Option<usize>,
    custom_bg: Option<&[u8]>,
    custom_tag: Option<&[u8]>,
    custom_heading: Option<&str>,
) -> Result<Vec<u8>> {
    let art = custom_bg.unwrap_or_else(|| theme.art());
    let mut im = picture(art).context("Décor live illisible")?.to_rgba8();
    let font = [
        "C:/Windows/Fonts/segoeuib.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    ]
    .iter()
    .find_map(|p| FontArc::try_from_vec(std::fs::read(p).ok()?).ok())
    .context("Police du titre absente")?;
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    const RIGHT: f32 = 458.;
    const LEFT: u32 = 30;
    let mut lines = Vec::new();
    let mut size = 52;
    loop {
        lines.clear();
        let mut line = String::new();
        let f = font.as_scaled(PxScale::from(size as f32));
        let width = |s: &str| {
            s.chars()
                .map(|c| f.h_advance(font.glyph_id(c)))
                .sum::<f32>()
        };
        for word in title.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && width(&candidate) > RIGHT - LEFT as f32 {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            for c in word.chars() {
                if width(&line) + f.h_advance(font.glyph_id(c)) > RIGHT - LEFT as f32 {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(c);
            }
        }
        if !line.is_empty() {
            lines.push(line)
        }
        if lines.len() * size <= 154 || size <= 18 {
            break;
        }
        size -= 2;
    }
    let (heading, accent) = match theme {
        Theme::Dev => ("DÉVELOPPEMENT", [172, 245, 203]),
        Theme::Gaming => ("GAMING", [255, 177, 151]),
        Theme::Sunday => ("LE DIMANCHE EN ROUX LIBRE", [255, 218, 145]),
    };
    let mut caption = |text: &str, y: u32, height: f32, color| {
        label(
            &mut im,
            &font,
            text,
            LEFT + 1,
            y + 2,
            height,
            [25, 18, 15],
            RIGHT + 1.,
        );
        label(&mut im, &font, text, LEFT, y, height, color, RIGHT);
    };
    caption(custom_heading.unwrap_or(heading), 52, 34., accent);
    for (i, line) in lines.iter().enumerate() {
        caption(
            line,
            (74 + (i + 1) * size) as u32,
            size as f32,
            [255, 255, 255],
        );
    }
    let mut cat_size = 34.;
    while cat_size > 12.
        && category
            .chars()
            .map(|c| font.as_scaled(cat_size).h_advance(font.glyph_id(c)))
            .sum::<f32>()
            > RIGHT - LEFT as f32
    {
        cat_size -= 1.;
    }
    caption(category, 273, cat_size, accent);
    if let Some(index) = tag {
        let &(bytes, width, left) = TAGS.get(index).context("Graffiti inconnu")?;
        let layer = picture(custom_tag.unwrap_or(bytes)).context("Graffiti illisible")?;
        let w = im.width() * width / 100;
        let h = w * layer.height() / layer.width();
        let layer = layer
            .resize_exact(w, h, image::imageops::FilterType::Lanczos3)
            .to_rgba8();
        let x = im.width() * left / 100;
        let y = (i64::from(im.height()) - i64::from(h)) / 2;
        image::imageops::overlay(&mut im, &layer, i64::from(x), y);
    }
    let mut out = Cursor::new(Vec::new());
    im.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}
#[test]
fn live_examples() {
    for (dev, title, cat) in [
        (
            true,
            "On crée les alertes Twitch de Pandora",
            "Software and Game Development",
        ),
        (false, "On repart explorer les Terres voilées", "Enshrouded"),
    ] {
        assert_eq!(development("", cat), dev);
        let bytes = render(title, cat, if dev { Theme::Dev } else { Theme::Gaming }).unwrap();
        assert_eq!(picture(&bytes).unwrap().width(), 960);
        if let Ok(dir) = std::env::var("PANDORA_LIVE_PREVIEW_DIR") {
            std::fs::write(
                std::path::Path::new(&dir).join(if dev {
                    "developpement.png"
                } else {
                    "gaming.png"
                }),
                bytes,
            )
            .unwrap();
        }
    }
}

#[test]
fn long_title_stays_clear_of_monitors() {
    for theme in [Theme::Gaming, Theme::Dev, Theme::Sunday] {
        let art = theme.art();
        let title = "Une soirée pour explorer le monde, finir notre projet et découvrir toutes les surprises que la communauté a préparées pour le live";
        let result = picture(&render(title, "Software and Game Development", theme).unwrap())
            .unwrap()
            .to_rgba8();
        let original = picture(art).unwrap().to_rgba8();
        for y in 0..320 {
            for x in 510..960 {
                assert_eq!(result.get_pixel(x, y), original.get_pixel(x, y));
            }
        }
    }
}

#[test]
fn sunday_in_paris_takes_priority() {
    assert_eq!(
        Theme::for_stream("2026-11-28T23:01:00Z".parse().unwrap(), "1469308723", ""),
        Theme::Sunday
    );
    assert_eq!(
        Theme::for_stream("2026-11-29T23:01:00Z".parse().unwrap(), "1469308723", ""),
        Theme::Dev
    );
}

pub(super) const TAGS: [(&[u8], u32, u32); 5] = [
    (include_bytes!("../../assets/live-tags/panda.png"), 78, 10),
    (include_bytes!("../../assets/live-tags/plie.png"), 78, 10),
    (include_bytes!("../../assets/live-tags/cri.png"), 97, 2),
    (include_bytes!("../../assets/live-tags/cable.png"), 90, 5),
    (include_bytes!("../../assets/live-tags/lit.png"), 78, 10),
];
