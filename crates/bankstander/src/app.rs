//! The app: the Accounts home (open, copy, back up, save), the swaps view, the bank
//! editor, the hidden ground items editor, and Settings.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

use eframe::egui;
use osrs_items::ItemDb;
use osrs_sync::FileKind;
use osrs_menus::MenuIndex;

use crate::background::{panic_for_log, spawn, Repaint, PANIC_TEXT_LOGGED};
use crate::drafts::{self, Keeper, Offer};
use crate::herb_labels;
use crate::icons::Icons;
use crate::menus::{self, MenusJob, Refreshed};
use crate::text_input;
use crate::ui::bank::BankView;
use crate::ui::ground::GroundView;
use crate::ui::insets;
use crate::ui::layout::{self, Room, TOP_SLOT_W};
use crate::ui::picker::Items;
use crate::ui::session_bar::{self, BarTap, SheetTap, Toasts};
use crate::ui::swaps::SwapsView;
use crate::session::{Area, Workspace};
use crate::settings::{self, DisplaySettings};
use crate::controller::{Controller, FsMaker, Outcome, Toast, ToastAction, ToastKind};
use crate::ui::accounts::AccountsScreen;
use crate::ui::settings::{ItemsInfo, MenusInfo, SettingsScreen, SettingsSection};
use crate::ui::{theme, widgets};

/// Storage key of the desktop sync folder.
const SYNC_DIR_KEY: &str = "sync_dir";

/// Installs the fonts for `choice`, and tells the native dialog where the RuneScape fonts
/// are when the text is in them (else it keeps the system font too).
fn install_rs(ctx: &egui::Context, rs: &crate::fonts::RsFonts, choice: theme::FontChoice, dir: &Path) {
    theme::install_fonts(ctx, rs, choice);
    let rs_dir = if theme::rs_in_use(rs, choice) { dir } else { Path::new("") };
    crate::native_bus::set_fonts_dir(rs_dir);
}

/// What this frame's Back press does (see [`App::begin_back`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Back {
    /// No press, or it is ignored.
    None,
    /// It closes the dialog, popup or menu open on top.
    Closing,
    /// Nothing was open: unless a dialog takes it, the screen's innermost mode closes,
    /// else go to Accounts or the background.
    Unclaimed,
    /// Desktop Escape with nothing open on top: unless something takes it, the screen's
    /// innermost mode closes; never another screen or the background.
    Escape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Accounts,
    Swaps,
    Bank,
    Ground,
    /// Behind the gear, not a tab.
    Settings,
}

impl Screen {
    /// The screen tabs (Medium and Expanded; the gear is beside them).
    const ALL: [(Screen, &'static str); 4] =
        [(Screen::Accounts, "Accounts"), (Screen::Swaps, "Swaps"), (Screen::Bank, "Bank"), (Screen::Ground, "Ground items")];

    /// The phone's bottom navigation (Compact): what each cell shows, and its name.
    const NAV: [(Screen, &'static str, &'static str); 5] = [
        (Screen::Accounts, "Accounts", "Accounts"),
        (Screen::Swaps, "Swaps", "Swaps"),
        (Screen::Bank, "Bank", "Bank"),
        (Screen::Ground, "Ground", "Ground items"),
        (Screen::Settings, "⚙", "Settings"),
    ];

    /// Swaps, Bank and Ground items: the open account's, each with an action.
    fn edits(self) -> bool {
        matches!(self, Screen::Swaps | Screen::Bank | Screen::Ground)
    }
}

/// "16 265 items": thousands grouped, joined by no-break spaces so it never wraps.
pub fn count_label(n: usize, noun: &str) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    let s = if n == 1 { "" } else { "s" };
    format!("{out}\u{a0}{noun}{s}")
}

/// Loads the cached item list at once, or downloads it and caches it when there is
/// none. A failed download is never cached.
fn load_item_db(cache_dir: &Path) -> Result<ItemDb, String> {
    let path = cache_dir.join("items.json");
    match osrs_items::load_cache(&path) {
        Ok(db) if !db.is_empty() => return Ok(db),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::warn!("item cache unreadable, downloading again: {e}"),
    }
    download_item_db(cache_dir)
}

/// Downloads the item list and caches it; nothing is cached if the download fails.
fn download_item_db(cache_dir: &Path) -> Result<ItemDb, String> {
    let db = ItemDb::from_items(osrs_items::fetch_all().map_err(|e| e.to_string())?);
    let saved = osrs_items::cache_bytes(&db).and_then(|b| osrs_sync::write_atomic(&cache_dir.join("items.json"), &b));
    if let Err(e) = saved {
        log::warn!("saving item cache: {e}");
    }
    Ok(db)
}

/// The fonts, the text sizes and the interface size (the zoom), and the Display settings
/// they follow. What ties them together:
/// - The interface size in use is the one picked, else a default decided once at start
///   and kept (`auto_scale`, never changed by resizing: a zoom changed mid-resize is drawn
///   by egui over the last frame's rect scaled, its zoom-change pass, so the window showed
///   a black band past it).
/// - That default is measured in points at the system's scale: the monitor's pixels over
///   the system scale, never over the app's own zoom, which would feed back.
/// - Only a change of zoom is applied (`zoom_set`), so anything else that sets the zoom (a
///   test's scale) stands until the size changes.
/// - The text sizes follow the screen's scale (`fonts_ppp`), not the zoom, which scales
///   them as they are.
///
/// Relies on egui-winit 0.35's convention: `update_viewport_info` sets `monitor_size`
/// to the monitor's pixels over `egui_winit::pixels_per_point` (zoom × native scale),
/// read once per frame before its first pass applies a new zoom, so points at the zoom of
/// the frame before's last pass; times that zoom gives points at the system's scale
/// (`layout::note_monitor` keeps it). Re-check this on an egui upgrade: no test here runs
/// egui-winit (the tests model it, see `lagging_monitor_step` and `two_pass_frame`;
/// docs/device-checklist.md, the desktop checks).
struct Display {
    /// The installed RuneScape fonts (any may be missing).
    fonts: crate::fonts::RsFonts,
    /// The screen's scale the text sizes were picked for (see `theme::rs_sizes`).
    fonts_ppp: f32,
    /// The zoom factor "Interface size" last set (see [`Display::apply_zoom`]).
    zoom_set: Option<f32>,
    /// Desktop: the interface size used while none is picked, decided once at start (see
    /// [`Display::ui_scale`]); not saved.
    auto_scale: Option<u16>,
    /// Desktop, until [`Display::auto_scale`] is decided without a monitor size: the pass
    /// and the window width (points at the system's scale) last seen.
    auto_seen: Option<(u64, f32)>,
    /// The start's rebuild of fonts saved by an older build, while it runs.
    fonts_rx: Option<Receiver<crate::fonts::Built>>,
    /// Where that rebuild downloads the fonts from (OpenRS2; tests swap in their own).
    fonts_fetch: crate::fonts::Fetch,
    /// Settings > Display (the herb labels, the holds, the interface size and the font).
    settings: DisplaySettings,
}

impl Display {
    /// The interface size in use, in percent: the one picked, else the default (see
    /// [`Display`]). The default is `layout::auto_scale` of the monitor's width in points
    /// at the system's scale, known from the first frames whatever the window's state;
    /// with no monitor size, of the window's width in the same points (`width` is in
    /// points at the zoom in use) once it is the same on two frames in a row (a restored
    /// maximized window can report its restored size first). 100 % until then.
    ///
    /// On the phone: the one picked, else 100 % (no default by width: the phone's
    /// density already fits its screen).
    ///
    /// A pick the screen has no room for now (see `layout::offered_scales`: a phone in
    /// portrait, a smaller monitor) uses the largest step offered under it; the pick is
    /// kept, for a screen with room.
    fn ui_scale(&mut self, ctx: &egui::Context, width: f32) -> u16 {
        let fit = |pct| layout::fit_scale(pct, &layout::offered_scales(ctx));
        if crate::ui::widgets::android_like() {
            return fit(self.settings.ui_scale.unwrap_or(100));
        }
        if let Some(pct) = self.settings.ui_scale.or(self.auto_scale) {
            return fit(pct);
        }
        // The window's width is in points at the zoom in use: undo the zoom only.
        let unzoomed = |pts: f32| pts * ctx.zoom_factor();
        if let Some(m) = layout::monitor_width(ctx) {
            return *self.auto_scale.insert(layout::auto_scale(m));
        }
        let (pass, w) = (ctx.cumulative_pass_nr(), unzoomed(width));
        match self.auto_seen {
            Some((seen, last)) if seen + 1 == pass && last == w && w > 0.0 => return *self.auto_scale.insert(layout::auto_scale(w)),
            Some((seen, _)) if seen == pass => {}
            _ => self.auto_seen = Some((pass, w)),
        }
        100
    }

