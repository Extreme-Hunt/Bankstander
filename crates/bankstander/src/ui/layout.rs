//! Size classes shared by every screen: computed once per frame from the safe rect
//! (insets removed) in `App::layout` and handed down in a [`Room`]. No screen measures
//! its own breakpoint.

use eframe::egui::{self, pos2, vec2, Rect, Ui, Vec2};

/// From this width (points of the safe rect): Medium.
pub const MEDIUM_MIN: f32 = 600.0;
/// From this width: Expanded.
pub const EXPANDED_MIN: f32 = 1024.0;
/// Below this height the view is `short` (a phone in landscape).
pub const SHORT_BELOW: f32 = 480.0;
/// From this width (and not Compact) the Swaps line editor is a pane beside the list.
pub const SWAPS_PANE_MIN: f32 = 840.0;
/// From this width (and not Compact) the bank's side panel sits beside the grid: its 340
/// pt beside the tag strip leave the grid's eight columns cells of at least 28 pt (37 at
/// 720). Narrower, on Medium too, it stays below the grid (beside it, cells were 19 pt at
/// 600, 24 at 640).
pub const BANK_SIDE_MIN: f32 = 720.0;
/// The widest single column of text and controls.
pub const READABLE_W: f32 = 720.0;
/// The widest two-column screen (Accounts at Expanded).
pub const TWO_COLUMN_W: f32 = 1200.0;
/// The widest an action bar's primary button gets.
pub const ACTION_MAX_W: f32 = 360.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeClass {
    /// Below [`MEDIUM_MIN`]: a phone in portrait.
    Compact,
    /// [`MEDIUM_MIN`] up to [`EXPANDED_MIN`]: a phone in landscape, a small window.
    Medium,
    /// From [`EXPANDED_MIN`]: a desktop window, a tablet in landscape.
    Expanded,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub class: SizeClass,
    /// Less than [`SHORT_BELOW`] high.
    pub short: bool,
    /// The safe rect's width, in points.
    pub width: f32,
}

impl Size {
    /// The size class of a safe rect of size `safe`.
    pub fn of(safe: Vec2) -> Size {
        let class = if safe.x >= EXPANDED_MIN {
            SizeClass::Expanded
        } else if safe.x >= MEDIUM_MIN {
            SizeClass::Medium
        } else {
            SizeClass::Compact
        };
        Size { class, short: safe.y < SHORT_BELOW, width: safe.x }
    }

    pub fn compact(self) -> bool {
        self.class == SizeClass::Compact
    }

    pub fn expanded(self) -> bool {
        self.class == SizeClass::Expanded
    }

    /// The Swaps line editor opens in a pane beside the list (else as a page).
    pub fn swaps_pane(self) -> bool {
        !self.compact() && self.width >= SWAPS_PANE_MIN
    }

    /// The bank's side panel goes beside the grid (else below it); see [`BANK_SIDE_MIN`].
    pub fn bank_side_beside(self) -> bool {
        !self.compact() && self.width >= BANK_SIDE_MIN
    }

    /// The screen's action goes into the top bar, keeping the height for the content.
    pub fn action_on_top(self) -> bool {
        self.short && !self.compact()
    }

    /// The top bar (Medium, Expanded) is one row: the tabs and the gear, then the action's
    /// `slot` (if it is there) and the session bar. Else they are a second row.
    pub fn one_row_top_bar(self, slot: bool) -> bool {
        self.width >= if slot { ONE_ROW_BAR_SLOT_MIN } else { ONE_ROW_BAR_MIN }
    }
}

/// The width of the action's slot in the top bar (see [`Size::action_on_top`]).
pub const TOP_SLOT_W: f32 = 160.0;
/// From this width the session bar fits beside the screen tabs and the gear (the account
/// chip keeps about 80 pt); narrower, it is a second row under them.
pub const ONE_ROW_BAR_MIN: f32 = 760.0;
/// The same with the action's slot in the row too: [`ONE_ROW_BAR_MIN`], the slot and its
/// gap, and a little to spare.
pub const ONE_ROW_BAR_SLOT_MIN: f32 = 940.0;

