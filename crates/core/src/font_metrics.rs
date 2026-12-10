//! Mesures d'une police, lues dans son fichier (tables OpenType `head`,
//! `hhea` et `OS/2`) : de quoi placer le texte comme conky, qui laisse à
//! chaque ligne la hauteur de sa police. Le fichier est celui que
//! fontconfig choisit, police de remplacement comprise.

use std::collections::HashMap;
use std::process::Command;
use std::sync::Mutex;

/// Proportions d'une police, en fractions de sa taille en pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub ascent: f64,
    pub descent: f64,
    /// Largeur moyenne d'un caractère.
    pub average: f64,
}

impl Default for Metrics {
    fn default() -> Self {
        Metrics {
            ascent: 0.93,
            descent: 0.24,
            average: 0.52,
        }
    }
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?))
}

fn i16_at(b: &[u8], i: usize) -> Option<i16> {
    u16_at(b, i).map(|v| v as i16)
}

fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// Mesures lues dans les octets d'un fichier TrueType/OpenType (ou de la
/// première police d'une collection).
pub fn parse(bytes: &[u8]) -> Option<Metrics> {
    let base = if bytes.get(..4) == Some(b"ttcf") {
        u32_at(bytes, 12)? as usize
    } else {
        0
    };
    let count = u16_at(bytes, base + 4)? as usize;
    let mut tables = HashMap::new();
    for i in 0..count {
        let rec = base + 12 + i * 16;
        let tag = bytes.get(rec..rec + 4)?;
        tables.insert(tag.to_vec(), u32_at(bytes, rec + 8)? as usize);
    }
    let head = *tables.get(b"head".as_slice())?;
    let hhea = *tables.get(b"hhea".as_slice())?;
    let upem = f64::from(u16_at(bytes, head + 18)?).max(1.0);
    let mut ascent = f64::from(i16_at(bytes, hhea + 4)?);
    let mut descent = -f64::from(i16_at(bytes, hhea + 6)?);
    let os2 = tables.get(b"OS/2".as_slice()).copied();
    if ascent == 0.0 && descent == 0.0 {
        // Comme FreeType : valeurs Windows de la table OS/2.
        let os2 = os2?;
        ascent = f64::from(u16_at(bytes, os2 + 74)?);
        descent = f64::from(u16_at(bytes, os2 + 76)?);
    }
    let average = os2
        .and_then(|o| i16_at(bytes, o + 2))
        .map(|w| f64::from(w) / upem)
        .filter(|w| *w > 0.1)
        .unwrap_or(0.52);
    Some(Metrics {
        ascent: ascent / upem,
        descent: descent.abs() / upem,
        average,
    })
}

static CACHE: Mutex<Option<HashMap<String, Metrics>>> = Mutex::new(None);

/// Mesures de la police que fontconfig choisit pour `family` (valeurs
/// moyennes si elle est introuvable).
pub fn metrics(family: &str, bold: bool) -> Metrics {
    let key = format!("{family}{}", if bold { ":bold" } else { "" });
    if let Some(m) = CACHE
        .lock()
        .ok()
        .and_then(|c| c.as_ref().and_then(|c| c.get(&key).copied()))
    {
        return m;
    }
    let found = Command::new("fc-match")
        .args(["-f", "%{file}", &key])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|file| std::fs::read(file.trim()).ok())
        .and_then(|bytes| parse(&bytes))
        .unwrap_or_default();
    if let Ok(mut c) = CACHE.lock() {
        c.get_or_insert_with(HashMap::new).insert(key, found);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_system_font() {
        // Police toujours présente sous Fedora ; sinon valeurs par défaut.
        let m = metrics("DejaVu Sans", false);
        assert!(m.ascent > 0.6 && m.ascent < 1.3, "{m:?}");
        assert!(m.descent > 0.1 && m.descent < 0.5, "{m:?}");
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse(b"not a font").is_none());
    }
}
