//! Reverb field blending (`BlendFloat`, `BlendInt`) and event-to-reverb-instance routing.

use super::ReverbGroups;

/// One numeric field of a preset mid-fade (`ReverbChannelGroup_BlendFloat` 0x005BFC40): `start + (target - start) *
/// progress`, worked on the x87 stack at double precision and rounded to a float once as it is stored (0x005BFC60).
/// The progress is `1 - remaining`, computed on the stack and never rounded to a float (0x005BFC4C).
/// The integer fields are [`blend_int`] (`BlendInt` 0x005BFC00).
pub fn blend(start: f32, target: f32, progress: f64) -> f32 {
    let start = f64::from(start);
    (start + (f64::from(target) - start) * progress) as f32
}

/// `ReverbChannelGroup_BlendInt` (0x005BFC00): `start + (target - start) * progress`, truncated toward zero
/// (`_ftol2_sse` 0x008E34F0). Only `start` is rounded to a float first (0x005BFC04); `target` is loaded as it is
/// (0x005BFC12), the sum is worked at the x87's double precision and rounded to a float once (0x005BFC24) before it is
/// truncated. The progress is `1 - remaining` as it stands on the stack (0x005BFC10).
pub fn blend_int(start: i32, target: i32, progress: f64) -> i32 {
    let start = f64::from(start as f32);
    let blended = (start + (f64::from(target) - start) * progress) as f32;
    blended as i32
}

/// Which reverb an event sends to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReverbSend {
    /// A path with `audio_cat`: the event's authored sends are kept.
    Authored,
    /// Muted on every instance (a `gui`, `music` or `master` group's event, +0xCC).
    Dry,
    /// Wet into exactly this FMOD reverb instance (0 to 2).
    Instance(u8),
}

/// The dry flag (+0xCC) [`reverb_send`] takes: set when the event's parent group is named `gui`, `music` or `master`
/// (`Play`, compared as whole strings), and for a voice of the music (whose events are made with their reverb wet at
/// -60 dB, DAOLib dev/AUDIO.md, "Music": the same silence).
pub fn reverb_dry(path: &str, music: bool) -> bool {
    let parent = path.rsplit('/').nth(1).unwrap_or("");
    music || matches!(parent, "gui" | "music" | "master")
}

/// `ApplyReverbInstance` (0x005C1B40) and `SetEventReverbInstance` (0x005BE6A0). The instance is the index of the group
/// holding the event's own preset (+0x70) when it has one and a group holds it, else group 1, less one; a result
/// outside 0 to 3, or `dry`, leaves the event muted on all of them.
pub fn reverb_send(path: &str, event_preset: &str, dry: bool, groups: &ReverbGroups) -> ReverbSend {
    if path.contains("audio_cat") {
        return ReverbSend::Authored;
    }
    if dry {
        return ReverbSend::Dry;
    }
    let group = if event_preset.is_empty() {
        Some(1)
    } else {
        groups.find_reverb_channel_group_index(event_preset).or(Some(1))
    };
    match group {
        Some(g) if (1..=3).contains(&g) => ReverbSend::Instance((g - 1) as u8),
        _ => ReverbSend::Dry,
    }
}
