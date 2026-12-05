// SPDX-License-Identifier: GPL-3.0-only
//! Flexwormhole app: Slint UI, D-pad navigation and the Android entry point.

pub mod nav;

use std::cell::RefCell;
use std::rc::Rc;

use nav::{Axis, Dir, FocusNav, RegionId};
use slint::{ComponentHandle, Model, SharedString, VecModel};

slint::include_modules!();

// Must match the region ids in the Nav global of ui/app.slint.
const SIDEBAR: RegionId = 0;
const FILES: RegionId = 1;
const ACTIONS: RegionId = 2;

const SIDEBAR_LABELS: [&str; 3] = ["Senden", "Empfangen", "Einstellungen"];

/// Placeholder entries until the file browser of milestone 3 exists.
fn demo_files() -> Vec<FileEntry> {
    let dirs = ["Download", "Movies", "Music", "Pictures", "USB-Stick"];
    let mut files: Vec<FileEntry> = dirs
        .iter()
        .map(|name| FileEntry {
            name: (*name).into(),
            detail: "Ordner".into(),
            is_dir: true,
            selected: false,
        })
        .collect();
    files.extend((1..=30).map(|n| FileEntry {
        name: format!("Beispieldatei-{n:02}.mkv").into(),
        detail: format!("{} MB", n * 37).into(),
        is_dir: false,
        selected: false,
    }));
    files
}

struct State {
    nav: FocusNav,
    files: Rc<VecModel<FileEntry>>,
    /// Whether the regions are linked for the portrait layout; None before
    /// the first key press.
    narrow: Option<bool>,
}

impl State {
    fn new(files: Rc<VecModel<FileEntry>>) -> Self {
        let mut nav = FocusNav::new();
        let sidebar = nav.add_region(SIDEBAR_LABELS.len(), Axis::Vertical);
        let list = nav.add_region(files.row_count(), Axis::Vertical);
        let actions = nav.add_region(2, Axis::Horizontal);
        debug_assert_eq!((sidebar, list, actions), (SIDEBAR, FILES, ACTIONS));
        let mut state = Self {
            nav,
            files,
            narrow: None,
        };
        state.set_layout(false);
        state
    }

    /// Links the regions to match the layout on screen. Landscape: sidebar
    /// left of the list. Portrait: the sidebar is a button row above it.
    fn set_layout(&mut self, narrow: bool) {
        if self.narrow == Some(narrow) {
            return;
        }
        self.narrow = Some(narrow);
        let nav = &mut self.nav;
        nav.clear_links();
        nav.link(FILES, Dir::Down, ACTIONS);
        if narrow {
            nav.set_axis(SIDEBAR, Axis::Horizontal);
            nav.link(SIDEBAR, Dir::Down, FILES);
        } else {
            nav.set_axis(SIDEBAR, Axis::Vertical);
            nav.link(SIDEBAR, Dir::Right, FILES);
            nav.link_one_way(ACTIONS, Dir::Left, SIDEBAR);
        }
    }

    fn selected_count(&self) -> usize {
        self.files.iter().filter(|f| f.selected).count()
    }

    /// Runs the action of the focused item and returns a status line.
    fn activate(&mut self) -> String {
        let (region, index) = self.nav.focused();
        match region {
            SIDEBAR => format!(
                "„{}“ gewählt (kommt in einem späteren Meilenstein)",
                SIDEBAR_LABELS[index]
            ),
            FILES => {
                let Some(mut entry) = self.files.row_data(index) else {
                    return String::new();
                };
                if entry.is_dir {
                    return format!("Ordner „{}“ öffnen kommt mit dem Dateibrowser", entry.name);
                }
                entry.selected = !entry.selected;
                let verb = if entry.selected {
                    "ausgewählt"
                } else {
                    "abgewählt"
                };
                let msg = format!("„{}“ {verb}", entry.name);
                self.files.set_row_data(index, entry);
                msg
            }
            ACTIONS if index == 0 => {
                for i in 0..self.files.row_count() {
                    if let Some(mut entry) = self.files.row_data(i).filter(|e| e.selected) {
                        entry.selected = false;
                        self.files.set_row_data(i, entry);
                    }
                }
                "Auswahl aufgehoben".into()
            }
            ACTIONS => format!(
                "{} Datei(en) senden: kommt mit Meilenstein 2",
                self.selected_count()
            ),
            _ => String::new(),
        }
    }

    /// Back goes to the sidebar first; from there the system handles it.
    fn back(&mut self) -> bool {
        if self.nav.focused().0 == SIDEBAR {
            return false;
        }
        self.nav.focus_region(SIDEBAR)
    }
}

fn sync(ui: &AppWindow, state: &State) {
    let (region, index) = state.nav.focused();
    let nav = ui.global::<Nav>();
    nav.set_region(region as i32);
    nav.set_index(index as i32);
    ui.set_selected_count(state.selected_count() as i32);
}

/// Builds the window and runs the event loop until the app quits.
pub fn run() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    let files = Rc::new(VecModel::from(demo_files()));
    let state = Rc::new(RefCell::new(State::new(files.clone())));

    ui.set_version(SharedString::from(flexwormhole_core::VERSION));
    ui.set_files(files.into());
    ui.set_status("Bereit".into());
    sync(&ui, &state.borrow());

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_navigate(move |dir| {
        let dir = match dir {
            0 => Dir::Up,
            1 => Dir::Down,
            2 => Dir::Left,
            _ => Dir::Right,
        };
        let Some(ui) = weak.upgrade() else { return };
        let mut s = st.borrow_mut();
        s.set_layout(ui.get_narrow());
        s.nav.move_focus(dir);
        sync(&ui, &s);
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_activate(move || {
        let msg = st.borrow_mut().activate();
        if let Some(ui) = weak.upgrade() {
            ui.set_status(msg.into());
            sync(&ui, &st.borrow());
        }
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.on_back(move || {
        let handled = st.borrow_mut().back();
        if let Some(ui) = weak.upgrade() {
            sync(&ui, &st.borrow());
        }
        handled
    });

    let weak = ui.as_weak();
    let st = state.clone();
    ui.global::<Nav>().on_clicked(move |region, index| {
        let Some(ui) = weak.upgrade() else { return };
        let mut s = st.borrow_mut();
        if s.nav.focus(region as usize, index as usize) {
            let msg = s.activate();
            ui.set_status(msg.into());
        }
        sync(&ui, &s);
    });

    ui.run()
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    slint::android::init(app).expect("Slint Android backend failed to start");
    run().expect("Flexwormhole UI failed");
}
