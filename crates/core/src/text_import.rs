//! Conversion du `conky.text` d'un thème en éléments de disposition.
//!
//! Le texte est lu comme conky le dessine : police et couleur courantes,
//! `${offset}`, `${voffset}`, `${goto}`, `${alignr}`, `${alignc}`, conditions,
//! barres, graphiques, traits et images. Chaque morceau devient un élément
//! placé librement dans un bloc transparent de la taille du widget :
//!
//! - le texte, variables comprises, devient un « texte libre » évalué par
//!   conky (`conky_parse`) : scripts et variables continuent de marcher ;
//! - les barres et graphiques deviennent des barres ou graphiques
//!   personnalisés de la même taille et des mêmes couleurs ;
//! - les images PNG deviennent des éléments image.
//!
//! Les positions sont estimées (conky ne dit pas la taille de ses polices) :
//! elles se retouchent ensuite à la souris. Ce qui ne se convertit pas (images
//! non PNG) reste dans `conky.text`. Les dessins Lua du thème ne sont pas
//! touchés.

use std::fs;
use std::path::Path;

use crate::blocks::{Block, OptValue};
use crate::editor::{self, ConfigValue};
use crate::font_metrics::{self, Metrics};
use crate::layout::{Layout, Panel, Placed};
use crate::style::{BarStyle, GraphStyle};
use crate::{Error, Result, tr};

/// Ce que la conversion a produit.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Converted {
    pub source: String,
    pub layout: Layout,
    pub elements: usize,
    /// Morceaux laissés dans `conky.text`.
    pub kept: usize,
}

/// Emplacement du contenu de `conky.text = [[…]]` (crochets exclus).
fn text_span(src: &str) -> Option<(usize, usize)> {
    let start = src.find("conky.text")?;
    let after = &src[start..];
    let eq = after.find('=')?;
    let open_at = start + eq + 1 + after[eq + 1..].find('[')?;
    let rest = &src[open_at + 1..];
    let level = rest.chars().take_while(|c| *c == '=').count();
    if !rest[level..].starts_with('[') {
        return None;
    }
    let content = open_at + 1 + level + 1;
    let close = format!("]{}]", "=".repeat(level));
    let end = content + src[content..].find(&close)?;
    Some((content, end))
}

/// Morceau d'une ligne : texte brut ou variable `${nom args}`.
#[derive(Debug, Clone, PartialEq)]
enum Token {
    Text(String),
    Var { name: String, args: String, raw: String },
}

fn tokenize(line: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut rest = line;
    while let Some(i) = rest.find('$') {
        text.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        if let Some(r) = rest.strip_prefix('$') {
            text.push_str("$$");
            rest = r;
            continue;
        }
        let (name, args, len) = if rest.starts_with('{') {
            let mut depth = 0;
            let mut end = None;
            for (j, c) in rest.char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(j);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let Some(end) = end else {
                text.push('$');
                continue;
            };
            let inner = rest[1..end].trim();
            let (n, a) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
            (n.to_owned(), a.trim().to_owned(), end + 1)
        } else {
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            if end == 0 {
                text.push('$');
                continue;
            }
            (rest[..end].to_owned(), String::new(), end)
        };
        if !text.is_empty() {
            out.push(Token::Text(std::mem::take(&mut text)));
        }
        out.push(Token::Var {
            name,
            args,
            raw: format!("${}", &rest[..len]),
        });
        rest = &rest[len..];
    }
    text.push_str(rest);
    if !text.is_empty() {
        out.push(Token::Text(text));
    }
    out
}

/// Variables dont le premier argument est une interface réseau.
const NET_VARS: &[&str] = &[
    "downspeed",
    "downspeedf",
    "upspeed",
    "upspeedf",
    "totaldown",
    "totalup",
    "downspeedgraph",
    "upspeedgraph",
    "addr",
    "addrs",
    "addrs6",
    "v6addrs",
    "if_up",
    "wireless_essid",
    "wireless_mode",
    "wireless_bitrate",
    "wireless_ap",
    "wireless_channel",
    "wireless_freq",
    "wireless_link_qual",
    "wireless_link_qual_max",
    "wireless_link_qual_perc",
    "wireless_link_bar",
];

/// Interface écrite en dur (`${downspeed wlp9s0}`) remplacée par `${iface}`,
/// l'interface de la route par défaut au moment du dessin.
fn generalize_iface(token: Token) -> Token {
    let Token::Var { name, args, raw } = token else {
        return token;
    };
    let first = args.split_whitespace().next().unwrap_or("");
    let is_iface = !first.is_empty()
        && !first.starts_with('-')
        && !first.contains(['$', '{', ','])
        && first.parse::<f64>().is_err();
    if !NET_VARS.contains(&name.as_str()) || !is_iface {
        return Token::Var { name, args, raw };
    }
    let args = format!("${{iface}}{}", &args[first.len()..]);
    Token::Var {
        raw: format!("${{{name} {args}}}"),
        name,
        args,
    }
}

