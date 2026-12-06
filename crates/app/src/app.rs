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
use crate::i18n::{self, Lang, LongText};
use crate::jobs::{self, Job, Update};
use crate::nav::{Axis, Dir, FocusNav, RegionId};
use crate::platform::{self, CameraState, Shared};
use crate::qr;
use crate::settings::{self, Settings};
use crate::tr;
#[cfg(feature = "self-update")]
use crate::update;
use crate::{AppWindow, Data, FileEntry, KeyCap, Nav, SettingRow};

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
const SUB_ACTIONS: RegionId = 11;

const REPO_URL: &str = "https://github.com/FionaPreroll/flexwormhole";
const LICENSE_TEXT: &str = include_str!("../../../LICENSE");
const NOTICE_TEXT: &str = include_str!("../../../NOTICE");
const LIBRARIES_TEXT: &str = include_str!("../licenses.txt");
fn access_hint() -> &'static str {
    tr!(
        "If “Allow access” does not work (some TV boxes): “Open app info”, then allow “All files access” under Permissions. Or with adb: adb shell appops set --uid io.github.fionapreroll.flexwormhole MANAGE_EXTERNAL_STORAGE allow"
    )
}

fn app_info_hint() -> &'static str {
    tr!("App info opened: allow “All files access” under Permissions.")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Send = 0,
    Receive = 1,
    Settings = 2,
    Transfer = 3,
    Scan = 4,
    /// Long text: help, licences, privacy, the project address.
    Text = 5,
    /// Entering a server address.
    Edit = 6,
    /// Choosing the folder for received files.
    Folder = 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SendAction {
    ClearSelection,
    SendFolder,
    SendClipboard,
    SendClipboardFile,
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
    Language,
    ReceiveDir,
    CopyText,
    CustomServer,
    EditRendezvous,
    EditTransit,
    ResetServer,
    Access,
    AppSettings,
    AdbHelp,
    ProjectPage,
    License,
    Libraries,
    Privacy,
    #[cfg(feature = "self-update")]
    UpdateEnabled,
    #[cfg(feature = "self-update")]
    UpdateChannel,
    #[cfg(feature = "self-update")]
    UpdateCheck,
    #[cfg(feature = "self-update")]
    UpdateInstall,
}

