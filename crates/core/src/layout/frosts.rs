//! Which blurred images of the wallpaper a layout needs: read from the layout,
//! or from one line of its script.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use super::{Layout, lua_file_name};
use crate::style::{Effect, Frost};

/// Different images made for one theme (a theme may come from anyone).
const MAX_FROSTS: usize = 8;

/// Images needed by the visible blocks of a layout.
pub fn frosts(layout: &Layout) -> BTreeSet<Frost> {
    layout
        .panels
        .iter()
        .filter(|p| !p.hidden && p.effect == Effect::Frosted)
        .map(|p| p.frost())
        .take(MAX_FROSTS)
        .collect()
}

/// Start of the line of a layout script that lists its images: the process
/// that prepares them does not have to understand the rest.
const MARKER: &str = "-- conky-studio-glass:";

/// That line, or nothing for a layout without frosted glass.
pub(crate) fn marker(layout: &Layout) -> String {
    let frosts = frosts(layout);
    if frosts.is_empty() {
        return String::new();
    }
    let list: String = frosts.iter().map(|f| format!(" {}/{}", f.blur, f.saturation)).collect();
    format!("{MARKER}{list}\n")
}

fn parse_marker(script: &str) -> BTreeSet<Frost> {
    script
        .lines()
        .take(5)
        .find_map(|l| l.strip_prefix(MARKER))
        .into_iter()
        .flat_map(str::split_whitespace)
        .filter_map(|f| {
            let (blur, saturation) = f.split_once('/')?;
            Some(Frost::new(blur.parse().ok()?, saturation.parse().ok()?))
        })
        .take(MAX_FROSTS)
        .collect()
}

/// Images needed by the script of a theme (its layout as conky draws it).
pub fn frosts_of(config: &Path) -> BTreeSet<Frost> {
    use std::io::Read;
    let path = config.with_file_name(lua_file_name(config));
    let mut start = Vec::new();
    match fs::File::open(path).map(|f| f.take(2048).read_to_end(&mut start)) {
        Ok(Ok(_)) => parse_marker(&String::from_utf8_lossy(&start)),
        _ => BTreeSet::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::layout::{self, Panel};
    use crate::style::{MAX_BLUR, MAX_SATURATION};

    fn frosted(blur: u32, saturation: u32) -> Panel {
        let mut p = Panel::new("A".into(), 0, 0);
        p.effect = Effect::Frosted;
        (p.blur, p.saturation) = (blur, saturation);
        p
    }

    #[test]
    fn script_lists_the_images_it_needs() {
        let mut l = Layout::default();
        assert_eq!(marker(&l), "", "no frosted glass: the script does not change");
        l.panels = vec![frosted(30, 140), frosted(12, 100), frosted(30, 140)];
        let mut hidden = frosted(50, 50);
        hidden.hidden = true;
        l.panels.push(hidden);
        let script = layout::render_lua(&l, &[]);
        assert_eq!(parse_marker(&script), [Frost::new(12, 100), Frost::new(30, 140)].into());
    }

    #[test]
    fn scripts_from_others_are_bounded() {
        let many: String = (0..100).map(|i| format!(" {i}/100")).collect();
        assert_eq!(parse_marker(&format!("{MARKER}{many}")).len(), MAX_FROSTS);
        assert_eq!(
            parse_marker(&format!("{MARKER} 99999/99999 x/1 -3/4")),
            [Frost::new(MAX_BLUR, MAX_SATURATION)].into()
        );
    }
}
