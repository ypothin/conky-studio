//! Nouveaux thèmes à partir d'un modèle : une config Lua minimale branchée
//! sur une disposition (blocs et éléments) prête à éditer.

use std::fs;

use crate::blocks::{self, Block, OptValue};
use crate::import;
use crate::layout::{self, Layout, Panel, Placed};
use crate::settings::Settings;
use crate::style;
use crate::theme::{ConfigFormat, Theme};
use crate::{Error, Result, tr};

/// Modèle proposé : identifiant, nom, description.
pub struct Template {
    pub id: &'static str,
    pub name: String,
    pub description: String,
}

pub fn templates() -> Vec<Template> {
    vec![
        Template {
            id: "empty",
            name: tr!("Empty"),
            description: tr!("A blank frame, to build everything yourself"),
        },
        Template {
            id: "sidebar",
            name: tr!("Sidebar"),
            description: tr!("A column of blocks: clock, system, memory, network"),
        },
        Template {
            id: "cards",
            name: tr!("Cards"),
            description: tr!("Four cards in a grid: processor, memory, disk, network"),
        },
        Template {
            id: "gauges",
            name: tr!("Gauges"),
            description: tr!("A row of ring gauges"),
        },
    ]
}

const BASE: &str = "\
conky.config = {
    alignment = 'top_right',
    gap_x = 40,
    gap_y = 60,
    update_interval = 1,
    double_buffer = true,
    own_window = true,
    font = 'DejaVu Sans:size=10',
    default_color = 'white',
    draw_shades = false,
}

-- The content is drawn by the layout (Layout tab of the conky-studio editor).
conky.text = [[]]
";

struct Builder<'a> {
    catalog: &'a [Block],
    look: style::Look,
}

impl Builder<'_> {
    #[expect(
        clippy::expect_used,
        reason = "the templates only use ids of the built-in catalog, checked by the tests"
    )]
    fn element(&self, kind: &str, x: i32, y: i32, width: u32, values: &[(&str, OptValue)]) -> Placed {
        let block = self
            .catalog
            .iter()
            .find(|b| b.id == kind)
            .expect("élément du catalogue");
        let mut e = Placed::new(block, x, y);
        e.width = width;
        for (id, v) in values {
            e.set_value(id, v.clone());
        }
        self.look.apply_to_element(&mut e);
        e
    }

    /// Bloc dont les éléments sont empilés de haut en bas.
    fn stacked(&self, name: String, x: i32, y: i32, width: u32, elements: Vec<Placed>) -> Panel {
        let mut panel = Panel::new(name, x, y);
        panel.width = width;
        self.look.apply_to_panel(&mut panel);
        let mut top = 10.0;
        for mut e in elements {
            e.x = 10;
            e.y = top as i32;
            top += layout::element_height(&e, self.catalog) + 8.0;
            panel.elements.push(e);
        }
        panel.fit(self.catalog);
        panel.width = width;
        panel
    }
}

fn look(id: &str) -> style::Look {
    style::looks()
        .into_iter()
        .find(|l| l.id == id)
        .unwrap_or_else(|| style::looks().remove(0))
}

fn text(s: String) -> OptValue {
    OptValue::Text(s)
}

fn choice(s: &str) -> OptValue {
    OptValue::Choice(s.into())
}