    /// Zooms the app to its interface size when that changes (on the phone over the
    /// system's density). Only a change is applied, so anything else that sets the zoom
    /// (a test's scale) stands until the size changes. The size classes follow by
    /// themselves: they are measured in points, at the zoom in use. The system's font
    /// size (Android's `fontScale`) is not read: following it would change the default
    /// phone layout, and its larger steps leave too few points on a phone.
    fn apply_zoom(&mut self, ctx: &egui::Context, width: f32) {
        let z = f32::from(self.ui_scale(ctx, width)) / 100.0;
        if self.zoom_set != Some(z) {
            self.zoom_set = Some(z);
            ctx.set_zoom_factor(z);
        }
    }

    /// Ctrl+= (Ctrl++), Ctrl+- and Ctrl+0: the next interface size offered (see
    /// `layout::offered_scales`) up, down, or 100 %, to be saved as a pick in Settings
    /// is. Not on Android.
    fn zoom_keys(&mut self, ctx: &egui::Context, width: f32) -> Option<DisplaySettings> {
        use egui::{Key, Modifiers};
        if cfg!(target_os = "android") {
            return None;
        }
        let (up, down, reset) = ctx.input_mut(|i| {
            let up = i.consume_key(Modifiers::COMMAND, Key::Equals) | i.consume_key(Modifiers::COMMAND, Key::Plus);
            (up, i.consume_key(Modifiers::COMMAND, Key::Minus), i.consume_key(Modifiers::COMMAND, Key::Num0))
        });
        let now = self.ui_scale(ctx, width);
        let pct = if reset {
            100
        } else if up {
            layout::step_scale(now, true, &layout::offered_scales(ctx))
        } else if down {
            layout::step_scale(now, false, &layout::offered_scales(ctx))
        } else {
            return None;
        };
        Some(DisplaySettings { ui_scale: Some(pct), ..self.settings })
    }
}

/// The game's item and NPC menus, and their start-up read, check and builds.
struct MenusState {
    /// The menus, if built (swap editing falls back without them).
    index: Option<Arc<MenuIndex>>,
    /// The saved menus being read at start-up (off the UI thread: the file is large).
    load: Option<Receiver<Option<MenuIndex>>>,
    /// A newer cache the start-up check found, offered by "Update menus".
    available: Option<u32>,
    /// The start-up check or a "Refresh menus" run, while it runs.
    rx: Option<Receiver<MenusJob>>,
    /// Whether that run is "Refresh menus" (else the start-up check).
    forced: bool,
    /// The last start-up check couldn't reach the server (the saved menus are in use).
    unchecked: bool,
    /// Where those runs download from (OpenRS2; tests swap in their own).
    source: menus::Source,
}

impl Default for MenusState {
    fn default() -> MenusState {
        MenusState { index: None, load: None, available: None, rx: None, forced: false, unchecked: false, source: menus::Source::OPENRS2 }
    }
}

/// The item list, and its load or download while it runs.
#[derive(Default)]
struct ItemsState {
    db: ItemDb,
    rx: Option<Receiver<Result<ItemDb, String>>>,
    /// Why the last load failed.
    error: Option<String>,
}

pub struct App {
    cache_dir: PathBuf,
    screen: Screen,
    /// The accounts, their jobs and the open session's lifecycle (see `controller`).
    ctl: Controller,
    accounts: AccountsScreen,
    settings: SettingsScreen,
    /// Desktop: the window was asked to close while a job ran; it closes when that ends.
    #[cfg(not(target_os = "android"))]
    close_when_idle: bool,
    /// Desktop: the window has been held against its monitor (see [`App::fit_window`]).
    #[cfg(not(target_os = "android"))]
    window_fitted: bool,
    swaps_view: SwapsView,
    bank: BankView,
    /// The account menu asked to open an account: the screen to stay on once it is open.
    stay_on: Option<Screen>,
    ground: GroundView,
    ws: Option<Workspace>,
    /// The item list and its loading.
    items: ItemsState,
    icons: Icons,
    /// Space kept clear for system bars and cutouts, in points `[l, t, r, b]`.
    safe_area: [f32; 4],
    /// The room the screens were laid out in (from the safe area), this frame or last.
    room: Room,
    /// When to read the insets again (after start, rotation or resize).
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    insets_watch: insets::Watch,
    /// The fonts, the text sizes, the interface size and the Display settings.
    display: Display,
    /// The first start's build offer waits for the settings to be read (it is made
    /// once, and answered for good: see [`App::offer_build`]).
    offer_due: bool,
    /// The game's menus and their loading, checks and builds.
    menus: MenusState,
    /// How often Back sent the app to the background (see [`App::send_to_background`]).
    backgrounded: u32,
    /// A text field had the keyboard focus at the end of last frame: this frame's Escape
    /// only drops it (see [`App::begin_back`]).
    typing: bool,
    /// The draft of unsaved edits (see `drafts`).
    drafts: Arc<Keeper>,
    /// What finished, shown over every screen (a save's result).
    toasts: Toasts,
    /// The toast saying drafts can't be written, while it may show.
    draft_toast: Option<u64>,
    /// A snack's Undo pressed while a job ran: done (if its edit is still the last) once
    /// none runs.
    undo_due: Option<(u64, osrs_sync::SaveTarget)>,
    /// The change sheet (the session bar's count was tapped) is open.
    sheet: bool,
    /// Whether the window had the focus last frame (`None` before the first frame): it
    /// getting it back means the app came back to the foreground.
    focused: Option<bool>,
}

impl App {
    /// `start_dir`, if given, is opened at start (desktop: a folder from the command line).
    pub fn new(cc: &eframe::CreationContext<'_>, cache_dir: PathBuf, start_dir: Option<PathBuf>) -> App {
        let sync_dir = cc.storage.and_then(|s| s.get_string(SYNC_DIR_KEY)).map(|d| osrs_sync::sync_root_for(Path::new(&d)));
        let mut app = App::styled(&cc.egui_ctx, cache_dir, sync_dir, osrs_items::fetch_icon);
        app.load_db(&cc.egui_ctx, false);
        app.load_menus(&cc.egui_ctx);
        app.rebuild_old_fonts(&cc.egui_ctx);
        if app.ctl.settings_known() {
            app.offer_build();
        } else {
            app.offer_due = true;
        }
        // The Android lifecycle hook and the restart path write this app's draft, and
        // the hook writes the settings changes not written yet.
        drafts::install(app.drafts.clone());
        app.ctl.install_settings_writer();
        app.begin(start_dir);
        app
    }

