// SPDX-License-Identifier: GPL-3.0-only
//! The app's state and behaviour: pages, D-pad focus, file browser, code
//! entry, transfers, QR codes. Lives on the UI thread; the transfer and QR
//! decoding threads report back through `post`.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use flexwormhole_core::{
    CancelToken, Connection, Event, Outcome, ServerConfig, free_path, parse_code, transfer_uri,
};
use slint::{ComponentHandle, Image, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::browser::{Browser, Kind, format_size};
use crate::code_entry;
use crate::jobs::{self, Job, Update};
use crate::nav::{Axis, Dir, FocusNav, RegionId};
use crate::platform::{self, CameraState, Shared};
use crate::qr;
use crate::{AppWindow, Data, FileEntry, KeyCap, Nav, SettingItem};

// Must match the region ids in the Nav global of ui/app.slint.
const SIDEBAR: RegionId = 0;
const FILES: RegionId = 1;
const SEND_ACTIONS: RegionId = 2;
const ACCESS: RegionId = 3;
const CODE: RegionId = 4;
const SUGGEST: RegionId = 5;
const KEYS: RegionId = 6;
const RECV_ACTIONS: RegionId = 7;
const SETTINGS: RegionId = 8;
const TRANSFER_ACTIONS: RegionId = 9;
const SCAN_ACTIONS: RegionId = 10;

const ACCESS_HINT: &str = "Klappt „Zugriff erlauben“ nicht (manche TV-Boxen): „App-Info öffnen“, \
    dann unter Berechtigungen „Zugriff auf alle Dateien“ erlauben. Oder per adb: \
    adb shell appops set --uid io.github.fionapreroll.flexwormhole MANAGE_EXTERNAL_STORAGE allow";
const APP_INFO_HINT: &str =
    "App-Info geöffnet: unter Berechtigungen „Zugriff auf alle Dateien“ erlauben.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Send = 0,
    Receive = 1,
    Settings = 2,
    Transfer = 3,
    Scan = 4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SendAction {
    ClearSelection,
    SendFolder,
    SendClipboard,
    SendSelected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RecvAction {
    Receive,
    Paste,
    Scan,
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingAction {
    Access,
    AppSettings,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TransferAction {
    Cancel,
    Done,
    Copy,
    SaveText,
}

/// What the transfer page shows.
#[derive(Default)]
struct TransferView {
    title: String,
    code: String,
    qr: Option<Image>,
    detail: String,
    status: String,
    progress: f32,
    text: String,
    failed: bool,
    running: bool,
    actions: Vec<TransferAction>,
    /// For the transfer speed.
    started: Option<Instant>,
    /// Name of what is being sent or received, for the notification.
    name: String,
    sending: bool,
    sent_selection: bool,
}

pub struct App {
    ui: slint::Weak<AppWindow>,
    nav: FocusNav,
    page: Page,
    /// The page to return to after a transfer or the scanner.
    return_page: Page,
    narrow: bool,
    browser: Browser,
    files: Rc<VecModel<FileEntry>>,
    send_actions: Vec<SendAction>,
    recv_actions: Vec<RecvAction>,
    setting_actions: Vec<SettingAction>,
    suggestions: Vec<String>,
    keys: Vec<code_entry::Key>,
    access: bool,
    downloads: PathBuf,
    server: ServerConfig,
    transfer: TransferView,
    cancel: Option<CancelToken>,
    last_notification: Option<Instant>,
    scan_busy: Arc<AtomicBool>,
    camera: CameraState,
    feedback: Feedback,
    ticks: u32,
}

thread_local! {
    static APP: RefCell<Option<Rc<RefCell<App>>>> = const { RefCell::new(None) };
}

/// Runs `f` with the app on the UI thread; for updates from other threads.
fn post(f: impl FnOnce(&mut App) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        let app = APP.with(|a| a.borrow().clone());
        if let Some(app) = app {
            f(&mut app.borrow_mut());
        }
    });
}

fn server_config() -> ServerConfig {
    let mut server = ServerConfig::default();
    if let Ok(url) = std::env::var("FLEXWORMHOLE_RENDEZVOUS") {
        server.rendezvous_url = url;
    }
    if let Ok(url) = std::env::var("FLEXWORMHOLE_TRANSIT") {
        server.transit_url = url;
    }
    server
}

fn strings(list: impl IntoIterator<Item = impl Into<SharedString>>) -> ModelRc<SharedString> {
    let v: Vec<SharedString> = list.into_iter().map(Into::into).collect();
    ModelRc::new(VecModel::from(v))
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

impl App {
    /// Creates the app state, wires the UI callbacks and starts the timer.
    /// Returns the timer, which must live as long as the UI.
    pub fn install(ui: &AppWindow) -> Timer {
        let files = Rc::new(VecModel::default());
        let mut nav = FocusNav::new();
        let regions = [
            (SIDEBAR, 3, Axis::Vertical),
            (FILES, 0, Axis::Vertical),
            (SEND_ACTIONS, 0, Axis::Horizontal),
            (ACCESS, 0, Axis::Horizontal),
            (CODE, 1, Axis::Horizontal),
            (SUGGEST, 0, Axis::Horizontal),
            (KEYS, 0, Axis::Custom),
            (RECV_ACTIONS, 0, Axis::Horizontal),
            (SETTINGS, 0, Axis::Vertical),
            (TRANSFER_ACTIONS, 0, Axis::Horizontal),
            (SCAN_ACTIONS, 0, Axis::Horizontal),
        ];
        for (expected, len, axis) in regions {
            let id = nav.add_region(len, axis);
            debug_assert_eq!(id, expected);
        }
        let downloads = platform::download_dir();
        let app = App {
            ui: ui.as_weak(),
            nav,
            page: Page::Send,
            return_page: Page::Send,
            narrow: ui.get_narrow(),
            browser: Browser::new(),
            files: files.clone(),
            send_actions: Vec::new(),
            recv_actions: Vec::new(),
            setting_actions: Vec::new(),
            suggestions: Vec::new(),
            keys: code_entry::keys(),
            access: platform::has_all_files_access(),
            downloads,
            server: server_config(),
            transfer: TransferView::default(),
            cancel: None,
            last_notification: None,
            scan_busy: Arc::new(AtomicBool::new(false)),
            camera: CameraState::Stopped,
            feedback: Feedback::new(),
            ticks: 0,
        };
        let app = Rc::new(RefCell::new(app));
        APP.with(|a| *a.borrow_mut() = Some(app.clone()));

        let data = ui.global::<Data>();
        data.set_version(format!("Version {}", flexwormhole_core::VERSION).into());
        data.set_files(files.into());
        let caps: Vec<KeyCap> = app
            .borrow()
            .keys
            .iter()
            .map(|k| KeyCap {
                label: k.label.into(),
                row: k.row as i32,
                x: k.x,
                width: k.width,
            })
            .collect();
        data.set_keys(ModelRc::new(VecModel::from(caps)));
        data.set_receive_dir(app.borrow().downloads.to_string_lossy().as_ref().into());
        data.set_scan_actions(strings(["Abbrechen"]));

        {
            let mut a = app.borrow_mut();
            let downloads = a.downloads.clone();
            a.browser.show_volumes(platform::volumes(), &downloads);
            a.refresh_files();
            a.refresh_send_actions();
            a.refresh_recv_actions();
            a.refresh_settings();
            a.refresh_access();
            a.set_page(Page::Send);
        }

        let with = |f: fn(&mut App)| {
            let app = app.clone();
            move || f(&mut app.borrow_mut())
        };
        let a = app.clone();
        ui.on_navigate(move |dir| {
            let dir = match dir {
                0 => Dir::Up,
                1 => Dir::Down,
                2 => Dir::Left,
                _ => Dir::Right,
            };
            a.borrow_mut().navigate(dir);
        });
        ui.on_activate(with(App::activate_focused));
        let a = app.clone();
        ui.on_back(move || a.borrow_mut().back());
        let a = app.clone();
        ui.global::<Nav>().on_clicked(move |region, index| {
            let mut app = a.borrow_mut();
            if app.nav.focus(region as usize, index as usize) {
                app.sync_focus();
                app.activate_focused();
            }
        });
        data.on_code_edited(with(App::code_edited));
        data.on_code_accepted(with(App::start_receive));
        let a = app.clone();
        data.on_code_focus(move |focused| {
            if focused {
                let mut app = a.borrow_mut();
                app.nav.focus(CODE, 0);
                app.sync_focus();
            }
        });
        let a = app.clone();
        data.on_code_exit(move |dir| {
            let mut app = a.borrow_mut();
            if let Some(ui) = app.ui.upgrade() {
                ui.invoke_focus_navigation();
            }
            match dir {
                0 => app.navigate(Dir::Up),
                1 => app.navigate(Dir::Down),
                _ => {}
            }
        });

        let timer = Timer::default();
        let a = app.clone();
        timer.start(TimerMode::Repeated, Duration::from_millis(100), move || {
            a.borrow_mut().tick();
        });
        timer
    }

    fn with_ui(&self, f: impl FnOnce(&AppWindow)) {
        if let Some(ui) = self.ui.upgrade() {
            f(&ui);
        }
    }

    fn toast(&mut self, msg: &str) {
        if let Some(ui) = self.ui.upgrade() {
            self.feedback.show(&ui, msg);
        }
    }

    fn set_status(&self, msg: &str) {
        self.with_ui(|ui| ui.global::<Data>().set_status(msg.into()));
    }

    // ---- Pages and focus ----

    fn set_page(&mut self, page: Page) {
        if self.page == Page::Scan && page != Page::Scan {
            platform::stop_camera();
            self.camera = CameraState::Stopped;
        }
        self.page = page;
        self.with_ui(|ui| ui.global::<Data>().set_page(page as i32));
        self.relink();
        let first = match page {
            Page::Send if self.access => FILES,
            Page::Send => ACCESS,
            Page::Receive => CODE,
            Page::Settings => SETTINGS,
            Page::Transfer => TRANSFER_ACTIONS,
            Page::Scan => SCAN_ACTIONS,
        };
        // Moving over the sidebar switches pages but keeps the focus there.
        if matches!(page, Page::Transfer | Page::Scan) || self.nav.focused().0 != SIDEBAR {
            self.nav.focus_region(first);
        }
        self.sync_focus();
    }

    /// Links the regions of the current page to match the layout on screen.
    /// Landscape: sidebar left of the page; portrait: a button row above.
    fn relink(&mut self) {
        let nav = &mut self.nav;
        nav.clear_links();
        let keys_len = if self.narrow { 0 } else { self.keys.len() };
        nav.set_len(KEYS, keys_len);
        nav.set_axis(
            SIDEBAR,
            if self.narrow {
                Axis::Horizontal
            } else {
                Axis::Vertical
            },
        );
        let to_page = if self.narrow { Dir::Down } else { Dir::Right };
        let column: &[RegionId] = match self.page {
            Page::Send => &[ACCESS, FILES, SEND_ACTIONS],
            Page::Receive => &[CODE, SUGGEST, KEYS, RECV_ACTIONS],
            Page::Settings => &[SETTINGS],
            Page::Transfer => &[TRANSFER_ACTIONS],
            Page::Scan => &[SCAN_ACTIONS],
        };
        for pair in column.windows(2) {
            nav.link(pair[0], Dir::Down, pair[1]);
        }
        if matches!(self.page, Page::Transfer | Page::Scan) {
            return;
        }
        // Into the page: its first non-empty region.
        if let Some(&first) = column.iter().find(|&&r| nav.len(r) > 0) {
            nav.link_one_way(SIDEBAR, to_page, first);
        }
        if self.narrow {
            // In portrait, Up from the top of the page goes to the tabs;
            // empty regions above pass it on.
            nav.link_one_way(column[0], Dir::Up, SIDEBAR);
        } else {
            for &r in column {
                nav.link_one_way(r, Dir::Left, SIDEBAR);
            }
        }
    }

    fn sync_focus(&self) {
        let (region, index) = self.nav.focused();
        self.with_ui(|ui| {
            let nav = ui.global::<Nav>();
            nav.set_region(region as i32);
            nav.set_index(index as i32);
        });
    }

    fn navigate(&mut self, dir: Dir) {
        let narrow = self.ui.upgrade().map(|ui| ui.get_narrow()).unwrap_or(false);
        if narrow != self.narrow {
            self.narrow = narrow;
            self.relink();
        }
        let before = self.nav.focused();
        let moved_in_keys = before.0 == KEYS
            && code_entry::move_key(&self.keys, before.1, dir)
                .is_some_and(|i| self.nav.focus(KEYS, i));
        if !moved_in_keys {
            self.nav.move_focus(dir);
        }
        let (region, index) = self.nav.focused();
        // The sidebar switches pages as the focus moves over it.
        if region == SIDEBAR && (region, index) != before {
            let page = [Page::Send, Page::Receive, Page::Settings][index.min(2)];
            if page != self.page {
                self.set_page(page);
            }
        }
        self.sync_focus();
    }

    fn back(&mut self) -> bool {
        match self.page {
            Page::Transfer => {
                if self.transfer.running {
                    self.toast("Zum Abbrechen „Abbrechen“ wählen");
                } else {
                    self.close_transfer();
                }
                return true;
            }
            Page::Scan => {
                self.set_page(self.return_page);
                return true;
            }
            _ => {}
        }
        let (region, _) = self.nav.focused();
        if self.page == Page::Send && region == FILES && self.browser.location.is_some() {
            self.go_up();
            return true;
        }
        if region == SIDEBAR {
            return false;
        }
        let ok = self.nav.focus_region(SIDEBAR);
        self.sync_focus();
        ok
    }

    fn activate_focused(&mut self) {
        let (region, index) = self.nav.focused();
        self.with_ui(|ui| self.feedback.flash(ui));
        match region {
            SIDEBAR => {
                let page = [Page::Send, Page::Receive, Page::Settings][index.min(2)];
                self.set_page(page);
                // OK on a tab enters the page.
                let dir = if self.narrow { Dir::Down } else { Dir::Right };
                self.nav.move_focus(dir);
                self.sync_focus();
            }
            FILES => self.activate_file(index),
            SEND_ACTIONS => {
                if let Some(&action) = self.send_actions.get(index) {
                    self.send_action(action);
                }
            }
            ACCESS if index == 0 => self.request_access(),
            ACCESS => self.open_app_info(),
            CODE => self.with_ui(|ui| {
                let data = ui.global::<Data>();
                data.set_code_focus_request(data.get_code_focus_request() + 1);
            }),
            SUGGEST => {
                if let Some(s) = self.suggestions.get(index).cloned() {
                    self.set_code(&code_entry::pick(&s));
                }
            }
            KEYS => {
                if let Some(key) = self.keys.get(index) {
                    let code = self.code();
                    self.set_code(&code_entry::press(&code, key.label));
                }
            }
            RECV_ACTIONS => {
                if let Some(&action) = self.recv_actions.get(index) {
                    self.recv_action(action);
                }
            }
            SETTINGS => {
                if let Some(&action) = self.setting_actions.get(index) {
                    self.setting_action(action);
                }
            }
            TRANSFER_ACTIONS => {
                if let Some(&action) = self.transfer.actions.get(index) {
                    self.transfer_action(action);
                }
            }
            SCAN_ACTIONS => self.set_page(self.return_page),
            _ => {}
        }
    }

    // ---- Send page ----

    fn refresh_files(&mut self) {
        let entries: Vec<FileEntry> = self
            .browser
            .entries
            .iter()
            .map(|e| FileEntry {
                name: e.name.as_str().into(),
                detail: e.detail.as_str().into(),
                kind: match e.kind {
                    Kind::Volume if e.path == self.downloads => 4,
                    Kind::Volume if self.browser.is_removable(&e.path) => 5,
                    Kind::Volume => 0,
                    Kind::Parent => 1,
                    Kind::Dir => 2,
                    Kind::File => 3,
                },
                selected: e.kind == Kind::File && self.browser.is_selected(&e.path),
            })
            .collect();
        self.nav.set_len(FILES, entries.len());
        self.files.set_vec(entries);
        let location = self.browser.location_label();
        self.with_ui(|ui| ui.global::<Data>().set_location(location.into()));
        self.relink();
    }

    fn refresh_send_actions(&mut self) {
        let n = self.browser.selected.len();
        let mut actions = vec![SendAction::SendSelected];
        let mut labels = vec![if n == 0 {
            "Senden".to_string()
        } else {
            format!("Senden ({n})")
        }];
        if n > 0 {
            actions.push(SendAction::ClearSelection);
            labels.push("Abwählen".into());
        }
        if self.browser.location.is_some() {
            actions.push(SendAction::SendFolder);
            labels.push("Ganzen Ordner".into());
        }
        actions.push(SendAction::SendClipboard);
        labels.push("Zwischenablage".into());
        self.send_actions = actions;
        self.nav.set_len(SEND_ACTIONS, labels.len());
        self.with_ui(|ui| ui.global::<Data>().set_send_actions(strings(labels)));
        self.sync_focus();
    }

    fn refresh_access(&mut self) {
        let missing = !self.access;
        let labels: &[&str] = if cfg!(target_os = "android") {
            &["Zugriff erlauben", "App-Info öffnen"]
        } else {
            &["Zugriff erlauben"]
        };
        self.nav
            .set_len(ACCESS, if missing { labels.len() } else { 0 });
        self.with_ui(|ui| {
            let data = ui.global::<Data>();
            data.set_access_missing(missing);
            data.set_access_actions(strings(labels.iter().copied()));
            data.set_access_hint(ACCESS_HINT.into());
        });
        self.relink();
    }

    fn request_access(&mut self) {
        match platform::request_all_files_access() {
            platform::AccessScreen::AllFilesAccess => {}
            platform::AccessScreen::AppInfo => self.toast(APP_INFO_HINT),
            platform::AccessScreen::None => {
                self.toast("Keine Einstellungsseite gefunden. Bleibt nur adb, siehe Hinweis.")
            }
        }
    }

    fn open_app_info(&mut self) {
        if platform::open_app_settings() {
            self.toast(APP_INFO_HINT);
        } else {
            self.toast("Die App-Info lässt sich nicht öffnen.");
        }
    }

    fn activate_file(&mut self, index: usize) {
        let Some(entry) = self.browser.entries.get(index).cloned() else {
            return;
        };
        match entry.kind {
            Kind::Volume | Kind::Dir => {
                if self.browser.open(&entry.path) {
                    self.refresh_files();
                    self.refresh_send_actions();
                    self.nav
                        .focus(FILES, if self.browser.entries.len() > 1 { 1 } else { 0 });
                    self.sync_focus();
                    self.set_status("");
                } else if let Some(e) = self.browser.error.clone() {
                    let hint = if self.access { "" } else { " Zugriff fehlt." };
                    self.toast(&format!("{e}{hint}"));
                }
            }
            Kind::Parent => self.go_up(),
            Kind::File => {
                self.browser.toggle(&entry.path);
                self.refresh_files();
                self.refresh_send_actions();
                let n = self.browser.selected.len();
                self.set_status(&format!("{n} Datei(en) ausgewählt"));
            }
        }
    }

    fn go_up(&mut self) {
        let left = self.browser.location.clone();
        let downloads = self.downloads.clone();
        if self.browser.up(&downloads) {
            self.refresh_files();
            self.refresh_send_actions();
            let index = left.and_then(|p| self.browser.index_of(&p)).unwrap_or(0);
            self.nav.focus(FILES, index);
            self.sync_focus();
        }
    }

    fn send_action(&mut self, action: SendAction) {
        match action {
            SendAction::ClearSelection => {
                self.browser.selected.clear();
                self.refresh_files();
                self.refresh_send_actions();
                self.nav.focus(SEND_ACTIONS, 0);
                self.sync_focus();
                self.set_status("Auswahl aufgehoben");
            }
            SendAction::SendSelected => {
                if self.browser.selected.is_empty() {
                    self.toast("Erst Dateien auswählen: OK auf einer Datei");
                    return;
                }
                let files: Vec<PathBuf> = self.browser.selected.iter().cloned().collect();
                self.start_send_files(files, true);
            }
            SendAction::SendFolder => {
                if let Some(dir) = self.browser.location.clone() {
                    self.start_send_files(vec![dir], false);
                }
            }
            SendAction::SendClipboard => {
                let text = self
                    .ui
                    .upgrade()
                    .map(|ui| ui.invoke_paste_text().to_string())
                    .unwrap_or_default();
                if text.is_empty() {
                    self.toast("Die Zwischenablage ist leer oder enthält keinen Text.");
                } else {
                    self.start_send_text(text);
                }
            }
        }
    }

    // ---- Receive page ----

    fn code(&self) -> String {
        self.ui
            .upgrade()
            .map(|ui| ui.global::<Data>().get_code().to_string())
            .unwrap_or_default()
    }

    fn set_code(&mut self, code: &str) {
        self.with_ui(|ui| ui.global::<Data>().set_code(code.into()));
        self.code_edited();
    }

    fn code_edited(&mut self) {
        let code = self.code();
        self.suggestions = code_entry::suggestions(&code);
        let words: Vec<&str> = self
            .suggestions
            .iter()
            .map(|s| code_entry::last_word(s))
            .collect();
        self.nav.set_len(SUGGEST, words.len());
        self.with_ui(|ui| ui.global::<Data>().set_suggestions(strings(words)));
        self.sync_focus();
    }

    fn refresh_recv_actions(&mut self) {
        let mut actions = vec![RecvAction::Receive, RecvAction::Paste];
        let mut labels = vec!["Empfangen", "Einfügen"];
        if platform::has_camera() {
            actions.push(RecvAction::Scan);
            labels.push("QR scannen");
        }
        actions.push(RecvAction::Clear);
        labels.push("Leeren");
        self.recv_actions = actions;
        self.nav.set_len(RECV_ACTIONS, labels.len());
        self.with_ui(|ui| ui.global::<Data>().set_recv_actions(strings(labels)));
    }

    fn recv_action(&mut self, action: RecvAction) {
        match action {
            RecvAction::Receive => self.start_receive(),
            RecvAction::Paste => {
                let text = self
                    .ui
                    .upgrade()
                    .map(|ui| ui.invoke_paste_text().to_string())
                    .unwrap_or_default();
                match parse_code(&text) {
                    Some(input) => {
                        self.set_code(&input.code);
                        self.toast("Code eingefügt");
                    }
                    None => self.toast("In der Zwischenablage ist kein Wormhole-Code."),
                }
            }
            RecvAction::Scan => self.start_scan(),
            RecvAction::Clear => self.set_code(""),
        }
    }

    fn start_receive(&mut self) {
        let code = self.code();
        let Some(input) = parse_code(&code) else {
            self.toast("Das ist kein vollständiger Code, z. B. 7-guitarist-revenge");
            return;
        };
        self.receive_code(input.code, input.rendezvous_url);
    }

    fn receive_code(&mut self, code: String, rendezvous: Option<String>) {
        let mut server = self.server.clone();
        if let Some(url) = rendezvous {
            server.rendezvous_url = url;
        }
        self.with_ui(|ui| ui.invoke_focus_navigation());
        self.begin_transfer(
            "Empfangen".into(),
            String::new(),
            false,
            false,
            Job::Receive { code, server },
        );
        self.transfer.detail = "Verbinde mit dem Sender …".into();
        self.show_transfer();
    }

    // ---- Settings page ----

    fn refresh_settings(&mut self) {
        let mut items = Vec::new();
        let mut actions = Vec::new();
        let mut add = |title: &str, detail: String, action| {
            items.push(SettingItem {
                title: title.into(),
                detail: detail.into(),
            });
            actions.push(action);
        };
        add(
            "Speicherzugriff",
            if self.access {
                "Erteilt: alle Dateien sind lesbar".into()
            } else {
                "Fehlt: OK öffnet die Einstellungen".into()
            },
            SettingAction::Access,
        );
        if cfg!(target_os = "android") {
            add(
                "App-Info öffnen",
                "Berechtigungen: Zugriff auf alle Dateien, Kamera, Benachrichtigungen".into(),
                SettingAction::AppSettings,
            );
        }
        add(
            "Empfangsordner",
            self.downloads.to_string_lossy().into_owned(),
            SettingAction::None,
        );
        add(
            "Server",
            format!(
                "{} · {}",
                self.server.rendezvous_url, self.server.transit_url
            ),
            SettingAction::None,
        );
        add(
            "Vollzugriff per adb",
            "adb shell appops set --uid io.github.fionapreroll.flexwormhole MANAGE_EXTERNAL_STORAGE allow".into(),
            SettingAction::None,
        );
        add(
            "Über Flexwormhole",
            format!(
                "Version {} · GPL-3.0 · github.com/FionaPreroll/flexwormhole",
                flexwormhole_core::VERSION
            ),
            SettingAction::None,
        );
        self.setting_actions = actions;
        self.nav.set_len(SETTINGS, items.len());
        self.with_ui(|ui| {
            ui.global::<Data>()
                .set_settings(ModelRc::new(VecModel::from(items)))
        });
    }

    fn setting_action(&mut self, action: SettingAction) {
        match action {
            SettingAction::Access => {
                if self.access {
                    self.toast("Der Zugriff ist bereits erteilt.");
                } else {
                    self.request_access();
                }
            }
            SettingAction::AppSettings => self.open_app_info(),
            SettingAction::None => {}
        }
    }

    // ---- Transfers ----

    fn start_send_files(&mut self, files: Vec<PathBuf>, from_selection: bool) {
        let name = match files.as_slice() {
            [one] => name_of(one),
            many => format!("{} Dateien", many.len()),
        };
        let size: u64 = files
            .iter()
            .filter_map(|f| std::fs::metadata(f).ok())
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .sum();
        let detail = if files.len() == 1 && files[0].is_dir() {
            format!("Ordner „{name}“ (wird als Zip gesendet)")
        } else if files.len() == 1 {
            format!("„{name}“, {}", format_size(size))
        } else {
            format!("{name}, {} (werden als Zip gesendet)", format_size(size))
        };
        self.begin_transfer(
            "Senden".into(),
            name,
            true,
            from_selection,
            Job::SendFiles(files),
        );
        self.transfer.detail = detail;
        self.show_transfer();
    }

    fn start_send_text(&mut self, text: String) {
        let preview: String = text.chars().take(2000).collect();
        let chars = text.chars().count();
        self.begin_transfer(
            "Text senden".into(),
            "Text".into(),
            true,
            false,
            Job::SendText(text),
        );
        self.transfer.detail = format!("Text aus der Zwischenablage, {chars} Zeichen");
        self.transfer.text = preview;
        self.show_transfer();
    }

    fn begin_transfer(
        &mut self,
        title: String,
        name: String,
        sending: bool,
        sent_selection: bool,
        job: Job,
    ) {
        if self.cancel.is_some() {
            self.toast("Es läuft schon eine Übertragung.");
            return;
        }
        self.transfer = TransferView {
            title,
            status: "Verbinde mit dem Server …".into(),
            progress: -1.0,
            running: true,
            actions: vec![TransferAction::Cancel],
            name,
            sending,
            sent_selection,
            ..Default::default()
        };
        if !matches!(self.page, Page::Transfer | Page::Scan) {
            self.return_page = self.page;
        }
        self.set_status("");
        let cancel = jobs::start(
            job,
            self.server.clone(),
            self.downloads.clone(),
            platform::cache_dir().join("outgoing"),
            |update| post(move |app| app.on_update(update)),
        );
        self.cancel = Some(cancel);
        let title = self.notification_title();
        platform::transfer_started(&title, "Verbinde …", -1);
        self.last_notification = Some(Instant::now());
    }

    fn notification_title(&self) -> String {
        if self.transfer.sending {
            format!("Sende {}", self.transfer.name)
        } else if self.transfer.name.is_empty() {
            "Empfange".into()
        } else {
            format!("Empfange {}", self.transfer.name)
        }
    }

    fn show_transfer(&mut self) {
        let t = &self.transfer;
        let actions: Vec<&str> = t
            .actions
            .iter()
            .map(|a| match a {
                TransferAction::Cancel => "Abbrechen",
                TransferAction::Done => "Fertig",
                TransferAction::Copy => "Kopieren",
                TransferAction::SaveText => "Als Datei speichern",
            })
            .collect();
        self.nav.set_len(TRANSFER_ACTIONS, actions.len());
        self.with_ui(|ui| {
            let d = ui.global::<Data>();
            d.set_t_title(t.title.as_str().into());
            d.set_t_code(t.code.as_str().into());
            d.set_t_qr(t.qr.clone().unwrap_or_default());
            d.set_t_detail(t.detail.as_str().into());
            d.set_t_status(t.status.as_str().into());
            d.set_t_progress(t.progress);
            d.set_t_text(t.text.as_str().into());
            d.set_t_failed(t.failed);
            d.set_t_actions(strings(actions));
        });
        if self.page != Page::Transfer {
            self.set_page(Page::Transfer);
        } else {
            self.sync_focus();
        }
    }

    fn on_update(&mut self, update: Update) {
        match update {
            Update::Event(event) => self.on_event(event),
            Update::Finished(result) => self.on_finished(result),
        }
        self.show_transfer();
    }

    fn on_event(&mut self, event: Event) {
        let t = &mut self.transfer;
        match event {
            Event::Zipping { done, total } => {
                t.status = format!(
                    "Packe Zip-Datei … {} von {}",
                    format_size(done),
                    format_size(total)
                );
                t.progress = if total > 0 {
                    done as f32 / total as f32
                } else {
                    -1.0
                };
            }
            Event::Connecting => t.status = "Verbinde mit dem Server …".into(),
            Event::Code(code) => {
                t.qr = qr::qr_image(&transfer_uri(&code, &self.server));
                t.code = code;
                t.status = "Warte auf den Empfänger …".into();
                t.progress = -1.0;
            }
            Event::Offer { name, size } => {
                t.detail = format!("„{name}“, {}", format_size(size));
                t.name = name;
            }
            Event::Connected(connection) => {
                t.status = match connection {
                    Connection::Direct(_) => "Direkt verbunden".into(),
                    Connection::Relay(_) => "Über den Relay-Server verbunden".into(),
                };
                t.started = Some(Instant::now());
            }
            Event::Progress { done, total } => {
                t.progress = if total > 0 {
                    done as f32 / total as f32
                } else {
                    0.0
                };
                let mut status = format!("{} von {}", format_size(done), format_size(total));
                if let Some(start) = t.started {
                    let secs = start.elapsed().as_secs_f64();
                    if secs > 1.0 {
                        status += &format!(" · {}/s", format_size((done as f64 / secs) as u64));
                    }
                }
                t.status = status;
            }
        }
        let now = Instant::now();
        if self
            .last_notification
            .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(1))
        {
            self.last_notification = Some(now);
            let percent = if self.transfer.progress >= 0.0 {
                (self.transfer.progress * 100.0) as i32
            } else {
                -1
            };
            let title = self.notification_title();
            platform::transfer_progress(&title, &self.transfer.status, percent);
        }
    }

    fn on_finished(&mut self, result: Result<Outcome, String>) {
        self.cancel = None;
        platform::transfer_finished();
        let t = &mut self.transfer;
        t.running = false;
        t.actions = vec![TransferAction::Done];
        match result {
            Ok(Outcome::Sent { .. }) => {
                t.status = "Gesendet.".into();
                t.progress = 1.0;
                if t.sent_selection {
                    self.browser.selected.clear();
                    self.refresh_files();
                    self.refresh_send_actions();
                }
            }
            Ok(Outcome::Received { path }) => {
                platform::scan_file(&path);
                let t = &mut self.transfer;
                t.status = format!("Gespeichert als {}", path.display());
                t.progress = 1.0;
                // Show the new file when the browser is in that folder.
                if self.browser.location.as_deref() == path.parent() {
                    let downloads = self.downloads.clone();
                    self.browser.refresh(&downloads);
                    self.refresh_files();
                }
            }
            Ok(Outcome::ReceivedText(text)) => {
                self.with_ui(|ui| ui.invoke_copy_text(text.as_str().into()));
                let t = &mut self.transfer;
                t.detail = format!("Text, {} Zeichen", text.chars().count());
                t.status = "Text empfangen und in die Zwischenablage kopiert.".into();
                t.progress = -1.0;
                t.text = text;
                t.actions = vec![
                    TransferAction::Done,
                    TransferAction::Copy,
                    TransferAction::SaveText,
                ];
            }
            Ok(Outcome::Cancelled) => {
                t.status = "Abgebrochen.".into();
                t.progress = -1.0;
            }
            Err(e) => {
                t.status = format!("Fehlgeschlagen: {e}");
                t.failed = true;
                t.progress = -1.0;
            }
        }
        self.nav.focus(TRANSFER_ACTIONS, 0);
    }

    fn transfer_action(&mut self, action: TransferAction) {
        match action {
            TransferAction::Cancel => {
                if let Some(cancel) = &self.cancel {
                    cancel.cancel();
                    self.transfer.status = "Breche ab …".into();
                    self.show_transfer();
                }
            }
            TransferAction::Done => self.close_transfer(),
            TransferAction::Copy => {
                let text = self.transfer.text.clone();
                self.with_ui(|ui| ui.invoke_copy_text(text.into()));
                self.toast("In die Zwischenablage kopiert");
            }
            TransferAction::SaveText => {
                let saved = free_path(&self.downloads, "Wormhole-Text.txt")
                    .ok_or_else(|| "kein freier Name".to_string())
                    .and_then(|path| {
                        std::fs::write(&path, &self.transfer.text)
                            .map(|_| path)
                            .map_err(|e| e.to_string())
                    });
                match saved {
                    Ok(path) => {
                        platform::scan_file(&path);
                        self.toast(&format!("Gespeichert als {}", path.display()));
                    }
                    Err(e) => self.toast(&format!("Speichern fehlgeschlagen: {e}")),
                }
            }
        }
    }

    fn close_transfer(&mut self) {
        let page = self.return_page;
        self.set_page(page);
    }

    // ---- Shared items, QR scanner, timers ----

    fn on_shared(&mut self, shared: Shared) {
        if self.cancel.is_some() {
            self.toast("Es läuft schon eine Übertragung; das Geteilte wird ignoriert.");
            return;
        }
        match shared {
            Shared::Busy => self.set_status("Geteilte Dateien werden vorbereitet …"),
            Shared::Text(text) => self.start_send_text(text),
            Shared::Code(link) => match parse_code(&link) {
                Some(input) => {
                    self.set_code(&input.code);
                    self.receive_code(input.code, input.rendezvous_url);
                }
                None => self.toast("Der Link enthält keinen gültigen Code."),
            },
            Shared::Files { files, error } => {
                if let Some(e) = error {
                    self.toast(&format!("Nicht alles ließ sich lesen: {e}"));
                }
                if !files.is_empty() {
                    self.set_status("");
                    self.start_send_files(files, false);
                }
            }
        }
    }

    fn start_scan(&mut self) {
        if !matches!(self.page, Page::Transfer | Page::Scan) {
            self.return_page = self.page;
        }
        self.camera = platform::start_camera();
        self.with_ui(|ui| {
            let d = ui.global::<Data>();
            d.set_scan_image(Image::default());
            d.set_scan_status("Kamera startet …".into());
        });
        self.nav.set_len(SCAN_ACTIONS, 1);
        self.set_page(Page::Scan);
    }

    fn scan_tick(&mut self) {
        let state = platform::camera_state();
        if state != self.camera {
            self.camera = state;
            let msg = match state {
                CameraState::Running => "Kamera auf den QR-Code des anderen Geräts richten.",
                CameraState::Waiting => "Warte auf die Kamera-Berechtigung …",
                CameraState::Denied => {
                    "Keine Kamera-Berechtigung. Sie lässt sich in den App-Einstellungen erteilen."
                }
                CameraState::Failed => "Die Kamera lässt sich nicht öffnen.",
                CameraState::Stopped => "Kamera aus.",
            };
            self.with_ui(|ui| ui.global::<Data>().set_scan_status(msg.into()));
        }
        let Some(frame) = platform::take_camera_frame() else {
            return;
        };
        let preview = qr::preview(&frame, 480);
        self.with_ui(|ui| {
            ui.global::<Data>()
                .set_scan_image(Image::from_rgb8(preview))
        });
        if self.scan_busy.swap(true, Ordering::AcqRel) {
            return;
        }
        let busy = self.scan_busy.clone();
        std::thread::spawn(move || {
            let found = qr::decode(&frame);
            busy.store(false, Ordering::Release);
            if let Some(text) = found {
                post(move |app| app.on_scanned(text));
            }
        });
    }

    fn on_scanned(&mut self, text: String) {
        if self.page != Page::Scan {
            return;
        }
        match parse_code(&text) {
            Some(input) => {
                platform::stop_camera();
                self.set_code(&input.code);
                self.receive_code(input.code, input.rendezvous_url);
            }
            None => self.with_ui(|ui| {
                ui.global::<Data>()
                    .set_scan_status(format!("Kein Wormhole-Code: {text}").into())
            }),
        }
    }

    fn tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        if self.page == Page::Scan {
            self.scan_tick();
        }
        if self.ticks.is_multiple_of(3)
            && let Some(shared) = platform::take_shared()
        {
            self.on_shared(shared);
        }
        if self.ticks.is_multiple_of(10) {
            let access = platform::has_all_files_access();
            if access != self.access {
                self.access = access;
                self.refresh_access();
                self.refresh_settings();
                let downloads = self.downloads.clone();
                self.browser.show_volumes(platform::volumes(), &downloads);
                self.refresh_files();
                if self.page == Page::Send && self.nav.focused().0 == ACCESS {
                    self.nav.focus_region(FILES);
                }
                self.sync_focus();
            }
        }
        #[cfg(target_os = "android")]
        {
            let code =
                i_slint_backend_android_activity::LAST_UNMAPPED_KEY.swap(0, Ordering::Relaxed);
            if code != 0 {
                self.toast(&format!("Taste ohne Funktion (Android-Keycode {code})"));
            }
        }
    }
}

/// Visible response to OK, A or a tap: the focused item flashes, and
/// messages show over the UI for a few seconds.
struct Feedback {
    flash: Timer,
    toast: Timer,
}

impl Feedback {
    fn new() -> Self {
        Self {
            flash: Timer::default(),
            toast: Timer::default(),
        }
    }

    fn flash(&self, ui: &AppWindow) {
        ui.global::<Nav>().set_pressed(true);
        let weak = ui.as_weak();
        self.flash.start(
            TimerMode::SingleShot,
            Duration::from_millis(180),
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.global::<Nav>().set_pressed(false);
                }
            },
        );
    }

    fn show(&self, ui: &AppWindow, msg: &str) {
        ui.global::<Data>().set_toast(msg.into());
        let weak = ui.as_weak();
        self.toast.start(
            TimerMode::SingleShot,
            Duration::from_millis(3500),
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.global::<Data>().set_toast(SharedString::new());
                }
            },
        );
    }
}
