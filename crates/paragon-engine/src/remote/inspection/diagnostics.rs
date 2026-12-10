//! Read the JSON log and the script trace.

use crate::remote::{bad, param_str, param_u64};
use crate::scripting::ScriptTrace;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use serde_json::{Value, json};

/// The most lines `paragon/log` answers with when `limit` is not given: a page a reader takes in at once.
const LOG_PAGE: u64 = 200;

/// Issue #86: the log's lines as PARAGON_LOG_JSON has them (log_json.rs), each whole: from line `since` (0, the first),
/// of `level` or more severe (error, warn, info, debug, trace), whose target begins with `target`, whose message holds
/// `contains` (without case), at most `limit`. Answers the lines and `next`, the `since` that goes on from them.
pub(in crate::remote) fn log_lines(
    In(params): In<Option<Value>>,
    settings: Option<Res<crate::settings::Settings>>,
) -> BrpResult {
    let path = settings
        .as_ref()
        .and_then(|s| s.diagnostics.log_json.as_deref())
        .ok_or_else(|| bad("PARAGON_LOG_JSON names no file: the log is written as JSON lines only when it does"))?;
    let text = |name: &str| param_str(params.as_ref(), name).map(str::to_owned);
    let level = match param_str(params.as_ref(), "level") {
        Some(level) => Some(level.parse().map_err(|_| bad(format!("no log level {level}")))?),
        None => None,
    };
    let query = crate::log_json::Query {
        since: param_u64(params.as_ref(), "since").unwrap_or(0) as usize,
        level,
        target: text("target"),
        contains: text("contains"),
        limit: param_u64(params.as_ref(), "limit").unwrap_or(LOG_PAGE) as usize,
    };
    let file = std::fs::File::open(path).map_err(|e| bad(format!("{}: {e}", path.display())))?;
    let found = crate::log_json::query(std::io::BufReader::new(file), &query)
        .map_err(|e| bad(format!("{}: {e}", path.display())))?;
    Ok(Value::Object(
        [
            ("lines".to_owned(), Value::Array(found.lines)),
            ("next".to_owned(), json!(found.next)),
        ]
        .into_iter()
        .collect(),
    ))
}

/// The script trace since `after` (a line's number): events delivered and commands begun and ended.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a remote method's handler, registered with Bevy's remote plugin, answers a BrpResult whether or not it can fail"
)]
pub(in crate::remote) fn trace(In(params): In<Option<Value>>, trace: Res<ScriptTrace>) -> BrpResult {
    let after = param_u64(params.as_ref(), "after").unwrap_or(0);
    let lines: Vec<Value> = trace
        .since(after)
        .map(|(n, line)| json!({ "n": n, "line": line }))
        .collect();
    Ok(Value::Object(
        [
            ("lines".to_owned(), Value::Array(lines)),
            ("last".to_owned(), json!(trace.last())),
        ]
        .into_iter()
        .collect(),
    ))
}
