//! Restarting the app in a new process (Android: a second activity in a running
//! process, see `android_main`): first the draft of unsaved edits is written, then a
//! running file operation may finish, without ever blocking the activity's thread.

use std::time::Duration;

use crate::drafts::Keeper;

/// How long a restart waits for a running file operation: one root command's limit, and
/// a margin for the operation's last steps.
pub(crate) const RESTART_WAIT: Duration = Duration::from_secs(osrs_sync::SU_TIMEOUT.as_secs() + 10);

/// Waits while `busy`, checking every `step`, at most `limit`: `Some(waited)` once it is
/// not, `None` if it still is after `limit`.
pub(crate) fn wait_while(mut busy: impl FnMut() -> bool, limit: Duration, step: Duration, mut sleep: impl FnMut(Duration)) -> Option<Duration> {
    let mut waited = Duration::ZERO;
    while busy() {
        if waited >= limit {
            return None;
        }
        sleep(step);
        waited += step;
    }
    Some(waited)
}

/// Before the process ends for a restart (Android, a second activity): writes the draft,
/// then lets a running file operation finish (a save's own removal of the draft then
/// happens too), at most [`RESTART_WAIT`]. `keeper`: the installed one.
pub(crate) fn before_restart(keeper: Option<&Keeper>, busy: impl FnMut() -> bool, limit: Duration, sleep: impl FnMut(Duration)) {
    if keeper.is_some_and(|k| k.flush()) {
        log::info!("draft written before the restart");
    }
    match wait_while(busy, limit, Duration::from_millis(100), sleep) {
        Some(d) if d.is_zero() => {}
        Some(d) => log::info!("restart waited {} ms for a running file operation", d.as_millis()),
        None => log::warn!("restart: a file operation still runs after {} s; restarting anyway", limit.as_secs()),
    }
}

/// Waits `d` by `poll`ing for at most what is left, until `d` has passed by `now`: a
/// poll may return early (an event came), and is called again for the rest. A poll that
/// says the activity is gone (`true`) ends the wait at once; so does the result.
pub(crate) fn pump_for(d: Duration, mut now: impl FnMut() -> std::time::Instant, mut poll: impl FnMut(Duration) -> bool) -> bool {
    let end = now() + d;
    loop {
        let left = end.saturating_duration_since(now());
        if left.is_zero() {
            return false;
        }
        if poll(left) {
            return true;
        }
    }
}

/// [`before_restart`], waiting by `poll`ing (see [`pump_for`]) rather than sleeping.
/// Once a poll says the activity is gone (Android's Destroy), Android no longer waits on
/// this thread: a running job is still waited for, by `sleep`ing, within the same
/// limit (it is never cut short). Returns whether to restart: not once the activity is
/// gone, because the user left.
pub(crate) fn before_restart_polling(
    keeper: Option<&Keeper>,
    busy: impl FnMut() -> bool,
    limit: Duration,
    mut now: impl FnMut() -> std::time::Instant,
    mut poll: impl FnMut(Duration) -> bool,
    mut sleep: impl FnMut(Duration),
) -> bool {
    let mut gone = false;
    let pump = |d| {
        if gone {
            sleep(d);
        } else if pump_for(d, &mut now, &mut poll) {
            log::info!("restart: the activity is gone; a running job is still waited for, then the app ends");
            gone = true;
        }
    };
    before_restart(keeper, busy, limit, pump);
    !gone
}

