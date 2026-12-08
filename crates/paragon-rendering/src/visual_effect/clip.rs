//! Burst emitter event matching (`Object::TriggerEmitterBurst` 0x00549800).

/// The emit type of a burst emitter, the only kind `TriggerEmitterBurst` arms (the emitter's +0x414 compared with 1 at
/// 0x005498A1 and 0x0054992D).
pub const BURST_EMIT_TYPE: u32 = 1;

/// `GraphicsStructures::Object::TriggerEmitterBurst` (0x00549800): which of the effect's emitters (in order, each given
/// as its emit type and its name) a burst event naming `name` arms (their byte +0x410 set, 0x005498AA, 0x0054994C).
/// Only a burst emitter ([`BURST_EMIT_TYPE`]) is armed. An empty name (0x00549808) arms every one; another name every
/// one whose name equals it with ASCII case ignored (`EqualsNoCase` 0x004C0AA0), each match and not only the first. An
/// emitter armed before stays armed.
pub fn trigger_emitter_burst<'a>(
    emitters: impl IntoIterator<Item = (u32, &'a str)>,
    name: &str,
) -> impl Iterator<Item = usize> {
    let name = name.to_owned();
    emitters
        .into_iter()
        .enumerate()
        .filter(move |(_, (emit_type, own))| {
            *emit_type == BURST_EMIT_TYPE && (name.is_empty() || own.eq_ignore_ascii_case(&name))
        })
        .map(|(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The positions `trigger_emitter_burst` (0x00549800) arms of the emitters given as (emit type, name).
    fn burst(emitters: &[(u32, &str)], name: &str) -> Vec<usize> {
        trigger_emitter_burst(emitters.iter().copied(), name).collect()
    }

    #[test]
    fn trigger_emitter_burst_0x00549800_empty_name_arms_every_burst_emitter() {
        let emitters = [
            (BURST_EMIT_TYPE, "spark"),
            (BURST_EMIT_TYPE, ""),
            (BURST_EMIT_TYPE, "Smoke"),
        ];
        assert_eq!(burst(&emitters, ""), [0, 1, 2]);
    }

    #[test]
    fn trigger_emitter_burst_0x00549800_never_arms_another_emit_type() {
        let emitters = [(0, "spark"), (BURST_EMIT_TYPE, "spark"), (2, "spark"), (3, "glow")];
        assert_eq!(burst(&emitters, ""), [1]);
        assert_eq!(burst(&emitters, "spark"), [1]);
        assert!(burst(&emitters, "glow").is_empty());
    }

    #[test]
    fn trigger_emitter_burst_0x00549800_name_arms_its_own_ignoring_case() {
        let emitters = [(BURST_EMIT_TYPE, "Spark"), (BURST_EMIT_TYPE, "smoke")];
        assert_eq!(burst(&emitters, "spark"), [0]);
        assert_eq!(burst(&emitters, "SPARK"), [0]);
        assert_eq!(burst(&emitters, "SmOkE"), [1]);
    }

    #[test]
    fn trigger_emitter_burst_0x00549800_arms_every_match() {
        let emitters = [
            (0, "spark"),
            (BURST_EMIT_TYPE, "spark"),
            (BURST_EMIT_TYPE, "smoke"),
            (BURST_EMIT_TYPE, "SPARK"),
        ];
        assert_eq!(burst(&emitters, "Spark"), [1, 3]);
    }

    #[test]
    fn trigger_emitter_burst_0x00549800_unknown_name_arms_nothing() {
        let emitters = [(BURST_EMIT_TYPE, "spark"), (0, "smoke")];
        assert!(burst(&emitters, "flare").is_empty());
        assert!(burst(&emitters, "smoke").is_empty());
    }

    #[test]
    fn trigger_emitter_burst_0x00549800_no_prefix_or_near_match() {
        let emitters = [(BURST_EMIT_TYPE, "spark")];
        assert!(burst(&emitters, "spar").is_empty());
        assert!(burst(&emitters, "sparks").is_empty());
        assert!(burst(&emitters, "spork").is_empty());
        assert!(burst(&emitters, "spark ").is_empty());
    }

    #[test]
    fn trigger_emitter_burst_0x00549800_only_sets_the_armed_byte() {
        let emitters = [(BURST_EMIT_TYPE, "spark"), (BURST_EMIT_TYPE, "smoke"), (0, "glow")];
        let mut armed = [false, true, true];
        for at in trigger_emitter_burst(emitters.iter().copied(), "spark") {
            armed[at] = true;
        }
        assert_eq!(armed, [true, true, true]);
        let mut armed = [true, false, false];
        for at in trigger_emitter_burst(emitters.iter().copied(), "spark") {
            armed[at] = true;
        }
        assert_eq!(armed, [true, false, false]);
    }

    #[test]
    fn trigger_emitter_burst_0x00549800_no_emitters_arms_nothing() {
        assert!(burst(&[], "").is_empty());
        assert!(burst(&[], "spark").is_empty());
    }
}
