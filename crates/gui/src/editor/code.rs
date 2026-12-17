//! "Code" tab: the text of the config, highlighted, with autocompletion.

use super::*;

/// Highlighting definition and words for autocompletion.
const LANG: &str = include_str!("../../../../data/conky.lang");
const WORDS: &str = include_str!("../../../../data/conky-words.txt");

/// Sets up GtkSourceView (the "conky" definition) only once.
fn language() -> Option<sourceview5::Language> {
    thread_local! {
        static READY: Cell<bool> = const { Cell::new(false) };
    }
    let manager = sourceview5::LanguageManager::default();
    if !READY.get() {
        READY.set(true);
        let dir: PathBuf = glib::user_cache_dir().join("conky-studio/sourceview");
        if std::fs::create_dir_all(&dir).is_ok() && std::fs::write(dir.join("conky.lang"), LANG).is_ok() {
            manager.append_search_path(&dir.to_string_lossy());
        }
    }
    manager.language("conky").or_else(|| manager.language("lua"))
}

fn apply_scheme(buffer: &sourceview5::Buffer) {
    let dark = adw::StyleManager::default().is_dark();
    let manager = sourceview5::StyleSchemeManager::default();
    let scheme = manager
        .scheme(if dark { "Adwaita-dark" } else { "Adwaita" })
        .or_else(|| manager.scheme(if dark { "classic-dark" } else { "classic" }));
    buffer.set_style_scheme(scheme.as_ref());
}

pub(super) struct Code {
    pub buffer: sourceview5::Buffer,
    pub view: sourceview5::View,
    /// conky variables and settings offered for autocompletion.
    pub dictionary: gtk::TextBuffer,
}

/// The code editor, showing `text`.
pub(super) fn code_view(text: &str) -> Code {
    let buffer = sourceview5::Buffer::new(None);
    buffer.set_language(language().as_ref());
    buffer.set_highlight_syntax(true);
    apply_scheme(&buffer);
    let b = buffer.clone();
    adw::StyleManager::default().connect_dark_notify(move |_| apply_scheme(&b));
    buffer.begin_irreversible_action();
    buffer.set_text(text);
    buffer.end_irreversible_action();

    let view = sourceview5::View::with_buffer(&buffer);
    view.set_monospace(true);
    view.set_show_line_numbers(true);
    view.set_highlight_current_line(true);
    view.set_auto_indent(true);
    view.set_tab_width(4);
    view.set_insert_spaces_instead_of_tabs(true);
    view.set_top_margin(6);
    view.set_bottom_margin(6);
    view.set_left_margin(6);
    // Autocompletion: words from the text and conky variables / settings.
    let words = sourceview5::CompletionWords::new(Some(&tr!("conky")));
    words.set_minimum_word_size(2);
    let dictionary = gtk::TextBuffer::new(None);
    dictionary.set_text(&WORDS.split_whitespace().collect::<Vec<_>>().join("\n"));
    words.register(&dictionary);
    words.register(&buffer);
    view.completion().add_provider(&words);

    Code {
        buffer,
        view,
        dictionary,
    }
}
