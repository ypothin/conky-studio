//! Installation paths hard-coded in configs.
//!
//! Many themes refer to their files by where their author installed
//! them (`~/.config/conky/Mimosa/res/bg.png`). Imported elsewhere,
//! the theme no longer finds its images or scripts. Such a path is
//! rewritten to the theme folder when it leads nowhere but the file
//! exists there; the others are left untouched.

use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::theme::Theme;
use crate::{Result, editor};

/// Folders where themes are usually installed.
const MARKERS: &[&str] = &["/.config/conky/", "/.conky/", "/conky/"];

/// End of a path in a config.
fn is_delimiter(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\'' | '"' | ']' | '}' | ')' | ',' | ';' | '`')
}

/// Home folder prefix just before `i`: `~`, `$HOME`, `${HOME}`
/// or `/home/<name>`. Returns where it starts.
fn home_prefix(src: &str, i: usize) -> Option<usize> {
    let before = &src[..i];
    for p in ["${HOME}", "$HOME", "~"] {
        if before.ends_with(p) {
            return Some(i - p.len());
        }
    }
    let start = before.rfind("/home/")?;
    let user = &before[start + "/home/".len()..];
    (!user.is_empty() && !user.contains(|c: char| c == '/' || is_delimiter(c))).then_some(start)
}

/// A broken path: bytes of the prefix to replace, and its replacement.
#[derive(Debug, Clone, PartialEq)]
pub struct Broken {
    pub range: Range<usize>,
    pub original: String,
    pub replacement: String,
}

/// Broken paths in `src`. `bases`: folders where to look for the files, from
/// the config folder up through the theme.
pub(crate) fn find_broken(src: &str, bases: &[PathBuf], home: &Path) -> Vec<Broken> {
    let mut found = Vec::new();
    for marker in MARKERS {
        let mut from = 0;
        while let Some(pos) = src[from..].find(marker) {
            let i = from + pos;
            from = i + marker.len();
            let Some(start) = home_prefix(src, i) else { continue };
            // Theme folder on the author's machine, then the rest of the path.
            let after = &src[i + marker.len()..];
            let Some(slash) = after.find('/') else { continue };
            let folder = &after[..slash];
            if folder.is_empty() || folder.contains(is_delimiter) {
                continue;
            }
            let rest_start = i + marker.len() + slash + 1;
            let rest_len = src[rest_start..].find(is_delimiter).unwrap_or(src.len() - rest_start);
            let rest = &src[rest_start..rest_start + rest_len];
            let original = home.join(&marker[1..]).join(folder).join(rest);
            if original.exists() {
                continue;
            }
            let Some(base) = bases.iter().find(|b| b.join(rest).exists()) else {
                continue;
            };
            found.push(Broken {
                range: start..rest_start,
                original: src[start..rest_start + rest_len].to_owned(),
                replacement: format!("{}/", base.display()),
            });
        }
    }
    found.sort_by_key(|b| b.range.start);
    found
}

/// Text with the broken paths rewritten.
pub(crate) fn fix_text(src: &str, broken: &[Broken]) -> String {
    let mut out = String::with_capacity(src.len());
    let mut last = 0;
    for b in broken {
        if b.range.start < last {
            continue;
        }
        out.push_str(&src[last..b.range.start]);
        out.push_str(&b.replacement);
        last = b.range.end;
    }
    out.push_str(&src[last..]);
    out
}

/// Folders where a theme keeps its files: the config's folder and its
/// parents, up to the themes folder (excluded) or three levels.
fn bases(theme: &Theme) -> Vec<PathBuf> {
    let root = crate::import::themes_root().ok();
    let mut out = Vec::new();
    let mut dir = Some(theme.dir().to_path_buf());
    while let Some(d) = dir {
        if out.len() >= 3 || Some(&d) == root.as_ref() || d.parent().is_none() {
            break;
        }
        dir = d.parent().map(Path::to_path_buf);
        out.push(d);
    }
    out
}

/// Broken paths in a theme's config.
pub(crate) fn broken_in(theme: &Theme) -> Vec<Broken> {
    let (Ok(src), Some(home)) = (fs::read_to_string(&theme.path), dirs::home_dir()) else {
        return Vec::new();
    };
    find_broken(&src, &bases(theme), &home)
}

/// Repairs a theme's paths (with `backup`, copies the config to
/// `.bak`). Returns the number of paths rewritten.
pub(crate) fn fix_theme(theme: &Theme, backup: bool) -> Result<usize> {
    let broken = broken_in(theme);
    if broken.is_empty() {
        return Ok(0);
    }
    let src = fs::read_to_string(&theme.path)?;
    if backup {
        let mut copy = theme.path.as_os_str().to_owned();
        copy.push(".bak");
        fs::copy(&theme.path, PathBuf::from(copy))?;
    }
    editor::write_file(&theme.path, &fix_text(&src, &broken))?;
    Ok(broken.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_missing_install_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let theme = tmp.path().join("Mimosa");
        fs::create_dir_all(theme.join("res")).unwrap();
        fs::create_dir_all(theme.join("scripts")).unwrap();
        fs::write(theme.join("res/bg.png"), "").unwrap();
        fs::write(theme.join("scripts/rings.lua"), "").unwrap();
        let home = tmp.path().join("home");
        let src = "lua_load = '~/.config/conky/Mimosa/scripts/rings.lua',\n\
                   ${image ~/.config/conky/Mimosa/res/bg.png -s 300x461}\n\
                   ${image $HOME/.conky/Other/missing.png}\n\
                   ${execi 600 /home/bob/.config/conky/Mimosa/scripts/rings.lua}";
        let broken = find_broken(src, std::slice::from_ref(&theme), &home);
        assert_eq!(broken.len(), 3, "{broken:?}");
        // "~/conky/<theme>/…" too, without confusing it with "~/.config/conky/".
        let other = find_broken(
            "lua_load = '~/conky/Mimosa/scripts/rings.lua'",
            std::slice::from_ref(&theme),
            &home,
        );
        assert_eq!(other.len(), 1, "{other:?}");
        let out = fix_text(src, &broken);
        let t = theme.display();
        assert!(out.contains(&format!("lua_load = '{t}/scripts/rings.lua',")), "{out}");
        assert!(out.contains(&format!("${{image {t}/res/bg.png -s 300x461}}")));
        assert!(out.contains(&format!("${{execi 600 {t}/scripts/rings.lua}}")));
        // File missing from the theme: left as is.
        assert!(out.contains("$HOME/.conky/Other/missing.png"));
    }

    #[test]
    fn keeps_paths_that_exist() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_path_buf();
        fs::create_dir_all(home.join(".config/conky/T")).unwrap();
        fs::write(home.join(".config/conky/T/a.png"), "").unwrap();
        let theme = tmp.path().join("theme");
        fs::create_dir_all(&theme).unwrap();
        fs::write(theme.join("a.png"), "").unwrap();
        assert!(find_broken("${image ~/.config/conky/T/a.png}", &[theme], &home).is_empty());
    }
}