/// Script d'affichage du nom du Wi-Fi (`iwgetid -r`, souvent absent des
/// distributions récentes) remplacé par `iw`, sur l'interface en cours.
/// (`${wireless_essid}` n'existe que si conky est compilé avec le Wi-Fi, ce
/// qui n'est pas le cas sous Fedora.)
const SSID_COMMAND: &str = "${execi 10 iw dev ${iface} link 2>/dev/null | sed -n 's/^.*SSID: //p'}";
fn replace_ssid_script(token: Token, dir: &Path) -> Token {
    let Token::Var { name, args, raw } = &token else {
        return token;
    };
    if !matches!(name.as_str(), "exec" | "execi" | "execp" | "execpi") {
        return token;
    }
    let mut words = args.split_whitespace();
    if name.ends_with('i') {
        words.next(); // intervalle
    }
    let Some(command) = words.next() else { return token };
    let uses_iwgetid = command.contains("iwgetid")
        || fs::metadata(resolve(command, dir)).is_ok_and(|m| m.len() < 64 * 1024)
            && fs::read_to_string(resolve(command, dir)).is_ok_and(|s| s.contains("iwgetid"));
    if !uses_iwgetid {
        return Token::Var {
            name: name.clone(),
            args: args.clone(),
            raw: raw.clone(),
        };
    }
    Token::Var {
        name: "execi".into(),
        args: SSID_COMMAND["${execi ".len()..SSID_COMMAND.len() - 1].into(),
        raw: SSID_COMMAND.into(),
    }
}

/// Police conky : famille, taille en pixels, gras.
#[derive(Debug, Clone, PartialEq)]
struct Font {
    family: String,
    px: f64,
    bold: bool,
    metrics: Metrics,
}

impl Font {
    fn parse(spec: &str, default: &Font) -> Font {
        let spec = spec.trim();
        if spec.is_empty() {
            return default.clone();
        }
        let (family, size, bold, _) = editor::parse_font(spec);
        let pixel = spec.to_lowercase().contains("pixelsize=");
        let px = match size {
            Some(s) if pixel => s,
            // Taille en points, écran à 96 ppp.
            Some(s) => s * 96.0 / 72.0,
            None => 12.0 * 96.0 / 72.0,
        };
        let family = if family.is_empty() {
            default.family.clone()
        } else {
            family
        };
        Font {
            metrics: font_metrics::metrics(&family, bold),
            family,
            px: px.max(4.0),
            bold,
        }
    }

    fn new(family: &str, px: f64) -> Font {
        Font {
            family: family.into(),
            px,
            bold: false,
            metrics: font_metrics::metrics(family, false),
        }
    }

    /// Comme Xft : hauteur au-dessus et au-dessous de la ligne de base,
    /// arrondies au pixel supérieur.
    fn ascent(&self) -> f64 {
        (self.metrics.ascent * self.px).ceil()
    }

    fn height(&self) -> f64 {
        self.ascent() + (self.metrics.descent * self.px).ceil()
    }

    /// Largeur estimée d'un texte.
    fn width(&self, s: &str) -> f64 {
        s.chars().count() as f64 * self.px * self.metrics.average * if self.bold { 1.05 } else { 1.0 }
    }
}

/// Couleurs nommées les plus courantes dans les thèmes.
fn named_colour(name: &str) -> Option<&'static str> {
    Some(match name.to_lowercase().as_str() {
        "white" => "ffffff",
        "black" => "000000",
        "red" => "ff0000",
        "green" => "00ff00",
        "blue" => "0000ff",
        "yellow" => "ffff00",
        "cyan" => "00ffff",
        "magenta" => "ff00ff",
        "gray" | "grey" => "bebebe",
        "lightgray" | "lightgrey" => "d3d3d3",
        "darkgray" | "darkgrey" => "a9a9a9",
        "orange" => "ffa500",
        "purple" => "a020f0",
        "pink" => "ffc0cb",
        "brown" => "a52a2a",
        "gold" => "ffd700",
        "silver" => "c0c0c0",
        "navy" => "000080",
        "teal" => "008080",
        _ => return None,
    })
}

/// Couleur conky (« ffffff », « #ffffff », « white ») en « #rrggbbff ».
fn parse_colour(s: &str) -> Option<String> {
    let s = s.trim().trim_start_matches('#');
    let hex = if s.len() == 6 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        s.to_lowercase()
    } else {
        named_colour(s)?.to_owned()
    };
    Some(format!("#{hex}ff"))
}

/// Réglages de la config utiles à la conversion.
struct Config {
    font: Font,
    colour: String,
    colours: [Option<String>; 10],
    width: Option<f64>,
    height: Option<f64>,
}

impl Config {
    fn read(src: &str) -> Config {
        let get = |key: &str| match editor::config_value(src, key) {
            Some(ConfigValue::Str(s)) => Some(s),
            Some(other) => other.as_num().map(|n| format!("{n}")),
            None => None,
        };
        let default_font = Font::new("DejaVu Sans Mono", 12.0 * 96.0 / 72.0);
        let font = get("font").map_or(default_font.clone(), |f| Font::parse(&f, &default_font));
        let colour = get("default_color")
            .and_then(|c| parse_colour(&c))
            .unwrap_or_else(|| "#ffffffff".into());
        let colours = std::array::from_fn(|i| get(&format!("color{i}")).and_then(|c| parse_colour(&c)));
        let num = |key: &str| {
            editor::config_value(src, key)
                .and_then(|v| v.as_num())
                .filter(|v| *v > 0.0)
        };
        let width = match (num("minimum_width"), num("maximum_width")) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        Config {
            font,
            colour,
            colours,
            width,
            height: num("minimum_height"),
        }
    }
}

