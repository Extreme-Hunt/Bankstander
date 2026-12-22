//! Settings, behind the gear: what is app-wide rather than per account. Setup first (on
//! the desktop the game folder, then the backups folder and "Open folder…"); Display; the
//! item list, fonts and menus; Keep backups; the Results log, closed at first; the build and
//! Licences.
//!
//! The jobs, the Results log and "Keep backups" belong to the [`Controller`], which runs
//! them; Settings shows them, and keeps only what is being typed.

use eframe::egui::{self, RichText};
use osrs_sync::retention::{self, Keep};
use osrs_sync::{AccountId, Refused, Subject};

use crate::controller::report::{line_text, refusal_line};
use crate::controller::{running_text, Controller, Outcome, Refusal, Toast, ToastKind, FORCE_CLOSE};
use crate::settings::{DisplaySettings, LabelLength};
use crate::settings::DragHold;
use crate::session::Workspace;
use crate::ui::accounts::{button_if, error_line};
use crate::ui::layout::{self, Room, READABLE_W};
use crate::ui::theme::{FontChoice, DANGER as FAIL, SUCCESS as OK};
use crate::ui::{theme, widgets};

/// Space between sections.
const GAP: f32 = theme::SPACE_S;

/// Under "Keep backups": what the Custom number counts.
const KEEP_NOTE: &str = "Counted per account: a backup is the files one Save, Copy settings, Restore or Back up now backed up together, kept or deleted whole. With Custom, each of them keeps this many and deletes older ones; the newest backup of each file is always kept.";

/// The most digits the Custom number takes: up to 9999 backups, well within what
/// `retention` parses (a `u32`).
const KEEP_DIGITS: usize = 4;

/// "Keep backups" as it is being changed: "Custom" (`last`: keep the last `n`) or
/// "Forever", and the number as typed (digits only).
#[derive(Debug, Clone, PartialEq, Eq)]
struct KeepEdit {
    last: bool,
    n: String,
}

impl KeepEdit {
    /// The saved setting, as the controls show it (Forever offers Custom at its default).
    fn of(k: Keep) -> KeepEdit {
        match k {
            Keep::Forever => KeepEdit { last: false, n: retention::DEFAULT_LAST.to_string() },
            Keep::Last(n) => KeepEdit { last: true, n: n.to_string() },
        }
    }

    /// The setting chosen, if it is one: Custom's number must be at least 5.
    fn keep(&self) -> Option<Keep> {
        if !self.last {
            return Some(Keep::Forever);
        }
        self.n.parse().ok().and_then(Keep::last)
    }
}

/// The game menus' state shown in Settings.
pub struct MenusInfo {
    /// What the running check or refresh is doing, if one runs.
    pub busy: Option<&'static str>,
    /// What menus are in use.
    pub status: String,
    /// The start-up check couldn't reach the server.
    pub unchecked: bool,
    /// A newer cache is out (its id): offered under the Menus row, whose button then
    /// reads "Update" ("Update menus").
    pub available: Option<u32>,
    /// Menus were built (are in use). Until then the button reads "Build" ("Build
    /// menus"), as the start-up offer does.
    pub built: bool,
}

/// A section Settings can be asked to show (see [`SettingsScreen::scroll_to`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsSection {
    GameFolder,
}

/// Item-list state shown in Settings.
pub struct ItemsInfo<'a> {
    pub count: usize,
    pub busy: bool,
    pub error: Option<&'a str>,
    /// The RuneScape faces built.
    pub fonts: &'a crate::fonts::RsFonts,
    /// The start's rebuild of fonts saved by an older build runs (see `App::rebuild_old_fonts`).
    pub fonts_rebuilding: bool,
    pub menus: MenusInfo,
    /// The Display settings in use.
    pub display: DisplaySettings,
}

pub struct SettingsScreen {
    /// The folder of the app's log (`file_log`), which "Copy log" reads.
    log_dir: std::path::PathBuf,
    /// Beside "Copy log": what the last one did, when it didn't fail (a failure is a
    /// toast).
    log_note: Option<String>,
    /// A copy the phone hasn't answered yet: its request (`native_bus`) and the number of
    /// lines.
    copying: Option<(u64, usize)>,
    /// The third-party notices are shown ("Licences").
    licences: bool,
    /// "Keep backups" being changed, when it differs from the saved setting.
    keep_edit: Option<KeepEdit>,
    /// Apply was pressed on a number too small: "Keep at least 5 backups." shows (until
    /// the number is fine), even while the field is still being typed into.
    keep_refused: bool,
    /// The section to scroll to the top when Settings is next drawn.
    pub(crate) scroll_to: Option<SettingsSection>,
}