    /// Applies the theme and fonts and builds an idle app (nothing loading yet); icons
    /// not cached are got with `fetch`.
    fn styled(ctx: &egui::Context, cache_dir: PathBuf, sync_dir: Option<PathBuf>, fetch: crate::icons::Fetch) -> App {
        theme::apply(ctx);
        // "Interface size" has its own steps and keys (see `Display::zoom_keys`); egui's
        // 10 % zoom keys would apply on top of them.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let fonts_dir = crate::fonts::fonts_dir(&cache_dir);
        let fonts = crate::fonts::load(&fonts_dir);
        let drafts = Arc::new(Keeper::new(drafts::dir_for(&cache_dir)));
        let paths = settings::LocalPaths::of(&cache_dir);
        let ctl = Controller::new(FsMaker::new(cache_dir.clone()), Repaint::of(ctx), sync_dir, fonts_dir.clone(), paths, drafts.clone());
        let display = DisplaySettings::from_doc(ctl.settings());
        install_rs(ctx, &fonts, display.font, &fonts_dir);
        App {
            icons: Icons::new(&cache_dir, fetch),
            ctl,
            accounts: AccountsScreen,
            settings: SettingsScreen::new(crate::file_log::dir_for(&cache_dir)),
            drafts,
            screen: Screen::Accounts,
            swaps_view: SwapsView::default(),
            bank: BankView::default(),
            stay_on: None,
            ground: GroundView::default(),
            ws: None,
            items: ItemsState::default(),
            safe_area: [0.0; 4],
            room: Room::of(egui::Vec2::ZERO),
            insets_watch: insets::Watch::default(),
            menus: MenusState::default(),
            backgrounded: 0,
            typing: false,
            toasts: Toasts::default(),
            draft_toast: None,
            undo_due: None,
            sheet: false,
            focused: None,
            #[cfg(not(target_os = "android"))]
            close_when_idle: false,
            #[cfg(not(target_os = "android"))]
            window_fitted: false,
            offer_due: false,
            display: Display {
                fonts,
                fonts_ppp: theme::native_ppp(ctx),
                zoom_set: None,
                auto_scale: None,
                auto_seen: None,
                fonts_rx: None,
                fonts_fetch: osrs_fonts::fetch_fonts,
                settings: display,
            },
            cache_dir,
        }
    }

    /// At start, with no RuneScape font built and the offer never answered: one toast
    /// offers to build the fonts and menus ([Build] [Not now]). The item list downloads by
    /// itself; these are only built when asked.
    pub(crate) fn offer_build(&mut self) {
        if self.display.fonts.usable() || self.display.settings.build_offered {
            return;
        }
        let text = "Build the RuneScape fonts and game menus from the game cache (about 3 MB download)?".to_string();
        self.toasts.push(Toast::new(text, ToastKind::Info, vec![("Build", ToastAction::BuildGameData), ("Not now", ToastAction::BuildLater)]));
    }

    /// Reads the saved menus in the background; once read, they are checked
    /// ([`App::refresh_menus`]).
    fn load_menus(&mut self, ctx: &egui::Context) {
        let cache = self.cache_dir.clone();
        self.menus.load = Some(spawn(&Repaint::of(ctx), move || osrs_menus::load_index(&menus::menus_dir(&cache)), |m| {
            log::warn!("reading the game menus {}", panic_for_log(&m, PANIC_TEXT_LOGGED));
            None
        }));
    }

    /// Checks whether a newer cache is out (start-up: offered, never built unasked; at
    /// most one download of the list a week), or with `forced` rebuilds the menus
    /// ("Refresh menus", "Update menus"). The menus in use stay until a new index is
    /// built and saved. Without menus there is nothing to check.
    fn refresh_menus(&mut self, ctx: &egui::Context, forced: bool) {
        let saved = self.menus.index.clone();
        if !forced && saved.is_none() {
            return;
        }
        let dir = menus::menus_dir(&self.cache_dir);
        let src = self.menus.source;
        self.menus.forced = forced;
        self.menus.rx = Some(spawn(
            &Repaint::of(ctx),
            move || {
                let now = std::time::SystemTime::now();
                let result = match saved.filter(|_| !forced) {
                    Some(saved) => menus::check(&dir, &saved, now, src.caches_json),
                    None => menus::rebuild(&dir, now, src.caches_json, src.build),
                };
                MenusJob { forced, result }
            },
            move |m| {
                log::warn!("refreshing the game menus {}", panic_for_log(&m, PANIC_TEXT_LOGGED));
                MenusJob { forced, result: Err(menus::Failed::other(format!("Stopped with an error: {m}"))) }
            },
        ));
    }

    /// Fonts saved by an older build of `osrs_fonts` stay in use, and are rebuilt once in
    /// the background ("Refresh fonts" without its busy line, Results run or error): the
    /// new ones are installed when saved; a failure (offline) is only logged, and the next
    /// start tries again. Fonts never built are offered once ([`App::offer_build`]).
    fn rebuild_old_fonts(&mut self, ctx: &egui::Context) {
        if self.display.fonts_rx.is_some() || !crate::fonts::outdated(&self.display.fonts) {
            return;
        }
        let dir = crate::fonts::fonts_dir(&self.cache_dir);
        let fetch = self.display.fonts_fetch;
        self.display.fonts_rx = Some(spawn(&Repaint::of(ctx), move || crate::fonts::refresh(&dir, fetch), |m| {
            // Only logged (`poll_fonts`): the log's wording.
            Err(crate::fonts::RefreshError { message: panic_for_log(&m, PANIC_TEXT_LOGGED), kept: true })
        }));
    }