/// [`before_restart_polling`] with the installed keeper (`drafts::installed`) and
/// `busy`, the Accounts screen's running jobs. It waits by `poll`ing the new activity's
/// events (`AndroidApp::poll_events`, which answers Android's lifecycle calls), never by
/// sleeping: Java's main thread waits for them, and a sleep would freeze it into an "app
/// not responding". `poll` returns whether the activity is gone (Destroy); returns
/// whether to restart.
#[cfg(target_os = "android")]
pub(crate) fn before_restart_installed(busy: impl FnMut() -> bool, poll: impl FnMut(Duration) -> bool) -> bool {
    before_restart_polling(crate::drafts::installed(), busy, RESTART_WAIT, std::time::Instant::now, poll, std::thread::sleep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drafts::tests::{edit, open, scratch, shown};

    /// The restart's waits poll events until the whole step has passed, however early
    /// each poll returns.
    #[test]
    fn pump_for_polls_until_the_time_is_up() {
        let t0 = std::time::Instant::now();
        let clock = std::cell::Cell::new(t0);
        let mut polls = Vec::new();
        let gone = pump_for(Duration::from_millis(100), || clock.get(), |left| {
            polls.push(left);
            // An event after 30 ms at most.
            clock.set(clock.get() + left.min(Duration::from_millis(30)));
            false
        });
        let ms: Vec<u128> = polls.iter().map(|d| d.as_millis()).collect();
        assert_eq!(ms, [100, 70, 40, 10]);
        assert_eq!(clock.get() - t0, Duration::from_millis(100));
        assert!(!gone);
    }

    /// The activity going away (Destroy) ends the restart's wait at once, even while a
    /// job still runs; the draft is written first all the same.
    #[test]
    fn restart_wait_after_destroy_sleeps_for_the_job_then_does_not_restart() {
        let k = Keeper::new(scratch("restart-gone"));
        let mut w = open();
        edit(&mut w, "Zz gone");
        k.offer(Some(&w), shown, 0.0);
        let clock = std::cell::Cell::new(std::time::Instant::now());
        let (mut polls, mut slept) = (0, Duration::ZERO);
        // The job runs for 10 checks; Destroy comes with the fifth event.
        let mut checks = 0;
        let busy = || {
            checks += 1;
            checks <= 10
        };
        let poll = |left: Duration| {
            polls += 1;
            clock.set(clock.get() + left.min(Duration::from_millis(30)));
            polls == 5
        };
        let restart = before_restart_polling(Some(&k), busy, Duration::from_secs(40), || clock.get(), poll, |d| slept += d);
        assert!(!restart, "the user left: no restart");
        assert_eq!(polls, 5, "no poll after Destroy");
        assert!(slept > Duration::ZERO, "the job is still waited for, by sleeping");
        assert_eq!(k.load().len(), 1, "the draft is written first");
        // Without Destroy: polled throughout, then restarted. Still bounded when the job
        // never ends, by sleeping too.
        let mut sleeps = 0;
        assert!(before_restart_polling(None, || false, Duration::from_secs(40), std::time::Instant::now, |_| true, |_| sleeps += 1));
        let clock = std::cell::Cell::new(std::time::Instant::now());
        let tick = |d: Duration| {
            clock.set(clock.get() + d);
            true
        };
        let mut total = Duration::ZERO;
        assert!(!before_restart_polling(None, || true, Duration::from_secs(1), || clock.get(), tick, |d| total += d));
        assert!(total <= Duration::from_secs(1), "bounded: {total:?}");
        assert_eq!(sleeps, 0);
    }

    #[test]
    fn restart_waits_for_a_running_job_then_gives_up() {
        let k = Keeper::new(scratch("restart"));
        let mut w = open();
        edit(&mut w, "Zz one");
        k.offer(Some(&w), shown, 0.0);
        let mut left = 3;
        let mut slept = Duration::ZERO;
        before_restart(Some(&k), || { left -= 1; left > 0 }, Duration::from_secs(40), |d| slept += d);
        assert_eq!(k.load().len(), 1, "the draft is written first");
        assert_eq!(slept, Duration::from_millis(200), "waited until the job ended");
        assert_eq!(wait_while(|| true, Duration::from_secs(1), Duration::from_millis(100), |_| {}), None, "gives up");
        assert_eq!(wait_while(|| false, Duration::from_secs(1), Duration::from_millis(100), |_| panic!("no wait")), Some(Duration::ZERO));
        assert_eq!(RESTART_WAIT, Duration::from_secs(40));
    }
}