/// Condition ouverte : son code (`${if_up eth0}`) et si l'on est dans le `${else}`.
#[derive(Debug, Clone)]
struct Cond {
    raw: String,
    in_else: bool,
    /// Position au début de la condition : le `${else}` y revient.
    x: f64,
}

/// Texte en cours de construction.
#[derive(Debug, Default)]
struct Run {
    raw: String,
    sample: String,
    x: f64,
    /// Ligne de base au début du morceau.
    base: f64,
}

/// Morceau placé, avant d'en faire un élément.
#[derive(Debug)]
enum Piece {
    Text {
        x: f64,
        y: f64,
        width: f64,
        anchor: f64,
        raw: String,
        font: Font,
        colour: String,
    },
    Meter {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        value: String,
        graph: bool,
        max: f64,
        colours: (String, Option<String>),
    },
    Rule {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        dotted: bool,
        colour: String,
    },
    Image {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        path: String,
    },
}

/// Taille d'une image PNG (lue dans son en-tête).
fn png_size(path: &Path) -> Option<(f64, f64)> {
    let bytes = fs::read(path).ok()?;
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((f64::from(w), f64::from(h)))
}

/// Chemin d'image : `~` développé, relatif au dossier du thème.
fn resolve(path: &str, dir: &Path) -> std::path::PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        dirs::home_dir().unwrap_or_default().join(rest)
    } else if let Some(rest) = path.strip_prefix("$HOME/").or_else(|| path.strip_prefix("${HOME}/")) {
        dirs::home_dir().unwrap_or_default().join(rest)
    } else {
        dir.join(path)
    }
}

/// Variable dont une barre affiche la valeur (de 0 à 100).
fn bar_value(name: &str, args: &[&str]) -> Option<String> {
    let base = match name {
        "fs_bar" => "fs_used_perc",
        "fs_bar_free" => "fs_free_perc",
        "cpubar" | "cpugauge" => "cpu",
        "membar" | "memgauge" | "memwithbuffersbar" => "memperc",
        "swapbar" => "swapperc",
        "battery_bar" => "battery_percent",
        "execbar" | "execgauge" => "exec",
        "execibar" | "execigauge" => "execi",
        "lua_bar" | "lua_gauge" => "lua",
        "mixerbar" => "mixer",
        "wireless_link_bar" => "wireless_link_qual_perc",
        "nvidiabar" | "nvidiagauge" => "nvidia",
        n => n
            .strip_suffix("bar")
            .or_else(|| n.strip_suffix("gauge"))?
            .trim_end_matches('_'),
    };
    Some(if args.is_empty() {
        format!("${{{base}}}")
    } else {
        format!("${{{base} {}}}", args.join(" "))
    })
}

/// Variable d'un graphique, et son maximum (0 : automatique).
fn graph_value(name: &str, args: &[&str]) -> Option<(String, f64)> {
    let (base, max) = match name {
        "cpugraph" => ("cpu", 100.0),
        "memgraph" => ("memperc", 100.0),
        "downspeedgraph" => ("downspeedf", 0.0),
        "upspeedgraph" => ("upspeedf", 0.0),
        "loadgraph" => ("loadavg", 0.0),
        "execgraph" => ("exec", 0.0),
        "execigraph" => ("execi", 0.0),
        "lua_graph" => ("lua", 0.0),
        "diskiograph" => ("diskio", 0.0),
        "diskiograph_read" => ("diskio_read", 0.0),
        "diskiograph_write" => ("diskio_write", 0.0),
        "nvidiagraph" => ("nvidia", 100.0),
        _ => return None,
    };
    let args = if name == "loadgraph" { vec!["1"] } else { args.to_vec() };
    Some((
        if args.is_empty() {
            format!("${{{base}}}")
        } else {
            format!("${{{base} {}}}", args.join(" "))
        },
        max,
    ))
}

/// Arguments d'une barre ou d'un graphique : taille (hauteur, largeur),
/// couleurs, et le reste (périphérique, commande…).
fn special_args(args: &str, graph: bool) -> (Option<f64>, Option<f64>, Vec<String>, Vec<String>) {
    let (mut h, mut w) = (None, None);
    let mut colours = Vec::new();
    let mut rest = Vec::new();
    let mut words: Vec<&str> = args.split_whitespace().collect();
    // Les commandes (exec…) gardent leurs espaces : seul le début est analysé.
    let mut i = 0;
    while i < words.len() {
        let word = words[i];
        let dims: Vec<&str> = word.split(',').collect();
        let numeric = |s: &str| s.parse::<f64>().ok();
        if h.is_none() && dims.len() == 2 && dims.iter().all(|d| numeric(d).is_some()) {
            h = numeric(dims[0]);
            w = numeric(dims[1]).filter(|w| *w > 0.0);
        } else if h.is_none() && dims.len() == 1 && rest.is_empty() && numeric(word).is_some() && !graph {
            h = numeric(word);
        } else if graph && parse_colour(word).is_some() && word.len() >= 6 && colours.len() < 2 {
            colours.push(word.to_owned());
        } else if word.starts_with('-') && word.len() == 2 {
            // Options de graphique (-t, -l).
        } else if graph && !colours.is_empty() && numeric(word).is_some() {
            // Échelle d'un graphique.
        } else {
            rest.push(word.to_owned());
        }
        i += 1;
    }
    words.clear();
    (h, w, colours, rest)
}