/// The log lines "Copy log" copies, the newest last.
const LOG_LINES: usize = 200;

impl SettingsScreen {
    /// Settings whose "Copy log" reads the log in `log_dir`.
    pub fn new(log_dir: std::path::PathBuf) -> SettingsScreen {
        SettingsScreen { log_dir, log_note: None, copying: None, licences: false, keep_edit: None, keep_refused: false, scroll_to: None }
    }

    /// Waits for the phone's answer to copy request `id` of `n` lines, as an Android
    /// "Copy log" does.
    #[cfg(test)]
    pub(crate) fn await_copy_for_test(&mut self, id: u64, n: usize) {
        crate::native_bus::requests().start(id);
        self.copying = Some((id, n));
    }

    #[cfg_attr(target_os = "android", allow(unused_variables))]
    pub fn ui(&mut self, ui: &mut egui::Ui, _room: &Room, ctl: &mut Controller, ws: &Option<Workspace>, items: ItemsInfo) -> Outcome {
        let mut out = Outcome::default();
        let to_game_folder = self.scroll_to.take() == Some(SettingsSection::GameFolder);
        // One readable column at every size: the whole width when narrower.
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            layout::readable(ui, READABLE_W, |ui| {
                error_line(ui, ctl);
                #[cfg(not(target_os = "android"))]
                folders_section(ui, ctl, ws, to_game_folder);
                display_section(ui, items.display, items.fonts.usable(), &mut out);
                ui.add_space(GAP);
                items_section(ui, ctl, &items, &mut out);
                ui.add_space(GAP);
                self.retention_section(ui, ctl);
                ui.add_space(GAP);
                self.log_section(ui, ctl, &mut out, !to_game_folder);
                ui.add_space(GAP);
                ui.horizontal_wrapped(|ui| {
                    widgets::muted(ui, crate::BUILD_LABEL);
                    if button_if(ui, true, "Licences") {
                        self.licences = true;
                    }
                });
            });
        });
        self.licences_dialog(ui.ctx());
        out
    }

    /// "Keep backups": "Forever" or "Custom" (keep that many, at least 5), and Apply. A
    /// setting that would delete backups asks first (see `ask_retention`). A number too
    /// small says so once it is done with: when the field loses focus, or Apply (which
    /// then changes nothing) is pressed.
    fn retention_section(&mut self, ui: &mut egui::Ui, ctl: &mut Controller) {
        let idle = ctl.idle();
        let no_folder = ctl.layout().is_none();
        let mut apply = None;
        widgets::panel(ui, None, |ui| {
            widgets::collapsible(ui, "sync-retention", "Keep backups", true, |ui| {
                let Some(saved) = ctl.keep() else {
                    let text = if no_folder {
                        "Choose the Backups folder first: the setting is kept there."
                    } else {
                        "Not read yet: Refresh on Accounts reads it."
                    };
                    widgets::muted(ui, text);
                    return;
                };
                widgets::muted(ui, KEEP_NOTE);
                let mut edit = self.keep_edit.clone().unwrap_or_else(|| KeepEdit::of(saved));
                widgets::segmented(ui, &mut edit.last, &[(false, "Forever"), (true, "Custom")]);
                if edit.last {
                    let hint = format!("{} or more", retention::MIN_KEEP);
                    let r = crate::text_input::number_field(ui, "sync-keep-n", &mut edit.n, &hint, 90.0, KEEP_DIGITS);
                    let typing = crate::text_input::typing_in(ui, "sync-keep-n", &r);
                    if edit.keep().is_none() && (self.keep_refused || !typing) {
                        ui.label(RichText::new(format!("Keep at least {} backups.", retention::MIN_KEEP)).color(FAIL));
                    }
                }
                let chosen = edit.keep();
                // A number too small can be applied: Apply then says why it can't.
                if button_if(ui, idle && chosen != Some(saved), "Apply") {
                    apply = chosen;
                    self.keep_refused = chosen.is_none();
                }
                if chosen.is_some() {
                    self.keep_refused = false;
                }
                self.keep_edit = (edit != KeepEdit::of(saved)).then_some(edit);
            });
        });
        if let Some(k) = apply {
            if ctl.ask_retention(k) {
                self.keep_edit = None;
            }
        }
    }

    /// "Licences": the third-party notices the app carries (`crate::notices`).
    fn licences_dialog(&mut self, ctx: &egui::Context) {
        if !self.licences {
            return;
        }
        // Over a thousand paragraphs: only those in view are laid out (P3-1).
        let header = |ui: &mut egui::Ui| {
            ui.label(RichText::new(ITEM_DATA_LINE).small().color(theme::TEXT));
        };
        let closed = widgets::paragraphs_dialog(ctx, "settings-licences", "Licences", header, crate::notices::paragraphs(), theme::TEXT);
        if closed {
            self.licences = false;
        }
    }
}

