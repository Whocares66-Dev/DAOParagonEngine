//! The log as JSON lines (#86). With PARAGON_LOG_JSON=<file>, every event the log keeps (the ones Bevy's formatter
//! writes to stderr, after LogPlugin's filter) is also written to that file as one line of JSON, whole however long:
//! `time` (UTC, RFC 3339), `level` (ERROR, WARN, INFO, DEBUG, TRACE), `target`, `message`, and `fields` with the event's
//! other fields when it has any. An event of the `log` crate (wgpu's, naga's), which LogPlugin's bridge turns into an
//! event of target `log`, keeps its own target. The remote control's `paragon/log` reads the file back, filtered
//! ([`query`]).

use bevy::log::BoxedLayer;
use bevy::log::tracing::field::{Field, Visit};
use bevy::log::tracing::{Event, Level, Subscriber};
use bevy::log::tracing_subscriber::Layer;
use bevy::log::tracing_subscriber::layer::Context;
use serde_json::{Map, Value};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

/// The variable naming the file the log is written to.
const VARIABLE: &str = "PARAGON_LOG_JSON";

/// The file the log is written to, when PARAGON_LOG_JSON names one.
pub fn path() -> Option<PathBuf> {
    std::env::var_os(VARIABLE).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// LogPlugin's extra layer: the JSON lines, when PARAGON_LOG_JSON names a file (made anew each run).
pub fn layer(_app: &mut bevy::app::App) -> Option<BoxedLayer> {
    let path = path()?;
    match std::fs::File::create(&path) {
        Ok(file) => Some(Box::new(JsonLines::new(file))),
        Err(e) => {
            // The log is not up yet: stderr is where this can be said.
            eprintln!("{VARIABLE}: {} cannot be written: {e}", path.display());
            None
        }
    }
}

/// The layer: each event one line of JSON, written whole in one write so that a reader never meets half of one.
pub struct JsonLines<W> {
    out: Mutex<W>,
}

impl<W: Write> JsonLines<W> {
    pub fn new(out: W) -> Self {
        Self { out: Mutex::new(out) }
    }
}

impl<W: Write + Send + 'static, S: Subscriber> Layer<S> for JsonLines<W> {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        let meta = event.metadata();
        let time = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, true);
        let mut line = fields.line(&time, *meta.level(), meta.target());
        line.push('\n');
        if let Ok(mut out) = self.out.lock() {
            // A line that cannot be written is lost: a log of the failure would come back here.
            let _ = out.write_all(line.as_bytes()).and_then(|()| out.flush());
        }
    }
}

/// An event's fields as they are recorded: its message, the `log` crate's own target, and the rest by name.
#[derive(Default)]
struct Fields {
    message: Option<String>,
    target: Option<String>,
    rest: Map<String, Value>,
}

impl Fields {
    fn put(&mut self, field: &Field, value: Value) {
        let text = |value: Value| match value {
            Value::String(s) => s,
            other => other.to_string(),
        };
        match field.name() {
            "message" => self.message = Some(text(value)),
            // The `log` crate's record, bridged by LogPlugin's LogTracer: the event's target is `log`, the record's own
            // in this field; its module path, file and line are the bridge's bookkeeping.
            "log.target" => self.target = Some(text(value)),
            name if name.starts_with("log.") => {}
            name => {
                self.rest.insert(name.to_owned(), value);
            }
        }
    }

    /// The event's line, without its newline.
    fn line(self, time: &str, level: Level, target: &str) -> String {
        let mut line = Map::new();
        line.insert("time".into(), time.into());
        line.insert("level".into(), level.as_str().into());
        line.insert("target".into(), self.target.unwrap_or_else(|| target.to_owned()).into());
        line.insert("message".into(), self.message.unwrap_or_default().into());
        if !self.rest.is_empty() {
            line.insert("fields".into(), Value::Object(self.rest));
        }
        Value::Object(line).to_string()
    }
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.put(field, Value::String(format!("{value:?}")));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.put(field, value.into());
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.put(field, value.into());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.put(field, value.into());
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.put(field, value.into());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.put(field, value.into());
    }
}

/// What `paragon/log` asks of the file: the lines from line `since` (counted from 0, the file's first), of `level` or
/// more severe, whose target begins with `target`, whose message holds `contains` (without case), at most `limit`.
#[cfg(any(feature = "remote", test))]
pub struct Query {
    pub since: usize,
    pub level: Option<Level>,
    pub target: Option<String>,
    pub contains: Option<String>,
    pub limit: usize,
}

/// The lines found, and the line to ask from next: past every line read, or, once `limit` were found, the line after the
/// last one matched against the query.
#[cfg(any(feature = "remote", test))]
pub struct Found {
    pub lines: Vec<Value>,
    pub next: usize,
}

#[cfg(any(feature = "remote", test))]
impl Query {
    fn matches(&self, line: &Value) -> bool {
        let text = |key: &str| line.get(key).and_then(Value::as_str).unwrap_or("");
        // tracing orders the more verbose level as the greater: ERROR < WARN < INFO.
        self.level
            .is_none_or(|most| text("level").parse::<Level>().is_ok_and(|level| level <= most))
            && self.target.as_deref().is_none_or(|t| text("target").starts_with(t))
            && self
                .contains
                .as_deref()
                .is_none_or(|c| text("message").to_lowercase().contains(&c.to_lowercase()))
    }
}