/// Lecteur du texte : position, police, couleur et conditions en cours.
struct Reader<'a> {
    cfg: &'a Config,
    dir: &'a Path,
    width: f64,
    font: Font,
    colour: String,
    conds: Vec<Cond>,
    y: f64,
    pieces: Vec<Piece>,
    kept: Vec<String>,
}

impl Reader<'_> {
    fn wrap(&self, raw: &str) -> String {
        let mut out = String::new();
        for c in &self.conds {
            out.push_str(&c.raw);
            if c.in_else {
                out.push_str("${else}");
            }
        }
        out.push_str(raw);
        for _ in &self.conds {
            out.push_str("${endif}");
        }
        out
    }

    fn colour_of(&self, arg: &str) -> String {
        if arg.trim().is_empty() {
            return self.cfg.colour.clone();
        }
        parse_colour(arg).unwrap_or_else(|| self.cfg.colour.clone())
    }

    /// Une ligne, placée comme conky le fait (`draw_line`) : la ligne de base
    /// descend à la plus grande police rencontrée, une barre ou un graphique
    /// plus haut que la police allonge la ligne, qui finit par la descente de
    /// la dernière police.
    #[allow(unused_assignments)]
    fn line(&mut self, line: &str) {
        let tokens: Vec<Token> = tokenize(line)
            .into_iter()
            .map(generalize_iface)
            .map(|t| replace_ssid_script(t, self.dir))
            .collect();
        let mut base = self.y + self.font.ascent();
        let mut extra: f64 = 0.0;
        let mut x = 0.0;
        let mut anchor = 0.0;
        // Bord droit pour `${alignr N}` (N pixels avant le bord).
        let mut right = self.width;
        let mut run = Run::default();
        // Morceaux alignés à droite depuis le dernier `${alignr}` (indice,
        // largeur avec espaces) : conky aligne le reste de la ligne d'un bloc.
        let mut group: Vec<(usize, f64)> = Vec::new();

        macro_rules! close_group {
            () => {
                if group.len() > 1 {
                    let total: f64 = group.iter().map(|(_, w)| w).sum();
                    let mut gx = (right - total).max(0.0);
                    let last = group.len() - 1;
                    for (i, (idx, w)) in group.iter().enumerate() {
                        if let Some(Piece::Text {
                            x, width, anchor: a, ..
                        }) = self.pieces.get_mut(*idx)
                        {
                            *x = gx;
                            if i == last {
                                *width = (right - gx).max(20.0);
                                *a = 1.0;
                            } else {
                                *width = w.max(20.0);
                                *a = 0.0;
                            }
                        }
                        gx += w;
                    }
                }
                group.clear();
            };
        }

        macro_rules! flush {
            () => {
                if !run.raw.is_empty() {
                    let trimmed = run.raw.trim_end().to_owned();
                    let visible = !run.sample.trim().is_empty() || trimmed.contains('$');
                    if visible {
                        let lead = run.raw.len() - run.raw.trim_start().len();
                        let lead_w = self.font.width(&run.raw[..lead]);
                        let raw = trimmed.trim_start().to_owned();
                        let w = self.font.width(run.sample.trim()).max(20.0);
                        let (px, width) = if anchor == 1.0 {
                            let left = (right - w).max(run.x).min(right - 20.0).max(0.0);
                            (left, right - left)
                        } else if anchor == 0.5 {
                            ((self.width - w) / 2.0, w)
                        } else {
                            (run.x + lead_w, w)
                        };
                        if anchor == 1.0 {
                            group.push((self.pieces.len(), self.font.width(&run.sample)));
                        }
                        self.pieces.push(Piece::Text {
                            x: px,
                            y: run.base - self.font.px,
                            width,
                            anchor,
                            raw: self.wrap(&raw),
                            font: self.font.clone(),
                            colour: self.colour.clone(),
                        });
                    }
                }
                run = Run::default();
            };
        }

        for t in tokens {
            match t {
                Token::Text(s) => {
                    if run.raw.is_empty() {
                        run.x = x;
                        run.base = base;
                    }
                    x += self.font.width(&s);
                    run.sample.push_str(&s);
                    run.raw.push_str(&s);
                }
                Token::Var { name, args, raw } => match name.as_str() {
                    "font" => {
                        // Même police : le texte continue d'un seul tenant.
                        let font = Font::parse(&args, &self.cfg.font);
                        if font != self.font {
                            flush!();
                            let old = self.font.ascent();
                            self.font = font;
                            base += (self.font.ascent() - old).max(0.0);
                        }
                    }
                    n if n == "color"
                        || (n.len() == 6 && n.starts_with("color") && n[5..].parse::<usize>().is_ok()) =>
                    {
                        let colour = if n == "color" {
                            self.colour_of(&args)
                        } else {
                            let i: usize = n[5..].parse().unwrap_or(0);
                            self.cfg.colours[i].clone().unwrap_or_else(|| self.cfg.colour.clone())
                        };
                        // Même couleur : le texte continue d'un seul tenant.
                        if colour != self.colour {
                            flush!();
                            self.colour = colour;
                        }
                    }
                    "voffset" => {
                        flush!();
                        base += args.trim().parse::<f64>().unwrap_or(0.0);
                    }
                    "offset" => {
                        flush!();
                        x += args.trim().parse::<f64>().unwrap_or(0.0);
                    }
                    "goto" => {
                        flush!();
                        close_group!();
                        x = args.trim().parse::<f64>().unwrap_or(x);
                    }
                    "tab" => {
                        flush!();
                        x += self.font.px * 2.0;
                    }
                    "alignr" => {
                        flush!();
                        close_group!();
                        anchor = 1.0;
                        right = self.width - args.trim().parse::<f64>().unwrap_or(0.0);
                    }
                    "alignc" => {
                        flush!();
                        close_group!();
                        anchor = 0.5;
                    }
                    n if n.starts_with("if_") || n == "if_match" => {
                        flush!();
                        self.conds.push(Cond { raw, in_else: false, x });
                    }
                    "else" => {
                        flush!();
                        if let Some(c) = self.conds.last_mut() {
                            c.in_else = true;
                            x = c.x;
                        }
                    }
                    "endif" => {
                        flush!();
                        self.conds.pop();
                    }
                    "hr" | "stippled_hr" => {
                        flush!();
                        let h = args
                            .split_whitespace()
                            .next()
                            .and_then(|a| a.parse().ok())
                            .unwrap_or(1.0);
                        self.pieces.push(Piece::Rule {
                            x,
                            y: base - ((self.font.ascent() / 2.0).floor() / 2.0).floor(),
                            w: (self.width - x).max(10.0),
                            h,
                            dotted: name == "stippled_hr",
                            colour: self.colour.clone(),
                        });
                    }
                    "image" => {
                        flush!();
                        self.image(&raw, &args, x, base - self.font.ascent());
                    }
                    n if graph_value(n, &[]).is_some()
                        || bar_value(n, &[]).is_some() && (n.ends_with("bar") || n.ends_with("gauge")) =>
                    {
                        flush!();
                        let graph = graph_value(n, &[]).is_some();
                        let (h, w, colours, rest) = special_args(&args, graph);
                        let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
                        let h = h.unwrap_or(if graph { 25.0 } else { 6.0 });
                        let w = w.unwrap_or((self.width - x - 1.0).max(20.0));
                        // Haut du dessin, comme conky.
                        let font_h = self.font.height();
                        let mut by = base - (self.font.ascent() / 2.0).floor() - 1.0;
                        if h < font_h {
                            by -= (h / 2.0).floor() - 1.0;
                        } else {
                            extra = extra.max(h);
                        }
                        let (value, max) = if graph {
                            graph_value(n, &rest).unwrap_or_default()
                        } else {
                            (bar_value(n, &rest).unwrap_or_default(), 100.0)
                        };
                        let colours = match colours.as_slice() {
                            [a, b, ..] => (parse_colour(a).unwrap_or(self.colour.clone()), parse_colour(b)),
                            [a] => (parse_colour(a).unwrap_or(self.colour.clone()), None),
                            [] => (self.colour.clone(), None),
                        };
                        self.pieces.push(Piece::Meter {
                            x,
                            y: by,
                            w,
                            h,
                            value,
                            graph,
                            max,
                            colours,
                        });
                        x += w;
                    }
                    _ => {
                        if run.raw.is_empty() {
                            run.x = x;
                            run.base = base;
                        }
                        let sample = crate::blocks::sample_text(&raw);
                        x += self.font.width(&sample);
                        run.sample.push_str(&sample);
                        run.raw.push_str(&raw);
                    }
                },
            }
        }
        flush!();
        close_group!();
        self.y = base + extra + (self.font.metrics.descent * self.font.px).ceil();
    }

    fn image(&mut self, raw: &str, args: &str, x: f64, y: f64) {
        let words: Vec<&str> = args.split_whitespace().collect();
        let Some(path) = words.first() else { return };
        let mut pos = None;
        let mut size = None;
        let pair = |s: &str, sep: char| {
            let (a, b) = s.split_once(sep)?;
            Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?))
        };
        let mut i = 1;
        while i < words.len() {
            match words[i] {
                "-p" => pos = words.get(i + 1).and_then(|s| pair(s, ',')),
                "-s" => size = words.get(i + 1).and_then(|s| pair(s, 'x')),
                _ => {}
            }
            i += 1;
        }
        let full = resolve(path, self.dir);
        let Some(natural) = png_size(&full) else {
            // Pas une image PNG lisible : laissée dans conky.text.
            self.kept.push(raw.to_owned());
            return;
        };
        let (w, h) = size.unwrap_or(natural);
        let (ix, iy) = pos.unwrap_or((x, y));
        self.pieces.push(Piece::Image {
            x: ix,
            y: iy,
            w,
            h,
            path: full.display().to_string(),
        });
    }
}

