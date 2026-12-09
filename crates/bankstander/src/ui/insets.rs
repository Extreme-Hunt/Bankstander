//! Keeping the UI clear of the status bar, display cutout and navigation bar.
//! Only Android reads insets; the desktop build uses [`shrink`] with none.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use eframe::egui::{pos2, Rect, Vec2};

/// Seconds after a size or scale change during which the insets are read every frame.
pub const SETTLE: f64 = 1.0;
/// Otherwise the insets are read at most this often (on frames that happen anyway).
pub const PERIOD: f64 = 1.0;

/// When to read the insets. After a rotation the window gets its new size before
/// Android has laid out the new system bars, so the insets read on that first frame
/// can still be the old orientation's; they are read again on every frame for
/// [`SETTLE`] seconds after each change, and until a first read succeeds.
///
/// A 180 degree flip (landscape to reverse landscape) keeps the size and scale but
/// moves the cutout and navigation bar to the other side, and winit does not pass
/// Android's insets-changed event on; so they are also re-read every [`PERIOD`].
#[derive(Debug, Default)]
pub struct Watch {
    /// Screen size and scale last seen, and when they changed.
    seen: Option<(Vec2, f32, f64)>,
    /// When the last read succeeded (`None`: never, the window isn't attached yet).
    read_at: Option<f64>,
}

impl Watch {
    /// Should the insets be read on this frame (screen `size`, scale `ppp`, time `now`)?
    pub fn due(&mut self, size: Vec2, ppp: f32, now: f64) -> bool {
        match self.seen {
            Some((s, p, _)) if s == size && p == ppp => {}
            _ => self.seen = Some((size, ppp, now)),
        }
        match self.read_at {
            None => true,
            Some(at) => self.settling(now) || now - at >= PERIOD,
        }
    }

    /// Within [`SETTLE`] of a size or scale change, or never read: the caller keeps
    /// frames coming so a late change is picked up. The periodic read needs no frames
    /// of its own.
    pub fn settling(&self, now: f64) -> bool {
        self.read_at.is_none() || self.seen.is_some_and(|(_, _, t)| now - t <= SETTLE)
    }

    /// A read succeeded at `now`.
    pub fn got(&mut self, now: f64) {
        self.read_at = Some(now);
    }
}

/// Insets `[left, top, right, bottom]` from physical pixels to egui points.
pub fn to_points(px: [i32; 4], pixels_per_point: f32) -> [f32; 4] {
    if pixels_per_point <= 0.0 || !pixels_per_point.is_finite() {
        return [0.0; 4];
    }
    px.map(|p| p.max(0) as f32 / pixels_per_point)
}

/// `rect` minus the insets; never inverted.
pub fn shrink(rect: Rect, [l, t, r, b]: [f32; 4]) -> Rect {
    let min = pos2(rect.min.x + l, rect.min.y + t);
    let max = pos2((rect.max.x - r).max(min.x), (rect.max.y - b).max(min.y));
    Rect::from_min_max(min, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_pixels_to_points() {
        assert_eq!(to_points([0, 132, 0, 66], 2.75), [0.0, 48.0, 0.0, 24.0]);
        assert_eq!(to_points([-5, 10, 0, 0], 2.0), [0.0, 5.0, 0.0, 0.0]);
        assert_eq!(to_points([10, 10, 10, 10], 0.0), [0.0; 4]);
    }

    #[test]
    fn insets_are_read_again_for_a_while_after_rotating() {
        let mut w = Watch::default();
        let portrait = Vec2::new(412.0, 915.0);
        let landscape = Vec2::new(915.0, 412.0);
        assert!(w.due(portrait, 2.625, 0.0), "never read yet");
        assert!(w.settling(0.0));
        assert!(w.due(portrait, 2.625, 5.0), "still not attached: keep trying");
        w.got(5.0);
        assert!(!w.due(portrait, 2.625, 5.5), "read, nothing changed");
        assert!(!w.settling(5.5), "no extra frames asked for");
        assert!(w.due(landscape, 2.625, 5.6), "rotated");
        w.got(5.6);
        assert!(w.due(landscape, 2.625, 6.0), "the bars may still be the old ones");
        assert!(w.settling(6.0));
        w.got(6.0);
        assert!(w.due(landscape, 2.625, 5.6 + SETTLE), "until the window settles");
        w.got(5.6 + SETTLE);
        assert!(!w.due(landscape, 2.625, 5.7 + SETTLE));
        assert!(!w.settling(5.7 + SETTLE));
        assert!(w.due(landscape, 3.0, 20.0), "a new scale reads again");
    }

    #[test]
    fn a_180_degree_flip_is_picked_up_by_the_periodic_read() {
        let mut w = Watch::default();
        let landscape = Vec2::new(915.0, 412.0);
        assert!(w.due(landscape, 2.625, 0.0));
        w.got(0.0);
        let t = SETTLE + 0.5; // settled after start
        assert!(w.due(landscape, 2.625, t));
        w.got(t);
        assert!(!w.due(landscape, 2.625, t + PERIOD * 0.5), "not yet");
        // Flipped: same size and scale, nothing else tells us.
        assert!(w.due(landscape, 2.625, t + PERIOD), "read again after a period");
        w.got(t + PERIOD);
        assert!(!w.settling(t + PERIOD), "without forcing frames");
        assert!(!w.due(landscape, 2.625, t + PERIOD * 1.5));
        assert!(w.due(landscape, 2.625, t + 2.0 * PERIOD));
    }

    #[test]
    fn shrinks_rect() {
        let r = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 800.0));
        assert_eq!(shrink(r, [10.0, 48.0, 0.0, 20.0]), Rect::from_min_max(pos2(10.0, 48.0), pos2(400.0, 780.0)));
        let tiny = shrink(r, [300.0, 0.0, 300.0, 0.0]);
        assert!(tiny.width() >= 0.0);
    }
}
