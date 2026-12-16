//! Settings, behind the gear: what is app-wide rather than per account. The item list,
//! fonts and menus; Display; Keep backups; the Results log; on the desktop the backups
//! folder and "Open folder…"; the build and Licences.
//!
//! The jobs, the Results log and "Keep backups" belong to [`AccountsScreen`], which runs
//! them; Settings only shows them.

use eframe::egui::{self, RichText};

use crate::herb_labels::{LabelLength, LabelSettings};
use crate::session::Workspace;
use crate::ui::accounts::{button_if, AccountsScreen, Outcome};
use crate::ui::layout::{self, Room, READABLE_W};
use crate::ui::{theme, widgets};

/// Space between sections.
const GAP: f32 = theme::SPACE_S;

/// The game menus' state shown in Settings.
pub struct MenusInfo {
    /// What the running check or refresh is doing, if one runs.
    pub busy: Option<&'static str>,
    /// What menus are in use.
    pub status: String,
    /// The start-up check couldn't reach the server.
    pub unchecked: bool,
    /// A newer cache is out (its id): offered beside an "Update menus" button.
    pub available: Option<u32>,
}

/// Item-list state shown in Settings.
pub struct ItemsInfo<'a> {
    pub count: usize,
    pub busy: bool,
    pub error: Option<&'a str>,
    /// RuneScape faces in use (of 4).
    pub fonts: usize,
    pub menus: MenusInfo,
    /// The herb label settings in use.
    pub labels: LabelSettings,
}

#[derive(Default)]
pub struct SettingsScreen {
    /// The third-party notices are shown ("Licences").
    licences: bool,
}

impl SettingsScreen {
    #[cfg_attr(target_os = "android", allow(unused_variables))]
    pub fn ui(&mut self, ui: &mut egui::Ui, _room: &Room, accounts: &mut AccountsScreen, ws: &Option<Workspace>, items: ItemsInfo) -> Outcome {
        let mut out = Outcome::default();
        // One readable column at every size: the whole width when narrower.
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            layout::readable(ui, READABLE_W, |ui| {
                accounts.error_line(ui);
                items_section(ui, accounts, &items, &mut out);
                ui.add_space(GAP);
                display_section(ui, items.labels, &mut out);
                ui.add_space(GAP);
                accounts.retention_section(ui);
                accounts.log_section(ui);
                ui.add_space(GAP);
                #[cfg(not(target_os = "android"))]
                accounts.folders_section(ui, ws);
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

    /// "Licences": the third-party notices the app carries (`crate::notices`).
    fn licences_dialog(&mut self, ctx: &egui::Context) {
        if !self.licences {
            return;
        }
        let closed = widgets::list_dialog(ctx, "settings-licences", "Licences", |ui| {
            for p in crate::notices::paragraphs() {
                ui.label(RichText::new(p).small().color(theme::TEXT));
            }
        });
        if closed {
            self.licences = false;
        }
    }
}

/// "Item list, fonts and menus": what is in use, and a refresh of each.
fn items_section(ui: &mut egui::Ui, accounts: &mut AccountsScreen, items: &ItemsInfo, out: &mut Outcome) {
    let ctx = ui.ctx().clone();
    let idle = accounts.idle();
    widgets::panel(ui, None, |ui| {
        widgets::collapsible(ui, "sync-items", "Item list, fonts and menus", true, |ui| {
            ui.horizontal_wrapped(|ui| {
                if items.busy {
                    ui.spinner();
                    ui.label(RichText::new("Downloading the item list…").color(theme::TEXT));
                } else {
                    ui.label(RichText::new(crate::app::count_label(items.count, "item")).color(theme::TEXT));
                }
            });
            if let Some(e) = items.error {
                ui.label(RichText::new(format!("Item list: {e}")).color(theme::DANGER));
            }
            let fonts = match items.fonts {
                4 => "RuneScape fonts in use".to_string(),
                0 => "RuneScape fonts not built yet; Refresh fonts builds them (until then, fallback fonts are used)".to_string(),
                n => format!("{n} of 4 RuneScape fonts in use"),
            };
            ui.label(RichText::new(fonts).color(theme::TEXT));
            ui.horizontal_wrapped(|ui| match items.menus.busy {
                Some(label) => {
                    ui.spinner();
                    ui.label(RichText::new(label).color(theme::TEXT));
                }
                None => {
                    ui.label(RichText::new(&items.menus.status).color(theme::TEXT));
                }
            });
            if items.menus.unchecked && items.menus.busy.is_none() {
                widgets::muted(ui, "Couldn't check for newer menus");
            }
            if let Some(id) = items.menus.available.filter(|_| items.menus.busy.is_none()) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(crate::menus::offer(id)).color(theme::TEXT));
                    if button_if(ui, true, "Update menus") {
                        out.refresh_menus = true;
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                if button_if(ui, !items.busy, "Refresh item list") {
                    out.refresh_items = true;
                }
                if button_if(ui, idle, "Refresh fonts") {
                    accounts.refresh_fonts(&ctx);
                }
                if button_if(ui, items.menus.busy.is_none(), "Refresh menus") {
                    out.refresh_menus = true;
                }
            });
            widgets::muted(ui, "Fonts and menus are built from the game cache on archive.openrs2.org.");
        });
    });
}

/// "Display": the herb labels on item slots.
fn display_section(ui: &mut egui::Ui, labels: LabelSettings, out: &mut Outcome) {
    widgets::panel(ui, None, |ui| {
        widgets::collapsible(ui, "sync-display", "Display", true, |ui| {
            let mut s = labels;
            widgets::muted(ui, "Herb labels on item slots, like RuneLite's Item Identification.");
            widgets::checkbox(ui, &mut s.seeds, "Herb seeds");
            widgets::checkbox(ui, &mut s.herbs, "Herbs");
            widgets::checkbox(ui, &mut s.grimy, "Grimy herbs");
            widgets::segmented(ui, &mut s.length, &[(LabelLength::Short, "Short"), (LabelLength::Medium, "Medium")]);
            if s != labels {
                out.labels = Some(s);
            }
        });
    });
}