/// Where the item list and the item pictures come from, shown first under "Licences".
pub(crate) const ITEM_DATA_LINE: &str = "Item data: OSRS Wiki (CC BY-NC-SA 3.0). Item icons and herb labels: RuneLite.";

impl SettingsScreen {
    /// "Results": "Copy log", then the last runs, newest first; closed at first. A finished
    /// run without a toast of its own (or a toast's Details) opens it and, if `may_scroll`,
    /// scrolls it into view. Failures not yet seen open are counted in its header
    /// ("Results · 1 failed"), so one in a run that wasn't scrolled to is never hidden.
    fn log_section(&mut self, ui: &mut egui::Ui, ctl: &mut Controller, out: &mut Outcome, may_scroll: bool) {
        self.take_copy_answer(out);
        let show = ctl.take_scroll();
        let title = match ctl.unseen_failures() {
            0 => "Results".to_string(),
            n => format!("Results \u{b7} {n} failed"),
        };
        let mut seen = false;
        let accounts = &ctl.accounts;
        let label = |a: &AccountId| accounts.label(a);
        // The game's process is often still cached after the user left it: offer to stop it.
        let (phone, idle) = (ctl.phone(), !ctl.busy() && !ctl.prompts.force_close);
        let mut ask_force = false;
        let r = widgets::panel(ui, None, |ui| {
            if show {
                widgets::open_collapsible(ui, "sync-results");
            }
            widgets::collapsible(ui, "sync-results", &title, false, |ui| {
                seen = true;
                ui.horizontal_wrapped(|ui| {
                    if button_if(ui, self.copying.is_none(), "Copy log") {
                        self.copy_log(ui.ctx(), out);
                    }
                    if let Some(note) = &self.log_note {
                        widgets::muted(ui, note);
                    }
                });
                for run in ctl.results().iter() {
                    ui.separator();
                    ui.label(RichText::new(format!("{}  {}", run.at, run.title)).text_style(theme::label_style()).color(theme::GOLD_INK));
                    match &run.result {
                        // The game running: said as its toast says it, with the same button.
                        Err(Refusal::Sync(Refused::GameRunning)) => {
                            ui.label(RichText::new(running_text(&run.title)).color(FAIL));
                            if phone && button_if(ui, idle, FORCE_CLOSE) {
                                ask_force = true;
                            }
                        }
                        Err(r) => {
                            ui.label(RichText::new(refusal_line(r, &label)).color(FAIL));
                        }
                        Ok(rep) => {
                            for l in &rep.lines {
                                // Backups and skips are the quieter lines; copies and failures stand out.
                                let color = match (&l.subject, l.ok) {
                                    (_, false) => FAIL,
                                    (Some(Subject::Backup(_) | Subject::BackupThere(_) | Subject::Skipped { .. }), true) => theme::MUTED,
                                    _ => theme::TEXT,
                                };
                                ui.label(RichText::new(line_text(l, &run.base, &label)).color(color));
                            }
                            if rep.failures > 0 {
                                ui.label(RichText::new(format!("{} failed or missing", rep.failures)).color(FAIL));
                            } else {
                                ui.label(RichText::new("Done").color(OK));
                            }
                        }
                    }
                }
            });
        });
        ctl.prompts.force_close |= ask_force;
        if seen {
            ctl.results_seen();
        }
        if show && may_scroll {
            r.scroll_to_me(Some(egui::Align::TOP));
        }
    }