/// The lines of a log written by [`JsonLines`] that the query asks for. A last line without its newline is one being
/// written as the file is read: it is left for the next query.
#[cfg(any(feature = "remote", test))]
pub fn query(mut log: impl std::io::BufRead, q: &Query) -> std::io::Result<Found> {
    let (mut lines, mut text, mut n) = (Vec::new(), String::new(), 0);
    loop {
        text.clear();
        if log.read_line(&mut text)? == 0 || !text.ends_with('\n') {
            break;
        }
        if n >= q.since {
            if lines.len() == q.limit {
                break;
            }
            if let Ok(line) = serde_json::from_str::<Value>(&text)
                && q.matches(&line)
            {
                lines.push(line);
            }
        }
        n += 1;
    }
    Ok(Found { lines, next: n })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::log::tracing_subscriber::Registry;
    use bevy::log::tracing_subscriber::layer::SubscriberExt;
    use std::sync::Arc;

    /// A file in memory the layer writes and the test reads.
    #[derive(Clone, Default)]
    struct Shared(Arc<Mutex<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// The lines the layer writes for the events `log` makes.
    fn logged(log: impl FnOnce()) -> Vec<Value> {
        let file = Shared::default();
        let subscriber = Registry::default().with(JsonLines::new(file.clone()));
        bevy::log::tracing::subscriber::with_default(subscriber, log);
        let text = String::from_utf8(file.0.lock().unwrap().clone()).unwrap();
        text.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    #[test]
    fn each_event_is_one_whole_line() {
        // The warning the replay of 2026-10-19 lost to a cut line: here a long one, with a newline in it.
        let long = "x".repeat(4096);
        let lines = logged(|| {
            bevy::log::warn!(target: "paragon::world::level", room = 3, found = false, "pre440cs_ogre.cub has no\n{long}");
            bevy::log::info!(target: "paragon::audio", "second");
        });
        assert_eq!(
            lines.len(),
            2,
            "two events, two lines: the newline in the first is escaped"
        );
        let first = &lines[0];
        assert_eq!(first["level"], "WARN");
        assert_eq!(first["target"], "paragon::world::level");
        assert_eq!(first["message"], format!("pre440cs_ogre.cub has no\n{long}"));
        assert_eq!(first["fields"]["room"], 3);
        assert_eq!(first["fields"]["found"], false);
        assert!(chrono::DateTime::parse_from_rfc3339(first["time"].as_str().unwrap()).is_ok());
        assert_eq!(lines[1]["message"], "second");
        assert!(
            lines[1].get("fields").is_none(),
            "an event with no fields but its message has none"
        );
    }

    #[test]
    fn a_log_crate_record_keeps_its_own_target() {
        // LogPlugin's bridge makes a `log` record an event of target `log` with these fields.
        let lines = logged(|| {
            // The field names as literals, in the macro's braced field list: `target` is a word of the macro's own (its
            // `target:`), and a bare literal after it would be read as the message.
            bevy::log::error!(target: "log", { "log.target" = "wgpu_core::device",
                "log.module_path" = "wgpu_core::device", "log.line" = 42u64 }, "device lost");
        });
        assert_eq!(lines[0]["target"], "wgpu_core::device");
        assert_eq!(lines[0]["message"], "device lost");
        assert!(
            lines[0].get("fields").is_none(),
            "the bridge's bookkeeping is not the record's"
        );
    }

    const LOG: &str = concat!(
        r#"{"time":"t","level":"INFO","target":"paragon::world","message":"area loaded"}"#,
        "\n",
        r#"{"time":"t","level":"WARN","target":"paragon::world::level","message":"pre440cs_ogre.cub has no room"}"#,
        "\n",
        r#"{"time":"t","level":"ERROR","target":"wgpu_core::device","message":"Device lost"}"#,
        "\n",
        r#"{"time":"t","level":"DEBUG","target":"paragon::world","message":"a step"}"#,
        "\n",
    );

    fn ask(log: &str, q: Query) -> Found {
        query(log.as_bytes(), &q).unwrap()
    }

    fn everything() -> Query {
        Query {
            since: 0,
            level: None,
            target: None,
            contains: None,
            limit: usize::MAX,
        }
    }

    fn messages(found: &Found) -> Vec<&str> {
        found.lines.iter().map(|l| l["message"].as_str().unwrap()).collect()
    }

    #[test]
    fn a_level_keeps_it_and_the_more_severe() {
        let found = ask(
            LOG,
            Query {
                level: Some(Level::WARN),
                ..everything()
            },
        );
        assert_eq!(messages(&found), ["pre440cs_ogre.cub has no room", "Device lost"]);
        assert_eq!(found.next, 4, "every line was read");
    }

    #[test]
    fn a_target_is_a_prefix_and_contains_is_without_case() {
        let world = ask(
            LOG,
            Query {
                target: Some("paragon::world".into()),
                ..everything()
            },
        );
        assert_eq!(
            messages(&world),
            ["area loaded", "pre440cs_ogre.cub has no room", "a step"]
        );
        let ogre = ask(
            LOG,
            Query {
                contains: Some("OGRE.CUB".into()),
                ..everything()
            },
        );
        assert_eq!(messages(&ogre), ["pre440cs_ogre.cub has no room"]);
    }

    #[test]
    fn since_and_limit_page_through_the_file() {
        let first = ask(
            LOG,
            Query {
                limit: 3,
                ..everything()
            },
        );
        assert_eq!(first.lines.len(), 3);
        assert_eq!(first.next, 3, "the next page begins after the page's last line");
        let rest = ask(
            LOG,
            Query {
                since: first.next,
                ..everything()
            },
        );
        assert_eq!(messages(&rest), ["a step"]);
        assert_eq!(rest.next, 4);
    }

    #[test]
    fn a_line_still_being_written_waits() {
        let log = format!("{LOG}{}", r#"{"time":"t","level":"INFO","target":"paragon","mess"#);
        let found = ask(&log, everything());
        assert_eq!(found.lines.len(), 4);
        assert_eq!(found.next, 4, "the unfinished line is read again next time, whole");
    }
}
