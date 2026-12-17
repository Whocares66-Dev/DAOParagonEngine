use crate::{Error, Result};
use paragon_formats::clip as fmt_clip;

/// An event a clip raises as it plays (its `.evt`): an effect's are id 16, naming an emitter
/// that fires.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipEvent {
    /// Seconds into the clip, stored as F64 in .evt field 4016.
    pub time: f64,
    pub id: u32,
    pub target: u32,
    pub text: String,
}

/// Reads a clip's events (`<clip>.evt`), in the file's order.
pub fn clip_events(bytes: &[u8]) -> Result<Vec<ClipEvent>> {
    let events = fmt_clip::events(bytes).map_err(|e| Error(e.to_string()))?;
    Ok(events
        .into_iter()
        .map(|e| ClipEvent {
            time: e.time,
            id: e.id,
            target: e.target,
            text: e.text,
        })
        .collect())
}
