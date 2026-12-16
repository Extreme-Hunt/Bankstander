//! Size classes: the app measures its room once, from the safe area, and every screen
//! fits at the edges between the classes.
//!
//! Driven headless with egui_kittest (synthetic input into the app's own queue only).

use super::bank_tests::tap;
use super::layout_tests::{accounts_scenes, bank_scenes, ground_scenes, menus_scenes, overflows, phone_harness, swaps_scenes, tags0_cell};
use super::*;
use crate::ui::layout::SizeClass;

/// 640 wide is Medium, but a 48 pt cutout on the left leaves a Compact 592.
#[test]
fn size_comes_from_the_safe_area() {
    let mut h = harness("adaptive-safe", vec2(640.0, 800.0));
    h.run_steps(2);
    assert_eq!(app(&h).room_for_test().size.class, SizeClass::Medium, "the whole window");
    h.state_mut().as_mut().unwrap().safe_area = [48.0, 0.0, 0.0, 0.0];
    h.run_steps(2);
    let size = app(&h).room_for_test().size;
    assert_eq!(size.class, SizeClass::Compact);
    assert_eq!(size.width, 592.0);
}

/// Every screen and dialog, either side of each class edge.
#[test]
fn screens_fit_at_class_edges() {
    let mut out = Vec::new();
    for size in [(599.0, 800.0), (600.0, 800.0), (1023.0, 700.0), (1024.0, 700.0)] {
        let mut h = phone_harness(&format!("adaptive-fit-{}x{}", size.0, size.1), size);
        accounts_scenes(&mut h, &mut out);
        menus_scenes(&mut h, &mut out);
        swaps_scenes(&mut h, &mut out);
        bank_scenes(&mut h, &mut out);
        ground_scenes(&mut h, &mut out);
    }
    assert!(out.is_empty(), "{} overflows:\n{}", out.len(), out.join("\n"));
}

/// The bank's side panel (340 wide) sits beside the grid only where the grid's eight
/// columns keep touch-sized cells beside it (from 720); below, on the narrowest Medium
/// widths too, it stays below the grid (with it beside, cells were 19 pt at 600 and 24 at
/// 640, under the 28 pt minimum).
#[test]
fn bank_side_panel_beside_the_grid_only_with_room() {
    for (size, beside) in [((600.0, 800.0), false), ((640.0, 900.0), false), ((719.0, 800.0), false), ((720.0, 800.0), true), ((915.0, 412.0), true)] {
        let mut h = phone_harness(&format!("adaptive-bank-{}x{}", size.0, size.1), size);
        let tab = points(&h, h.get_by_label("Bank").rect());
        click(&h, tab.center(), PointerButton::Primary);
        h.run_steps(3);
        let (c, r) = tags0_cell(&h);
        let at = app(&h).bank.cell_center_for_test(c, r);
        tap(&mut h, at, PointerButton::Primary);
        h.remove_cursor();
        h.run_steps(3);
        assert!(app(&h).bank.swaps_open_for_test().is_some(), "{size:?}: the swaps panel is open");
        let close = points(&h, h.get_by_label("Close").rect());
        let last = app(&h).bank.cell_rect_for_test(crate::bank_state::GRID_COLS - 1, 0);
        if beside {
            assert!(last.right() < close.left() && close.top() < size.1 / 4.0, "{size:?}: the panel is beside the grid: last column {last:?}, Close {close:?}");
        } else {
            assert!(close.top() > last.bottom() && close.top() > size.1 / 3.0, "{size:?}: the panel is below the grid: last column {last:?}, Close {close:?}");
        }
        let min = crate::ui::widgets::min_touch();
        assert!(last.width() >= min, "{size:?}: cells of {:.0} pt, under {min}", last.width());
        let out = overflows(&h, "bank swaps panel");
        assert!(out.is_empty(), "{} overflows:\n{}", out.len(), out.join("\n"));
    }
}

/// The desktop window never gets narrower than the smallest phone, nor short and
/// Compact at once.
#[cfg(not(target_os = "android"))]
#[test]
fn window_has_a_minimum_size() {
    assert_eq!(crate::native_options().viewport.min_inner_size, Some(vec2(360.0, 480.0)));
}
