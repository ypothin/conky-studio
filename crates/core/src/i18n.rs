//! Translation with gettext. Source strings are in English; translations
//! live in `po/` and are installed as `share/locale/<lang>/LC_MESSAGES/conky-studio.mo`.
//!
//! Use [`tr!`](crate::tr) for a message and [`trn!`](crate::trn) when it
//! depends on a count. Placeholders are `{}` (in order) or `{0}`, `{1}`…
//! (by position, so translators can reorder them).

use std::fmt::Display;
use std::path::PathBuf;

pub const DOMAIN: &str = "conky-studio";

/// Selects the user's language and loads the translations. Call once at the
/// very start of `main`, before any other thread exists.
pub fn init() {
    use gettextrs::{LocaleCategory, bind_textdomain_codeset, bindtextdomain, setlocale, textdomain};
    // SAFETY: setlocale is not thread-safe; init() runs first thing in main,
    // while the process is still single-threaded.
    let _ = unsafe { setlocale(LocaleCategory::LcAll, "") };
    if let Some(dir) = locale_dir() {
        let _ = bindtextdomain(DOMAIN, dir);
    }
    let _ = bind_textdomain_codeset(DOMAIN, "UTF-8");
    let _ = textdomain(DOMAIN);
}

/// Where the compiled translations are: `$CONKY_STUDIO_LOCALEDIR`, next to the
/// executable (`<prefix>/bin/../share/locale`), or the build tree in development.
fn locale_dir() -> Option<PathBuf> {
    let has_ours = |dir: &PathBuf| {
        std::fs::read_dir(dir).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|e| e.path().join("LC_MESSAGES").join(format!("{DOMAIN}.mo")).exists())
        })
    };
    if let Some(dir) = std::env::var_os("CONKY_STUDIO_LOCALEDIR") {
        return Some(dir.into());
    }
    let exe = std::env::current_exe().ok()?;
    let installed = exe.parent()?.parent()?.join("share/locale");
    if has_ours(&installed) {
        return Some(installed);
    }
    // Dossier de construction : seulement en développement, pour ne pas
    // inscrire ce chemin dans les binaires distribués.
    #[cfg(debug_assertions)]
    {
        let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/locale");
        if has_ours(&dev) {
            return Some(dev);
        }
    }
    None
}

pub fn gettext(msgid: &str) -> String {
    gettextrs::gettext(msgid)
}

pub fn ngettext(singular: &str, plural: &str, n: u64) -> String {
    gettextrs::ngettext(singular, plural, n.min(u64::from(u32::MAX)) as u32)
}

/// Replaces `{}` (in order) and `{N}` (by index) with `args`. `{{` and `}}`
/// give literal braces.
pub fn fill(template: &str, args: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut next = 0;
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '{' => {
                let mut index = String::new();
                while let Some(&d) = chars.peek() {
                    if d == '}' {
                        break;
                    }
                    index.push(d);
                    chars.next();
                }
                if chars.next() != Some('}') {
                    out.push('{');
                    out.push_str(&index);
                    continue;
                }
                let i = if index.is_empty() {
                    next += 1;
                    next - 1
                } else if let Ok(i) = index.parse::<usize>() {
                    i
                } else {
                    out.push('{');
                    out.push_str(&index);
                    out.push('}');
                    continue;
                };
                match args.get(i) {
                    Some(a) => out.push_str(&a.to_string()),
                    None => {
                        out.push('{');
                        out.push_str(&index);
                        out.push('}');
                    }
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Translated message, with optional `{}` arguments.
#[macro_export]
macro_rules! tr {
    ($msg:literal) => {
        $crate::i18n::gettext($msg)
    };
    ($msg:literal, $($arg:expr),+ $(,)?) => {
        $crate::i18n::fill(&$crate::i18n::gettext($msg), &[$(&$arg as &dyn ::std::fmt::Display),+])
    };
}

/// Marks a string for translation without translating it (for constants);
/// translate it where it is shown, with [`gettext`].
#[macro_export]
macro_rules! n_ {
    ($msg:literal) => {
        $msg
    };
}

/// Translated message whose form depends on `n` (singular / plural).
#[macro_export]
macro_rules! trn {
    ($singular:literal, $plural:literal, $n:expr $(, $arg:expr)* $(,)?) => {
        $crate::i18n::fill(
            &$crate::i18n::ngettext($singular, $plural, ($n) as u64),
            &[$(&$arg as &dyn ::std::fmt::Display),*],
        )
    };
}

#[cfg(test)]
mod tests {
    use super::fill;

    #[test]
    fn fills_placeholders() {
        assert_eq!(fill("{} of {}", &[&1, &"two"]), "1 of two");
        assert_eq!(fill("{1} before {0}", &[&"a", &"b"]), "b before a");
        assert_eq!(fill("{{literal}} {}", &[&3]), "{literal} 3");
        assert_eq!(fill("missing {}", &[]), "missing {}");
        assert_eq!(fill("{name} stays", &[&1]), "{name} stays");
    }

    #[test]
    fn untranslated_is_the_source() {
        assert_eq!(crate::tr!("Theme “{}” started", "x"), "Theme “x” started");
        assert_eq!(crate::trn!("{} setting", "{} settings", 2, 2), "2 settings");
    }
}
