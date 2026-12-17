//! Process that keeps the state files of the frosted widgets up to date.
//!
//! One for all the widgets, started with the first one ([`spawn`]), gone a few
//! seconds after the last one. It is only woken by events: settings of the
//! desktop, wallpaper file, screens, position of the widgets, configs written
//! by conky-studio.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gio::glib;
use gio::prelude::*;
use nix::fcntl::{Flock, FlockArg};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    ChangeWindowAttributesAux, ConnectionExt as _, EXPOSE_EVENT, EventMask, ExposeEvent, Window,
};
use x11rb::rust_connection::RustConnection;

use super::wallpaper::{Painter, Source, source};
use super::{Shot, WATCH_COMMAND, state_path, state_text};
use crate::geometry::{self, Rect};
use crate::instances;
use crate::layout::frosts_of;
use crate::runtime;
use crate::style::Frost;
use crate::theme::{ConfigFormat, Theme};
use crate::window;
use crate::{Error, Result, autostart};

/// Settings often change several at a time (image, dark image, mode).
const SETTINGS_DELAY: Duration = Duration::from_millis(250);
/// Time left to a widget to create its window, in steps.
const RETRY_DELAY: Duration = Duration::from_millis(250);
const RETRIES: u32 = 40;
/// A widget being moved: its position is written at most this often.
const MOVE_DELAY: Duration = Duration::from_millis(40);
/// Without any widget left, time before leaving (a widget being restarted).
const IDLE_DELAY: Duration = Duration::from_secs(3);
/// Images no longer used are kept this long (going back to a wallpaper).
const KEEP_IMAGES: Duration = Duration::from_secs(7 * 24 * 3600);

/// Only one process, for as long as the file is locked.
fn lock() -> Result<Option<Flock<fs::File>>> {
    let file = fs::File::create(runtime::ensure_runtime_dir()?.join("glass.lock"))?;
    match Flock::lock(file, FlockArg::LockExclusiveNonblock) {
        Ok(lock) => Ok(Some(lock)),
        Err((_, nix::errno::Errno::EWOULDBLOCK)) => Ok(None),
        Err((_, e)) => Err(Error::Io(e.into())),
    }
}

/// Starts the process, unless it is already running. Without it the blocks are
/// transparent: not a reason to refuse to start the widget.
pub(super) fn spawn() {
    match lock() {
        Ok(Some(lock)) => drop(lock),
        _ => return,
    }
    let Some(exe) = autostart::find_cli() else { return };
    let child = Command::new(exe)
        .arg(WATCH_COMMAND)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    if let Ok(mut child) = child {
        // Collected when it ends, for a long-lived caller (the interface).
        std::thread::spawn(move || child.wait());
    }
}

thread_local! {
    /// The watcher of this process, for the events received in another thread.
    static CURRENT: RefCell<Weak<Watcher>> = const { RefCell::new(Weak::new()) };
}

/// A running widget.
struct Widget {
    theme: Theme,
    window: Window,
    origin: (i32, i32),
    frosts: BTreeSet<Frost>,
}

struct Watcher {
    main_loop: glib::MainLoop,
    conn: Arc<RustConnection>,
    root: Window,
    source: Option<Box<dyn Source>>,
    widgets: RefCell<Vec<Widget>>,
    monitors: RefCell<Vec<Rect>>,
    painter: RefCell<Option<Painter>>,
    shots: RefCell<HashMap<Frost, Vec<Shot>>>,
    /// State files as last written.
    written: RefCell<HashMap<PathBuf, String>>,
    /// Attempts left to find the window of every widget.
    retries: Cell<u32>,
    files: RefCell<Vec<gio::FileMonitor>>,
    scan_timer: Timer,
    move_timer: Timer,
    paint_timer: Timer,
    next_timer: Timer,
    idle_timer: Timer,
}

/// Deferred call, replaced or kept when asked again.
#[derive(Default, Clone)]
struct Timer(Rc<RefCell<Option<glib::SourceId>>>);

impl Timer {
    fn is_set(&self) -> bool {
        self.0.borrow().is_some()
    }
    fn cancel(&self) {
        if let Some(id) = self.0.borrow_mut().take() {
            id.remove();
        }
    }
    fn set(&self, delay: Duration, run: impl FnOnce() + 'static) {
        self.cancel();
        let slot = self.0.clone();
        let id = glib::timeout_add_local_once(delay, move || {
            slot.borrow_mut().take();
            run();
        });
        *self.0.borrow_mut() = Some(id);
    }
}

