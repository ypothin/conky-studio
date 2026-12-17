//! Preview images of a theme: thumbnail in the list, large image in the card.

use super::*;

/// Row thumbnail and large image in a theme's details.
#[derive(Clone)]
pub(super) struct PreviewWidgets {
    pub(super) thumb: gtk::Stack,
    pub(super) thumb_picture: gtk::Picture,
    pub(super) big: gtk::Stack,
    pub(super) big_picture: gtk::Picture,
    pub(super) button: gtk::Button,
    /// Displayed image, opened full size on click.
    pub(super) current: Rc<RefCell<Option<PathBuf>>>,
}

impl PreviewWidgets {
    pub(super) fn new() -> Self {
        let thumb_picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Contain)
            .can_shrink(true)
            .build();
        let thumb = gtk::Stack::builder()
            .width_request(72)
            .height_request(44)
            .valign(gtk::Align::Center)
            .css_classes(["card"])
            .overflow(gtk::Overflow::Hidden)
            .build();
        thumb.add_named(&thumb_picture, Some("image"));
        thumb.add_named(
            &gtk::Image::builder()
                .icon_name("image-x-generic-symbolic")
                .pixel_size(32)
                .css_classes(["dim-label"])
                .build(),
            Some("none"),
        );

        let big_picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Contain)
            .can_shrink(true)
            .height_request(160)
            .build();
        let big = gtk::Stack::builder().vexpand(false).build();
        big.add_named(&big_picture, Some("image"));
        big.add_named(
            &gtk::Label::builder()
                .label(tr!("No preview yet"))
                .css_classes(["dim-label"])
                .height_request(60)
                .build(),
            Some("none"),
        );
        let button = gtk::Button::builder()
            .label(tr!("Generate the preview"))
            .tooltip_text(tr!(
                "Captures the widget; if it is not running, starts it for a few seconds"
            ))
            .halign(gtk::Align::End)
            .build();
        let widgets = PreviewWidgets {
            thumb,
            thumb_picture,
            big,
            big_picture,
            button,
            current: Rc::new(RefCell::new(None)),
        };
        widgets.make_clickable(&widgets.big_picture);
        widgets
    }

    /// Click on the image: opens it in the system image viewer.
    pub(super) fn make_clickable(&self, picture: &gtk::Picture) {
        picture.set_cursor_from_name(Some("pointer"));
        picture.set_tooltip_text(Some(&tr!("Click to enlarge")));
        let click = gtk::GestureClick::new();
        let current = self.current.clone();
        click.connect_released(move |gesture, _, _, _| {
            let Some(path) = current.borrow().clone() else { return };
            let widget = gesture.widget();
            let window = widget.as_ref().and_then(|w| w.root()).and_downcast::<gtk::Window>();
            gtk::FileLauncher::new(Some(&gio::File::for_path(&path))).launch(
                window.as_ref(),
                gio::Cancellable::NONE,
                |res| {
                    if let Err(e) = res {
                        eprintln!("conky-studio: {}", tr!("Could not open the file: {}", e));
                    }
                },
            );
        });
        picture.add_controller(click);
    }

    /// Shows the image `path`, or the empty placeholder.
    pub(super) fn show(&self, path: Option<&Path>, bundled: bool) {
        // Read the file directly: an image regenerated at the same path
        // is not served again from a cache.
        let texture = path.and_then(|p| gtk::gdk::Texture::from_filename(p).ok());
        *self.current.borrow_mut() = texture.as_ref().and(path.map(Path::to_path_buf));
        let page = if texture.is_some() { "image" } else { "none" };
        // The card gets a reduced copy: the image's own size would set the
        // card's natural width, and the gallery would show one card a line.
        let thumb = path
            .filter(|_| texture.is_some())
            .and_then(|p| gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(p, 320, 200, true).ok())
            .map(|pixbuf| gtk::gdk::Texture::for_pixbuf(&pixbuf));
        self.thumb_picture.set_paintable(thumb.as_ref().or(texture.as_ref()));
        self.big_picture.set_paintable(texture.as_ref());
        self.thumb.set_visible_child_name(page);
        self.big.set_visible_child_name(page);
        // A preview shipped with the theme is not replaced.
        self.button.set_visible(!bundled);
        self.button.set_label(&if texture.is_some() {
            tr!("Regenerate the preview")
        } else {
            tr!("Generate the preview")
        });
    }
}

/// Draws the preview of a theme made with the layout editor, when it has none
/// or its layout changed since: no need to start conky for it. A theme that
/// also draws something else (conky text, its own Lua) is left alone.
pub(super) fn draw_preview(theme: &Theme, catalog: &[conky_studio_core::blocks::Block]) {
    use conky_studio_core::{layout, text_import};
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let Some(changed) = modified(&layout::toml_file(&theme.path)) else {
        return;
    };
    let Some(path) = preview::cache_path(theme) else { return };
    if modified(&path).is_some_and(|drawn| drawn >= changed) || preview::bundled(theme).is_some() {
        return;
    }
    let Ok(Some(layout)) = layout::load(&theme.path) else {
        return;
    };
    let only_layout = !layout.is_empty()
        && layout.previous_hook.is_none()
        && layout.under_hook.is_none()
        && std::fs::read_to_string(&theme.path).is_ok_and(|text| !text_import::has_text(&text));
    if only_layout && let Err(e) = crate::layout_view::render_png(&layout, catalog, &path) {
        eprintln!("conky-studio: preview of {}: {e}", theme.name);
    }
}
