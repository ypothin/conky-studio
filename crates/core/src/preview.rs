//! Aperçus des thèmes : image fournie avec le thème si elle existe, sinon
//! capture du widget mise en cache dans `~/.cache/conky-studio/previews`.

use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use crate::geometry::{self, Image};
use crate::process;
use crate::theme::{self, Theme};
use crate::{Error, Result, tr};

const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp"];
/// Mots qui désignent une image d'aperçu dans un nom de fichier.
const HINTS: &[&str] = &[
    "preview",
    "screenshot",
    "screen",
    "capture",
    "apercu",
    "aperçu",
    "thumb",
];

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTENSIONS.contains(&e.to_lowercase().as_str()))
}

/// Image d'aperçu fournie avec le thème, dans le dossier de sa config.
/// Dans un dossier partagé par plusieurs thèmes (`~/.config/conky`, le
/// dossier personnel…), seule une image portant le nom de la config compte.
pub fn bundled(theme: &Theme) -> Option<PathBuf> {
    let dir = theme.path.parent()?;
    let stem = theme.path.file_stem()?.to_string_lossy().to_lowercase();
    let shared = dirs::home_dir().as_deref() == Some(dir) || theme::search_paths().iter().any(|p| p == dir);
    let mut candidates: Vec<(u8, PathBuf)> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_image(p))
        .filter_map(|p| {
            let name = p.file_stem()?.to_string_lossy().to_lowercase();
            let rank = if name == stem {
                0
            } else if !shared && HINTS.iter().any(|h| name.contains(h)) {
                1
            } else {
                return None;
            };
            Some((rank, p))
        })
        .collect();
    candidates.sort();
    candidates.into_iter().next().map(|(_, p)| p)
}

/// Emplacement de l'aperçu généré d'un thème.
pub fn cache_path(theme: &Theme) -> Option<PathBuf> {
    Some(
        dirs::cache_dir()?
            .join("conky-studio/previews")
            .join(format!("{}.png", process::sanitize(&theme.path))),
    )
}

/// Aperçu généré, s'il existe.
pub fn cached(theme: &Theme) -> Option<PathBuf> {
    cache_path(theme).filter(|p| p.is_file())
}

/// Aperçu à afficher : celui du thème, sinon celui généré.
pub fn find(theme: &Theme) -> Option<PathBuf> {
    bundled(theme).or_else(|| cached(theme))
}

/// Une image entièrement transparente n'apprend rien : on ne l'enregistre pas.
fn is_blank(image: &Image) -> bool {
    image.rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 0)
}

/// Enregistre une capture comme aperçu du thème (écriture atomique).
pub fn save(theme: &Theme, image: &Image) -> Result<PathBuf> {
    if is_blank(image) {
        return Err(Error::Preview(tr!("the widget has not drawn anything yet")));
    }
    let path = cache_path(theme).ok_or_else(|| Error::Preview(tr!("no cache directory")))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("png.tmp");
    {
        let file = fs::File::create(&tmp)?;
        let mut encoder = png::Encoder::new(BufWriter::new(file), image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| Error::Preview(e.to_string()))?;
        writer
            .write_image_data(&image.rgba)
            .map_err(|e| Error::Preview(e.to_string()))?;
    }
    fs::rename(&tmp, &path)?;
    Ok(path)
}

/// Capture le widget s'il tourne et enregistre l'aperçu.
pub fn capture_running(theme: &Theme) -> Result<PathBuf> {
    let image = geometry::capture_widget(theme)
        .ok_or_else(|| Error::Preview(tr!("the widget window could not be captured")))?;
    save(theme, &image)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ConfigFormat;

    fn theme_in(dir: &Path, file: &str) -> Theme {
        let path = dir.join(file);
        fs::write(&path, "conky.config = {}\nconky.text = [[x]]\n").unwrap();
        Theme {
            name: "t".into(),
            path,
            format: ConfigFormat::Lua,
        }
    }

    #[test]
    fn finds_bundled_preview_by_name() {
        let tmp = tempfile::tempdir().unwrap();
        let t = theme_in(tmp.path(), "gotham.conf");
        assert_eq!(bundled(&t), None);
        fs::write(tmp.path().join("background.png"), b"x").unwrap();
        assert_eq!(bundled(&t), None, "une image quelconque n'est pas un aperçu");
        fs::write(tmp.path().join("Screenshot-1.jpg"), b"x").unwrap();
        assert_eq!(bundled(&t), Some(tmp.path().join("Screenshot-1.jpg")));
        fs::write(tmp.path().join("gotham.png"), b"x").unwrap();
        assert_eq!(
            bundled(&t),
            Some(tmp.path().join("gotham.png")),
            "le nom de la config prime"
        );
    }

    #[test]
    fn png_roundtrip_and_blank_refused() {
        let image = Image {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 0, 0, 0],
        };
        assert!(!is_blank(&image));
        let blank = Image {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 0],
        };
        assert!(is_blank(&blank));
    }
}
