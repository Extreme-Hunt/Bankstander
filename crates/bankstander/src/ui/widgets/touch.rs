//! Touch sizes: the smallest tappable size, finger-sized rows and slots, and the
//! test hooks that file what was painted where.
// Clippy 1.100.1 false positive: it flags this module's test `thread_local!`, whose
// initializer is already `const { … }` (lint attributes on the macro call are ignored).
#![cfg_attr(test, allow(clippy::missing_const_for_thread_local))]

use eframe::egui::{self, Rect, Response, Sense, Ui};

use crate::ui::theme;

#[cfg(test)]
use eframe::egui::Id;

/// The smallest tappable size: [`theme::TOUCH`] on Android, 28 on desktop.
pub fn min_touch() -> f32 {
    if cfg!(target_os = "android") || phone_touch() {
        theme::TOUCH
    } else {
        28.0
    }
}

#[cfg(test)]
thread_local! {
    static PHONE_TOUCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Tests: draw with the phone's touch size on this thread (see [`phone_touch_for_test`]).
#[cfg(test)]
fn phone_touch() -> bool {
    PHONE_TOUCH.with(|p| p.get())
}

#[cfg(not(test))]
fn phone_touch() -> bool {
    false
}

/// Tests: until the guard drops, this thread's [`min_touch`] is the phone's 48, as on
/// Android; dropping it restores what it was.
#[cfg(test)]
#[must_use = "the phone's touch size lasts only while the guard is held"]
pub fn phone_touch_for_test() -> PhoneTouch {
    PhoneTouch(PHONE_TOUCH.with(|p| p.replace(true)))
}

/// See [`phone_touch_for_test`].
#[cfg(test)]
pub struct PhoneTouch(bool);

#[cfg(test)]
impl Drop for PhoneTouch {
    fn drop(&mut self) {
        PHONE_TOUCH.with(|p| p.set(self.0));
    }
}

/// Android, or a test drawing as on Android (see [`phone_touch_for_test`]): what differs
/// by platform beyond the touch size (Interface size's steps, Settings' wording).
pub(crate) fn android_like() -> bool {
    cfg!(target_os = "android") || phone_touch()
}

/// The height of the hit slots in a wrapped row of chips or filter pills, and of a swap
/// card's name band: [`theme::TOUCH_ROW`] on the phone, [`min_touch`] on the desktop. The
/// slots fill the band and never overlap; isolated controls keep [`min_touch`].
pub fn row_touch() -> f32 {
    min_touch().min(theme::TOUCH_ROW)
}

/// Tests: files the hit slot `slot` of `name` as one [`row_touch`] high (a chip, a filter
/// pill), which the touch sweep lets be [`theme::TOUCH_ROW`] rather than [`min_touch`].
/// Does nothing outside tests.
#[cfg_attr(not(test), allow(unused_variables))]
pub(crate) fn note_row_slot(ui: &Ui, name: &str, slot: Rect) {
    #[cfg(test)]
    file_for_test(ui.ctx(), "widgets-row-slots", (name.to_owned(), slot));
}

/// Tests: the slots [`note_row_slot`] filed in the last pass that filed any, by name.
#[cfg(test)]
pub(crate) fn row_slots_for_test(ctx: &egui::Context) -> Vec<(String, Rect)> {
    filed_for_test(ctx, "widgets-row-slots")
}

/// Tests: files `item` under `key` in egui's memory, for this pass: the first item a pass
/// files starts the list again. Read back with [`filed_for_test`].
#[cfg(test)]
pub(super) fn file_for_test<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, key: &'static str, item: T) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let (at, items) = d.get_temp_mut_or_default::<(u64, Vec<T>)>(Id::new(key));
        if *at != pass {
            *at = pass;
            items.clear();
        }
        items.push(item);
    });
}

/// Tests: what [`file_for_test`] filed under `key` in the last pass that filed any.
#[cfg(test)]
pub(super) fn filed_for_test<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, key: &'static str) -> Vec<T> {
    ctx.data(|d| d.get_temp::<(u64, Vec<T>)>(Id::new(key))).map(|(_, items)| items).unwrap_or_default()
}

/// The least height of a list row that is a tap target (a ground or picker row): the
/// touch size on the phone, 40 on desktop (where `min_touch` is smaller).
pub fn row_min() -> f32 {
    min_touch().max(theme::SPACE_XXL + theme::SPACE_S)
}

/// The painted height of a compact control sized `token` (a `theme::CONTROL_*`) showing
/// text `text_h` tall: the token, but never taller than the touch size (so on the desktop
/// a control is painted as big as its hit area, as before) nor shorter than its text.
pub fn painted_h(token: f32, text_h: f32) -> f32 {
    (text_h + 2.0 * theme::SPACE_XS).max(token.min(min_touch()))
}

/// Whether controls are sized for a finger (the phone): their hit slots are larger than
/// what is painted, so the painted padding can be tighter than on the desktop.
pub(crate) fn finger_sized() -> bool {
    min_touch() >= theme::TOUCH
}

/// The word a hint uses for the primary action: "Tap" on the phone, "Click" on the
/// desktop (see [`finger_sized`]). Lower-case it mid-sentence.
pub(crate) fn tap_word() -> &'static str {
    if finger_sized() { "Tap" } else { "Click" }
}

/// The word a hint uses for what opens a menu: "hold" on the phone (there is no
/// right-click), "right-click" on the desktop (see [`finger_sized`]).
pub(crate) fn more_word() -> &'static str {
    if finger_sized() { "hold" } else { "right-click" }
}

/// `word` (one of the words above) at the start of a sentence: "Hold", "Right-click".
pub(crate) fn capitalised(word: &str) -> String {
    let mut c = word.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// Allocates a hit slot for a control painted `visual` big: `visual` grown to
/// [`min_touch`] in each axis. Returns the painted rect, centred in the slot, and the
/// response, which covers the whole slot.
pub fn touch_slot(ui: &mut Ui, visual: egui::Vec2, sense: Sense) -> (Rect, Response) {
    let (slot, resp) = ui.allocate_exact_size(visual.max(egui::Vec2::splat(min_touch())), sense);
    (Rect::from_center_size(slot.center(), visual), resp)
}

/// The hit area of a hand-placed control painted at `visual`: grown to [`min_touch`]
/// about its centre, within `room`.
pub fn touch_rect(visual: Rect, room: Rect) -> Rect {
    Rect::from_center_size(visual.center(), visual.size().max(egui::Vec2::splat(min_touch()))).intersect(room)
}

/// Tests: files the painted box of the compact control read out as `name` (see
/// [`painted_for_test`]). Does nothing outside tests.
#[cfg_attr(not(test), allow(unused_variables))]
pub(crate) fn note_painted(ui: &Ui, name: &str, visual: Rect) {
    #[cfg(test)]
    file_for_test(ui.ctx(), "widgets-painted", (name.to_owned(), visual));
}

/// Tests: the painted boxes of the compact controls of the last pass that drew any, each
/// with its accessible name.
#[cfg(test)]
pub(crate) fn painted_for_test(ctx: &egui::Context) -> Vec<(String, Rect)> {
    filed_for_test(ctx, "widgets-painted")
}

/// Is the pointer here a finger? On the phone always (so the first touch counts too),
/// elsewhere once a touch screen has been used.
pub(crate) fn touch_screen(ctx: &egui::Context) -> bool {
    ctx.os() == egui::os::OperatingSystem::Android || ctx.input(|i| i.has_touch_screen())
}
