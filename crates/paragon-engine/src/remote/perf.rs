//! Remote performance inspection (`paragon/perf`): Bevy diagnostics (FPS, frame time, GPU render passes)
//! and `tracing` span timing summaries (`PARAGON_TRACE_SPANS=1` + `--features trace`).

use crate::remote::{param_bool, param_u64};
use crate::trace_spans;
use bevy::diagnostic::DiagnosticsStore;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use serde_json::{Map, Value, json};

const DEFAULT_TOP: usize = 40;

#[expect(
    clippy::unnecessary_wraps,
    reason = "a remote method's handler, registered with Bevy's remote plugin, answers a BrpResult whether or not it can fail"
)]
pub(super) fn perf(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let reset = param_bool(params.as_ref(), "reset").unwrap_or(false);
    let top = param_u64(params.as_ref(), "top").map_or(DEFAULT_TOP, |n| n as usize);
    let take_load_profile = param_bool(params.as_ref(), "load_profile").unwrap_or(false);

    let mut diagnostics = Map::new();
    if let Some(store) = world.get_resource::<DiagnosticsStore>() {
        for diag in store.iter() {
            let mut entry = Map::new();
            if let Some(v) = diag.value() {
                entry.insert("value".into(), json!(v));
            }
            if let Some(v) = diag.smoothed() {
                entry.insert("smoothed".into(), json!(v));
            }
            if let Some(v) = diag.average() {
                entry.insert("average".into(), json!(v));
            }
            if !entry.is_empty() {
                diagnostics.insert(diag.path().as_str().to_owned(), Value::Object(entry));
            }
        }
    }

    let (window, mut spans) = trace_spans::snapshot(reset);
    let to_json = |r: &trace_spans::SpanReport| {
        json!({
            "name": r.name,
            "count": r.count,
            "mainCount": r.main_count,
            "mainSelfMs": (r.main_self_ms * 1000.0).round() / 1000.0,
            "selfMs": (r.self_ms * 1000.0).round() / 1000.0,
            "totalMs": (r.total_ms * 1000.0).round() / 1000.0,
            "meanSelfUs": (r.mean_self_us * 10.0).round() / 10.0,
            "meanTotalUs": (r.mean_total_us * 10.0).round() / 10.0,
            "maxMs": (r.max_ms * 1000.0).round() / 1000.0,
            "maxSelfMs": (r.max_self_ms * 1000.0).round() / 1000.0,
        })
    };

    spans.sort_by(|a, b| b.self_ms.total_cmp(&a.self_ms));
    let by_self: Vec<Value> = spans.iter().take(top).map(to_json).collect();

    spans.sort_by(|a, b| b.total_ms.total_cmp(&a.total_ms));
    let by_total: Vec<Value> = spans.iter().take(top).map(to_json).collect();

    let mut out = Map::new();
    if let Ok(window) = world
        .query_filtered::<&Window, With<bevy::window::PrimaryWindow>>()
        .single(world)
    {
        let win = (window.physical_width(), window.physical_height());
        let render_res = world
            .get_resource::<crate::render::render_scale::RenderResolution>()
            .copied();
        let eff = render_res.map_or(win, |r| r.effective_size(window));
        let sel = render_res.map_or(UVec2::ZERO, |r| r.selected());
        out.insert("windowPhysicalSize".into(), json!([win.0, win.1]));
        out.insert("renderSize".into(), json!([eff.0, eff.1]));
        out.insert("selectedResolution".into(), json!([sel.x, sel.y]));
    }
    out.insert("windowMs".into(), json!((window.as_secs_f64() * 1000.0).round()));
    out.insert("spanCount".into(), json!(spans.len()));
    out.insert("diagnostics".into(), Value::Object(diagnostics));
    out.insert("spansBySelf".into(), Value::Array(by_self));
    out.insert("spansByTotal".into(), Value::Array(by_total));
    if take_load_profile {
        out.insert("loadProfile".into(), json!(paragon_assets::profile::take_report()));
    }
    Ok(Value::Object(out))
}