    /// "Copy log": the log's last [`LOG_LINES`] lines to the clipboard (Android: the
    /// phone's, which answers later), so a log reaches any messenger without adb.
    fn copy_log(&mut self, ctx: &egui::Context, out: &mut Outcome) {
        self.log_note = None;
        let Some(text) = crate::file_log::tail(&self.log_dir, LOG_LINES) else {
            self.log_note = Some("No log yet.".into());
            return;
        };
        let n = text.lines().count();
        match put_on_clipboard(ctx, text) {
            Ok(Some(id)) => self.copying = Some((id, n)),
            Ok(None) => self.copied(n, Ok(()), out),
            Err(e) => self.copied(n, Err(e), out),
        }
    }

    /// The phone's answer to the copy under way, once it came.
    fn take_copy_answer(&mut self, out: &mut Outcome) {
        let Some((id, n)) = self.copying else { return };
        if let Some(answer) = crate::native_bus::requests().take(id) {
            self.copying = None;
            self.copied(n, answer.map_or(Ok(()), Err), out);
        }
    }

    /// A copy of `n` lines ended: "Copied…" beside the button, or a Failed toast.
    fn copied(&mut self, n: usize, r: Result<(), String>, out: &mut Outcome) {
        match r {
            Ok(()) => self.log_note = Some(format!("Copied the last {n} lines.")),
            Err(e) => out.toasts.push(Toast::new(format!("Could not copy the log: {e}"), ToastKind::Failed, Vec::new())),
        }
    }
}

/// Desktop: "Game folder", where the PC client keeps its accounts (Auto, or one chosen),
/// scrolled to the top if `show_game_folder`; the folder holding the backups (and the
/// copies), "Backups folder", with its "Choose…"; and "Open folder…", to edit any folder holding the three files.
#[cfg(not(target_os = "android"))]
fn folders_section(ui: &mut egui::Ui, ctl: &mut Controller, ws: &Option<Workspace>, show_game_folder: bool) {
    if ctl.phone() {
        return;
    }
    let idle = ctl.idle();
    let game_folder = game_folder_panel(ui, ctl, idle);
    if show_game_folder {
        game_folder.scroll_to_me(Some(egui::Align::Min));
    }
    ui.add_space(GAP);
    widgets::panel(ui, Some("Backups folder"), |ui| {
        if let Some(n) = ctl.sync_dir_note() {
            widgets::muted(ui, n);
        }
        ui.horizontal_wrapped(|ui| {
            match &ctl.sync_dir {
                Some(d) => ui.label(RichText::new(d.display().to_string()).color(theme::TEXT)),
                None => ui.label(RichText::new("not chosen").color(FAIL)),
            };
            if button_if(ui, idle, "Choose…") {
                ctl.choose_sync_dir();
            }
        });
        ui.separator();
        widgets::muted(ui, "Advanced: edit any folder holding the three files.");
        if button_if(ui, idle, "Open folder…") {
            open_folder_dialog(ctl, ws);
        }
    });
    ui.add_space(GAP);
}

/// "Game folder": the PC client's folder in use (Auto's find, or the one chosen, with why
/// it isn't used when it isn't), "Choose game folder…" and "Use Auto".
#[cfg(not(target_os = "android"))]
fn game_folder_panel(ui: &mut egui::Ui, ctl: &mut Controller, idle: bool) -> egui::Response {
    let g = ctl.game_folder();
    let (mut choose, mut auto) = (false, false);
    let r = widgets::panel(ui, Some("Game folder"), |ui| {
        widgets::muted(ui, "Where the game client keeps its accounts: the Old School Runescape folder, holding users/.");
        match &g.chosen {
            None => match g.found.split_first() {
                Some((first, others)) => {
                    ui.label(RichText::new(format!("Auto: {}", first.dir.display())).color(theme::TEXT));
                    if !others.is_empty() {
                        let list: Vec<String> = others.iter().map(|c| c.dir.display().to_string()).collect();
                        widgets::muted(ui, format!("Also found: {}. Choose one to use it instead.", list.join(", ")));
                    }
                }
                None if !g.looked => {
                    widgets::muted(ui, "Auto: looking for it (Refresh on Accounts)…");
                }
                None => {
                    ui.label(RichText::new("Auto: no game folder found").color(FAIL));
                    widgets::muted(ui, "If the game is installed, choose its folder (under Wine or Steam on Linux: inside the prefix's drive_c/users/<name>/AppData/Local/Jagex).");
                }
            },
            Some(dir) => {
                ui.label(RichText::new(dir.display().to_string()).color(theme::TEXT));
                if let Some(p) = g.problem() {
                    ui.label(RichText::new(p).color(FAIL));
                }
            }
        }
        if let Some(r) = &g.refused {
            ui.label(RichText::new(r).color(FAIL));
        }
        ui.horizontal_wrapped(|ui| {
            choose = button_if(ui, idle, "Choose game folder…");
            auto = button_if(ui, idle && g.chosen.is_some(), "Use Auto");
        });
    });
    // Acted on once the panel's borrow of `ctl` ends.
    if choose {
        ctl.choose_game_folder();
    } else if auto {
        ctl.auto_game_folder();
    }
    r
}