    /// Takes in the start's font rebuild, once it is done.
    fn poll_fonts(&mut self, ctx: &egui::Context) {
        let r = match self.display.fonts_rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(r)) => r,
            Some(Err(TryRecvError::Disconnected)) => {
                Err(crate::fonts::RefreshError { message: "Stopped without a result.".into(), kept: true })
            }
            _ => return,
        };
        self.display.fonts_rx = None;
        match r {
            Ok(built) => self.install_fonts(ctx, crate::fonts::to_rs_fonts(built)),
            Err(e) => log::warn!("rebuilding the fonts of an older build failed (kept: {}): {}", e.kept, e.message),
        }
    }

    /// Installs `rs` (in the font chosen) and sizes the text for the current scale.
    fn install_fonts(&mut self, ctx: &egui::Context, rs: crate::fonts::RsFonts) {
        install_rs(ctx, &rs, self.display.settings.font, &crate::fonts::fonts_dir(&self.cache_dir));
        self.display.fonts = rs;
        self.display.fonts_ppp = theme::native_ppp(ctx);
    }

    /// The settings file as saved, once the writer has written every change asked for
    /// (empty: none saved).
    #[cfg(test)]
    pub(crate) fn saved_display_text(&self) -> String {
        self.ctl.saved_settings_for_test()
    }

    /// The Display settings as saved (see [`App::saved_display_text`]).
    #[cfg(test)]
    pub(crate) fn saved_display(&self) -> DisplaySettings {
        DisplaySettings::from_doc(&osrs_sync::settings::Doc::parse(&self.saved_display_text()))
    }

    /// Is a menus read, check or build running?
    fn menus_busy(&self) -> bool {
        self.menus.load.is_some() || self.menus.rx.is_some()
    }

    fn poll_menus(&mut self, ctx: &egui::Context) {
        let loaded = match self.menus.load.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(ix)) => Some(ix),
            Some(Err(TryRecvError::Disconnected)) => Some(None),
            _ => None,
        };
        if let Some(ix) = loaded {
            self.menus.load = None;
            self.menus.index = ix.map(Arc::new);
            self.refresh_menus(ctx, false);
        }
        let job = match self.menus.rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(job)) => job,
            Some(Err(TryRecvError::Disconnected)) => {
                MenusJob { forced: self.menus.forced, result: Err(menus::Failed::other("Stopped without a result.".into())) }
            }
            _ => return,
        };
        self.menus.rx = None;
        self.menus.unchecked = menus::unchecked(&job, self.menus.index.is_some());
        if let Some((title, report)) = menus::report(&job, self.menus.index.is_some()) {
            self.ctl.add_result(title, report, job.forced);
        }
        match job.result {
            Ok(Refreshed::Built(ix)) => {
                self.menus.index = Some(Arc::new(ix));
                self.menus.available = None;
            }
            Ok(Refreshed::Available(id)) => self.menus.available = Some(id),
            Ok(Refreshed::UpToDate) => self.menus.available = None,
            Err(_) => {}
        }
    }

    /// Loads the item list (cache first), or with `force` downloads it again.
    /// Does nothing while a load runs (a second one could write `items.json` too).
    fn load_db(&mut self, ctx: &egui::Context, force: bool) {
        if self.items_busy() {
            return;
        }
        self.items.error = None;
        let dir = self.cache_dir.clone();
        self.items.rx = Some(spawn(
            &Repaint::of(ctx),
            move || if force { download_item_db(&dir) } else { load_item_db(&dir) },
            |m| {
                log::warn!("loading the item list {}", panic_for_log(&m, PANIC_TEXT_LOGGED));
                Err(format!("loading stopped with an error: {m}"))
            },
        ));
    }

    /// Is the item list loading?
    fn items_busy(&self) -> bool {
        self.items.rx.is_some()
    }

    /// The start's file work: a draft of unsaved edits is asked about first, then
    /// `start_dir` is opened and the accounts read (see [`Controller::begin`]).
    fn begin(&mut self, start_dir: Option<PathBuf>) {
        self.ctl.begin(&self.ws, start_dir);
    }

    /// Keeps the draft of unsaved edits: the session is offered every frame, and written
    /// off the UI thread at most every 30 s while it has edits not drafted yet.
    fn keep_draft(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        match self.drafts.offer(self.ws.as_ref(), |w| self.ctl.draft_title(w), now) {
            Offer::Idle => {}
            Offer::Wait(secs) => ctx.request_repaint_after_secs(secs as f32),
            Offer::Due => {
                let (k, ctx) = (self.drafts.clone(), ctx.clone());
                // A frame after it, to show a failure at once (or take it down).
                std::thread::spawn(move || {
                    k.flush();
                    ctx.request_repaint();
                });
            }
        }
        // A draft that can't be written is shown, once, until one is written again
        // (W-7). Text that can't be encoded stays silent: Save says why.
        match self.drafts.take_failure() {
            Some(Some(why)) => {
                let t = Toast::new(format!("Unsaved changes can't be kept as a draft: {why}"), ToastKind::Failed, Vec::new());
                if let Some(old) = self.draft_toast.replace(self.toasts.push(t)) {
                    self.toasts.remove(old);
                }
            }
            Some(None) => {
                if let Some(id) = self.draft_toast.take() {
                    self.toasts.remove(id);
                }
            }
            None => {}
        }
        // This session's edits of a file still held from an earlier draft aren't drafted
        // (Task 3 Minor 2): said once per file, so a crash doesn't lose them unsaid.
        if let Some(note) = self.drafts.take_notice() {
            self.toasts.push(Toast::new(note, ToastKind::Failed, Vec::new()));
        }
    }

    /// Re-reads the tags after a session was opened, saved or reloaded.
    fn session_changed(&mut self) {
        self.kinds_reloaded(&FileKind::ALL);
    }

    /// The open session's files of `kinds` were read again: the views of those files
    /// start afresh (the bank and ground items are the settings file's, the swaps the
    /// swaps files'); the others keep what is under way.
    fn kinds_reloaded(&mut self, kinds: &[FileKind]) {
        if kinds.contains(&FileKind::Preferences2) {
            self.bank.reload(self.ws.as_ref().map(|w| &w.session));
            self.ground.reset();
        }
        if kinds.iter().any(|k| matches!(k, FileKind::EntrySwaps | FileKind::EntrySwapsAlt)) {
            self.swaps_view.reset();
        }
    }

    /// Undoes (with `redo`: makes again) the open session's last edit; the views of that
    /// file read it again, keeping the screen and what is open where it still makes sense.
    /// Nothing while a job runs (a save or read works on the session as it was), as Save.
    fn undo(&mut self, redo: bool) {
        if self.ctl.busy() {
            return;
        }
        let Some(w) = self.ws.as_mut() else { return };
        // Only the file undone changes, so a change in these is its lines moving.
        let lines = |s: &crate::session::Session| (s.swaps().ok().map(|f| f.lines.len()), s.swaps_alt().ok().map(|f| f.lines.len()));
        let before = lines(&w.session);
        let Some(kind) = (if redo { w.session.redo() } else { w.session.undo() }) else { return };
        let moved = lines(&w.session) != before;
        match kind {
            // The ground items keep nothing of the file between frames.
            FileKind::Preferences2 => self.bank.refresh(&w.session),
            FileKind::EntrySwaps => {
                self.swaps_view.undone(moved);
                self.bank.swaps_undone(moved);
            }
            FileKind::EntrySwapsAlt => self.swaps_view.undone(moved),
        }
    }

    /// Takes in what finished in the background: every frame, whichever screen is shown.
    fn poll(&mut self, ctx: &egui::Context) {
        self.poll_menus(ctx);
        self.poll_fonts(ctx);
        let out = self.ctl.poll(&mut self.ws);
        self.apply(ctx, out);
        self.undo_when_idle();
        let r = match self.items.rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(r)) => Some(r),
            Some(Err(TryRecvError::Disconnected)) => Some(Err("loading stopped without a result".to_string())),
            _ => None,
        };
        if let Some(r) = r {
            self.items.rx = None;
            match r {
                Ok(db) => self.items.db = db,
                Err(e) => self.items.error = Some(e),
            }
        }
    }

    /// Acts on what Accounts or Settings report changed (by a finished job or a button).
    fn apply(&mut self, ctx: &egui::Context, out: Outcome) {
        if let Some(rs) = out.fonts {
            self.install_fonts(ctx, rs);
        }
        if let Some(s) = out.display_read {
            self.show_display(ctx, s);
            if std::mem::take(&mut self.offer_due) {
                self.offer_build();
            }
        }
        if let Some(s) = out.display {
            let before = self.display.settings;
            self.show_display(ctx, s);
            // Only what changed, written on the writer's thread: a typed hold or a click
            // never waits for the disk (or root) here, and a setting not changed is never
            // written over the file (on the phone, not yet read: the start-up copy's).
            self.ctl.save_settings(s.changes_from(&before));
        }
        let stay = if out.opened { self.stay_on.take() } else { None };
        if out.opened {
            if stay.is_some() {
                // Another account: nothing of the old one's bank (selection, open tag, find
                // text) may point into the new one's.
                self.bank = BankView::default();
            }
            self.session_changed();
        } else {
            self.kinds_reloaded(&out.reloaded);
        }
        if out.edit {
            self.screen = stay.unwrap_or(Screen::Swaps);
        }
        // Nothing is left to open (the question was cancelled, the open refused): a later
        // open from a card must not inherit the wish.
        if !out.opened && self.ctl.idle() && self.ctl.prompts.confirm.is_none() {
            self.stay_on = None;
        }
        if out.settings {
            self.screen = Screen::Settings;
            self.settings.scroll_to = Some(SettingsSection::GameFolder);
        }
        if out.refresh_items && !self.items_busy() {
            self.load_db(ctx, true);
        }
        if out.refresh_menus && !self.menus_busy() {
            self.refresh_menus(ctx, true);
        }
        for t in out.toasts {
            self.toasts.push(t);
        }
    }

    /// The snack's Undo kept by [`Self::toast_action`], once no job runs; a toast says so
    /// when a save since leaves it nothing to undo.
    fn undo_when_idle(&mut self) {
        if self.ctl.busy() {
            return;
        }
        if let Some((revision, source)) = self.undo_due.take() {
            if self.ws.as_ref().is_some_and(|w| w.session.revision() == revision) {
                self.undo(false);
            } else if self.ctl.saved_since(&source, revision) {
                self.toasts.push(Toast::new("Nothing to undo: saved since".into(), ToastKind::Ok, Vec::new()));
            }
        }
    }

    /// Puts the Display settings `s` in use (the fonts again if the font changed).
    fn show_display(&mut self, ctx: &egui::Context, s: DisplaySettings) {
        let font = s.font != self.display.settings.font;
        self.display.settings = s;
        if font {
            self.install_fonts(ctx, self.display.fonts.clone());
        }
    }

    /// Does what a toast's button asks.
    fn toast_action(&mut self, ctx: &egui::Context, action: ToastAction) {
        // The first start's offer: either answer is kept; Build builds the menus here,
        // and the controller refreshes the fonts once idle.
        if matches!(action, ToastAction::BuildGameData | ToastAction::BuildLater) {
            let display = DisplaySettings { build_offered: true, ..self.display.settings };
            self.apply(ctx, Outcome { display: Some(display), ..Outcome::default() });
            if action == ToastAction::BuildLater {
                return;
            }
            if !self.menus_busy() {
                self.refresh_menus(ctx, true);
            }
        }
        // The snack's own edit only: if the open session moved on since (another edit, an
        // undo, a save, another account), the Undo does nothing.
        if let ToastAction::Undo(revision, source) = action {
            self.undo_due = Some((revision, source));
            self.undo_when_idle();
            return;
        }
        if action == ToastAction::ShowResults {
            self.screen = Screen::Settings;
        }
        self.ctl.toast_action(&mut self.ws, action);
    }

    /// The change sheet, while open: Save saves, Discard discards at once (the sheet was
    /// the confirmation), an area's line shows its screen; each closes it.
    fn change_sheet(&mut self, ctx: &egui::Context) {
        if !self.sheet {
            return;
        }
        let Some(w) = &self.ws else {
            self.sheet = false;
            return;
        };
        let areas = w.session.changes_named_by_area();
        let blocker = self.ctl.save_blocker(&self.ws);
        let can_discard = !self.ctl.busy() && !w.session.dirty().is_empty();
        let Some(tap) = session_bar::change_sheet(ctx, &areas, blocker.as_deref(), blocker.is_none(), can_discard) else { return };
        self.sheet = false;
        match tap {
            SheetTap::Save => self.ctl.save_now(&mut self.ws),
            SheetTap::Discard => {
                let mut out = Outcome::default();
                self.ctl.discard(&mut self.ws, &mut out);
                self.apply(ctx, out);
            }
            SheetTap::Go(area) => {
                self.screen = match area {
                    Area::Swaps | Area::ShiftSwaps => {
                        self.swaps_view.show_file(area == Area::ShiftSwaps);
                        Screen::Swaps
                    }
                    Area::BankTags => Screen::Bank,
                    Area::GroundItems => Screen::Ground,
                }
            }
            SheetTap::Close => {}
        }
    }

    /// The top bar. Medium and Expanded: the screen tabs and the gear, then the action's slot
    /// (when short, on a screen with an action; see `Size::action_on_top`) and the session
    /// bar, in the same row when they fit beside the tabs (`layout::one_row_top_bar`), else
    /// in a second row. Compact (the screens are in the bottom navigation): the session bar.
    /// `session`: the session bar shows (not on Settings).
    fn top_bar(&mut self, ui: &mut egui::Ui, session: bool) {
        if self.room.size.compact() {
            self.close_note(ui);
            if session {
                self.session_bar(ui);
            }
            return;
        }
        // The action's slot and the session bar, beside the tabs or under them.
        let rest = |app: &mut App, ui: &mut egui::Ui, slot: bool| {
            if slot {
                let (r, _) = ui.allocate_exact_size(egui::vec2(TOP_SLOT_W, widgets::button_height(ui)), egui::Sense::hover());
                app.room.top_slot = Some(r);
            }
            if session {
                app.session_bar(ui);
            }
        };
        // The account chip's two lines can be taller than the tabs: the row is as tall as
        // they are from its start, so all of it is centred on one line.
        let chip_h = session.then(|| session_bar::chip_slot_h(ui, &self.ctl.open_chip(&self.ws)));
        let second_row = ui
            .horizontal(|ui| {
                if let Some(h) = chip_h {
                    ui.set_min_height(h);
                }
                let mut screen = self.screen;
                if widgets::segmented_keys(ui, &mut screen, &Screen::ALL, &["Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4"]) {
                    self.screen = screen;
                }
                // Not a tab, but selected while Settings shows, as a tab would be.
                let gear = widgets::place_button(ui, "⚙", "Settings", self.screen == Screen::Settings);
                if widgets::shortcut_tip(gear, "Settings", "Ctrl+,").clicked() {
                    self.screen = Screen::Settings;
                }
                self.close_note(ui);
                // For this frame's screen: the one just picked. The bank's action is in its
                // inspector at Expanded.
                let size = self.room.size;
                let inspector = self.screen == Screen::Bank && size.expanded();
                let slot = size.action_on_top() && self.screen.edits() && self.ws.is_some() && !inspector;
                let left = ui.max_rect().right() - ui.cursor().left();
                if layout::one_row_top_bar(ui.ctx(), left, ui.spacing().item_spacing.x, slot, session) {
                    rest(self, ui, slot);
                    None
                } else {
                    Some(slot)
                }
            })
            .inner;
        if let Some(slot) = second_row.filter(|&slot| slot || session) {
            ui.horizontal(|ui| rest(self, ui, slot));
        }
    }

    /// Under the top bar of Swaps, Bank and Ground items: that a file the screen shows is
    /// read only (in a version bankstander doesn't know), and "Edit anyway…", which asks
    /// again.
    fn read_only_strip(&mut self, ui: &mut egui::Ui) {
        let kinds: &[FileKind] = match self.screen {
            Screen::Swaps => &[FileKind::EntrySwaps, FileKind::EntrySwapsAlt],
            Screen::Bank => &[FileKind::Preferences2, FileKind::EntrySwaps],
            Screen::Ground => &[FileKind::Preferences2],
            Screen::Accounts | Screen::Settings => return,
        };
        let Some(note) = self.ctl.read_only_note(&self.ws, kinds) else { return };
        if session_bar::read_only_strip(ui, &note.text) {
            self.ctl.ask_version_again(&note.ask);
        }
    }

    /// Desktop, while a close waits for a job: what it waits for.
    fn close_note(&self, ui: &mut egui::Ui) {
        #[cfg(not(target_os = "android"))]
        if let (true, Some(label)) = (self.close_when_idle, self.ctl.job_label_any()) {
            widgets::muted(ui, format!("Will close when this finishes: {label}"));
        }
        #[cfg(target_os = "android")]
        let _ = ui;
    }

    /// The open account, Undo, its change count and Save (on every screen).
    fn session_bar(&mut self, ui: &mut egui::Ui) {
        let account = self.ctl.open_chip(&self.ws);
        let blocker = self.ctl.save_blocker(&self.ws);
        let changes = self.ws.as_ref().map_or(0, |w| w.session.changes());
        let undo = self.ws.as_ref().is_some_and(|w| w.session.can_undo());
        // The accounts a card's tap would open, but the open one; none while one can't be.
        let others: Vec<osrs_sync::AccountId> = if self.ctl.idle() { crate::ui::accounts::openable(&self.ctl, &self.ws) } else { Vec::new() };
        let names: Vec<String> = others.iter().map(|a| self.ctl.accounts.label(a)).collect();
        let open = self.ws.is_some();
        let back = self.ctl.idle();
        let bar = session_bar::Bar { account: &account, open, others: &names, changes, blocker: blocker.as_deref(), undo, busy: self.ctl.busy(), back };
        match session_bar::bar(ui, &bar) {
            Some(BarTap::Account) => self.screen = Screen::Accounts,
            // Never the live account (`openable` leaves it out), so this always starts an
            // open job (or asks about the edits first).
            Some(BarTap::Switch(i)) => {
                self.stay_on = Some(self.screen);
                crate::ui::accounts::open_account(&mut self.ctl, &self.ws, others[i].clone());
            }
            // As a switch: the screen stays.
            Some(BarTap::BackToLive) => {
                self.stay_on = Some(self.screen);
                crate::ui::accounts::back_to_live(&mut self.ctl, &self.ws);
            }
            Some(BarTap::Changes) => self.sheet = true,
            Some(BarTap::Save) => self.ctl.save_now(&mut self.ws),
            Some(BarTap::Undo) => self.undo(false),
            None => {}
        }
    }

}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame_ui(ui);
    }

    /// Remembers the desktop sync folder (eframe persistence: it is where the
    /// settings file is).
    #[cfg(not(target_os = "android"))]
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if let Some(d) = &self.ctl.sync_dir {
            storage.set_string(SYNC_DIR_KEY, d.to_string_lossy().into_owned());
        }
    }

    /// The window closes: unsaved edits are drafted, and a settings change not written
    /// yet is (on the phone only started: exit never waits for root).
    fn on_exit(&mut self) {
        if self.drafts.flush() {
            log::info!("draft written");
        }
        self.ctl.finish_settings();
    }
}

