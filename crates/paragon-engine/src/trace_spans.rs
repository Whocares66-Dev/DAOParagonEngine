//! Span-level CPU timing profiler (`PARAGON_TRACE_SPANS=1`, paired with `--features trace`).
//!
//! Collects enter/exit durations for every `tracing` span (including Bevy's per-system, per-schedule,
//! and per-render-node spans when compiled with `bevy/trace`) with zero overhead when unset.

use bevy::log::BoxedLayer;
use bevy::log::tracing::Subscriber;
use bevy::log::tracing::field::{Field, Visit};
use bevy::log::tracing::span::{Attributes, Id};
use bevy::log::tracing_subscriber::Layer;
use bevy::log::tracing_subscriber::layer::Context;
use bevy::log::tracing_subscriber::registry::LookupSpan;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::{self, ThreadId};
#[cfg(any(feature = "remote", test))]
use std::time::Duration;
use std::time::Instant;

/// Aggregated statistics for a single span label.
#[derive(Debug, Clone, Default)]
pub struct SpanStats {
    pub count: u64,
    pub main_count: u64,
    pub main_self_ns: u64,
    pub total_ns: u64,
    pub self_ns: u64,
    pub max_ns: u64,
    pub max_self_ns: u64,
}

/// Snapshot row for a span label.
#[cfg(any(feature = "remote", test))]
#[derive(Debug, Clone)]
pub struct SpanReport {
    pub name: String,
    pub count: u64,
    pub main_count: u64,
    pub main_self_ms: f64,
    pub total_ms: f64,
    pub self_ms: f64,
    pub mean_total_us: f64,
    pub mean_self_us: f64,
    pub max_ms: f64,
    pub max_self_ms: f64,
}

struct GlobalState {
    #[cfg(any(feature = "remote", test))]
    started: Instant,
    spans: HashMap<Arc<str>, SpanStats>,
}

impl GlobalState {
    fn new() -> Self {
        Self {
            #[cfg(any(feature = "remote", test))]
            started: Instant::now(),
            spans: HashMap::new(),
        }
    }
}

static STATE: LazyLock<Mutex<GlobalState>> = LazyLock::new(|| Mutex::new(GlobalState::new()));

/// Label stored in each span's extensions.
struct SpanLabel(Arc<str>);

/// Active span frame on the current thread.
struct ActiveFrame {
    id: Id,
    entered_at: Instant,
    child_ns: u64,
}

thread_local! {
    static STACK: RefCell<Vec<ActiveFrame>> = const { RefCell::new(Vec::new()) };
}

#[derive(Default)]
struct NameVisitor {
    name: Option<String>,
}

impl Visit for NameVisitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "name" || (field.name() == "system" && self.name.is_none()) {
            self.name = Some(value.to_owned());
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if (field.name() == "name" || field.name() == "system") && self.name.is_none() {
            let formatted = format!("{value:?}");
            self.name = Some(formatted.trim_matches('"').to_owned());
        }
    }
}

/// `tracing_subscriber::Layer` that records per-span inclusive and self durations.
pub struct SpanProfilerLayer {
    // The app installs this layer on the thread driving its schedule. A given system can
    // run on different threads across frames, so attribute each entry separately.
    main_thread: ThreadId,
}

impl SpanProfilerLayer {
    fn new() -> Self {
        Self {
            main_thread: thread::current().id(),
        }
    }
}

impl<S> Layer<S> for SpanProfilerLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else {
            return;
        };
        let mut visitor = NameVisitor::default();
        attrs.record(&mut visitor);
        let base = span.metadata().name();
        let label = match visitor.name {
            Some(detail) if !detail.is_empty() => format!("{base}:{detail}"),
            _ => base.to_owned(),
        };
        span.extensions_mut().insert(SpanLabel(label.into()));
    }

    fn on_record(&self, id: &Id, values: &bevy::log::tracing::span::Record<'_>, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else {
            return;
        };
        let mut visitor = NameVisitor::default();
        values.record(&mut visitor);
        if let Some(detail) = visitor.name
            && !detail.is_empty()
        {
            let base = span.metadata().name();
            span.extensions_mut()
                .replace(SpanLabel(format!("{base}:{detail}").into()));
        }
    }

    fn on_enter(&self, id: &Id, _ctx: Context<'_, S>) {
        STACK.with(|stack| {
            stack.borrow_mut().push(ActiveFrame {
                id: id.clone(),
                entered_at: Instant::now(),
                child_ns: 0,
            });
        });
    }

    fn on_exit(&self, id: &Id, ctx: Context<'_, S>) {
        let exited = STACK.with(|stack| {
            let mut stack = stack.borrow_mut();
            let pos = stack.iter().rposition(|frame| frame.id == *id)?;
            let frame = stack.remove(pos);
            let elapsed_ns = u64::try_from(frame.entered_at.elapsed().as_nanos()).unwrap_or(u64::MAX);
            if pos > 0
                && let Some(parent) = stack.get_mut(pos - 1)
            {
                parent.child_ns = parent.child_ns.saturating_add(elapsed_ns);
            }
            Some((elapsed_ns, elapsed_ns.saturating_sub(frame.child_ns)))
        });
        let Some((total_ns, self_ns)) = exited else {
            return;
        };
        let label = ctx.span(id).and_then(|span| {
            span.extensions()
                .get::<SpanLabel>()
                .map(|l| l.0.clone())
                .or_else(|| Some(span.metadata().name().into()))
        });
        let Some(label) = label else {
            return;
        };
        let on_main = thread::current().id() == self.main_thread;
        if let Ok(mut state) = STATE.lock() {
            let entry = state.spans.entry(label).or_default();
            entry.count += 1;
            if on_main {
                entry.main_count += 1;
                entry.main_self_ns = entry.main_self_ns.saturating_add(self_ns);
            }
            entry.total_ns = entry.total_ns.saturating_add(total_ns);
            entry.self_ns = entry.self_ns.saturating_add(self_ns);
            if total_ns > entry.max_ns {
                entry.max_ns = total_ns;
            }
            if self_ns > entry.max_self_ns {
                entry.max_self_ns = self_ns;
            }
        }
    }
}