/// Buttons under the sub-pages of the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SubAction {
    Close,
    PrevPage,
    NextPage,
    ApplyEdit,
    ClearEdit,
    DefaultEdit,
    ChooseFolder,
    DefaultFolder,
    #[cfg(feature = "self-update")]
    EnableUpdates,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditTarget {
    Rendezvous,
    Transit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TransferAction {
    Cancel,
    Done,
    Copy,
    SaveText,
}

/// What the updater found and is doing.
#[cfg(feature = "self-update")]
#[derive(Default)]
struct UpdateState {
    found: Option<update::Release>,
    busy: bool,
    /// Result of the last check, shown under "Jetzt nach Updates suchen".
    message: String,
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
    succeeded: bool,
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
    sub_actions: Vec<SubAction>,
    edit_target: Option<EditTarget>,
    /// Long texts are shown in pages, so that a TV box renders them fast.
    text_title: String,
    text_pages: Vec<String>,
    text_page: usize,
    /// The send page's browser while the folder choice uses its own.
    saved_browser: Option<Browser>,
    settings: Settings,
    settings_path: PathBuf,
    /// Server addresses come from environment variables (desktop testing).
    server_from_env: bool,
    /// Of the installed APK (on the desktop, the crate's version and 0).
    version_name: String,
    version_code: i64,
    #[cfg(feature = "self-update")]
    updates: UpdateState,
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

/// The language the settings ask for: a fixed one, or the system's.
fn language_of(settings: &Settings) -> Lang {
    match settings.language.as_str() {
        "system" | "" => Lang::from_locale(&platform::system_language()),
        code => Lang::from_locale(code),
    }
}

/// The servers to use: environment variables (for testing) win over the
/// settings. The flag says whether they did.
fn server_config(settings: &Settings) -> (ServerConfig, bool) {
    let mut server = settings.server();
    let mut from_env = false;
    if let Ok(url) = std::env::var("FLEXWORMHOLE_RENDEZVOUS") {
        server.rendezvous_url = url;
        from_env = true;
    }
    if let Ok(url) = std::env::var("FLEXWORMHOLE_TRANSIT") {
        server.transit_url = url;
        from_env = true;
    }
    (server, from_env)
}

fn strings(list: impl IntoIterator<Item = impl Into<SharedString>>) -> ModelRc<SharedString> {
    let v: Vec<SharedString> = list.into_iter().map(Into::into).collect();
    ModelRc::new(VecModel::from(v))
}

/// Characters per page of a long text.
const TEXT_PAGE_CHARS: usize = 6000;

/// Splits a long text into pages at line breaks.
fn paginate(text: &str, max: usize) -> Vec<String> {
    let mut pages = Vec::new();
    let mut page = String::new();
    for line in text.split_inclusive('\n') {
        if !page.is_empty() && page.len() + line.len() > max {
            pages.push(std::mem::take(&mut page));
        }
        page.push_str(line);
    }
    if !page.trim().is_empty() || pages.is_empty() {
        pages.push(page);
    }
    pages
}

/// Builds the rows of the settings page and the action behind each
/// focusable one.
#[derive(Default)]
struct Rows {
    rows: Vec<SettingRow>,
    actions: Vec<SettingAction>,
}

impl Rows {
    fn heading(&mut self, title: &str) {
        let first = self.rows.is_empty();
        self.rows.push(SettingRow {
            kind: 0,
            title: title.into(),
            on: first,
            idx: -1,
            ..Default::default()
        });
    }

    fn hint(&mut self, text: &str) {
        self.rows.push(SettingRow {
            kind: 3,
            title: text.into(),
            idx: -1,
            ..Default::default()
        });
    }

    fn push(&mut self, action: SettingAction, kind: i32, title: &str, value: &str, on: bool) {
        self.rows.push(SettingRow {
            kind,
            title: title.into(),
            value: value.into(),
            on,
            idx: self.actions.len() as i32,
        });
        self.actions.push(action);
    }

    fn action(&mut self, action: SettingAction, title: &str, value: &str) {
        self.push(action, 1, title, value, false);
    }

    fn switch(&mut self, action: SettingAction, title: &str, value: &str, on: bool) {
        self.push(action, 2, title, value, on);
    }
}

/// How the buttons under the file list are laid out (ButtonGrid in
/// ui/app.slint): two columns in portrait; in landscape one row, or rows of
/// three when there are more than four.
fn send_actions_axis(narrow: bool, len: usize) -> Axis {
    if narrow {
        Axis::Grid(2)
    } else if len > 4 {
        Axis::Grid(3)
    } else {
        Axis::Horizontal
    }
}

/// Writes text to a new file in the cache, named after the current time
/// (UTC), so that the receiver does not meet a name it already has.
fn write_clipboard_file(text: &str) -> std::io::Result<PathBuf> {
    let dir = platform::cache_dir().join("clipboard");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("clipboard-{}.txt", timestamp(secs)));
    std::fs::write(&path, text)?;
    Ok(path)
}

/// "20261206-093012" for a time in seconds since 1970 (UTC).
fn timestamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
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
            (SUB_ACTIONS, 0, Axis::Horizontal),
        ];
        for (expected, len, axis) in regions {
            let id = nav.add_region(len, axis);
            debug_assert_eq!(id, expected);
        }
        let downloads = platform::download_dir();
        let settings_path = platform::config_dir().join("settings.json");
        let settings = Settings::load(&settings_path);
        i18n::set_language(language_of(&settings));
        let (server, server_from_env) = server_config(&settings);
        let (version_name, version_code) =
            platform::app_version().unwrap_or_else(|| (flexwormhole_core::VERSION.to_string(), 0));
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
            sub_actions: Vec::new(),
            edit_target: None,
            text_title: String::new(),
            text_pages: Vec::new(),
            text_page: 0,
            saved_browser: None,
            settings,
            settings_path,
            server_from_env,
            version_name,
            version_code,
            #[cfg(feature = "self-update")]
            updates: UpdateState::default(),
            suggestions: Vec::new(),
            keys: code_entry::keys(),
            access: platform::has_all_files_access(),
            downloads,
            server,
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
        let version = app.borrow().version_name.clone();
        data.set_version(tr!("Version {}", version).into());
        data.set_files(files.into());
        app.borrow().show_keys();
        let receive_dir = app.borrow().receive_dir();
        data.set_receive_dir(receive_dir.to_string_lossy().as_ref().into());
        data.set_scan_actions(strings([tr!("Cancel")]));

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
            #[cfg(feature = "self-update")]
            a.auto_check_update();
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
        data.on_edit_accepted(with(App::apply_edit));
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
        // The address page has its own keyboard layout.
        let url_keys = page == Page::Edit;
        if url_keys != (self.page == Page::Edit) {
            self.keys = if url_keys {
                code_entry::url_keys()
            } else {
                code_entry::keys()
            };
            self.show_keys();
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
            Page::Text => SUB_ACTIONS,
            Page::Edit if self.narrow => CODE,
            Page::Edit => KEYS,
            Page::Folder => FILES,
        };
        // Moving over the sidebar switches pages but keeps the focus there.
        if self.is_full_screen() || self.nav.focused().0 != SIDEBAR {
            self.nav.focus_region(first);
        }
        self.sync_focus();
    }

    /// Pages without the sidebar.
    fn is_full_screen(&self) -> bool {
        !matches!(self.page, Page::Send | Page::Receive | Page::Settings)
    }

    fn show_keys(&self) {
        let caps: Vec<KeyCap> = self
            .keys
            .iter()
            .map(|k| KeyCap {
                label: k.label.into(),
                row: k.row as i32,
                x: k.x,
                width: k.width,
            })
            .collect();
        self.with_ui(|ui| {
            ui.global::<Data>()
                .set_keys(ModelRc::new(VecModel::from(caps)))
        });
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
        // Portrait shows these buttons in two columns; see also
        // send_actions_axis().
        let buttons = if self.narrow {
            Axis::Grid(2)
        } else {
            Axis::Horizontal
        };
        let send_axis = send_actions_axis(self.narrow, self.send_actions.len());
        nav.set_axis(SEND_ACTIONS, send_axis);
        nav.set_axis(RECV_ACTIONS, buttons);
        let to_page = if self.narrow { Dir::Down } else { Dir::Right };
        let column: &[RegionId] = match self.page {
            Page::Send => &[ACCESS, FILES, SEND_ACTIONS],
            Page::Receive => &[CODE, SUGGEST, KEYS, RECV_ACTIONS],
            Page::Settings => &[SETTINGS],
            Page::Transfer => &[TRANSFER_ACTIONS],
            Page::Scan => &[SCAN_ACTIONS],
            Page::Text => &[SUB_ACTIONS],
            Page::Edit => &[CODE, KEYS, SUB_ACTIONS],
            Page::Folder => &[FILES, SUB_ACTIONS],
        };
        for pair in column.windows(2) {
            nav.link(pair[0], Dir::Down, pair[1]);
        }
        if !matches!(self.page, Page::Send | Page::Receive | Page::Settings) {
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
        if self.page == Page::Text && matches!(dir, Dir::Up | Dir::Down) {
            self.with_ui(|ui| {
                let data = ui.global::<Data>();
                data.set_sub_scroll_dir(if dir == Dir::Up { -1 } else { 1 });
                data.set_sub_scroll_request(data.get_sub_scroll_request() + 1);
            });
            return;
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
                    self.toast(tr!("To stop, choose “Cancel”"));
                } else {
                    self.close_transfer();
                }
                return true;
            }
            Page::Scan => {
                self.set_page(self.return_page);
                return true;
            }
            Page::Text | Page::Edit => {
                self.close_sub();
                return true;
            }
            Page::Folder => {
                if self.nav.focused().0 == FILES && self.browser.location.is_some() {
                    self.go_up();
                } else {
                    self.close_sub();
                }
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
            KEYS if self.page == Page::Edit => {
                if let Some(key) = self.keys.get(index) {
                    let text = self.edit_text();
                    let text = code_entry::press_plain(&text, key.label);
                    self.with_ui(|ui| ui.global::<Data>().set_edit_text(text.into()));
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
            SUB_ACTIONS => {
                if let Some(&action) = self.sub_actions.get(index) {
                    self.sub_action(action);
                }
            }
            _ => {}
        }
    }

    // ---- Send page ----

    fn refresh_files(&mut self) {
        let picking = self.saved_browser.is_some();
        let entries: Vec<FileEntry> = self
            .browser
            .entries
            .iter()
            .filter(|e| !(picking && e.kind == Kind::File))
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
        let mut actions = Vec::new();
        let mut labels: Vec<String> = Vec::new();
        // Without a selection there is nothing to send, so no button.
        if n > 0 {
            actions.push(SendAction::SendSelected);
            labels.push(if n == 1 {
                tr!("Send 1 file").into()
            } else {
                tr!("Send {} files", n)
            });
            actions.push(SendAction::ClearSelection);
            labels.push(tr!("Deselect").into());
        }
        if self.browser.location.is_some() {
            actions.push(SendAction::SendFolder);
            labels.push(tr!("Whole folder").into());
        }
        actions.push(SendAction::SendClipboard);
        labels.push(tr!("Clipboard").into());
        // As a file, text arrives byte for byte: the wormhole command line
        // tool prints received text with escapes (\n) instead.
        actions.push(SendAction::SendClipboardFile);
        labels.push(tr!("Clipboard as file").into());
        self.send_actions = actions;
        self.nav.set_len(SEND_ACTIONS, labels.len());
        self.nav
            .set_axis(SEND_ACTIONS, send_actions_axis(self.narrow, labels.len()));
        self.with_ui(|ui| ui.global::<Data>().set_send_actions(strings(labels)));
        self.sync_focus();
    }

    fn refresh_access(&mut self) {
        let missing = !self.access;
        let mut labels = vec![tr!("Allow access")];
        if cfg!(target_os = "android") {
            labels.push(tr!("Open app info"));
        }
        self.nav
            .set_len(ACCESS, if missing { labels.len() } else { 0 });
        self.with_ui(|ui| {
            let data = ui.global::<Data>();
            data.set_access_missing(missing);
            data.set_access_actions(strings(labels.iter().copied()));
            data.set_access_hint(access_hint().into());
        });
        self.relink();
    }

    fn request_access(&mut self) {
        match platform::request_all_files_access() {
            platform::AccessScreen::AllFilesAccess => {}
            platform::AccessScreen::AppInfo => self.toast(app_info_hint()),
            platform::AccessScreen::None => self.toast(tr!(
                "No settings screen found. Only adb is left, see the hint."
            )),
        }
    }

    fn open_app_info(&mut self) {
        if platform::open_app_settings() {
            self.toast(app_info_hint());
        } else {
            self.toast(tr!("Cannot open the app info."));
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
                    self.refresh_folder_actions();
                    self.nav
                        .focus(FILES, if self.browser.entries.len() > 1 { 1 } else { 0 });
                    self.sync_focus();
                    self.set_status("");
                } else if let Some(e) = self.browser.error.clone() {
                    let hint = if self.access {
                        ""
                    } else {
                        tr!("Access is missing.")
                    };
                    self.toast(format!("{e} {hint}").trim_end());
                }
            }
            Kind::Parent => self.go_up(),
            Kind::File if self.saved_browser.is_some() => {}
            Kind::File => {
                self.browser.toggle(&entry.path);
                self.refresh_files();
                self.refresh_send_actions();
            }
        }
    }

    fn go_up(&mut self) {
        let left = self.browser.location.clone();
        let downloads = self.downloads.clone();
        if self.browser.up(&downloads) {
            self.refresh_files();
            self.refresh_send_actions();
            self.refresh_folder_actions();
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
            }
            SendAction::SendSelected => {
                if self.browser.selected.is_empty() {
                    self.toast(tr!("Select files first: OK on a file"));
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
            SendAction::SendClipboard | SendAction::SendClipboardFile => {
                let text = self
                    .ui
                    .upgrade()
                    .map(|ui| ui.invoke_paste_text().to_string())
                    .unwrap_or_default();
                if text.is_empty() {
                    self.toast(tr!("The clipboard is empty or holds no text."));
                } else if action == SendAction::SendClipboard {
                    self.start_send_text(text);
                } else {
                    match write_clipboard_file(&text) {
                        Ok(path) => self.start_send_files(vec![path], false),
                        Err(e) => self.toast(&tr!("Saving failed: {}", e)),
                    }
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
        // Portrait has room for three suggestion buttons.
        let narrow = self.ui.upgrade().is_some_and(|ui| ui.get_narrow());
        if narrow {
            self.suggestions.truncate(3);
        }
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
        let mut labels = vec![tr!("Receive"), tr!("Paste")];
        if platform::has_camera() {
            actions.push(RecvAction::Scan);
            labels.push(tr!("Scan QR"));
        }
        actions.push(RecvAction::Clear);
        labels.push(tr!("Clear"));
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
                        self.toast(tr!("Code pasted"));
                    }
                    None => self.toast(tr!("There is no wormhole code in the clipboard.")),
                }
            }
            RecvAction::Scan => self.start_scan(),
            RecvAction::Clear => self.set_code(""),
        }
    }

    fn start_receive(&mut self) {
        let code = self.code();
        let Some(input) = parse_code(&code) else {
            self.toast(tr!("That is not a complete code, e.g. 7-guitarist-revenge"));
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
            tr!("Receive").into(),
            String::new(),
            false,
            false,
            Job::Receive { code, server },
        );
        self.transfer.detail = tr!("Connecting to the sender …").into();
        self.show_transfer();
    }

    // ---- Settings page ----

    fn receive_dir(&self) -> PathBuf {
        self.settings
            .receive_dir
            .clone()
            .unwrap_or_else(|| self.downloads.clone())
    }

    fn save_settings(&mut self) {
        if let Err(e) = self.settings.save(&self.settings_path) {
            self.toast(&tr!("Settings not saved: {}", e));
        }
    }

    fn refresh_settings(&mut self) {
        let mut r = Rows::default();

        r.heading(tr!("Language"));
        let lang = i18n::language();
        let value = if self.settings.language == "system" {
            tr!("System ({})", lang.name())
        } else {
            lang.name().to_string()
        };
        // In both languages, so that it can be found in either.
        r.action(SettingAction::Language, "Sprache · Language", &value);

        r.heading(tr!("Receive"));
        r.action(
            SettingAction::ReceiveDir,
            tr!("Receive folder"),
            &self.receive_dir().to_string_lossy(),
        );
        r.switch(
            SettingAction::CopyText,
            tr!("Copy received text to the clipboard"),
            "",
            self.settings.copy_text,
        );

        r.heading(tr!("Connection"));
        r.switch(
            SettingAction::CustomServer,
            tr!("Use own servers"),
            if self.settings.custom_server {
                ""
            } else {
                tr!("Off: the public servers of the magic-wormhole project")
            },
            self.settings.custom_server,
        );
        if self.settings.custom_server {
            r.action(
                SettingAction::EditRendezvous,
                tr!("Rendezvous server"),
                &self.settings.rendezvous_url,
            );
            r.action(
                SettingAction::EditTransit,
                tr!("Relay server (transit)"),
                &self.settings.transit_url,
            );
            r.action(
                SettingAction::ResetServer,
                tr!("Reset to the public servers"),
                "",
            );
        }
        if self.server_from_env {
            r.hint(&tr!(
                "Environment variables set the servers: {} and {}",
                self.server.rendezvous_url,
                self.server.transit_url
            ));
        }
        r.hint(tr!("Both devices must use the same rendezvous server."));

        r.heading(tr!("Storage access"));
        r.hint(if self.access {
            tr!("Granted: Flexwormhole can read all files and save to any folder.")
        } else {
            tr!("Missing: without all files access the file browser shows little. Sending from the share menu of other apps still works.")
        });
        if !self.access {
            r.action(
                SettingAction::Access,
                tr!("Allow access"),
                tr!("Opens the system screen, or else the app info"),
            );
        }
        if cfg!(target_os = "android") {
            r.action(
                SettingAction::AppSettings,
                tr!("Open app info"),
                tr!("Permissions: all files access, camera, notifications"),
            );
        }
        r.action(
            SettingAction::AdbHelp,
            tr!("Help: access without a settings screen"),
            tr!("Through the app info or with adb"),
        );

        #[cfg(feature = "self-update")]
        self.update_rows(&mut r);

        r.heading(tr!("About Flexwormhole"));
        let build = if self.version_code > 0 {
            format!(" ({})", tr!("build {}", self.version_code))
        } else {
            String::new()
        };
        r.hint(&tr!(
            "Version {}{}. Free software under the GPL-3.0.",
            self.version_name,
            build
        ));
        r.action(
            SettingAction::ProjectPage,
            tr!("Project page"),
            "github.com/FionaPreroll/flexwormhole",
        );
        r.action(SettingAction::Privacy, tr!("Privacy"), "");
        r.action(SettingAction::License, tr!("Licence"), "GPL-3.0-only");
        r.action(
            SettingAction::Libraries,
            tr!("Libraries used"),
            tr!("Licences of the built-in Rust libraries"),
        );

        self.nav.set_len(SETTINGS, r.actions.len());
        self.setting_actions = r.actions;
        let rows = r.rows;
        self.with_ui(|ui| {
            ui.global::<Data>()
                .set_settings(ModelRc::new(VecModel::from(rows)))
        });
        self.sync_focus();
    }

    fn setting_action(&mut self, action: SettingAction) {
        match action {
            SettingAction::Language => {
                // System, then each language in turn.
                self.settings.language = match self.settings.language.as_str() {
                    "system" | "" => "en",
                    "en" => "de",
                    _ => "system",
                }
                .into();
                self.save_settings();
                i18n::set_language(language_of(&self.settings));
                self.retranslate();
            }
            SettingAction::ReceiveDir => self.open_folder_choice(),
            SettingAction::CopyText => {
                self.settings.copy_text = !self.settings.copy_text;
                self.save_settings();
                self.refresh_settings();
            }
            SettingAction::CustomServer => {
                self.settings.custom_server = !self.settings.custom_server;
                self.apply_server();
            }
            SettingAction::EditRendezvous => self.open_edit(EditTarget::Rendezvous),
            SettingAction::EditTransit => self.open_edit(EditTarget::Transit),
            SettingAction::ResetServer => {
                let default = Settings::default();
                self.settings.custom_server = false;
                self.settings.rendezvous_url = default.rendezvous_url;
                self.settings.transit_url = default.transit_url;
                self.apply_server();
                self.nav.focus(SETTINGS, 2);
                self.sync_focus();
                self.toast(tr!("Public servers set"));
            }
            SettingAction::Access => {
                if self.access {
                    self.toast(tr!("Access is already granted."));
                } else {
                    self.request_access();
                }
            }
            SettingAction::AppSettings => self.open_app_info(),
            SettingAction::AdbHelp => {
                self.open_text(
                    tr!("All files access"),
                    i18n::long_text(LongText::AdbHelp).into(),
                    None,
                )
            }
            SettingAction::ProjectPage => {
                if platform::open_url(REPO_URL) {
                    self.toast(tr!("Project page opened in the browser"));
                } else {
                    self.open_text(
                        tr!("Project page"),
                        tr!(
                            "No browser found. The address is\n\n{}\n\nA phone can open it with the QR code.",
                            REPO_URL
                        ),
                        Some(REPO_URL),
                    );
                }
            }
            SettingAction::Privacy => self.open_text(
                tr!("Privacy"),
                i18n::long_text(LongText::Privacy).into(),
                None,
            ),
            SettingAction::License => self.open_text(
                tr!("Licence"),
                format!(
                    "{}\n\n{NOTICE_TEXT}\n\n{LICENSE_TEXT}",
                    tr!(
                        "Flexwormhole is free software: you may use, share and change it under the terms of the GNU General Public License, version 3. It comes without any warranty.\n\nSource code: {}\nVersion {}",
                        REPO_URL,
                        self.version_name
                    )
                ),
                None,
            ),
            SettingAction::Libraries => {
                self.open_text(tr!("Libraries used"), LIBRARIES_TEXT.into(), None)
            }
            #[cfg(feature = "self-update")]
            SettingAction::UpdateEnabled => {
                if self.settings.update_enabled {
                    self.settings.update_enabled = false;
                    self.save_settings();
                    self.refresh_settings();
                } else {
                    self.open_update_consent();
                }
            }
            #[cfg(feature = "self-update")]
            SettingAction::UpdateChannel => {
                let next = match update::Channel::from_setting(&self.settings.update_channel) {
                    update::Channel::Stable => update::Channel::Snapshot,
                    update::Channel::Snapshot => update::Channel::Stable,
                };
                self.settings.update_channel = next.setting().into();
                self.updates.found = None;
                self.updates.message.clear();
                self.save_settings();
                self.refresh_settings();
            }
            #[cfg(feature = "self-update")]
            SettingAction::UpdateCheck => self.check_update(true),
            #[cfg(feature = "self-update")]
            SettingAction::UpdateInstall => self.download_update(),
        }
    }

    /// Shows the texts set from Rust again, after a change of language. The
    /// Slint texts follow by themselves.
    fn retranslate(&mut self) {
        let version = self.version_name.clone();
        let downloads = self.downloads.clone();
        self.browser.set_volumes(platform::volumes(), &downloads);
        self.refresh_files();
        self.refresh_send_actions();
        self.refresh_recv_actions();
        self.refresh_access();
        #[cfg(feature = "self-update")]
        self.updates.message.clear();
        self.refresh_settings();
        self.with_ui(|ui| {
            let data = ui.global::<Data>();
            data.set_version(tr!("Version {}", version).into());
            data.set_scan_actions(strings([tr!("Cancel")]));
        });
        self.set_status("");
    }

    /// Uses the servers from the settings (unless environment variables
    /// override them) and shows the change.
    fn apply_server(&mut self) {
        self.save_settings();
        let (server, from_env) = server_config(&self.settings);
        self.server = server;
        self.server_from_env = from_env;
        self.refresh_settings();
    }

    // ---- Sub-pages of the settings ----

    fn set_sub(&mut self, title: &str, text: &str, actions: Vec<(SubAction, &str)>) {
        let labels: Vec<&str> = actions.iter().map(|&(_, l)| l).collect();
        self.sub_actions = actions.iter().map(|&(a, _)| a).collect();
        self.nav.set_len(SUB_ACTIONS, labels.len());
        self.with_ui(|ui| {
            let data = ui.global::<Data>();
            data.set_sub_title(title.into());
            data.set_sub_text(text.into());
            data.set_sub_actions(strings(labels));
            data.set_sub_has_qr(false);
        });
    }

    fn open_text(&mut self, title: &str, text: String, qr_text: Option<&str>) {
        self.text_title = title.into();
        self.text_pages = paginate(&text, TEXT_PAGE_CHARS);
        self.show_text_page(0);
        if let Some(image) = qr_text.and_then(qr::qr_image) {
            self.with_ui(|ui| {
                let data = ui.global::<Data>();
                data.set_sub_qr(image);
                data.set_sub_has_qr(true);
            });
        }
        self.nav.focus(SUB_ACTIONS, 0);
        self.set_page(Page::Text);
    }

    fn show_text_page(&mut self, page: usize) {
        let n = self.text_pages.len();
        let page = page.min(n.saturating_sub(1));
        self.text_page = page;
        let title = if n > 1 {
            tr!("{} (page {} of {})", self.text_title, page + 1, n)
        } else {
            self.text_title.clone()
        };
        let mut actions = Vec::new();
        if page + 1 < n {
            actions.push((SubAction::NextPage, tr!("Next page")));
        }
        if page > 0 {
            actions.push((SubAction::PrevPage, tr!("Previous page")));
        }
        actions.push((SubAction::Close, tr!("Close")));
        let text = self.text_pages.get(page).cloned().unwrap_or_default();
        self.set_sub(&title, &text, actions);
        self.sync_focus();
    }

    fn open_edit(&mut self, target: EditTarget) {
        let (title, hint, value) = match target {
            EditTarget::Rendezvous => (
                tr!("Rendezvous server"),
                tr!(
                    "Brings sender and receiver together. Address with ws:// or wss://, e.g. ws://relay.magic-wormhole.io:4000/v1"
                ),
                self.settings.rendezvous_url.clone(),
            ),
            EditTarget::Transit => (
                tr!("Relay server"),
                tr!(
                    "Passes the data on when no direct connection works. Address with tcp:// and port, e.g. tcp://transit.magic-wormhole.io:4001"
                ),
                self.settings.transit_url.clone(),
            ),
        };
        self.edit_target = Some(target);
        self.set_sub(
            title,
            hint,
            vec![
                (SubAction::ApplyEdit, tr!("Apply")),
                (SubAction::ClearEdit, tr!("Clear")),
                (SubAction::DefaultEdit, tr!("Public server")),
                (SubAction::Close, tr!("Cancel")),
            ],
        );
        self.with_ui(|ui| ui.global::<Data>().set_edit_text(value.into()));
        // Start on backspace, the key most often needed first.
        let backspace = code_entry::url_keys()
            .iter()
            .position(|k| k.label == code_entry::BACKSPACE)
            .unwrap_or(0);
        self.nav.focus(KEYS, backspace);
        self.set_page(Page::Edit);
    }

    fn edit_text(&self) -> String {
        self.ui
            .upgrade()
            .map(|ui| ui.global::<Data>().get_edit_text().trim().to_string())
            .unwrap_or_default()
    }

    fn apply_edit(&mut self) {
        let Some(target) = self.edit_target else {
            return;
        };
        let text = self.edit_text();
        let check = match target {
            EditTarget::Rendezvous => settings::check_rendezvous(&text),
            EditTarget::Transit => settings::check_transit(&text),
        };
        if let Err(msg) = check {
            self.toast(i18n::tr(msg));
            return;
        }
        match target {
            EditTarget::Rendezvous => self.settings.rendezvous_url = text,
            EditTarget::Transit => self.settings.transit_url = text,
        }
        self.apply_server();
        self.close_sub();
        self.toast(tr!("Saved"));
    }

    fn open_folder_choice(&mut self) {
        let mut picker = Browser::new();
        let downloads = self.downloads.clone();
        picker.show_volumes(platform::volumes(), &downloads);
        let current = self.receive_dir();
        if !picker.open(&current) {
            picker.show_volumes(platform::volumes(), &downloads);
        }
        self.saved_browser = Some(std::mem::replace(&mut self.browser, picker));
        self.set_sub(tr!("Choose the receive folder"), "", Vec::new());
        self.refresh_files();
        self.refresh_folder_actions();
        self.nav.focus(FILES, 0);
        self.set_page(Page::Folder);
    }

    fn refresh_folder_actions(&mut self) {
        if self.saved_browser.is_none() {
            return;
        }
        let mut actions = Vec::new();
        if self.browser.location.is_some() {
            actions.push((SubAction::ChooseFolder, tr!("Choose this folder")));
        }
        if self.settings.receive_dir.is_some() {
            actions.push((SubAction::DefaultFolder, tr!("Download folder")));
        }
        actions.push((SubAction::Close, tr!("Cancel")));
        let labels: Vec<&str> = actions.iter().map(|&(_, l)| l).collect();
        self.sub_actions = actions.iter().map(|&(a, _)| a).collect();
        self.nav.set_len(SUB_ACTIONS, labels.len());
        self.with_ui(|ui| ui.global::<Data>().set_sub_actions(strings(labels)));
        self.sync_focus();
    }

    fn set_receive_dir(&mut self, dir: Option<PathBuf>) {
        if let Some(dir) = &dir
            && !settings::is_writable(dir)
        {
            self.toast(tr!("Flexwormhole may not write to this folder."));
            return;
        }
        // The Download folder itself is the default, not a choice.
        self.settings.receive_dir = dir.filter(|d| *d != self.downloads);
        self.save_settings();
        let shown = self.receive_dir();
        self.with_ui(|ui| {
            ui.global::<Data>()
                .set_receive_dir(shown.to_string_lossy().as_ref().into())
        });
        self.close_sub();
        self.refresh_settings();
        self.toast(tr!("Receive folder saved"));
    }

    fn sub_action(&mut self, action: SubAction) {
        match action {
            SubAction::Close => self.close_sub(),
            SubAction::NextPage => {
                self.show_text_page(self.text_page + 1);
                if self.text_page + 1 == self.text_pages.len() {
                    // "Next" is gone on the last page; stay on "Previous".
                    self.nav.focus(SUB_ACTIONS, 0);
                    self.sync_focus();
                }
            }
            SubAction::PrevPage => {
                self.show_text_page(self.text_page.saturating_sub(1));
                let prev = self
                    .sub_actions
                    .iter()
                    .position(|&a| a == SubAction::PrevPage)
                    .unwrap_or(0);
                self.nav.focus(SUB_ACTIONS, prev);
                self.sync_focus();
            }
            SubAction::ApplyEdit => self.apply_edit(),
            SubAction::ClearEdit => {
                self.with_ui(|ui| ui.global::<Data>().set_edit_text("".into()));
                self.nav.focus(KEYS, 0);
                self.sync_focus();
            }
            SubAction::DefaultEdit => {
                let default = Settings::default();
                let value = match self.edit_target {
                    Some(EditTarget::Transit) => default.transit_url,
                    _ => default.rendezvous_url,
                };
                self.with_ui(|ui| ui.global::<Data>().set_edit_text(value.into()));
            }
            SubAction::ChooseFolder => {
                let dir = self.browser.location.clone();
                self.set_receive_dir(dir);
            }
            SubAction::DefaultFolder => self.set_receive_dir(None),
            #[cfg(feature = "self-update")]
            SubAction::EnableUpdates => {
                self.settings.update_enabled = true;
                self.save_settings();
                self.close_sub();
                self.check_update(true);
            }
        }
    }

    /// Leaves a sub-page for the settings, on the row it was opened from.
    fn close_sub(&mut self) {
        if let Some(browser) = self.saved_browser.take() {
            self.browser = browser;
            self.refresh_files();
            self.refresh_send_actions();
        }
        self.edit_target = None;
        self.with_ui(|ui| ui.invoke_focus_navigation());
        self.set_page(Page::Settings);
    }

    // ---- Updates (GitHub build only) ----

    #[cfg(feature = "self-update")]
    fn update_rows(&self, r: &mut Rows) {
        if !platform::updater_available() {
            return;
        }
        let channel = update::Channel::from_setting(&self.settings.update_channel);
        r.heading(tr!("Updates"));
        r.switch(
            SettingAction::UpdateEnabled,
            tr!("Check for updates automatically"),
            if self.settings.update_enabled {
                tr!("Asks GitHub at start, at most once a day")
            } else {
                tr!("Off")
            },
            self.settings.update_enabled,
        );
        r.action(
            SettingAction::UpdateChannel,
            tr!("Channel"),
            channel.label(),
        );
        let status = if self.updates.busy {
            tr!("Running …").to_string()
        } else {
            self.updates.message.clone()
        };
        r.action(
            SettingAction::UpdateCheck,
            tr!("Check for updates now"),
            &status,
        );
        if let Some(found) = &self.updates.found {
            r.action(
                SettingAction::UpdateInstall,
                &tr!("Install version {}", found.version_name),
                tr!("Downloads the APK from GitHub; Android asks before installing"),
            );
        }
        r.hint(tr!(
            "Updates come straight from GitHub, not through an app store. They are only for this GitHub version of the app."
        ));
    }

    #[cfg(feature = "self-update")]
    fn open_update_consent(&mut self) {
        let consent = i18n::long_text(LongText::UpdateConsent);
        self.text_title = tr!("Automatic updates").into();
        self.text_pages = vec![consent.into()];
        self.text_page = 0;
        self.set_sub(
            tr!("Automatic updates"),
            consent,
            vec![
                (SubAction::EnableUpdates, tr!("Turn on")),
                (SubAction::Close, tr!("Cancel")),
            ],
        );
        self.nav.focus(SUB_ACTIONS, 0);
        self.set_page(Page::Text);
    }

    /// Checks at start, if the user turned it on and the last check is
    /// more than a day ago.
    #[cfg(feature = "self-update")]
    fn auto_check_update(&mut self) {
        let due = update::now_secs().saturating_sub(self.settings.update_checked)
            >= update::CHECK_INTERVAL_SECS;
        if self.settings.update_enabled && due && platform::updater_available() {
            self.check_update(false);
        }
    }

    /// Fetches the channel's version.json in the background. `manual`
    /// reports every outcome; automatic checks only report a new version.
    #[cfg(feature = "self-update")]
    fn check_update(&mut self, manual: bool) {
        if self.updates.busy {
            return;
        }
        self.updates.busy = true;
        self.refresh_settings();
        let url = update::Channel::from_setting(&self.settings.update_channel).url();
        let installed = self.version_code;
        std::thread::spawn(move || {
            let result = platform::update_fetch(&url)
                .ok_or_else(|| tr!("Cannot reach GitHub.").to_string())
                .and_then(|json| update::parse(&json))
                .map(|r| update::newer(r, installed));
            post(move |app| app.on_update_checked(result, manual));
        });
    }

    #[cfg(feature = "self-update")]
    fn on_update_checked(&mut self, result: Result<Option<update::Release>, String>, manual: bool) {
        self.updates.busy = false;
        let when = tr!("checked just now");
        match result {
            Ok(Some(release)) => {
                self.settings.update_checked = update::now_secs();
                self.save_settings();
                self.toast(&tr!(
                    "Version {} is available: Settings, Updates",
                    release.version_name
                ));
                self.updates.message = tr!("Version {}, {}", release.version_name, when);
                self.updates.found = Some(release);
            }
            Ok(None) => {
                self.settings.update_checked = update::now_secs();
                self.save_settings();
                self.updates.found = None;
                self.updates.message = tr!("Up to date, {}", when);
                if manual {
                    self.toast(tr!("Flexwormhole is up to date."));
                }
            }
            Err(e) => {
                self.updates.message = e.clone();
                if manual {
                    self.toast(&e);
                }
            }
        }
        self.refresh_settings();
    }

    #[cfg(feature = "self-update")]
    fn download_update(&mut self) {
        let Some(release) = self.updates.found.clone() else {
            return;
        };
        if self.updates.busy {
            return;
        }
        self.updates.busy = true;
        self.toast(tr!("Downloading the update …"));
        self.refresh_settings();
        std::thread::spawn(move || {
            let result = platform::update_download(&release.apk, &release.sha256);
            post(move |app| app.on_update_downloaded(result));
        });
    }

    #[cfg(feature = "self-update")]
    fn on_update_downloaded(&mut self, result: Result<PathBuf, String>) {
        self.updates.busy = false;
        match result {
            Ok(path) => match platform::update_install(&path) {
                platform::UpdateInstall::Started => {
                    self.toast(tr!("Android now asks whether to install the update."))
                }
                platform::UpdateInstall::NeedsPermission => self.toast(tr!(
                    "Please allow “Install unknown apps” for Flexwormhole, then choose “Install” again."
                )),
                platform::UpdateInstall::Failed => {
                    let msg = platform::update_status()
                        .unwrap_or_else(|| "Installation failed".into());
                    self.toast(&platform::translate_status(&msg));
                }
            },
            Err(e) => self.toast(&platform::translate_status(&e)),
        }
        self.refresh_settings();
    }

    // ---- Transfers ----

    fn start_send_files(&mut self, files: Vec<PathBuf>, from_selection: bool) {
        let name = match files.as_slice() {
            [one] => name_of(one),
            many => tr!("{} files", many.len()),
        };
        let size: u64 = files
            .iter()
            .filter_map(|f| std::fs::metadata(f).ok())
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .sum();
        let detail = if files.len() == 1 && files[0].is_dir() {
            tr!("Folder “{}” (sent as a zip)", name)
        } else if files.len() == 1 {
            tr!("“{}”, {}", name, format_size(size))
        } else {
            tr!("{}, {} (sent as a zip)", name, format_size(size))
        };
        self.begin_transfer(
            tr!("Send").into(),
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
            tr!("Send text").into(),
            tr!("Text").into(),
            true,
            false,
            Job::SendText(text),
        );
        self.transfer.detail = tr!("Text from the clipboard, {} characters", chars);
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
            self.toast(tr!("A transfer is already running."));
            return;
        }
        self.transfer = TransferView {
            title,
            status: tr!("Connecting to the server …").into(),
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
            self.receive_dir(),
            platform::cache_dir().join("outgoing"),
            |update| post(move |app| app.on_update(update)),
        );
        self.cancel = Some(cancel);
        let title = self.notification_title();
        platform::transfer_started(&title, tr!("Connecting …"), -1);
        self.last_notification = Some(Instant::now());
    }

    fn notification_title(&self) -> String {
        if self.transfer.sending {
            tr!("Sending {}", self.transfer.name)
        } else if self.transfer.name.is_empty() {
            tr!("Receiving").into()
        } else {
            tr!("Receiving {}", self.transfer.name)
        }
    }

    fn show_transfer(&mut self) {
        let t = &self.transfer;
        let actions: Vec<&str> = t
            .actions
            .iter()
            .map(|a| match a {
                TransferAction::Cancel => tr!("Cancel"),
                TransferAction::Done => tr!("Done"),
                TransferAction::Copy => tr!("Copy"),
                TransferAction::SaveText => tr!("Save as file"),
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
            d.set_t_done(t.succeeded);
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
                t.status = tr!(
                    "Packing the zip file … {} of {}",
                    format_size(done),
                    format_size(total)
                );
                t.progress = if total > 0 {
                    done as f32 / total as f32
                } else {
                    -1.0
                };
            }
            Event::Connecting => t.status = tr!("Connecting to the server …").into(),
            Event::Code(code) => {
                t.qr = qr::qr_image(&transfer_uri(&code, &self.server));
                t.code = code;
                t.status = tr!("Waiting for the receiver …").into();
                t.progress = -1.0;
            }
            Event::Offer { name, size } => {
                t.detail = tr!("“{}”, {}", name, format_size(size));
                t.name = name;
            }
            Event::Connected(connection) => {
                t.status = match connection {
                    Connection::Direct(_) => tr!("Connected directly").into(),
                    Connection::Relay(_) => tr!("Connected through the relay server").into(),
                };
                t.started = Some(Instant::now());
            }
            Event::Progress { done, total } => {
                t.progress = if total > 0 {
                    done as f32 / total as f32
                } else {
                    0.0
                };
                let mut status = tr!("{} of {}", format_size(done), format_size(total));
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
        t.succeeded = matches!(
            result,
            Ok(Outcome::Sent { .. } | Outcome::Received { .. } | Outcome::ReceivedText(_))
        );
        match result {
            Ok(Outcome::Sent { .. }) => {
                t.status = tr!("Sent.").into();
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
                t.status = tr!("Saved as {}", path.display());
                t.progress = 1.0;
                // Show the new file when the browser is in that folder.
                if self.browser.location.as_deref() == path.parent() {
                    let downloads = self.downloads.clone();
                    self.browser.refresh(&downloads);
                    self.refresh_files();
                }
            }
            Ok(Outcome::ReceivedText(text)) => {
                let copy = self.settings.copy_text;
                if copy {
                    self.with_ui(|ui| ui.invoke_copy_text(text.as_str().into()));
                }
                let t = &mut self.transfer;
                t.detail = tr!("Text, {} characters", text.chars().count());
                t.status = if copy {
                    tr!("Text received and copied to the clipboard.").into()
                } else {
                    tr!("Text received.").into()
                };
                t.progress = -1.0;
                t.text = text;
                t.actions = vec![
                    TransferAction::Done,
                    TransferAction::Copy,
                    TransferAction::SaveText,
                ];
            }
            Ok(Outcome::Cancelled) => {
                t.status = tr!("Cancelled.").into();
                t.progress = -1.0;
            }
            Err(e) => {
                t.status = tr!("Failed: {}", e);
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
                    self.transfer.status = tr!("Cancelling …").into();
                    self.show_transfer();
                }
            }
            TransferAction::Done => self.close_transfer(),
            TransferAction::Copy => {
                let text = self.transfer.text.clone();
                self.with_ui(|ui| ui.invoke_copy_text(text.into()));
                self.toast(tr!("Copied to the clipboard"));
            }
            TransferAction::SaveText => {
                let saved = free_path(&self.receive_dir(), "Wormhole-Text.txt")
                    .ok_or_else(|| tr!("no free name").to_string())
                    .and_then(|path| {
                        std::fs::write(&path, &self.transfer.text)
                            .map(|_| path)
                            .map_err(|e| e.to_string())
                    });
                match saved {
                    Ok(path) => {
                        platform::scan_file(&path);
                        self.toast(&tr!("Saved as {}", path.display()));
                    }
                    Err(e) => self.toast(&tr!("Saving failed: {}", e)),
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
            self.toast(tr!(
                "A transfer is already running; the shared items are ignored."
            ));
            return;
        }
        match shared {
            Shared::Busy => self.set_status(tr!("Preparing the shared files …")),
            Shared::Text(text) => self.start_send_text(text),
            Shared::Code(link) => match parse_code(&link) {
                Some(input) => {
                    self.set_code(&input.code);
                    self.receive_code(input.code, input.rendezvous_url);
                }
                None => self.toast(tr!("The link holds no valid code.")),
            },
            Shared::Files { files, error } => {
                if let Some(e) = error {
                    self.toast(&tr!("Not everything could be read: {}", e));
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
            d.set_scan_status(tr!("Starting the camera …").into());
        });
        self.nav.set_len(SCAN_ACTIONS, 1);
        self.set_page(Page::Scan);
    }

    fn scan_tick(&mut self) {
        let state = platform::camera_state();
        if state != self.camera {
            self.camera = state;
            let msg = match state {
                CameraState::Running => tr!("Point the camera at the QR code of the other device."),
                CameraState::Waiting => tr!("Waiting for the camera permission …"),
                CameraState::Denied => {
                    tr!("No camera permission. It can be granted in the app settings.")
                }
                CameraState::Failed => tr!("Cannot open the camera."),
                CameraState::Stopped => tr!("Camera off."),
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
                    .set_scan_status(tr!("Not a wormhole code: {}", text).into())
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
        #[cfg(feature = "self-update")]
        if self.ticks.is_multiple_of(10)
            && let Some(msg) = platform::update_status()
        {
            self.updates.busy = false;
            self.toast(&msg);
            self.refresh_settings();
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
                self.toast(&tr!("Key without a function (Android key code {})", code));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps() {
        assert_eq!(timestamp(0), "19700101-000000");
        assert_eq!(timestamp(951_782_400), "20000229-000000");
        assert_eq!(timestamp(1_796_549_412), "20261206-093012");
    }

    #[test]
    fn pages_break_at_lines() {
        let text = "aaaa\nbbbb\ncccc\n";
        assert_eq!(paginate(text, 10), ["aaaa\nbbbb\n", "cccc\n"]);
        assert_eq!(paginate("", 10), [""]);
        // A line longer than a page gets a page of its own.
        assert_eq!(
            paginate("x\n0123456789abc\ny", 10),
            ["x\n", "0123456789abc\n", "y"]
        );
        assert_eq!(
            paginate(LIBRARIES_TEXT, TEXT_PAGE_CHARS).concat(),
            LIBRARIES_TEXT
        );
    }
}