fn element(catalog: &[Block], kind: &str) -> Option<Placed> {
    catalog.iter().find(|b| b.id == kind).map(|b| Placed::new(b, 0, 0))
}

/// Convertit le `conky.text` de `src` en disposition. `dir` : dossier du
/// thème (images relatives).
pub fn convert(src: &str, dir: &Path, catalog: &[Block]) -> Result<Converted> {
    let (start, end) = text_span(src).ok_or_else(|| Error::Convert(tr!("no conky.text = [[ … ]] in this theme")))?;
    let cfg = Config::read(src);
    let body = &src[start..end];
    // Une ligne finissant par « \ » continue sur la suivante ; Lua ignore le
    // saut de ligne qui suit « [[ ».
    let body = remove_comments(&body.strip_prefix('\n').unwrap_or(body).replace("\\\n", ""));
    let width = cfg.width.unwrap_or(300.0).max(50.0);
    let mut reader = Reader {
        cfg: &cfg,
        dir,
        width,
        font: cfg.font.clone(),
        colour: cfg.colour.clone(),
        conds: Vec::new(),
        y: 0.0,
        pieces: Vec::new(),
        kept: Vec::new(),
    };
    let lines: Vec<&str> = body.split('\n').collect();
    let n = if body.ends_with('\n') {
        lines.len() - 1
    } else {
        lines.len()
    };
    for line in &lines[..n] {
        reader.line(line);
    }

    let mut elements = Vec::new();
    let mut bottom = reader.y;
    for piece in &reader.pieces {
        let e = match piece {
            Piece::Text {
                x,
                y,
                width,
                anchor,
                raw,
                font,
                colour,
            } => {
                let Some(mut e) = element(catalog, "text") else {
                    continue;
                };
                e.set_value("text", OptValue::Text(raw.clone()));
                e.set_value("bold", OptValue::Bool(font.bold));
                let align = if *anchor == 1.0 {
                    "right"
                } else if *anchor == 0.5 {
                    "center"
                } else {
                    "left"
                };
                e.set_value("align", OptValue::Choice(align.into()));
                e.font = font.family.clone();
                e.size = (font.px * 10.0).round() / 10.0;
                e.colour = colour.clone();
                e.label_colour = colour.clone();
                e.x = x.round() as i32;
                e.y = y.round() as i32;
                e.width = width.round().max(20.0) as u32;
                bottom = bottom.max(y + font.px * 1.25);
                e
            }
            Piece::Meter {
                x,
                y,
                w,
                h,
                value,
                graph,
                max,
                colours,
            } => {
                let Some(mut e) = element(catalog, "meter") else {
                    continue;
                };
                e.set_value("value", OptValue::Text(value.clone()));
                e.set_value("kind", OptValue::Choice(if *graph { "graph" } else { "bar" }.into()));
                if *graph {
                    e.set_value("max", OptValue::Number(*max as i64));
                    e.style.graph_height = *h;
                    e.style.graph = if colours.1.is_some() {
                        GraphStyle::Columns
                    } else {
                        GraphStyle::Area
                    };
                } else {
                    e.style.bar_height = *h;
                    e.style.bar = BarStyle::Flat;
                }
                // Taille minimale : seul le dessin compte dans la hauteur.
                e.size = 4.0;
                e.accent = colours.0.clone();
                if let Some(c2) = &colours.1 {
                    e.style.accent2 = c2.clone();
                }
                e.x = x.round() as i32;
                e.y = (y - 0.4).round() as i32;
                e.width = w.round().max(10.0) as u32;
                bottom = bottom.max(y + h + 2.0);
                e
            }
            Piece::Rule {
                x,
                y,
                w,
                h,
                dotted,
                colour,
            } => {
                let Some(mut e) = element(catalog, "rule") else {
                    continue;
                };
                e.set_value(
                    "kind",
                    OptValue::Choice(if *dotted { "stippled" } else { "line" }.into()),
                );
                e.set_value("height", OptValue::Number(h.round().clamp(1.0, 10.0) as i64));
                e.size = 4.0;
                e.accent = colour.clone();
                e.x = x.round() as i32;
                e.y = (y - 2.4).round() as i32;
                e.width = w.round() as u32;
                e
            }
            Piece::Image { x, y, w, h, path } => {
                let Some(mut e) = element(catalog, "image") else {
                    continue;
                };
                e.set_value("path", OptValue::Text(path.clone()));
                e.set_value("height", OptValue::Number(h.round().max(1.0) as i64));
                e.x = x.round() as i32;
                e.y = y.round() as i32;
                e.width = w.round().max(1.0) as u32;
                bottom = bottom.max(y + h);
                e
            }
        };
        elements.push(e);
    }

    // Bloc transparent couvrant tout le widget.
    let w = elements
        .iter()
        .map(|e| e.x.max(0) as u32 + e.width)
        .max()
        .unwrap_or(0)
        .max(width as u32);
    let h = (cfg.height.unwrap_or(0.0).max(bottom).ceil() as u32).max(50);
    let mut panel = Panel::new(tr!("Theme content"), 0, 0);
    panel.width = w;
    panel.height = h;
    panel.background = "#00000000".into();
    panel.border = "#00000000".into();
    panel.border_width = 0.0;
    panel.radius = 0.0;
    for e in &mut elements {
        e.x = e.x.max(0);
        e.y = e.y.max(0);
    }
    let count = elements.len();
    panel.elements = elements;

    let mut layout = Layout::default();
    // Le dessin Lua du thème passe entre les images et le reste (avant, conky
    // posait les images par-dessus).
    if let Some(ConfigValue::Str(hook)) = editor::config_value(src, "lua_draw_hook_pre")
        && !hook.trim().is_empty()
    {
        layout.under_hook = Some(hook.trim().to_owned());
    }
    layout.width = w;
    layout.height = h;
    layout.panels = vec![panel];

    // conky.text ne garde que ce qui n'a pas été converti.
    let kept = reader.kept.len();
    let mut new_text = String::from("\n");
    for k in &reader.kept {
        new_text.push_str(k);
        new_text.push('\n');
    }
    let mut source = format!("{}{}{}", &src[..start], new_text, &src[end..]);
    if layout.under_hook.is_some() {
        source = editor::set_config(&source, "lua_draw_hook_pre", None)?;
    }
    // La largeur est désormais celle de la disposition.
    if editor::config_value(&source, "maximum_width").is_some() {
        source = editor::set_config(&source, "maximum_width", None)?;
    }
    Ok(Converted {
        source,
        layout,
        elements: count,
        kept,
    })
}

