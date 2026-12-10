//! Édition d'un thème Lua avec aperçu en direct.
//!
//! - Les réglages de `conky.config` sont lus et modifiés **dans le texte** :
//!   full_moon donne la position exacte de chaque valeur, que l'on remplace
//!   sans toucher au reste (commentaires et mise en forme conservés).
//! - Une [`Session`] fait tourner le widget sur une copie de travail : conky
//!   recharge sa config dès qu'elle change, et le thème lui-même n'est écrit
//!   qu'à l'enregistrement.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use full_moon::ast::{Expression, Field, Stmt};
use full_moon::node::Node;
use full_moon::tokenizer::TokenType;

use crate::backend::{self, Layer};
use crate::blocks::{self, Block};
use crate::geometry::{self, Rect};
use crate::import;
use crate::layout::{self, Layout};
use crate::manager;
use crate::process;
use crate::settings::Settings;
use crate::theme::{self, ConfigFormat, Theme};
use crate::{Error, Result, tr};

/// Valeur d'un réglage telle qu'écrite dans le thème.
#[derive(Debug, Clone, PartialEq)]
pub enum ConfigValue {
    Str(String),
    Num(f64),
    Bool(bool),
    /// Expression calculée (variable, appel, concaténation…) : texte brut.
    Other(String),
}

