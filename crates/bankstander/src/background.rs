//! Work off the UI thread: [`spawn`] runs a closure on a thread and hands its result
//! back on a channel, then asks for a frame ([`Repaint`]) so the UI takes it in.

use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

/// Asks the UI for a new frame (egui's `request_repaint`), from any thread. The app
/// makes it from its `egui::Context`; what runs in the background needs nothing more.
#[derive(Clone)]
pub(crate) struct Repaint(Arc<dyn Fn() + Send + Sync>);

impl Repaint {
    pub(crate) fn new(f: impl Fn() + Send + Sync + 'static) -> Repaint {
        Repaint(Arc::new(f))
    }

    /// The repaint of `ctx`.
    pub(crate) fn of(ctx: &eframe::egui::Context) -> Repaint {
        let ctx = ctx.clone();
        Repaint::new(move || ctx.request_repaint())
    }

    pub(crate) fn request(&self) {
        (self.0)()
    }
}

impl std::fmt::Debug for Repaint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Repaint")
    }
}

/// The text of a caught panic.
pub(crate) fn panic_message(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into())
}

/// Runs `f` on a new thread; its result arrives on the returned channel and
/// triggers a repaint. If `f` panics, `on_panic(message)` is sent instead, so the
/// caller always gets an answer.
pub(crate) fn spawn<T: Send + 'static>(
    repaint: &Repaint,
    f: impl FnOnce() -> T + Send + 'static,
    on_panic: impl FnOnce(String) -> T + Send + 'static,
) -> Receiver<T> {
    let (tx, rx) = channel();
    let repaint = repaint.clone();
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
            .unwrap_or_else(|p| on_panic(panic_message(p.as_ref())));
        let _ = tx.send(result);
        repaint.request();
    });
    rx
}