/// "Open folder…": picks a folder of game files (desktop) and opens it.
#[cfg(not(target_os = "android"))]
fn open_folder_dialog(ctl: &mut Controller, ws: &Option<Workspace>) {
    let Some(dir) = rfd::FileDialog::new().set_title("Open a folder of game files").pick_folder() else {
        return;
    };
    ctl.open_folder(ws, &dir);
}

/// "Item list, fonts and menus": a row per resource (see [`resource_row`]), an error or
/// an offer on a line under its row, and where fonts and menus come from.
fn items_section(ui: &mut egui::Ui, ctl: &mut Controller, items: &ItemsInfo, out: &mut Outcome) {
    let idle = ctl.idle();
    widgets::panel(ui, None, |ui| {
        widgets::collapsible(ui, "sync-items", "Item list, fonts and menus", true, |ui| {
            let name_w = ["Item list", "Fonts", "Menus"].iter().map(|n| name_text(ui, n).size().x).fold(0.0, f32::max) + theme::SPACE_M;
            let count = crate::app::count_label(items.count, "item");
            let busy = items.busy.then_some("Downloading the item list…");
            if resource_row(ui, name_w, "Item list", busy, &count, ("Refresh", "Refresh item list", !items.busy)) {
                out.refresh_items = true;
            }
            if let Some(e) = items.error {
                under_row(ui, name_w, RichText::new(e).color(theme::DANGER));
            }
            let fonts = fonts_status(items.fonts, items.display.font, items.fonts_rebuilding);
            let running = ctl.job_label_any() == Some(crate::controller::FONTS_JOB);
            let busy = if items.fonts_rebuilding { Some(fonts.as_str()) } else { running.then_some(crate::controller::FONTS_JOB) };
            if resource_row(ui, name_w, "Fonts", busy, &fonts, ("Refresh", "Refresh fonts", idle && !items.fonts_rebuilding)) {
                ctl.refresh_fonts();
            }
            let menus = &items.menus;
            let offer = menus.available.filter(|_| menus.busy.is_none());
            let button = if offer.is_some() {
                ("Update", "Update menus", true)
            } else if !menus.built {
                ("Build", "Build menus", menus.busy.is_none())
            } else {
                ("Refresh", "Refresh menus", menus.busy.is_none())
            };
            if resource_row(ui, name_w, "Menus", menus.busy, &menus.status, button) {
                out.refresh_menus = true;
            }
            if menus.unchecked && menus.busy.is_none() {
                under_row(ui, name_w, RichText::new("Couldn't check for newer menus").small().color(theme::MUTED));
            }
            if let Some(id) = offer {
                under_row(ui, name_w, RichText::new(crate::menus::offer(id)).color(theme::GOLD_INK));
            }
            ui.add_space(theme::SPACE_XS);
            widgets::muted(ui, "Fonts and menus are built from the game cache on archive.openrs2.org.");
        });
    });
}

/// The least room a status keeps beside its button in "Item list, fonts and menus": with
/// less (a narrow phone) the button goes under the status.
const STATUS_MIN_W: f32 = 160.0;

/// A resource's name in "Item list, fonts and menus", laid out.
fn name_text(ui: &egui::Ui, name: &str) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout_no_wrap(name.to_owned(), egui::TextStyle::Body.resolve(ui.style()), theme::LABEL)
}