/// What a screen gets to lay itself out by.
#[derive(Clone, Debug)]
pub struct Room {
    pub size: Size,
    /// Where the screen's action goes in the top bar, when it goes there (see
    /// [`Size::action_on_top`]); `None`: in an action bar at the bottom.
    pub top_slot: Option<Rect>,
    /// What the running job does: the job strip's label.
    pub job: Option<String>,
}

impl Room {
    /// The room of a safe rect of size `safe`, with no top-bar slot and no job.
    pub fn of(safe: Vec2) -> Room {
        Room { size: Size::of(safe), top_slot: None, job: None }
    }
}

/// `add` in a column at most `max_w` wide, centred in the available width.
pub fn readable<R>(ui: &mut Ui, max_w: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let room = ui.available_rect_before_wrap();
    let w = room.width().min(max_w);
    // From the top (the height may be unbounded, in a scroll area).
    let rect = Rect::from_min_size(pos2(room.center().x - w / 2.0, room.top()), vec2(w, room.height()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), add).inner
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(w: f32) -> SizeClass {
        Size::of(vec2(w, 800.0)).class
    }

    #[test]
    fn classes_at_the_edges() {
        assert_eq!(class(599.0), SizeClass::Compact);
        assert_eq!(class(600.0), SizeClass::Medium);
        assert_eq!(class(1023.0), SizeClass::Medium);
        assert_eq!(class(1024.0), SizeClass::Expanded);
        assert!(Size::of(vec2(915.0, 479.0)).short);
        assert!(!Size::of(vec2(915.0, 480.0)).short);
        let s = Size::of(vec2(700.0, 500.0));
        assert_eq!(s.width, 700.0);
        assert!(!s.compact() && !s.expanded());
        assert!(Size::of(vec2(599.0, 800.0)).compact());
        assert!(Size::of(vec2(1024.0, 800.0)).expanded());
    }

    #[test]
    fn swaps_pane_from_840() {
        assert!(!Size::of(vec2(839.0, 800.0)).swaps_pane());
        assert!(Size::of(vec2(840.0, 800.0)).swaps_pane());
        // Never on Compact, whatever the width says.
        let narrow = Size { class: SizeClass::Compact, short: false, width: 900.0 };
        assert!(!narrow.swaps_pane());
    }

    #[test]
    fn bank_side_beside_from_720() {
        assert!(!Size::of(vec2(600.0, 800.0)).bank_side_beside());
        assert!(!Size::of(vec2(719.0, 800.0)).bank_side_beside());
        assert!(Size::of(vec2(720.0, 800.0)).bank_side_beside());
        let narrow = Size { class: SizeClass::Compact, short: false, width: 900.0 };
        assert!(!narrow.bank_side_beside());
    }

    #[test]
    fn action_on_top_only_when_short_and_wide_enough() {
        assert!(Size::of(vec2(915.0, 412.0)).action_on_top());
        assert!(!Size::of(vec2(412.0, 915.0)).action_on_top());
        assert!(!Size::of(vec2(500.0, 400.0)).action_on_top());
    }

    #[test]
    fn one_row_top_bar_from_760_or_940_with_the_slot() {
        assert!(!Size::of(vec2(759.0, 800.0)).one_row_top_bar(false));
        assert!(Size::of(vec2(760.0, 800.0)).one_row_top_bar(false));
        assert!(!Size::of(vec2(939.0, 400.0)).one_row_top_bar(true));
        assert!(Size::of(vec2(940.0, 400.0)).one_row_top_bar(true));
    }

    #[test]
    fn readable_is_a_centred_capped_column() {
        let ctx = egui::Context::default();
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1000.0, 600.0))), ..Default::default() };
        let mut got = None;
        let _ = ctx.run_ui(input, |ui| {
            let outer = ui.available_rect_before_wrap();
            let inner = readable(ui, READABLE_W, |ui| ui.available_rect_before_wrap());
            let narrow = readable(ui, 2000.0, |ui| ui.available_width());
            got = Some((outer, inner, narrow));
        });
        let (outer, inner, narrow) = got.unwrap();
        assert_eq!(inner.width(), READABLE_W);
        assert!((inner.center().x - outer.center().x).abs() < 0.5, "centred: {inner:?} in {outer:?}");
        assert_eq!(narrow, outer.width(), "never wider than the room");
    }
}
