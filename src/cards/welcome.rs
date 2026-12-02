use super::{label, picture};
use ab_glyph::FontArc;
use anyhow::{Context, Result};
use image::{ImageFormat, Rgba, RgbaImage, imageops};
use std::io::Cursor;

// Bounds of the transparent avatar opening in each 640 Ã— 480 illustration.
pub(super) const SCENES: &[(&[u8], (u32, u32, u32, u32))] = &[
    (
        include_bytes!("../../assets/welcome/chariot.png"),
        (418, 144, 173, 163),
    ),
    (
        include_bytes!("../../assets/welcome/halterophile.png"),
        (225, 17, 190, 182),
    ),
    (
        include_bytes!("../../assets/welcome/football.png"),
        (359, 316, 128, 125),
    ),
    (
        include_bytes!("../../assets/welcome/serveur.png"),
        (392, 36, 108, 107),
    ),
    (
        include_bytes!("../../assets/welcome/brouette.png"),
        (379, 140, 152, 151),
    ),
    (
        include_bytes!("../../assets/welcome/magicien.png"),
        (49, 40, 175, 182),
    ),
    (
        include_bytes!("../../assets/welcome/peche.png"),
        (402, 122, 190, 197),
    ),
    (
        include_bytes!("../../assets/welcome/neige.png"),
        (298, 175, 262, 260),
    ),
    (
        include_bytes!("../../assets/welcome/colis.png"),
        (362, 50, 159, 153),
    ),
    (
        include_bytes!("../../assets/welcome/monocycle.png"),
        (244, 328, 123, 125),
    ),
];

#[cfg(test)]
#[test]
fn each_poster_places_avatar_inside_its_opening() {
    let mut avatar = Cursor::new(Vec::new());
    RgbaImage::from_pixel(32, 32, Rgba([20, 255, 50, 255]))
        .write_to(&mut avatar, ImageFormat::Png)
        .unwrap();
    for (index, (_, (x, y, w, h))) in SCENES.iter().enumerate() {
        let png = poster(index, Some(avatar.get_ref()), "Panda").unwrap();
        let image = picture(&png).unwrap().to_rgba8();
        assert_eq!(image.dimensions(), (640, 480));
        assert_eq!(
            *image.get_pixel(x + w / 2, y + h / 2),
            Rgba([20, 255, 50, 255])
        );
    }
}
#[cfg(test)]
pub(super) fn poster(index: usize, avatar: Option<&[u8]>, name: &str) -> Result<Vec<u8>> {
    composite(SCENES[index], avatar, name)
}
#[cfg(test)]
pub(super) fn composite(
    scene: (&[u8], (u32, u32, u32, u32)),
    avatar: Option<&[u8]>,
    name: &str,
) -> Result<Vec<u8>> {
    composite_at(scene, avatar, name, false)
}
pub(super) fn composite_at(
    scene: (&[u8], (u32, u32, u32, u32)),
    avatar: Option<&[u8]>,
    name: &str,
    overlay: bool,
) -> Result<Vec<u8>> {
    let (art, (x, y, width, height)) = scene;
    let mut illustration = picture(art)
        .context("Affiche de bienvenue illisible")?
        .to_rgba8();
    let overlay = overlay || illustration.get_pixel(x + width / 2, y + height / 2)[3] > 240;
    let portrait = if let Some(photo) = avatar.and_then(picture) {
        photo
            .resize_to_fill(width, height, imageops::FilterType::Triangle)
            .to_rgba8()
    } else {
        let mut placeholder = RgbaImage::from_pixel(width, height, Rgba([57, 88, 111, 255]));
        if let Some(font) = [
            "C:/Windows/Fonts/segoeui.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
        ]
        .iter()
        .find_map(|p| {
            std::fs::read(p)
                .ok()
                .and_then(|v| FontArc::try_from_vec(v).ok())
        }) {
            let initial = name
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            label(
                &mut placeholder,
                &font,
                &initial,
                width / 3,
                height * 2 / 3,
                height as f32 * 0.65,
                [240, 244, 234],
                width as f32,
            );
        }
        placeholder
    };
    for (px, py, back) in portrait.enumerate_pixels() {
        let front = illustration.get_pixel_mut(x + px, y + py);
        let alpha = if overlay {
            let dx = (px as f32 + 0.5) / width as f32 * 2. - 1.;
            let dy = (py as f32 + 0.5) / height as f32 * 2. - 1.;
            if dx * dx + dy * dy > 1. {
                continue;
            }
            0
        } else {
            u32::from(front[3])
        };
        for k in 0..3 {
            front[k] =
                ((u32::from(front[k]) * alpha + u32::from(back[k]) * (255 - alpha)) / 255) as u8;
        }
        front[3] = 255;
    }
    let mut out = Cursor::new(Vec::new());
    illustration.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}