impl App {
    /// One frame of the whole app (no `eframe::Frame` needed, so tests can drive it).
    fn frame_ui(&mut self, ui: &mut egui::Ui) {
        self.poll(ui.ctx());
        self.came_back(ui.ctx());
        layout::note_monitor(ui.ctx());
        self.display.apply_zoom(ui.ctx(), ui.max_rect().width());
        // Crisp RuneScape text depends on the screen's scale (not on Interface size,
        // which scales it as it is): re-pick the sizes when it changes.
        let ppp = theme::native_ppp(ui.ctx());
        if ppp != self.display.fonts_ppp {
            self.display.fonts_ppp = ppp;
            theme::size_text(ui.ctx(), &self.display.fonts, self.display.settings.font);
            ui.ctx().request_repaint();
        }
        text_input::poll(ui.ctx());
        let full = ui.max_rect();
        #[cfg(target_os = "android")]
        self.refresh_safe_area(ui.ctx(), full.size());
        ui.painter().rect_filled(full, 0.0, theme::BG);
        let safe = insets::shrink(full, self.safe_area);
        widgets::set_safe_rect(ui.ctx(), safe);
        let back = self.begin_back(ui.ctx());
        if let Some(display) = self.display.zoom_keys(ui.ctx(), full.width()) {
            self.apply(ui.ctx(), Outcome { display: Some(display), ..Outcome::default() });
        }
        self.shortcuts(ui.ctx());
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(safe));
        self.layout(&mut inner);
        // The navigation's colour runs on under the system bar below it, to the screen's
        // edge (painted only).
        if self.room.size.compact() && full.bottom() > safe.bottom() {
            let under = egui::Rect::from_min_max(egui::pos2(full.left(), safe.bottom()), full.max);
            ui.painter().rect_filled(under, 0.0, theme::BAR);
        }
        // Ctrl+F's request is for this frame's search field: none drawn, it is dropped
        // (never kept for a later visit).
        self.swaps_view.focus_search = false;
        self.ground.focus_search = false;
        self.bank.focus_search = false;
        self.accounts.dialogs(ui.ctx(), &mut self.ctl, &self.ws);
        let out = self.accounts.draft_dialog(ui.ctx(), &mut self.ctl, &mut self.ws);
        self.apply(ui.ctx(), out);
        self.change_sheet(ui.ctx());
        let out = self.accounts.confirm_dialog(ui.ctx(), &mut self.ctl, &mut self.ws);
        self.apply(ui.ctx(), out);
        self.accounts.backups_dialog(ui.ctx(), &mut self.ctl, &self.ws);
        self.accounts.restore_dialog(ui.ctx(), &mut self.ctl, &self.ws);
        self.accounts.force_close_dialog(ui.ctx(), &mut self.ctl);
        let out = self.accounts.version_dialog(ui.ctx(), &mut self.ctl, &mut self.ws);
        self.apply(ui.ctx(), out);
        // A remove or reorder made this frame offers its Undo.
        if let Some(w) = self.ws.as_mut() {
            if let Some(snack) = w.session.take_snack() {
                self.toasts.push(Toast::snack(snack.text, w.session.revision(), w.session.source.clone()));
            }
        }
        // An edit tried on a read-only file says why, and offers to edit it anyway.
        if let Some(kind) = self.ws.as_mut().and_then(|w| w.session.take_tried()) {
            if let Some(t) = self.ctl.read_only_toast(&self.ws, kind) {
                self.toasts.push(t);
            }
        }
        if let Some(action) = self.toasts.ui(ui.ctx()) {
            self.toast_action(ui.ctx(), action);
        }
        self.keep_draft(ui.ctx());
        #[cfg(not(target_os = "android"))]
        self.hold_close(ui.ctx());
        #[cfg(not(target_os = "android"))]
        self.fit_window(ui.ctx());
        if matches!(back, Back::Unclaimed | Back::Escape) {
            self.back_fallback(ui.ctx(), back == Back::Unclaimed);
        }
        self.typing = ui.ctx().text_edit_focused();
    }

    /// When the window gets the focus back (the app comes back to the foreground; Android
    /// says so on resume), the open account's files are checked for changes the game made
    /// meanwhile (see [`Controller::check_disk`]).
    fn came_back(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.focused);
        if self.focused.replace(now) == Some(false) && now {
            self.ctl.check_disk(&mut self.ws, false);
        }
    }

    /// Desktop, once, on the first frame that knows the monitor: a window too large for
    /// it (the size it opens at, or a saved one) takes
    /// [`layout::first_window_size`]. One that fits, or is maximized or full screen, is
    /// left alone, as is every later resize. Call at the frame's end: the size asked for
    /// is read at the zoom of the frame's last pass.
    #[cfg(not(target_os = "android"))]
    fn fit_window(&mut self, ctx: &egui::Context) {
        if self.window_fitted || ctx.will_discard() {
            return;
        }
        let Some(monitor) = layout::monitor_size(ctx) else { return };
        self.window_fitted = true;
        if ctx.input(|i| i.viewport().maximized == Some(true) || i.viewport().fullscreen == Some(true)) {
            return;
        }
        // Points at 100 %, as the monitor's size is; half a point of rounding slack.
        let zoom = ctx.zoom_factor();
        let window = ctx.viewport_rect().size() * zoom;
        let most = monitor - layout::WINDOW_MARGIN + egui::Vec2::splat(0.5);
        if window.x > most.x || window.y > most.y {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(layout::first_window_size(Some(monitor)) / zoom));
        }
    }

    /// The window's close while a job runs (desktop): the close is cancelled, the top bar
    /// says what is awaited, and the window closes by itself when the job ends. Closing
    /// would end the process in the middle of a save, a copy, a restore or a delete.
    #[cfg(not(target_os = "android"))]
    fn hold_close(&mut self, ctx: &egui::Context) {
        if self.ctl.busy() {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.close_when_idle = true;
            }
        } else if std::mem::take(&mut self.close_when_idle) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Desktop keyboard shortcuts: Ctrl+S saves (as the session bar's Save does), Ctrl+1..4
    /// pick a screen and Ctrl+, shows Settings, Ctrl+F focuses the search field of Swaps,
    /// Ground items or (at Expanded) the bank inspector's Add items, Ctrl+Z undoes and
    /// Ctrl+Shift+Z redoes. Nothing is saved, no screen switched, the search not
    /// focused and nothing undone while a dialog is open; nothing undone while a menu is
    /// open or a job runs; in a text field Ctrl+Z and Ctrl+Shift+Z are the field's own.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        let typing = ctx.text_edit_focused();
        let (save, find, screen, undo) = ctx.input_mut(|i| {
            let save = i.consume_key(Modifiers::COMMAND, Key::S);
            let find = i.consume_key(Modifiers::COMMAND, Key::F);
            let nums = [Key::Num1, Key::Num2, Key::Num3, Key::Num4];
            let screen = nums.iter().position(|k| i.consume_key(Modifiers::COMMAND, *k)).map(|n| Screen::ALL[n].0);
            let screen = screen.or_else(|| i.consume_key(Modifiers::COMMAND, Key::Comma).then_some(Screen::Settings));
            // Ctrl+Shift+Z first: Ctrl+Z's check ignores Shift.
            let undo = if typing {
                None
            } else if i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) {
                Some(true)
            } else {
                i.consume_key(Modifiers::COMMAND, Key::Z).then_some(false)
            };
            (save, find, screen, undo)
        });
        if ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        // Not under a Choose Option or ⋯ menu either: what it offers is for the state shown.
        if let Some(redo) = undo.filter(|_| !egui::Popup::is_any_open(ctx)) {
            self.undo(redo);
        }
        if save {
            self.ctl.save_now(&mut self.ws);
        }
        if let Some(s) = screen {
            self.screen = s;
        }
        if find {
            match self.screen {
                Screen::Swaps => self.swaps_view.focus_search = true,
                Screen::Ground => self.ground.focus_search = true,
                // The inspector's search; below Expanded the bank has no search field.
                Screen::Bank if self.room.size.expanded() => self.bank.focus_search = true,
                Screen::Accounts | Screen::Bank | Screen::Settings => {}
            }
        }
    }

    /// Takes this frame's Back presses (Android's Back arrives as `Key::BrowserBack`).
    /// Back closes the topmost dialog, popup or menu as Cancel would: it becomes an
    /// Escape press, which egui's modals and popups close on (a modal only when it is
    /// the topmost one, and never while a popup is open over it). A dialog never
    /// confirms on Escape. While a run is in progress Back does nothing.
    ///
    /// A real Escape key press (desktop) with nothing open on top is [`Back::Escape`],
    /// unless a text field had the focus: egui spends that Escape on dropping the focus.
    fn begin_back(&mut self, ctx: &egui::Context) -> Back {
        let presses = ctx.input_mut(|i| i.count_and_consume_key(egui::Modifiers::NONE, egui::Key::BrowserBack));
        if self.ctl.busy() {
            return Back::None;
        }
        // Open last frame: a popup or menu (closes on Escape without consuming it), or
        // a modal (consumes it). Either way the press is spent on closing it.
        let open = egui::Popup::is_any_open(ctx) || ctx.memory(|m| m.top_modal_layer().is_some());
        if presses == 0 {
            let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            return if escape && !open && !self.typing { Back::Escape } else { Back::None };
        }
        ctx.input_mut(|i| {
            i.events.push(egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
        });
        if open {
            Back::Closing
        } else {
            Back::Unclaimed
        }
    }

    /// Back (`leave`) or Escape with nothing open on top: the next step, unless
    /// something this frame took the Escape (e.g. egui cancelling a drag). The screen's
    /// innermost mode closes first (an editor, a panel; see `SwapsView::back`,
    /// `BankView::back`). With none, Back goes on: any other screen goes to Accounts,
    /// Accounts sends the app to the background; Escape stops there. Never discards
    /// anything.
    fn back_fallback(&mut self, ctx: &egui::Context, leave: bool) {
        let taken = !ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if taken {
            return;
        }
        ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let closed = match self.screen {
            Screen::Swaps => self.swaps_view.back(&self.room),
            Screen::Bank => self.bank.back(&self.room),
            Screen::Ground => self.ground.back(),
            Screen::Accounts | Screen::Settings => false,
        };
        if closed {
            ctx.request_repaint();
            return;
        }
        if !leave {
            return;
        }
        if self.screen != Screen::Accounts {
            self.screen = Screen::Accounts;
            ctx.request_repaint();
        } else {
            self.send_to_background();
        }
    }

    /// Moves the app to the background (Android `moveTaskToBack`); elsewhere it does
    /// nothing but count (tests read the count).
    fn send_to_background(&mut self) {
        self.backgrounded += 1;
        #[cfg(target_os = "android")]
        crate::android::move_to_back();
    }

    /// Re-reads the system insets: every frame until they have settled after start,
    /// rotation or resize, and about once a second otherwise (a 180 degree flip keeps
    /// the size; see [`insets::Watch`]).
    #[cfg(target_os = "android")]
    fn refresh_safe_area(&mut self, ctx: &egui::Context, size: egui::Vec2) {
        let ppp = ctx.pixels_per_point();
        let now = ctx.input(|i| i.time);
        if !self.insets_watch.due(size, ppp, now) {
            return;
        }
        // Keep frames coming only while new insets may still arrive after a change.
        if self.insets_watch.settling(now) {
            ctx.request_repaint_after_secs(0.1);
        }
        if let Some(px) = crate::android::insets_px() {
            self.insets_watch.got(now);
            let pts = insets::to_points(px, ppp);
            if pts != self.safe_area {
                self.safe_area = pts;
                log::info!("insets px {px:?} -> points {pts:?} (screen {size:?})");
            }
        }
    }

    /// The room the screens were laid out in last frame.
    #[cfg(test)]
    pub(crate) fn room_for_test(&self) -> Room {
        self.room.clone()
    }

    /// `ui`: the safe area (insets removed), which the size class is measured on. On Compact
    /// the bottom navigation (outermost), then the top bar (none on Settings), then the
    /// screen; on Medium and Expanded the top bar, then the screen. The job strip is the
    /// screen's: above its action bar, or at its bottom on a screen without one.
    fn layout(&mut self, ui: &mut egui::Ui) {
        herb_labels::install(ui.ctx(), self.display.settings);
        self.room = Room::of(ui.max_rect().size());
        self.room.job = self.ctl.job_label_any().map(str::to_owned);
        // Settings is the app's, not the open account's: no session bar there (and on
        // Compact no top bar, unless a close waits).
        let session = self.screen != Screen::Settings;
        if self.room.size.compact() {
            self.layout_compact(ui, session);
        } else {
            self.layout_wide(ui, session);
        }
        self.layout_screen(ui);
    }

    /// Compact: the bottom navigation, and the top bar only with the session bar
    /// (`session`) or while a close waits.
    fn layout_compact(&mut self, ui: &mut egui::Ui, session: bool) {
        // Its height known from the first frame (else that frame lays it out too low).
        let nav = egui::Panel::bottom("nav").frame(egui::Frame::new().fill(theme::BAR)).resizable(false).exact_size(widgets::bottom_nav_height());
        let nav = nav.show(ui, |ui| {
            let mut screen = self.screen;
            if widgets::bottom_nav(ui, &mut screen, &Screen::NAV) {
                self.screen = screen;
            }
        });
        widgets::claim_bottom(ui.ctx(), nav.response.rect.top());
        #[cfg(not(target_os = "android"))]
        let waiting = self.close_when_idle && self.ctl.busy();
        #[cfg(target_os = "android")]
        let waiting = false;
        if session || waiting {
            self.top_panel(ui, session);
        }
    }

    /// Medium and Expanded: the top bar always (the screens are in it).
    fn layout_wide(&mut self, ui: &mut egui::Ui, session: bool) {
        self.top_panel(ui, session);
    }

    /// The top bar's panel (see [`App::top_bar`]).
    fn top_panel(&mut self, ui: &mut egui::Ui, session: bool) {
        let bar = egui::Frame::new().fill(theme::BAR).inner_margin(egui::Margin::symmetric(theme::SPACE_S as i8, theme::SPACE_S as i8));
        egui::Panel::top("top").frame(bar).show(ui, |ui| self.top_bar(ui, session));
    }

    /// The open screen, below the bars.
    fn layout_screen(&mut self, ui: &mut egui::Ui) {
        // On the phone the screens' content starts one gutter in (Swaps and Ground items
        // keep it in their own frames, under a full-width action bar).
        let sides = if self.room.size.compact() { theme::SCREEN_GUTTER } else { theme::SPACE_S };
        let frame = egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(sides as i8, theme::SPACE_S as i8));
        if self.screen.edits() && self.ws.is_none() {
            session_bar::job_strip(ui, &self.room);
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                if session_bar::no_account(ui) {
                    self.screen = Screen::Accounts;
                }
            });
            return;
        }
        self.read_only_strip(ui);
        match self.screen {
            Screen::Accounts => {
                session_bar::job_strip(ui, &self.room);
                let out = egui::CentralPanel::default().frame(frame).show(ui, |ui| self.accounts.ui(ui, &self.room, &mut self.ctl, &mut self.ws)).inner;
                self.apply(ui.ctx(), out);
            }
            Screen::Settings => {
                session_bar::job_strip(ui, &self.room);
                let out = egui::CentralPanel::default()
                    .frame(frame)
                    .show(ui, |ui| {
                        let items = ItemsInfo {
                            count: self.items.db.len(),
                            busy: self.items_busy(),
                            error: self.items.error.as_deref(),
                            fonts: &self.display.fonts,
                            fonts_rebuilding: self.display.fonts_rx.is_some(),
                            display: self.display.settings,
                            menus: MenusInfo {
                                busy: if self.menus.load.is_some() {
                                    Some("Reading the game menus…")
                                } else {
                                    self.menus.rx.is_some().then_some(if self.menus.forced {
                                        "Building the game menus…"
                                    } else {
                                        "Checking for newer game menus…"
                                    })
                                },
                                status: menus::status(self.menus.index.as_deref()),
                                unchecked: self.menus.unchecked,
                                available: self.menus.available,
                                built: self.menus.index.is_some(),
                            },
                        };
                        self.settings.ui(ui, &self.room, &mut self.ctl, &self.ws, items)
                    })
                    .inner;
                self.apply(ui.ctx(), out);
            }
            Screen::Bank => {
                let items_busy = self.items_busy();
                egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ui, |ui| {
                    let mut items =
                        Items {
                            db: &self.items.db,
                            icons: &mut self.icons,
                            loading: items_busy,
                            error: self.items.error.as_deref(),
                            menus: self.menus.index.as_deref(),
                        };
                    self.bank.ui(ui, &self.room, self.ws.as_mut().map(|w| &mut w.session), &mut items);
                });
            }
            Screen::Swaps => {
                // No margin: the view's action bar spans the full width.
                egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ui, |ui| {
                    if let Some(w) = &mut self.ws {
                        self.swaps_view.ui(ui, &self.room, &mut w.session, self.menus.index.as_deref(), &self.items.db, &mut self.icons);
                    }
                });
            }
            Screen::Ground => {
                // No margin: the view's action bar spans the full width.
                egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ui, |ui| {
                    self.ground.ui(ui, &self.room, self.ws.as_mut().map(|w| &mut w.session), self.menus.index.as_deref(), &self.items.db, &mut self.icons);
                });
            }
        }
    }
}