/// Returns the tracing layer when `PARAGON_TRACE_SPANS` is set.
pub fn layer(app: &bevy::app::App) -> Option<BoxedLayer> {
    if !crate::settings::Settings::in_world(app.world()).diagnostics.trace_spans {
        return None;
    }
    Some(Box::new(SpanProfilerLayer::new()))
}

/// Snapshot of accumulated spans, optionally resetting the counters.
#[cfg(any(feature = "remote", test))]
pub fn snapshot(reset: bool) -> (Duration, Vec<SpanReport>) {
    let Ok(mut state) = STATE.lock() else {
        return (Duration::ZERO, Vec::new());
    };
    let window = state.started.elapsed();
    let raw = if reset {
        state.started = Instant::now();
        std::mem::take(&mut state.spans)
    } else {
        state.spans.clone()
    };
    let rows = raw
        .into_iter()
        .map(|(name, stats)| {
            let count = stats.count.max(1) as f64;
            SpanReport {
                name: name.to_string(),
                count: stats.count,
                main_count: stats.main_count,
                main_self_ms: stats.main_self_ns as f64 / 1_000_000.0,
                total_ms: stats.total_ns as f64 / 1_000_000.0,
                self_ms: stats.self_ns as f64 / 1_000_000.0,
                mean_total_us: (stats.total_ns as f64 / 1_000.0) / count,
                mean_self_us: (stats.self_ns as f64 / 1_000.0) / count,
                max_ms: stats.max_ns as f64 / 1_000_000.0,
                max_self_ms: stats.max_self_ns as f64 / 1_000_000.0,
            }
        })
        .collect();
    (window, rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::log::tracing_subscriber::Registry;
    use bevy::log::tracing_subscriber::layer::SubscriberExt;

    #[test]
    fn records_nested_span_self_and_total_time() {
        let _ = snapshot(true);
        let subscriber = Registry::default().with(SpanProfilerLayer::new());
        bevy::log::tracing::subscriber::with_default(subscriber, || {
            let outer = bevy::log::tracing::info_span!("system", name = "test::outer");
            let _g1 = outer.enter();
            std::thread::sleep(Duration::from_millis(5));
            {
                let inner = bevy::log::tracing::info_span!("system", name = "test::inner");
                let _g2 = inner.enter();
                std::thread::sleep(Duration::from_millis(10));
            }
            let worker = outer.clone();
            thread::spawn(move || worker.in_scope(|| thread::sleep(Duration::from_millis(2))))
                .join()
                .unwrap();
        });
        let (_, rows) = snapshot(true);
        let outer = rows
            .iter()
            .find(|r| r.name == "system:test::outer")
            .expect("outer span");
        let inner = rows
            .iter()
            .find(|r| r.name == "system:test::inner")
            .expect("inner span");
        assert_eq!(outer.count, 2);
        assert_eq!(outer.main_count, 1);
        assert!(outer.main_self_ms < outer.self_ms);
        assert_eq!(inner.main_count, 1);
        assert_eq!(inner.main_self_ms, inner.self_ms);
        assert_eq!(inner.count, 1);
        assert!(outer.total_ms >= inner.total_ms);
        assert!(outer.self_ms < outer.total_ms);
        assert!(outer.mean_total_us > 0.0 && outer.mean_self_us > 0.0);
        assert!(outer.max_ms >= outer.max_self_ms && outer.max_self_ms > 0.0);
    }
}
