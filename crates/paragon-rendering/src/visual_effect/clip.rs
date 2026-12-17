//! Burst emitter event matching (`Object::TriggerEmitterBurst` 0x00549800).

/// The emit type of a burst emitter, the only kind `TriggerEmitterBurst` arms (the emitter's +0x414 compared with 1 at
/// 0x005498A1 and 0x0054992D).
pub const BURST_EMIT_TYPE: u32 = 1;

/// `GraphicsStructures::Object::TriggerEmitterBurst` (0x00549800): which of the effect's emitters (in order, each given
/// as its emit type and its name) a burst event naming `name` arms (their byte +0x410 set, 0x005498AA, 0x0054994C).
/// Only a burst emitter ([`BURST_EMIT_TYPE`]) is armed. An empty name (0x00549808) arms every one; another name every
/// one whose name equals it with ASCII case ignored (`EqualsNoCase` 0x004C0AA0), each match and not only the first. An
/// emitter armed before stays armed.
pub fn trigger_emitter_burst<'a, T>(
    emitters: impl IntoIterator<Item = (T, (u32, &'a str))>,
    name: &str,
) -> impl Iterator<Item = T> {
    emitters.into_iter().filter_map(move |(handle, (kind, own))| {
        (kind == BURST_EMIT_TYPE && (name.is_empty() || own.eq_ignore_ascii_case(name))).then_some(handle)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TriggerEmitterBurst (0x00549800) arms every type 1 match in order.
    /// An empty event name includes unnamed emitters and skips other types.
    #[test]
    fn a_burst_event_matches_whole_names_without_case() {
        let emitters = [
            (0, "spark"),
            (1, "Spark"),
            (1, "smoke"),
            (1, "SPARK"),
            (1, ""),
            (2, "spark"),
            (3, "glow"),
            (0, "mist"),
        ];
        let cases: &[(&str, &[usize])] = &[
            ("", &[1, 2, 3, 4]),
            ("spark", &[1, 3]),
            ("SPARK", &[1, 3]),
            ("Spark", &[1, 3]),
            ("SmOkE", &[2]),
            ("glow", &[]),
            ("mist", &[]),
            ("flare", &[]),
            ("spar", &[]),
            ("sparks", &[]),
            ("spork", &[]),
            ("spark ", &[]),
        ];
        for &(name, expected) in cases {
            assert_eq!(
                trigger_emitter_burst(emitters.into_iter().enumerate(), name).collect::<Vec<_>>(),
                expected,
                "{name:?}"
            );
            assert_eq!(trigger_emitter_burst::<usize>([], name).next(), None, "{name:?}");
        }
    }
}
