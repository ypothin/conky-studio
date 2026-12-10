//! Images d'aperçu d'un thème : miniature dans la liste, grande image dans la fiche.

use super::*;

/// Miniature de la ligne et grande image du détail d'un thème.
#[derive(Clone)]
pub(super) struct PreviewWidgets {
    pub(super) thumb: gtk::Stack,
    pub(super) thumb_picture: gtk::Picture,
    pub(super) big: gtk::Stack,
    pub(super) big_picture: gtk::Picture,
    pub(super) button: gtk::Button,
    /// Image affichée, ouverte en grand au clic.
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
        widgets.make_clickable(&widgets.thumb_picture);
        widgets.make_clickable(&widgets.big_picture);
        widgets
    }

    /// Clic sur l'image : ouverture dans la visionneuse d'images du système.
    pub(super) fn make_clickable(&self, picture: &gtk::Picture) {
        picture.set_cursor_from_name(Some("pointer"));
        picture.set_tooltip_text(Some(&tr!("Click to enlarge")));
        let click = gtk::GestureClick::new();
        let current = self.current.clone();
        // Sur la miniature, le clic ne doit pas aussi déplier la ligne : il
        // est réservé dès l'appui (s'il y a une image à ouvrir).
        let has_image = self.current.clone();
        click.connect_pressed(move |gesture, _, _, _| {
            if has_image.borrow().is_some() {
                gesture.set_state(gtk::EventSequenceState::Claimed);
            }
        });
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

    /// Affiche l'image `path`, ou l'emplacement vide.
    pub(super) fn show(&self, path: Option<&Path>, bundled: bool) {
        // Lecture directe du fichier : une image régénérée au même chemin
        // n'est pas resservie depuis un cache.
        let texture = path.and_then(|p| gtk::gdk::Texture::from_filename(p).ok());
        *self.current.borrow_mut() = texture.as_ref().and(path.map(Path::to_path_buf));
        let page = if texture.is_some() { "image" } else { "none" };
        self.thumb_picture.set_paintable(texture.as_ref());
        self.big_picture.set_paintable(texture.as_ref());
        self.thumb.set_visible_child_name(page);
        self.big.set_visible_child_name(page);
        // Un aperçu fourni par le thème n'est pas remplacé.
        self.button.set_visible(!bundled);
        self.button.set_label(&if texture.is_some() {
            tr!("Regenerate the preview")
        } else {
            tr!("Generate the preview")
        });
    }
}
