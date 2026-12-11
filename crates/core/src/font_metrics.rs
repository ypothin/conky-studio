//! Font metrics, read from the font file (OpenType `head`, `hhea` and
//! `OS/2` tables): enough to place text like conky, which gives each
//! line the height of its font. The file is the one fontconfig
//! chooses, fallback font included.

use std::collections::HashMap;
use std::process::Command;
use std::sync::Mutex;

/// Proportions of a font, as fractions of its size in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub ascent: f64,
    pub descent: f64,
    /// Average character width.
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

/// Metrics read from the bytes of a TrueType/OpenType file (or of the
/// first font of a collection).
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
        // Like FreeType: Windows values from the OS/2 table.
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

/// Metrics of the font fontconfig chooses for `family` (average
/// values if it cannot be found).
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
        // Font always present on Fedora; otherwise default values.
        let m = metrics("DejaVu Sans", false);
        assert!(m.ascent > 0.6 && m.ascent < 1.3, "{m:?}");
        assert!(m.descent > 0.1 && m.descent < 0.5, "{m:?}");
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse(b"not a font").is_none());
    }
}