impl ConfigValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            ConfigValue::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_num(&self) -> Option<f64> {
        match self {
            ConfigValue::Num(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            ConfigValue::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

/// Erreur de syntaxe Lua, avec sa ligne (à partir de 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&tr!("line {}: {}", self.line, self.message))
    }
}

/// Vérifie que le texte est du Lua valide.
pub fn check_syntax(src: &str) -> std::result::Result<(), SyntaxError> {
    match full_moon::parse(src) {
        Ok(_) => Ok(()),
        Err(errors) => {
            let first = errors.first();
            Err(SyntaxError {
                line: first.map_or(1, |e| e.range().0.line()),
                message: first.map(|e| e.error_message().into_owned()).unwrap_or_default(),
            })
        }
    }
}

/// Un réglage de `conky.config` et l'emplacement de sa valeur dans le texte.
struct Entry {
    key: String,
    value: ConfigValue,
    /// Octets de la valeur.
    value_span: (usize, usize),
    /// Octets du champ entier (`clé = valeur`), et de sa virgule éventuelle.
    field_span: (usize, usize),
    comma_end: Option<usize>,
}

/// Table `conky.config = { … }` : ses champs et la position de `}`.
struct ConfigTable {
    entries: Vec<Entry>,
    close_brace: usize,
    /// Le dernier champ est-il suivi d'une virgule ?
    trailing_separator: bool,
}

fn span(node: &impl Node) -> Option<(usize, usize)> {
    Some((node.start_position()?.bytes(), node.end_position()?.bytes()))
}

/// Contenu d'une chaîne Lua littérale (échappements simples décodés).
fn string_literal(expr: &Expression) -> Option<String> {
    let Expression::String(token) = expr else {
        return None;
    };
    let TokenType::StringLiteral {
        literal, quote_type, ..
    } = token.token_type()
    else {
        return None;
    };
    if matches!(quote_type, full_moon::tokenizer::StringLiteralQuoteType::Brackets) {
        return Some(literal.to_string());
    }
    let mut out = String::new();
    let mut chars = literal.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    Some(out)
}

fn value_of(expr: &Expression, src: &str, span: (usize, usize)) -> ConfigValue {
    if let Some(s) = string_literal(expr) {
        return ConfigValue::Str(s);
    }
    let raw = src[span.0..span.1].trim();
    match raw {
        "true" => ConfigValue::Bool(true),
        "false" => ConfigValue::Bool(false),
        _ => raw
            .parse::<f64>()
            .ok()
            .filter(|_| matches!(expr, Expression::Number(_)))
            .map_or_else(|| ConfigValue::Other(raw.to_owned()), ConfigValue::Num),
    }
}

fn config_table(src: &str) -> Option<ConfigTable> {
    let ast = full_moon::parse(src).ok()?;
    for stmt in ast.nodes().stmts() {
        let Stmt::Assignment(assignment) = stmt else { continue };
        for (var, expr) in assignment.variables().iter().zip(assignment.expressions().iter()) {
            if !crate::theme_config::is_conky_config(var) {
                continue;
            }
            let Expression::TableConstructor(table) = expr else {
                continue;
            };
            let (_, close) = table.braces().tokens();
            let mut entries = Vec::new();
            let mut trailing_separator = false;
            for pair in table.fields().pairs() {
                let field = pair.value();
                trailing_separator = pair.punctuation().is_some();
                let Field::NameKey { key, value, .. } = field else {
                    continue;
                };
                let (Some(value_span), Some(field_span)) = (span(value), span(field)) else {
                    continue;
                };
                entries.push(Entry {
                    key: key.token().to_string(),
                    value: value_of(value, src, value_span),
                    value_span,
                    field_span,
                    comma_end: pair.punctuation().and_then(|p| p.end_position()).map(|p| p.bytes()),
                });
            }
            return Some(ConfigTable {
                entries,
                close_brace: close.start_position()?.bytes(),
                trailing_separator,
            });
        }
    }
    None
}

/// Réglages de `conky.config`, dans l'ordre du fichier (`None` si la table
/// est introuvable ou le texte invalide).
pub fn config_entries(src: &str) -> Option<Vec<(String, ConfigValue)>> {
    Some(
        config_table(src)?
            .entries
            .into_iter()
            .map(|e| (e.key, e.value))
            .collect(),
    )
}

/// Valeur d'un réglage.
pub fn config_value(src: &str, key: &str) -> Option<ConfigValue> {
    config_entries(src)?
        .into_iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
}

/// Chaîne Lua pour `s` : entre apostrophes si possible, sinon chaîne longue.
pub fn lua_string(s: &str) -> String {
    if !s.contains(['\n', '\r', '\'', '\\']) {
        return format!("'{s}'");
    }
    let mut level = String::new();
    while s.contains(&format!("]{level}]")) {
        level.push('=');
    }
    // Lua ignore un saut de ligne juste après `[[` : on en ajoute un pour le garder.
    let lead = if s.starts_with('\n') { "\n" } else { "" };
    format!("[{level}[{lead}{s}]{level}]")
}

/// Indentation de la ligne qui contient l'octet `at`.
fn indent_at(src: &str, at: usize) -> &str {
    let line_start = src[..at].rfind('\n').map_or(0, |i| i + 1);
    let line = &src[line_start..];
    &line[..line.len() - line.trim_start().len()]
}

/// Remplace (ou ajoute) la valeur d'un réglage par `lua` (code Lua déjà
/// formé, par exemple `lua_string(..)`), ou le retire avec `None`.
pub fn set_config(src: &str, key: &str, lua: Option<&str>) -> Result<String> {
    let table =
        config_table(src).ok_or_else(|| Error::InvalidConfig(tr!("no conky.config table found (or invalid Lua)")))?;
    let existing = table.entries.iter().rev().find(|e| e.key == key);
    let mut out = String::with_capacity(src.len() + 32);
    match (existing, lua) {
        (Some(e), Some(lua)) => {
            out.push_str(&src[..e.value_span.0]);
            out.push_str(lua);
            out.push_str(&src[e.value_span.1..]);
        }
        (Some(e), None) => {
            // Retire le champ, sa virgule et, s'il est seul sur sa ligne, la ligne.
            let mut start = e.field_span.0;
            let mut end = e.comma_end.unwrap_or(e.field_span.1);
            let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
            let rest_end = src[end..].find('\n').map_or(src.len(), |i| end + i);
            let rest = &src[end..rest_end];
            if src[line_start..start].trim().is_empty()
                && (rest.trim().is_empty() || rest.trim_start().starts_with("--"))
            {
                start = line_start;
                end = (rest_end + 1).min(src.len());
            }
            out.push_str(&src[..start]);
            out.push_str(&src[end..]);
        }
        (None, Some(lua)) => {
            let close = table.close_brace;
            let indent = table
                .entries
                .last()
                .map_or("    ".to_owned(), |e| indent_at(src, e.field_span.0).to_owned());
            // Après le dernier champ (et sa virgule), avant les blancs qui précèdent `}`.
            let insert_at = table
                .entries
                .last()
                .map_or(close, |e| e.comma_end.unwrap_or(e.field_span.1));
            out.push_str(&src[..insert_at]);
            if !table.entries.is_empty() && !table.trailing_separator {
                out.push(',');
            }
            out.push('\n');
            out.push_str(&format!("{indent}{key} = {lua},"));
            if table.entries.is_empty() {
                out.push('\n');
            }
            out.push_str(&src[insert_at..]);
        }
        (None, None) => out.push_str(src),
    }
    Ok(out)
}

/// Police conky (« DejaVu Sans Mono:size=10:bold ») → famille, taille, gras, italique.
pub fn parse_font(s: &str) -> (String, Option<f64>, bool, bool) {
    let mut parts = s.split(':');
    let family = parts.next().unwrap_or("").trim().to_owned();
    let (mut size, mut bold, mut italic) = (None, false, false);
    for part in parts {
        let part = part.trim().to_lowercase();
        if let Some(v) = part.strip_prefix("size=").or_else(|| part.strip_prefix("pixelsize=")) {
            size = v.parse().ok();
        } else if part == "bold" || part == "style=bold" {
            bold = true;
        } else if part == "italic" || part == "style=italic" {
            italic = true;
        } else if part == "style=bold italic" {
            bold = true;
            italic = true;
        }
    }
    (family, size, bold, italic)
}

/// Famille, taille, gras, italique → police conky.
pub fn format_font(family: &str, size: Option<f64>, bold: bool, italic: bool) -> String {
    let mut s = family.trim().to_owned();
    if let Some(size) = size {
        let size = (size * 10.0).round() / 10.0;
        s.push_str(&format!(":size={size}"));
    }
    if bold {
        s.push_str(":bold");
    }
    if italic {
        s.push_str(":italic");
    }
    s
}

/// Le fichier du thème peut-il être modifié ?
pub fn is_writable(theme: &Theme) -> bool {
    nix::unistd::access(&theme.path, nix::unistd::AccessFlags::W_OK).is_ok()
}

/// Copie modifiable d'un thème dans les thèmes de conky-studio. Le dossier du
/// thème est copié en entier, sauf s'il est partagé (`~/.config/conky`,
/// dossier personnel…) : seul le fichier l'est alors.
pub fn editable_copy(theme: &Theme) -> Result<Theme> {
    let dir = theme.dir();
    let shared = dirs::home_dir().as_deref() == Some(dir)
        || theme::search_paths().iter().any(|p| p == dir)
        || dir == Path::new("/");
    let report = import::import(if shared { &theme.path } else { dir })?;
    let file_name = theme
        .path
        .file_name()
        .map(|n| n.to_string_lossy().trim_start_matches('.').to_owned());
    report
        .configs
        .iter()
        .find(|c| c.path.file_name().map(|n| n.to_string_lossy().into_owned()) == file_name)
        .or_else(|| report.configs.first())
        .cloned()
        .ok_or(Error::NoConfigFound)
}

/// Écrit `content` dans `path` de façon atomique, en gardant ses droits.
fn write_atomic(path: &Path, content: &str) -> Result<()> {
    let tmp = path.with_extension("conky-studio-edit.tmp");
    let _ = fs::remove_file(&tmp);
    {
        use std::io::Write;
        let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(content.as_bytes())?;
    }
    if let Ok(meta) = fs::metadata(path) {
        let _ = fs::set_permissions(&tmp, meta.permissions());
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Session d'édition : le widget tourne sur une copie de travail, depuis le
/// dossier du thème (pour ses chemins relatifs), et suit chaque modification.
pub struct Session {
    pub theme: Theme,
    working: Theme,
    was_running: bool,
    backend: backend::Backend,
    options: backend::LaunchOptions,
    /// Script de la disposition : nom dans la config, copie de travail.
    lua_name: String,
    working_lua: PathBuf,
    /// Disposition enregistrée avec le thème.
    pub saved_layout: Option<Layout>,
    /// Écran choisi pour le thème (numéro xinerama).
    screen: Option<u32>,
    /// Position changée dans l'éditeur, à enregistrer avec le thème.
    placement_changed: bool,
    /// Texte enregistré pour la dernière fois dans le thème.
    pub saved: String,
}

impl Session {
    /// Ouvre un thème Lua : arrête son widget s'il tourne et lance la copie
    /// de travail (au premier plan, pour la voir pendant l'édition).
    pub fn open(theme: &Theme) -> Result<Session> {
        if theme.format != ConfigFormat::Lua {
            return Err(Error::InvalidConfig(tr!(
                "the editor needs the Lua syntax: convert the theme first"
            )));
        }
        let saved = fs::read_to_string(&theme.path)?;
        let dir = process::ensure_runtime_dir()?.join("edit");
        fs::create_dir_all(&dir)?;
        let file_name = theme
            .path
            .file_name()
            .map_or("theme.conf".into(), |n| n.to_string_lossy().into_owned());
        let prefix = process::sanitize(theme.dir());
        let working_path = dir.join(format!("{prefix}--{file_name}"));
        let lua_name = layout::lua_file_name(&theme.path);
        let working_lua = dir.join(format!("{prefix}--{lua_name}"));
        let saved_layout = layout::load(&theme.path)?;
        write_atomic_or_create(
            &working_lua,
            &layout::render_lua(&saved_layout.clone().unwrap_or_default(), &blocks::catalog()),
        )?;
        write_atomic_or_create(&working_path, &working_source(&saved, &lua_name, &working_lua))?;
        let working = Theme {
            name: theme.name.clone(),
            path: working_path,
            format: ConfigFormat::Lua,
        };

        let was_running = process::is_running(theme);
        if was_running {
            process::stop_and_wait(theme, Duration::from_secs(5))?;
        }
        let mut w = Settings::load()?.get_or_default(&theme.path);
        w.raw = false;
        w.layer = Layer::Above;
        let session = Session {
            theme: theme.clone(),
            working,
            was_running,
            backend: backend::detect().backend,
            options: w.options(),
            lua_name,
            working_lua,
            saved_layout,
            screen: w.screen,
            placement_changed: false,
            saved,
        };
        process::start_in(&session.working, session.backend, &session.options, false, theme.dir())?;
        Ok(session)
    }

    /// Applique le texte au widget, s'il est du Lua valide.
    pub fn update(&self, src: &str) -> std::result::Result<(), SyntaxError> {
        check_syntax(src)?;
        let io = |e: Error| SyntaxError {
            line: 0,
            message: e.to_string(),
        };
        write_atomic(
            &self.working.path,
            &working_source(src, &self.lua_name, &self.working_lua),
        )
        .map_err(io)?;
        // conky ne surveille que son wrapper : on le réécrit pour qu'il recharge.
        if process::is_running(&self.working) {
            process::refresh(&self.working, self.backend, &self.options).map_err(io)?;
        }
        Ok(())
    }

    /// Écran du widget (celui où il s'affiche, sinon celui choisi pour le
    /// thème, sinon le premier) et sa zone utilisable (sans la barre du haut…).
    pub fn screen(&self) -> Option<(Rect, Rect)> {
        let monitors = geometry::monitors();
        let chosen = self.screen.and_then(|i| monitors.get(i as usize));
        let shown = geometry::widget_rect(&self.working).and_then(|r| {
            let (cx, cy) = r.center();
            monitors.iter().find(|m| m.contains(cx, cy))
        });
        let monitor = *chosen.or(shown).or(monitors.first())?;
        Some((monitor, geometry::usable_area(&monitor, &geometry::work_areas())))
    }

    /// Place le widget dans le coin haut-gauche de la zone utilisable de son
    /// écran (pour un cadre qui l'occupe entièrement). Appliqué tout de
    /// suite, enregistré dans les réglages du thème avec [`Session::save`].
    pub fn place_top_left(&mut self, margin: u32) -> Result<()> {
        let Some((monitor, usable)) = self.screen() else {
            return Ok(());
        };
        // Sans écran choisi, conky aligne sur tout l'écran X : décalages absolus.
        let (ox, oy) = if self.screen.is_some() {
            (monitor.x, monitor.y)
        } else {
            (0, 0)
        };
        // conky place la fenêtre à « décalage − marge/2 ».
        let half = (margin / 2) as i32;
        self.options.alignment = Some(backend::Alignment::TopLeft);
        self.options.gap_x = Some(usable.x - ox + half);
        self.options.gap_y = Some(usable.y - oy + half);
        self.placement_changed = true;
        if process::is_running(&self.working) {
            process::refresh(&self.working, self.backend, &self.options)?;
        }
        Ok(())
    }

    /// La position a-t-elle changé depuis le dernier enregistrement ?
    pub fn placement_changed(&self) -> bool {
        self.placement_changed
    }

    /// Nom du script de la disposition, tel qu'écrit dans `lua_load`.
    pub fn layout_script(&self) -> &str {
        &self.lua_name
    }

    /// Applique une disposition au widget (copie de travail du script).
    pub fn update_layout(&self, layout: &Layout, catalog: &[Block]) -> Result<()> {
        write_atomic(&self.working_lua, &layout::render_lua(layout, catalog))?;
        if process::is_running(&self.working) {
            process::refresh(&self.working, self.backend, &self.options)?;
        }
        Ok(())
    }

    /// Enregistre le texte dans le thème, et la disposition s'il y en a une.
    /// Enregistre le thème. `Ok(Some(e))` : enregistré, mais la version
    /// précédente n'a pas pu être gardée dans l'historique.
    pub fn save(&mut self, src: &str, layout: Option<&Layout>, catalog: &[Block]) -> Result<Option<Error>> {
        if let Err(e) = check_syntax(src) {
            return Err(Error::InvalidConfig(e.to_string()));
        }
        // L'état précédent part dans l'historique (sans bloquer l'enregistrement).
        let history_error = crate::history::snapshot(&self.theme.path).err();
        write_atomic(&self.theme.path, src)?;
        self.saved = src.to_owned();
        if let Some(layout) = layout {
            layout::save(&self.theme.path, layout, catalog)?;
            self.saved_layout = Some(layout.clone());
        }
        if self.placement_changed {
            let mut settings = Settings::load()?;
            let mut w = settings.get_or_default(&self.theme.path);
            w.alignment = self.options.alignment;
            w.gap_x = self.options.gap_x;
            w.gap_y = self.options.gap_y;
            settings.upsert(w);
            settings.save()?;
            self.placement_changed = false;
        }
        Ok(history_error)
    }

    /// Le widget de la copie de travail tourne-t-il encore ?
    pub fn is_running(&self) -> bool {
        process::is_running(&self.working)
    }

    /// Relance le widget de la copie de travail (après une erreur fatale).
    pub fn restart(&self) -> Result<()> {
        if self.is_running() {
            return Ok(());
        }
        process::start_in(&self.working, self.backend, &self.options, false, self.theme.dir())?;
        Ok(())
    }

    /// Dernières erreurs et avertissements de conky pour la copie de travail.
    pub fn log_problems(&self) -> Vec<String> {
        let Ok(log) = fs::read_to_string(process::log_path(&self.working)) else {
            return Vec::new();
        };
        // Seulement depuis le dernier (re)chargement.
        let start = log
            .rfind("modified, reloading")
            .or_else(|| log.rfind("created window"))
            .unwrap_or(0);
        log[start..]
            .lines()
            .filter(|l| l.contains("[error") || l.contains("llua") || l.contains("[critical"))
            .map(|l| {
                // « [date] [error ] [src/…] message » → message
                l.rsplit("] ").next().unwrap_or(l).trim().to_owned()
            })
            .collect()
    }

    /// Ferme la session : arrête la copie de travail et relance le widget du
    /// thème s'il tournait à l'ouverture.
    pub fn close(self) -> Result<()> {
        let _ = process::stop_and_wait(&self.working, Duration::from_secs(5));
        let _ = fs::remove_file(&self.working.path);
        let _ = fs::remove_file(&self.working_lua);
        let _ = fs::remove_file(process::log_path(&self.working));
        if self.was_running && !process::is_running(&self.theme) {
            let w = Settings::load()?.get_or_default(&self.theme.path);
            manager::launch(&self.theme, &w, backend::detect().backend)?;
        }
        Ok(())
    }
}

/// Écrit un fichier, atomiquement s'il existe déjà.
pub(crate) fn write_file(path: &Path, content: &str) -> Result<()> {
    write_atomic_or_create(path, content)
}

fn write_atomic_or_create(path: &Path, content: &str) -> Result<()> {
    if path.exists() {
        write_atomic(path, content)
    } else {
        fs::write(path, content)?;
        Ok(())
    }
}

/// Config de la copie de travail : le script de la disposition y désigne sa
/// copie de travail (le nom seul serait cherché dans le dossier du thème).
fn working_source(src: &str, lua_name: &str, working_lua: &Path) -> String {
    let path = working_lua.to_string_lossy();
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(i) = rest.find(lua_name) {
        let before = rest[..i].chars().next_back();
        let after = rest[i + lua_name.len()..].chars().next();
        let bounded = |c: Option<char>| c.is_none_or(|c| matches!(c, '\'' | '"' | ' ' | '[' | ']' | '\t'));
        out.push_str(&rest[..i]);
        out.push_str(if bounded(before) && bounded(after) {
            &path
        } else {
            lua_name
        });
        rest = &rest[i + lua_name.len()..];
    }
    out.push_str(rest);
    out
}

/// Chemin de la copie de travail (utile pour les tests et le débogage).
pub fn working_path(session: &Session) -> &PathBuf {
    &session.working.path
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "\
-- Mon thème
conky.config = {
    alignment = 'top_right', -- coin
    gap_x = 40,
    double_buffer = true,
    font = 'DejaVu Sans:size=10',
    own_window_colour = theme_colour, -- calculé
}

conky.text = [[
${time %H:%M}
]]
";

    #[test]
    fn reads_entries_with_types() {
        let e = config_entries(SRC).unwrap();
        assert_eq!(e[0], ("alignment".into(), ConfigValue::Str("top_right".into())));
        assert_eq!(e[1], ("gap_x".into(), ConfigValue::Num(40.0)));
        assert_eq!(e[2], ("double_buffer".into(), ConfigValue::Bool(true)));
        assert_eq!(
            e[4],
            ("own_window_colour".into(), ConfigValue::Other("theme_colour".into()))
        );
    }

    #[test]
    fn replaces_value_in_place() {
        let out = set_config(SRC, "gap_x", Some("12")).unwrap();
        assert!(out.contains("    gap_x = 12,\n"));
        let out = set_config(SRC, "alignment", Some(&lua_string("bottom_left"))).unwrap();
        assert!(
            out.contains("    alignment = 'bottom_left', -- coin\n"),
            "commentaire conservé"
        );
        assert_eq!(out.len(), SRC.len() + 2);
    }

    #[test]
    fn adds_missing_setting_after_last_field() {
        let out = set_config(SRC, "color1", Some("'#ff0000'")).unwrap();
        assert!(
            out.contains("    own_window_colour = theme_colour,\n    color1 = '#ff0000', -- calculé"),
            "{out}"
        );
        assert_eq!(config_value(&out, "color1"), Some(ConfigValue::Str("#ff0000".into())));
        check_syntax(&out).unwrap();
        // Table sans virgule finale ni champ.
        let out = set_config("conky.config = { a = 1 }", "b", Some("2")).unwrap();
        check_syntax(&out).unwrap();
        assert_eq!(config_value(&out, "b"), Some(ConfigValue::Num(2.0)));
        let out = set_config("conky.config = {}", "b", Some("2")).unwrap();
        check_syntax(&out).unwrap();
        assert_eq!(config_value(&out, "b"), Some(ConfigValue::Num(2.0)));
    }

    #[test]
    fn removes_setting_and_its_line() {
        let out = set_config(SRC, "gap_x", None).unwrap();
        assert!(!out.contains("gap_x"));
        assert!(out.contains("-- coin\n    double_buffer = true,"));
        check_syntax(&out).unwrap();
    }

    #[test]
    fn syntax_errors_have_a_line() {
        let err = check_syntax("conky.config = {\n  a = ,\n}").unwrap_err();
        assert_eq!(err.line, 2);
    }

    #[test]
    fn working_source_points_to_the_working_script() {
        let src = "lua_load = 'a.lua x.layout.lua', other = 'yx.layout.lua'";
        let out = working_source(src, "x.layout.lua", Path::new("/run/w.lua"));
        assert_eq!(out, "lua_load = 'a.lua /run/w.lua', other = 'yx.layout.lua'");
    }

    #[test]
    fn fonts_roundtrip() {
        assert_eq!(
            parse_font("DejaVu Sans Mono:size=10:bold"),
            ("DejaVu Sans Mono".into(), Some(10.0), true, false)
        );
        assert_eq!(
            format_font("Noto Sans", Some(9.5), false, true),
            "Noto Sans:size=9.5:italic"
        );
        assert_eq!(parse_font("Ubuntu"), ("Ubuntu".into(), None, false, false));
    }

    #[test]
    fn strings_are_quoted_safely() {
        assert_eq!(lua_string("a"), "'a'");
        assert_eq!(lua_string("it's"), "[[it's]]");
        assert_eq!(lua_string("x]]y"), "'x]]y'");
        assert_eq!(lua_string("a\n]]b"), "[=[a\n]]b]=]");
        assert_eq!(lua_string("\nx"), "[[\n\nx]]");
    }
}