/// Disposition d'un modèle.
pub fn layout_for(template: &str, catalog: &[Block]) -> Layout {
    let mut l = Layout::default();
    match template {
        "sidebar" => {
            let b = Builder {
                catalog,
                look: look("ocean"),
            };
            let w = 280;
            let inner = w - 20;
            let mut y = 0;
            let mut panels = vec![
                b.stacked(
                    tr!("Clock"),
                    0,
                    0,
                    w,
                    vec![b.element("clock", 0, 0, inner, &[("size", OptValue::Number(44))])],
                ),
                b.stacked(
                    tr!("System"),
                    0,
                    0,
                    w,
                    vec![
                        b.element("title", 0, 0, inner, &[("label", text(tr!("SYSTEM")))]),
                        b.element("system", 0, 0, inner, &[]),
                        b.element("cpu", 0, 0, inner, &[("style", choice("graph"))]),
                    ],
                ),
                b.stacked(
                    tr!("Memory"),
                    0,
                    0,
                    w,
                    vec![
                        b.element("memory", 0, 0, inner, &[]),
                        b.element("disk", 0, 0, inner, &[]),
                    ],
                ),
                b.stacked(
                    tr!("Network"),
                    0,
                    0,
                    w,
                    vec![b.element("network", 0, 0, inner, &[("style", choice("graph"))])],
                ),
            ];
            for p in &mut panels {
                p.y = y;
                y += p.height as i32 + 10;
            }
            l.panels = panels;
        }
        "cards" => {
            let b = Builder {
                catalog,
                look: look("ocean"),
            };
            let w = 300;
            let inner = w - 20;
            let mut cards = vec![
                b.stacked(
                    tr!("Processor"),
                    0,
                    0,
                    w,
                    vec![b.element("cpu", 0, 0, inner, &[("style", choice("graph"))])],
                ),
                b.stacked(tr!("Memory"), 0, 0, w, vec![b.element("memory", 0, 0, inner, &[])]),
                b.stacked(
                    tr!("Disk"),
                    0,
                    0,
                    w,
                    vec![b.element("disk", 0, 0, inner, &[("io", OptValue::Bool(true))])],
                ),
                b.stacked(
                    tr!("Network"),
                    0,
                    0,
                    w,
                    vec![b.element("network", 0, 0, inner, &[("style", choice("graph"))])],
                ),
            ];
            // Grille 2 × 2, chaque rangée à la hauteur de sa plus grande carte.
            let row_h = |a: &Panel, b: &Panel| a.height.max(b.height);
            let (h0, h1) = (row_h(&cards[0], &cards[1]), row_h(&cards[2], &cards[3]));
            for (i, c) in cards.iter_mut().enumerate() {
                c.x = if i % 2 == 0 { 0 } else { w as i32 + 10 };
                c.y = if i < 2 { 0 } else { h0 as i32 + 10 };
                c.height = if i < 2 { h0 } else { h1 };
            }
            l.panels = cards;
        }
        "gauges" => {
            let b = Builder {
                catalog,
                look: look("neon"),
            };
            let d = 120;
            let mut sources = vec!["cpu", "mem", "swap"];
            let temp = blocks::cpu_sensor().map(|s| format!("temp:{s}"));
            if let Some(t) = &temp {
                sources.push(t);
            }
            let mut panel = Panel::new(tr!("Gauges"), 0, 0);
            b.look.apply_to_panel(&mut panel);
            for (i, src) in sources.iter().enumerate() {
                panel.elements.push(b.element(
                    "ring",
                    10 + i as i32 * (d as i32 + 10),
                    10,
                    d,
                    &[("source", choice(src))],
                ));
            }
            panel.fit(catalog);
            l.panels = vec![panel];
        }
        _ => {}
    }
    if !l.panels.is_empty() {
        l.width = l
            .panels
            .iter()
            .map(|p| p.x.max(0) as u32 + p.width)
            .max()
            .unwrap_or(300)
            + 10;
        l.height = l
            .panels
            .iter()
            .map(|p| p.y.max(0) as u32 + p.height)
            .max()
            .unwrap_or(400)
            + 10;
    }
    l
}

/// Nom de fichier tiré du nom du thème (« Mon thème » → « mon-theme.conf »).
fn file_name(name: &str) -> String {
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        let c = match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    format!("{}.conf", if slug.is_empty() { "theme" } else { slug })
}

/// Crée un thème dans le dossier des thèmes à partir d'un modèle. Le fond
/// du widget est rendu transparent (on ne voit que les blocs).
pub(crate) fn create(name: &str, template: &str) -> Result<Theme> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.starts_with('.') {
        return Err(Error::InvalidName(name.to_owned()));
    }
    let root = import::themes_root()?;
    fs::create_dir_all(&root)?;
    let (dir, dir_name) = import::unique_dest(&root, name);
    fs::create_dir(&dir)?;
    let path = dir.join(file_name(name));

    let catalog = blocks::catalog();
    let mut layout = layout_for(template, &catalog);
    let lua_name = layout::lua_file_name(&path);
    let header = format!("-- {name}: created with conky-studio\n");
    let config = layout::attach(&format!("{header}{BASE}"), &mut layout, &lua_name)?;
    fs::write(&path, config)?;
    layout::save(&path, &layout, &catalog)?;

    let mut settings = Settings::load()?;
    let mut w = settings.get_or_default(&path);
    w.opacity = Some(0);
    settings.upsert(w);
    settings.save()?;

    Ok(Theme {
        name: dir_name,
        path,
        format: ConfigFormat::Lua,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names() {
        assert_eq!(file_name("Mon thème été"), "mon-theme-ete.conf");
        assert_eq!(file_name("***"), "theme.conf");
    }

    #[test]
    fn templates_build_layouts_that_fit() {
        let catalog = blocks::catalog();
        assert!(layout_for("empty", &catalog).is_empty());
        for t in ["sidebar", "cards", "gauges"] {
            let mut l = layout_for(t, &catalog);
            assert!(!l.is_empty(), "{t}");
            assert!(l.constrain(&catalog).is_empty(), "{t} déborde");
            let lua = layout::render_lua(&l, &catalog);
            assert!(crate::editor::check_syntax(&lua).is_ok());
        }
    }

    #[test]
    fn base_config_attaches() {
        let mut l = layout_for("cards", &blocks::catalog());
        let out = layout::attach(BASE, &mut l, "x.conf.layout.lua").unwrap();
        assert!(crate::editor::check_syntax(&out).is_ok());
        assert!(out.contains("lua_draw_hook_post"));
    }
}