/// One row of "Item list, fonts and menus": `name` in the first `name_w` points, then
/// `status` (while `busy`, a spinner and what runs instead), and the button `(text,
/// accessible name, enabled)` ending at the right, so every row's button ends at one x;
/// the name and the status's first line are level with the button's middle. Where the
/// status would keep less than [`STATUS_MIN_W`] beside the button (a narrow phone), the
/// button goes under the status, starting where it starts (never after its text). True
/// when the button is pressed.
fn resource_row(ui: &mut egui::Ui, name_w: f32, name: &str, busy: Option<&str>, status: &str, (text, label, enabled): (&str, &str, bool)) -> bool {
    use egui::{pos2, vec2, Align, Layout, Rect, UiBuilder};
    let room = ui.available_rect_before_wrap();
    let gap = theme::SPACE_M;
    let (bw, bh) = (widgets::button_width(ui, text), widgets::button_height(ui));
    let beside = room.width() - name_w - gap - bw >= STATUS_MIN_W;
    let pad = if beside { ((bh - ui.text_style_height(&egui::TextStyle::Body)) / 2.0).max(0.0) } else { 0.0 };
    let status_right = if beside { room.right() - gap - bw } else { room.right() };
    let column = |ui: &mut egui::Ui, part: &str, rect: Rect| {
        ui.new_child(UiBuilder::new().id_salt((name, part)).max_rect(rect).layout(Layout::top_down(Align::Min)))
    };
    let top = room.top() + pad;
    let mut n = column(ui, "name", Rect::from_min_max(pos2(room.left(), top), pos2(room.left() + name_w, room.bottom())));
    n.add(egui::Label::new(name_text(ui, name)).selectable(false));
    let mut s = column(ui, "status", Rect::from_min_max(pos2(room.left() + name_w, top), pos2(status_right, room.bottom())));
    match busy {
        // The spinner beside the whole text: wrapped lines start after it.
        Some(what) => {
            s.horizontal_top(|ui| {
                ui.spinner();
                ui.add(egui::Label::new(RichText::new(what).color(theme::TEXT)).wrap());
            });
        }
        None => {
            s.add(egui::Label::new(RichText::new(status).color(theme::TEXT)).wrap());
        }
    }
    let at = if beside { pos2(room.right() - bw, room.top()) } else { pos2(room.left() + name_w, s.min_rect().bottom() + theme::SPACE_XS) };
    let mut b = column(ui, "button", Rect::from_min_size(at, vec2(bw, bh)));
    let pressed = b.add_enabled(enabled, |ui: &mut egui::Ui| widgets::button_named(ui, text, label)).clicked();
    let bottom = n.min_rect().bottom().max(s.min_rect().bottom()).max(b.min_rect().bottom());
    ui.advance_cursor_after_rect(Rect::from_min_max(room.min, pos2(room.right(), bottom)));
    pressed
}

/// A line under a row of "Item list, fonts and menus" (its error, the menus' offer),
/// starting where the row's status starts.
fn under_row(ui: &mut egui::Ui, name_w: f32, text: RichText) {
    let room = ui.available_rect_before_wrap();
    let rect = egui::Rect::from_min_max(egui::pos2(room.left() + name_w, room.top()), room.max);
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    c.add(egui::Label::new(text).wrap());
    ui.advance_cursor_after_rect(c.min_rect());
}

/// "{which}: hold before dragging (ms)" ("(ms, touch screens)" on the desktop): a number field (digits only, the phone's number
/// keyboard) put in use as it is typed if 0 to 1000 (otherwise a note says so and the
/// setting is kept), a help line, and a "Reset to default" (disabled at the default)
/// read out with the setting's name. What is typed is kept while it isn't the setting.
fn hold_setting(ui: &mut egui::Ui, which: &str, help: &str, hold: &mut DragHold) {
    // A mouse never waits (see `widgets::drag_gesture_held`): on the desktop it is for a
    // touch screen, so it says so; a touch laptop still needs it.
    let title = if widgets::android_like() { format!("{which}: hold before dragging (ms)") } else { format!("{which}: hold before dragging (ms, touch screens)") };
    let typed_id = egui::Id::new(("hold-setting-typed", which));
    ui.add_space(theme::SPACE_S);
    ui.label(RichText::new(&title).color(theme::TEXT));
    widgets::muted(ui, help);
    let mut text = ui.data(|d| d.get_temp::<String>(typed_id)).unwrap_or_else(|| hold.ms().to_string());
    crate::text_input::number_field(ui, &format!("hold-ms-{which}"), &mut text, "0 to 1000", 90.0, 4);
    match text.parse::<u16>().ok().and_then(DragHold::from_ms) {
        Some(h) => *hold = h,
        None => {
            ui.label(RichText::new(format!("0 to {} ms.", DragHold::MAX_MS)).color(FAIL));
        }
    }
    widgets::muted(ui, "0 = drag at once; swipe on empty space to scroll.");
    let reset = ui.add_enabled(*hold != DragHold::default(), |ui: &mut egui::Ui| widgets::button_named(ui, "Reset to default", &format!("Reset {title} to default")));
    if reset.clicked() {
        *hold = DragHold::default();
        text = hold.ms().to_string();
    }
    ui.data_mut(|d| {
        if text == hold.ms().to_string() {
            d.remove::<String>(typed_id);
        } else {
            d.insert_temp(typed_id, text);
        }
    });
}