/// Copie de sauvegarde de la config avant conversion :
/// `<fichier>.text.bak`, puis `.text-2.bak`… (jamais à travers un lien).
pub fn backup(path: &Path) -> Result<std::path::PathBuf> {
    use std::io::Write;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut candidate = path.with_file_name(format!("{name}.text.bak"));
    let mut n = 2;
    while candidate.symlink_metadata().is_ok() {
        candidate = path.with_file_name(format!("{name}.text-{n}.bak"));
        n += 1;
    }
    let data = fs::read(path)?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&candidate)?
        .write_all(&data)?;
    Ok(candidate)
}

/// Comme conky (`remove_comments`) : un `#` retire la fin de la ligne, saut
/// de ligne compris ; `\#` donne un `#`.
fn remove_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'#') => {
                out.push('#');
                chars.next();
            }
            '#' => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Le thème a-t-il du contenu texte à convertir ?
pub fn has_text(src: &str) -> bool {
    text_span(src).is_some_and(|(a, b)| !src[a..b].trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks;

    const THEME: &str = "conky.config = {
    minimum_width = 300,
    maximum_width = 300,
    lua_load = 'rings.lua',
    lua_draw_hook_pre = 'ring_stats',
    font = 'DejaVu Sans:size=9',
    default_color = 'white',
    color1 = '5105DB',
}
conky.text = [[
${execi 600 ./weather.sh}\\
${font Abel:bold:size=45}${time %H:%M}${font}
${offset 14}${voffset 4}${color1}CPU ${cpu}%${alignr}${color red}${mem}
${if_running mpd}${mpd_artist}${else}No music${endif}
${offset 172}${downspeedgraph wlp9s0 24,110 5105DB FF1493}
Down ${downspeed wlp9s0} ${if_up eth0}up${endif}
${fs_bar 20,111 /home}
${hr 2}
${alignr 20}${time %a} ${color blue}${time %x}
${color1}A ${color1}B
]]
";

    fn texts(c: &Converted) -> Vec<String> {
        c.layout.panels[0]
            .elements
            .iter()
            .filter(|e| e.kind == "text")
            .map(|e| match e.values.get("text") {
                Some(OptValue::Text(t)) => t.clone(),
                _ => String::new(),
            })
            .collect()
    }

    #[test]
    fn comments_vanish_with_their_line_end() {
        assert_eq!(remove_comments("a\n# note\nb # fin\nc \\# d\n"), "a\nb c # d\n");
    }

    #[test]
    fn tokenizes_variables() {
        let t = tokenize("CPU ${cpu cpu0}% $mem $$");
        assert_eq!(
            t,
            vec![
                Token::Text("CPU ".into()),
                Token::Var {
                    name: "cpu".into(),
                    args: "cpu0".into(),
                    raw: "${cpu cpu0}".into()
                },
                Token::Text("% ".into()),
                Token::Var {
                    name: "mem".into(),
                    args: String::new(),
                    raw: "$mem".into()
                },
                Token::Text(" $$".into()),
            ]
        );
    }

    #[test]
    fn converts_a_theme() {
        let catalog = blocks::catalog();
        let c = convert(THEME, Path::new("/nonexistent"), &catalog).unwrap();
        let t = texts(&c);
        // Le script sans affichage reste un élément : conky continue de le lancer.
        assert!(t.contains(&"${execi 600 ./weather.sh}".to_owned()), "{t:?}");
        assert!(t.contains(&"${time %H:%M}".to_owned()), "{t:?}");
        assert!(t.contains(&"CPU ${cpu}%".to_owned()), "{t:?}");
        assert!(t.contains(&"${mem}".to_owned()), "{t:?}");
        // Couleur répétée sans changement : un seul morceau.
        assert!(t.contains(&"A B".to_owned()), "{t:?}");
        assert!(t.contains(&"Down ${downspeed ${iface}}".to_owned()), "{t:?}");
        assert!(t.contains(&"${if_up ${iface}}up${endif}".to_owned()), "{t:?}");
        assert!(
            t.contains(&"${if_running mpd}${mpd_artist}${endif}".to_owned()),
            "{t:?}"
        );
        assert!(
            t.contains(&"${if_running mpd}${else}No music${endif}".to_owned()),
            "{t:?}"
        );

        let els = &c.layout.panels[0].elements;
        let cpu = els
            .iter()
            .find(|e| e.values.get("text") == Some(&OptValue::Text("CPU ${cpu}%".into())))
            .unwrap();
        assert_eq!(cpu.x, 14);
        assert_eq!(cpu.colour, "#5105dbff");
        let mem = els
            .iter()
            .find(|e| e.values.get("text") == Some(&OptValue::Text("${mem}".into())))
            .unwrap();
        assert_eq!(mem.colour, "#ff0000ff");
        assert_eq!(mem.values.get("align"), Some(&OptValue::Choice("right".into())));
        assert_eq!(mem.x as u32 + mem.width, 300);
        // Plusieurs morceaux après ${alignr} : à la suite, le dernier au bord.
        let date = els
            .iter()
            .find(|e| e.values.get("text") == Some(&OptValue::Text("${time %x}".into())))
            .unwrap();
        let day = els
            .iter()
            .find(|e| e.values.get("text") == Some(&OptValue::Text("${time %a}".into())))
            .unwrap();
        assert!(day.x < date.x, "{} {}", day.x, date.x);
        assert_eq!(date.x as u32 + date.width, 280);
        assert_eq!(day.values.get("align"), Some(&OptValue::Choice("left".into())));

        let clock = els.iter().find(|e| e.font == "Abel").unwrap();
        assert!(clock.size > 59.0 && clock.size < 61.0, "{}", clock.size);
        assert_eq!(clock.values.get("bold"), Some(&OptValue::Bool(true)));

        let graph = els
            .iter()
            .find(|e| e.values.get("kind") == Some(&OptValue::Choice("graph".into())))
            .unwrap();
        assert_eq!(
            graph.values.get("value"),
            Some(&OptValue::Text("${downspeedf ${iface}}".into()))
        );
        assert_eq!((graph.x, graph.width, graph.style.graph_height), (172, 110, 24.0));
        assert_eq!(graph.style.accent2, "#ff1493ff");
        let bar = els
            .iter()
            .find(|e| e.values.get("kind") == Some(&OptValue::Choice("bar".into())))
            .unwrap();
        assert_eq!(
            bar.values.get("value"),
            Some(&OptValue::Text("${fs_used_perc /home}".into()))
        );
        assert!(els.iter().any(|e| e.kind == "rule"));

        // Le texte est vidé, la largeur maximale retirée, la config reste valide.
        assert!(c.source.contains("conky.text = [[\n]]"));
        assert!(editor::config_value(&c.source, "maximum_width").is_none());
        assert!(editor::config_value(&c.source, "lua_draw_hook_pre").is_none());
        assert_eq!(c.layout.under_hook.as_deref(), Some("ring_stats"));
        assert!(editor::check_syntax(&c.source).is_ok());
        // Rien ne déborde du bloc.
        let mut l = c.layout.clone();
        let r = l.constrain(&catalog);
        assert_eq!(r.panels, 0);
        assert_eq!(r.too_tall, 0);
    }

    #[test]
    fn ssid_scripts_become_a_variable() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(
            tmp.path().join("ssid"),
            "#!/bin/bash\nSSID_NAME=$(/sbin/iwgetid -r)\necho $SSID_NAME\n",
        )
        .unwrap();
        let src = "conky.text = [[\nWifi: ${execi 5 ./ssid} ${execi 5 ./other}\n]]";
        let c = convert(src, tmp.path(), &blocks::catalog()).unwrap();
        assert_eq!(texts(&c), vec![format!("Wifi: {SSID_COMMAND} ${{execi 5 ./other}}")]);
    }

    #[test]
    fn images_png_become_elements() {
        let tmp = tempfile::tempdir().unwrap();
        // PNG 2×3 minimal (en-tête seulement : la taille suffit).
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(2u32.to_be_bytes());
        png.extend(3u32.to_be_bytes());
        fs::write(tmp.path().join("bg.png"), &png).unwrap();
        fs::write(tmp.path().join("photo.jpg"), "").unwrap();
        let src =
            "conky.text = [[\n${image bg.png -p 0,135 -s 300x461}${image bg.png -p 5,5}\n${image photo.jpg -p 1,1}\n]]";
        let c = convert(src, tmp.path(), &blocks::catalog()).unwrap();
        let imgs: Vec<&Placed> = c.layout.panels[0]
            .elements
            .iter()
            .filter(|e| e.kind == "image")
            .collect();
        assert_eq!(imgs.len(), 2);
        assert_eq!((imgs[0].x, imgs[0].y, imgs[0].width), (0, 135, 300));
        assert_eq!(imgs[0].values.get("height"), Some(&OptValue::Number(461)));
        assert_eq!((imgs[1].x, imgs[1].y, imgs[1].width), (5, 5, 2));
        assert_eq!(c.kept, 1);
        assert!(c.source.contains("${image photo.jpg -p 1,1}"));
    }
}
