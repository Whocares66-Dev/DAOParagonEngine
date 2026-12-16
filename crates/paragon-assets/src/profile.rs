//! Load-time phases: a scope guard that adds its time to a named phase, minus the time of the phases nested in it
//! on the same thread. Work on different threads can overlap. Enabled by `PARAGON_PROFILE`.
//! Only for looking at where an area load spends its time (issue #93 and its table); nothing reads it back.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

static ENABLED: AtomicU8 = AtomicU8::new(2);
type PhaseKey = (&'static str, bool);
static TOTALS: Mutex<BTreeMap<PhaseKey, (Duration, u64)>> = Mutex::new(BTreeMap::new());

thread_local! {
    /// The time the phases nested in each open phase have taken so far.
    static NESTED: RefCell<Vec<Duration>> = const { RefCell::new(Vec::new()) };
    /// Whether this thread is doing work asked of the task pool, whose phases run beside the rest's.
    static ON_POOL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether `PARAGON_PROFILE` is set.
pub fn enabled() -> bool {
    match ENABLED.load(Ordering::Relaxed) {
        2 => {
            let on = std::env::var_os("PARAGON_PROFILE").is_some();
            ENABLED.store(u8::from(on), Ordering::Relaxed);
            on
        }
        n => n == 1,
    }
}

/// An open phase; its time is counted when it is dropped.
pub struct Phase(Option<(&'static str, Instant)>);

/// Runs `work` with its phases counted as the pool's (they run beside the main thread's, not in its time).
pub fn on_pool<T>(work: impl FnOnce() -> T) -> T {
    let before = ON_POOL.with(|p| p.replace(true));
    let made = work();
    ON_POOL.with(|p| p.set(before));
    made
}

/// Opens the phase `name` (a thread's phases nest).
#[must_use]
pub fn phase(name: &'static str) -> Phase {
    if !enabled() {
        return Phase(None);
    }
    NESTED.with(|n| n.borrow_mut().push(Duration::ZERO));
    Phase(Some((name, Instant::now())))
}

impl Drop for Phase {
    fn drop(&mut self) {
        let Some((name, began)) = self.0 else { return };
        let whole = began.elapsed();
        let nested = NESTED.with(|n| {
            let mut n = n.borrow_mut();
            let own = n.pop().unwrap_or_default();
            if let Some(parent) = n.last_mut() {
                *parent += whole;
            }
            own
        });
        if let Ok(mut totals) = TOTALS.lock() {
            let entry = totals.entry((name, ON_POOL.get())).or_default();
            entry.0 += whole.saturating_sub(nested);
            entry.1 += 1;
        }
    }
}

/// The table so far (seconds spent in each phase itself, and how often it ran), largest first; the totals are cleared.
pub fn take_report() -> String {
    let Ok(mut totals) = TOTALS.lock() else {
        return String::new();
    };
    let mut rows: Vec<_> = std::mem::take(&mut *totals).into_iter().collect();
    rows.sort_by_key(|a| std::cmp::Reverse(a.1.0));
    // Bevy workers also enter phases without going through on_pool. Only the span profiler
    // knows which thread is driving the app.
    let sum = |marked| -> Duration {
        rows.iter()
            .filter(|((_, pool), _)| *pool == marked)
            .map(|(_, (time, _))| *time)
            .sum()
    };
    let mut text = format!(
        "load phases (self time, {:.2} s outside marked pool jobs, {:.2} s in marked pool jobs)\n",
        sum(false).as_secs_f32(),
        sum(true).as_secs_f32()
    );
    for ((name, pool), (time, count)) in rows {
        let suffix = if pool { " [pool]" } else { "" };
        text.push_str(&format!(
            "  {:>8.3} s  x{:<6} {name}{suffix}\n",
            time.as_secs_f32(),
            count
        ));
    }
    text
}