/// Under "Interface size" when only 100 % fits the screen.
pub(crate) const LONE_SIZE_NOTE: &str = "Larger sizes need a bigger screen.";

/// "Interface size": the zoom steps that fit the screen (`layout::offered_scales`), the
/// one in use selected (on the desktop the default until one is picked, see
/// `layout::auto_scale`; on the phone 100 %; a pick with no room now, the step it falls
/// back to), zooming over the system's density. A lone 100 % says why.
fn interface_size(ui: &mut egui::Ui, s: &mut DisplaySettings) {
    ui.label(RichText::new("Interface size").color(theme::TEXT));
    let mut pct = (ui.ctx().zoom_factor() * 100.0).round() as u16;
    let steps: Vec<(u16, String)> = layout::offered_scales(ui.ctx()).into_iter().map(|p| (p, format!("{p}%"))).collect();
    let options: Vec<(u16, &str)> = steps.iter().map(|(p, l)| (*p, l.as_str())).collect();
    // The selected step may stand in for a pick with no room now: a tap on it picks it.
    if let Some(p) = widgets::segmented_tapped(ui, &mut pct, &options, |l| format!("Interface size {l}")).filter(|&p| s.ui_scale != Some(p)) {
        s.ui_scale = Some(p);
    }
    if steps.len() == 1 {
        widgets::muted(ui, LONE_SIZE_NOTE);
    }
    if !widgets::android_like() {
        widgets::muted(ui, "Also Ctrl+= and Ctrl+- (Ctrl+0: 100%).");
    }
    ui.add_space(theme::SPACE_S);
}

/// The fonts line: whether the text is in the RuneScape faces (chosen and usable), else
/// how many of the three faces the text uses are built.
fn fonts_status(rs: &crate::fonts::RsFonts, choice: FontChoice, rebuilding: bool) -> String {
    let built = [&rs.plain11, &rs.plain12, &rs.bold12].iter().filter(|f| f.is_some()).count();
    match built {
        _ if rebuilding => "Updating the RuneScape fonts…".to_string(),
        _ if theme::rs_in_use(rs, choice) => "RuneScape fonts in use".to_string(),
        _ if rs.usable() => "RuneScape fonts built; Font is Noto Sans".to_string(),
        3 => "The RuneScape fonts can't be read; Refresh fonts builds them again (until then, Noto Sans is used)".to_string(),
        0 => "RuneScape fonts not built yet; Refresh fonts builds them (until then, Noto Sans is used)".to_string(),
        n => format!("{n} of 3 RuneScape fonts built; Refresh fonts builds the rest (until then, Noto Sans is used)"),
    }
}

/// "Font": the RuneScape faces or Noto Sans for every text; RuneScape not built yet (or
/// not all of it) says Noto Sans is used meanwhile.
fn font_choice(ui: &mut egui::Ui, s: &mut DisplaySettings, rs_usable: bool) {
    ui.label(RichText::new("Font").color(theme::TEXT));
    let options = [(FontChoice::RuneScape, "RuneScape"), (FontChoice::NotoSans, "Noto Sans")];
    widgets::segmented_named(ui, &mut s.font, &options, |l| format!("Font {l}"));
    if s.font == FontChoice::RuneScape && !rs_usable {
        widgets::muted(ui, "The RuneScape fonts aren't built yet: Noto Sans is used until they are.");
    } else if s.font == FontChoice::RuneScape && !theme::rs_crisp(ui.ctx()) {
        let ppp = theme::native_ppp(ui.ctx());
        let mut steps: Vec<String> = theme::crisp_steps(ppp, &layout::offered_scales(ui.ctx())).iter().map(|p| format!("{p} %")).collect();
        widgets::muted(ui, match steps.pop() {
            None => format!("At your display scaling ({:.0} %) the RuneScape font can't sit on whole pixels; Noto Sans is sharper.", ppp * 100.0),
            Some(last) => {
                // "a", "a and b", "a, b and c".
                let list = if steps.is_empty() { last } else { format!("{} and {last}", steps.join(", ")) };
                format!("RuneScape text is crisp at {list}; Noto Sans is sharper at this size.")
            }
        });
    }
    ui.add_space(theme::SPACE_S);
}

