//! The modules of the core must not depend on each other in a circle: each can
//! then be read, tested and changed without those that use it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Names following `crate::` in some code: `crate::a::b`, `crate::{a, b::c}`.
fn used(code: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for part in code.split("crate::").skip(1) {
        let list = match part.strip_prefix('{') {
            // Top level of the braces only: `{a::{b, c}, d}` gives a and d.
            Some(inner) => {
                let mut depth = 0;
                inner
                    .chars()
                    .take_while(|c| {
                        depth += i32::from(*c == '{') - i32::from(*c == '}');
                        depth >= 0
                    })
                    .collect::<String>()
            }
            None => part.to_owned(),
        };
        let mut depth = 0;
        for item in list.split_inclusive([',', '{', '}']) {
            if depth == 0 {
                let name = item
                    .trim_start()
                    .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .next();
                names.extend(name.map(str::to_owned));
            }
            depth += i32::from(item.ends_with('{')) - i32::from(item.ends_with('}'));
            if !part.starts_with('{') {
                break;
            }
        }
    }
    names
}

fn read(path: &Path, code: &mut String) {
    if path.is_dir() {
        for entry in std::fs::read_dir(path).unwrap() {
            read(&entry.unwrap().path(), code);
        }
        return;
    }
    let text = std::fs::read_to_string(path).unwrap();
    // The tests of a module may use any other.
    let text = text.split("#[cfg(test)]\nmod ").next().unwrap_or_default();
    for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
        code.push_str(line);
        code.push('\n');
    }
}

#[test]
fn no_circular_dependency() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut modules: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for entry in std::fs::read_dir(&src).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        if name == "lib" {
            continue;
        }
        let mut code = String::new();
        read(&path, &mut code);
        modules.insert(name, used(&code));
    }
    let names: BTreeSet<String> = modules.keys().cloned().collect();
    for (name, uses) in &mut modules {
        uses.retain(|u| u != name && names.contains(u));
    }
    assert!(modules["layout"].contains("blocks"), "the dependencies are read");

    // Removes, again and again, the modules that depend on nothing left.
    while !modules.is_empty() {
        let free: Vec<String> = modules
            .iter()
            .filter(|(_, uses)| uses.is_empty())
            .map(|(name, _)| name.clone())
            .collect();
        assert!(
            !free.is_empty(),
            "these modules depend on each other in a circle: {modules:#?}"
        );
        modules.retain(|name, _| !free.contains(name));
        for uses in modules.values_mut() {
            uses.retain(|u| !free.contains(u));
        }
    }
}