/// Runs until no widget uses the effect any more (at once if another process
/// already does it).
pub fn run() -> Result<()> {
    let Some(_lock) = lock()? else { return Ok(()) };
    let x11 = |e: String| Error::Preview(format!("X11: {e}"));
    let (conn, screen) = x11rb::connect(None).map_err(|e| x11(e.to_string()))?;
    let root = conn.setup().roots[screen].root;
    let events = ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY);
    let _ = conn.change_window_attributes(root, &events);
    let _ = conn.randr_select_input(root, randr::NotifyMask::SCREEN_CHANGE);
    let _ = conn.flush();

    let w = Rc::new(Watcher {
        main_loop: glib::MainLoop::new(None, false),
        root,
        source: source(),
        widgets: RefCell::default(),
        monitors: RefCell::default(),
        painter: RefCell::default(),
        shots: RefCell::default(),
        written: RefCell::default(),
        retries: Cell::new(RETRIES),
        files: RefCell::default(),
        scan_timer: Timer::default(),
        move_timer: Timer::default(),
        paint_timer: Timer::default(),
        next_timer: Timer::default(),
        idle_timer: Timer::default(),
        conn: Arc::new(conn),
    });

    if let Some(source) = &w.source {
        let weak = Rc::downgrade(&w);
        source.watch(Box::new(move || {
            if let Some(w) = weak.upgrade() {
                w.repaint_soon();
            }
        }));
    }
    // A config written by conky-studio: widget started, moved or edited.
    let dir = gio::File::for_path(runtime::runtime_dir());
    let configs = dir.monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE);
    if let Ok(monitor) = &configs {
        let weak = Rc::downgrade(&w);
        monitor.connect_changed(move |_, file, other, _| {
            let config = |f: &gio::File| f.path().is_some_and(|p| p.extension().is_some_and(|e| e == "lua"));
            if (config(file) || other.is_some_and(config))
                && let Some(w) = weak.upgrade()
            {
                w.retries.set(RETRIES);
                w.scan_soon();
            }
        });
    }
    // X events: waited for in a thread, handled here.
    CURRENT.with(|c| *c.borrow_mut() = Rc::downgrade(&w));
    let conn = w.conn.clone();
    std::thread::spawn(move || {
        loop {
            let event = conn.wait_for_event();
            let over = event.is_err();
            glib::idle_add_once(move || {
                if let Some(w) = CURRENT.with(|c| c.borrow().upgrade()) {
                    match event {
                        Ok(event) => w.event(&event),
                        // The session is over.
                        Err(_) => w.main_loop.quit(),
                    }
                }
            });
            if over {
                break;
            }
        }
    });

    w.load();
    w.scan();
    w.main_loop.run();
    Ok(())
}

impl Watcher {
    fn event(self: &Rc<Self>, event: &Event) {
        match event {
            Event::ConfigureNotify(e) if e.window != self.root => self.moved_soon(),
            Event::DestroyNotify(_) => {
                self.retries.set(RETRIES);
                self.scan_soon();
            }
            Event::ConfigureNotify(_) | Event::RandrScreenChangeNotify(_) => self.repaint_soon(),
            _ => {}
        }
    }

    fn scan_soon(self: &Rc<Self>) {
        let w = self.clone();
        self.scan_timer.set(Duration::from_millis(100), move || w.scan());
    }

    fn moved_soon(self: &Rc<Self>) {
        // Kept, not postponed: the block follows during a long move.
        if !self.move_timer.is_set() {
            let w = self.clone();
            self.move_timer.set(MOVE_DELAY, move || w.moved());
        }
    }

    fn repaint_soon(self: &Rc<Self>) {
        let w = self.clone();
        self.paint_timer.set(SETTINGS_DELAY, move || {
            w.load();
            w.moved();
        });
    }