/// "Display": the font, the interface size, "Item labels" (the herb labels on item slots
/// and their length) and the drag holds.
fn display_section(ui: &mut egui::Ui, display: DisplaySettings, rs_usable: bool, out: &mut Outcome) {
    widgets::panel(ui, None, |ui| {
        widgets::collapsible(ui, "sync-display", "Display", true, |ui| {
            let mut s = display;
            font_choice(ui, &mut s, rs_usable);
            interface_size(ui, &mut s);
            // A group of its own: the labels' ticks and their length.
            ui.add_space(theme::SPACE_S);
            ui.label(RichText::new("Item labels").strong().color(theme::HEADING));
            widgets::muted(ui, "Labels on item slots for herbs, herb seeds and potted trees, like RuneLite's Item Identification.");
            widgets::checkbox(ui, &mut s.seeds, "Herb seeds");
            widgets::checkbox(ui, &mut s.herbs, "Herbs");
            widgets::checkbox(ui, &mut s.grimy, "Grimy herbs");
            widgets::checkbox(ui, &mut s.plants, "Tree seedlings and saplings");
            ui.label(RichText::new("Label length").color(theme::TEXT));
            widgets::segmented_named(ui, &mut s.length, &[(LabelLength::Short, "Short"), (LabelLength::Medium, "Medium")], |l| format!("Label length {l}"));
            ui.add_space(theme::SPACE_S);
            hold_setting(ui, "Bank", "How long to hold a bank item or tag still before moving it drags it.", &mut s.bank_drag_hold);
            hold_setting(ui, "Swaps", "How long to hold a swap option still before moving it drags it.", &mut s.swaps_drag_hold);
            if s != display {
                out.display = Some(s);
            }
        });
    });
}

/// Puts `text` on the clipboard: `Ok(None)` when done (the desktop), `Ok(Some(id))` when
/// the phone answers later under request `id` (`native_bus`), `Err` when it couldn't be
/// asked.
#[cfg(not(target_os = "android"))]
fn put_on_clipboard(ctx: &egui::Context, text: String) -> Result<Option<u64>, String> {
    ctx.copy_text(text);
    Ok(None)
}

#[cfg(target_os = "android")]
fn put_on_clipboard(_ctx: &egui::Context, text: String) -> Result<Option<u64>, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = egui::Id::new(("copy-log", NEXT.fetch_add(1, Ordering::Relaxed))).value();
    crate::native_bus::requests().start(id);
    crate::android::copy_text(id, &text).map(|()| Some(id)).inspect_err(|_| crate::native_bus::requests().forget(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::RsFonts;

    /// The fonts line says what the text is in: the RuneScape faces only while they are
    /// used (chosen and usable), counting the three the text uses.
    #[test]
    fn fonts_status_says_what_the_text_is_in() {
        let f = || Some(osrs_fonts::testutil::sample_ttf());
        let all = RsFonts { plain11: f(), plain12: f(), bold12: f() };
        let no_plain11 = RsFonts { plain11: None, ..all.clone() };
        let (rs, noto) = (FontChoice::RuneScape, FontChoice::NotoSans);
        assert_eq!(fonts_status(&all, rs, false), "RuneScape fonts in use");
        assert_eq!(fonts_status(&all, noto, false), "RuneScape fonts built; Font is Noto Sans");
        assert_eq!(fonts_status(&no_plain11, rs, false), "2 of 3 RuneScape fonts built; Refresh fonts builds the rest (until then, Noto Sans is used)");
        assert_eq!(fonts_status(&RsFonts::default(), rs, false), "RuneScape fonts not built yet; Refresh fonts builds them (until then, Noto Sans is used)");
        let broken = RsFonts { plain12: Some(vec![1, 2, 3]), ..all.clone() };
        assert_eq!(fonts_status(&broken, rs, false), "The RuneScape fonts can't be read; Refresh fonts builds them again (until then, Noto Sans is used)");
        assert_eq!(fonts_status(&all, rs, true), "Updating the RuneScape fonts…");
    }
}