#[cfg(test)]
#[path = "app_ui_tests.rs"]
mod ui_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Parsed;
    use crate::ui::bank::state_of;
    use osrs_sync::{AccountId, FileKind, Layout, MemFs, Place, SaveTarget};

    #[test]
    fn old_items_cache_loads_without_download() {
        let dir = std::env::temp_dir().join(format!("bankstander-old-items-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("items.json");
        let old = r#"[{"id":5295,"name":"Ranarr seed","icon_file":"Ranarr seed 1.png","icons":["Ranarr seed 5.png"],"variant":false}]"#;
        std::fs::write(&path, old).unwrap();
        // A list saved by an older build is used as it is, never downloaded again.
        let db = load_item_db(&dir).unwrap();
        assert_eq!(db.get(5295).unwrap().name, "Ranarr seed");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The u0 fixtures as the main account's copy, `current/u0-<id>/`.
    fn fixture_copy() -> Workspace {
        let fs = MemFs::new();
        let layout = Layout::android_default();
        let main = AccountId::fixture(Place::U0);
        let fixtures: [(FileKind, &[u8]); 3] = [
            (FileKind::EntrySwaps, include_bytes!("../../osrs-formats/tests/fixtures/swaps_u0.dat")),
            (FileKind::EntrySwapsAlt, include_bytes!("../../osrs-formats/tests/fixtures/swapsalt_u0.dat")),
            (FileKind::Preferences2, include_bytes!("../../osrs-formats/tests/fixtures/prefs_u0.dat")),
        ];
        for (k, bytes) in fixtures {
            fs.put(&layout.current_path(&main, k).to_string_lossy(), bytes);
        }
        let target = SaveTarget::current(&layout, &main);
        Workspace::load(&fs, layout, target)
    }

    #[test]
    fn reads_u0_copy_from_current_folder() {
        let ws = fixture_copy();
        assert!(ws.session.dirty().is_empty(), "{:?}", ws.session.dirty());
        let tags = state_of(&ws.session).unwrap().tags;
        assert_eq!(tags.len(), 6);
        assert_eq!(tags[0].name, "farming ");
        assert_eq!(tags[0].items.len(), 46);
    }

    #[test]
    fn locked_or_missing_prefs_explain_themselves() {
        let mut ws = fixture_copy();
        ws.session.set_prefs_for_test(Parsed::Locked("unknown file version \"6\"".into()));
        let e = state_of(&ws.session).unwrap_err();
        assert!(e.contains("preferences2.dat") && e.contains("version"), "{e}");
        ws.session.set_prefs_for_test(Parsed::Missing);
        assert!(state_of(&ws.session).unwrap_err().contains("missing"));
    }

    #[test]
    fn count_label_groups_thousands_without_breaks() {
        assert_eq!(count_label(16265, "item"), "16\u{a0}265\u{a0}items");
        assert_eq!(count_label(1234567, "item"), "1\u{a0}234\u{a0}567\u{a0}items");
        assert_eq!(count_label(1, "item"), "1\u{a0}item");
        assert_eq!(count_label(0, "item"), "0\u{a0}items");
        assert!(!count_label(16265, "item").contains(' '), "no breakable spaces");
    }
}