    /// Reads the screens and the wallpaper again.
    fn load(self: &Rc<Self>) {
        *self.monitors.borrow_mut() = geometry::monitors();
        let read = self.source.as_ref().and_then(|s| s.read());
        self.next_timer.cancel();
        self.files.borrow_mut().clear();
        let Some((wallpaper, next)) = read else {
            self.painter.take();
            self.shots.borrow_mut().clear();
            return;
        };
        if let Some(next) = next {
            let w = self.clone();
            self.next_timer
                .set(next + Duration::from_millis(500), move || w.repaint_soon());
        }
        // Same path, another image (wallpaper changers).
        for (path, _) in &wallpaper.layers {
            let file = gio::File::for_path(path);
            if let Ok(monitor) = file.monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) {
                let weak = Rc::downgrade(self);
                monitor.connect_changed(move |_, _, _, event| {
                    let opened = matches!(event, gio::FileMonitorEvent::AttributeChanged);
                    if !opened && let Some(w) = weak.upgrade() {
                        w.repaint_soon();
                    }
                });
                self.files.borrow_mut().push(monitor);
            }
        }
        let painter = Painter::new(wallpaper, self.monitors.borrow().clone());
        let same = self.painter.borrow().as_ref().is_some_and(|p| p.key() == painter.key());
        if !same {
            self.shots.borrow_mut().clear();
            *self.painter.borrow_mut() = Some(painter);
        }
    }

    /// Position of a window, if it still exists.
    fn origin(&self, window: Window) -> Option<(i32, i32)> {
        let pos = self
            .conn
            .translate_coordinates(window, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        Some((pos.dst_x.into(), pos.dst_y.into()))
    }

    /// Looks for the running widgets that use the effect.
    fn scan(self: &Rc<Self>) {
        let mut widgets = Vec::new();
        let mut missing = false;
        let mut seen = HashSet::new();
        for r in instances::running() {
            let Some(path) = r.config.filter(|_| r.managed) else {
                continue;
            };
            let frosts = frosts_of(&path);
            if frosts.is_empty() || !seen.insert(path.clone()) {
                continue;
            }
            let theme = Theme {
                name: String::new(),
                path,
                format: ConfigFormat::Lua,
            };
            let found = window::widget_window(&theme).and_then(|w| Some((w, self.origin(w)?)));
            let Some((window, origin)) = found else {
                missing = true;
                continue;
            };
            let events = ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY);
            let _ = self.conn.change_window_attributes(window, &events);
            widgets.push(Widget {
                theme,
                window,
                origin,
                frosts,
            });
        }
        let none = widgets.is_empty();
        *self.widgets.borrow_mut() = widgets;
        self.write();

        let left = self.retries.get();
        if left > 0 && (missing || none) {
            // conky is starting, or reloading its config.
            self.retries.set(left - 1);
            let w = self.clone();
            self.scan_timer.set(RETRY_DELAY, move || w.scan());
        }
        if !none || missing && left > 0 {
            self.idle_timer.cancel();
        } else if !self.idle_timer.is_set() {
            let w = self.clone();
            self.idle_timer.set(IDLE_DELAY, move || w.main_loop.quit());
        }
    }

    /// The widgets moved, or the images changed.
    fn moved(self: &Rc<Self>) {
        for w in self.widgets.borrow_mut().iter_mut() {
            if let Some(origin) = self.origin(w.window) {
                w.origin = origin;
            }
        }
        self.write();
    }

    /// Writes the states that changed, and has their widgets redrawn.
    fn write(&self) {
        let mut changed = false;
        for w in self.widgets.borrow().iter() {
            let mut shots = Vec::new();
            for frost in &w.frosts {
                let known = self.shots.borrow().get(frost).cloned();
                let made = known.or_else(|| {
                    // Unreadable wallpaper: transparent blocks.
                    let made = self.painter.borrow_mut().as_mut()?.shots(*frost).ok()?;
                    self.shots.borrow_mut().insert(*frost, made.clone());
                    Some(made)
                });
                shots.extend(made.unwrap_or_default());
            }
            let Some(path) = state_path(&w.theme) else { continue };
            let text = state_text(w.origin, &shots);
            if self.written.borrow().get(&path) == Some(&text) {
                continue;
            }
            if write_state(&path, &text).is_ok() {
                self.written.borrow_mut().insert(path, text);
                changed = true;
                let expose = ExposeEvent {
                    response_type: EXPOSE_EVENT,
                    sequence: 0,
                    window: w.window,
                    x: 0,
                    y: 0,
                    width: u16::MAX,
                    height: u16::MAX,
                    count: 0,
                };
                let _ = self.conn.send_event(false, w.window, EventMask::EXPOSURE, expose);
            }
        }
        // The decoded wallpaper (tens of MB) is not kept while waiting.
        if let Some(p) = self.painter.borrow_mut().as_mut() {
            p.unload();
        }
        let _ = self.conn.flush();
        if changed {
            prune();
        }
    }
}

fn write_state(path: &Path, text: &str) -> std::io::Result<()> {
    super::ensure_dir()?;
    let tmp = path.with_extension("state.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

/// Removes the old images that no state uses.
fn prune() {
    let Some(entries) = super::dir().and_then(|d| fs::read_dir(d).ok()) else {
        return;
    };
    let paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    let is = |p: &Path, ext: &str| p.extension().is_some_and(|e| e == ext);
    let used: String = paths
        .iter()
        .filter(|p| is(p, "state"))
        .filter_map(|p| fs::read_to_string(p).ok())
        .collect();
    for path in paths.iter().filter(|p| !is(p, "state")) {
        let old = fs::metadata(path)
            .and_then(|m| m.modified())
            .is_ok_and(|t| SystemTime::now().duration_since(t).is_ok_and(|age| age > KEEP_IMAGES));
        if old && !used.contains(&*path.to_string_lossy()) {
            let _ = fs::remove_file(path);
        }
    }
}
