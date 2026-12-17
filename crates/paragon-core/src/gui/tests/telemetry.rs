//! Tests of the online telemetry and statistics commands.

use super::*;

/// SendOnlineTelemetry (0x00652170) pops three cells and sends nothing offline (0x0047D4D0),
/// even for text long enough to split (0x0047D5DA). Its only effects are behind the online gates (0x0047D529..
/// 0x0047D586), so no game state changes. The script continues with the earlier stack intact.
#[test]
fn send_online_telemetry_offline_consumes_only_its_arguments() {
    for (kind, category, text) in [
        (1, 2, "hello"),
        (1, 2, "text"),
        (3, 7, ""),
        (3, 7, "fifteen chars!!"),
        (3, 7, "a text far longer than fifteen characters"),
    ] {
        let mut world = World::default();
        let before = format!("{:?}", world.interface());
        let (log, stack) = run(
            &mut world,
            vec![
                int(42),
                s(text),
                int(category),
                int(kind),
                action(SEND_ONLINE_TELEMETRY, 3),
                int(43),
                Op::Retn,
            ],
        );
        assert_eq!(stack, [I(42), I(43)], "{text:?}");
        assert!(log.is_empty(), "{text:?}");
        assert!(world.told::<views::Invoke>().is_empty());
        assert_eq!(format!("{:?}", world.interface()), before, "the interface is unchanged");
    }
}

/// UpdateStat (0x00651EC0) pops five cells and drops the result. With the online layer off
/// (0x0047F5F0, the JZ at 0x0047F62C), even a name or text past the service limits produces no output and changes no
/// game state.
#[test]
fn update_online_statistic_offline_consumes_only_its_arguments() {
    let long_name = "n".repeat(65);
    let long_text = "t".repeat(256);
    for (name, kind, text) in [
        ("STAT", 1, "text"),
        ("", 0, ""),
        (long_name.as_str(), 2, long_text.as_str()),
        ("STAT", 5, "text"),
    ] {
        let mut world = World::default();
        let before = format!("{:?}", world.interface());
        let (log, stack) = run(
            &mut world,
            vec![
                int(42),
                s(text),
                float(1.5),
                int(7),
                int(kind),
                s(name),
                action(UPDATE_ONLINE_STATISTIC, 5),
                int(43),
                Op::Retn,
            ],
        );
        assert_eq!(stack, [I(42), I(43)], "{name:?} {kind}");
        assert!(log.is_empty(), "{name:?} {kind}");
        assert!(world.interface().achievement_counts.is_empty());
        assert!(world.interface().achievements.is_empty());
        assert!(world.told::<views::Invoke>().is_empty());
        assert_eq!(format!("{:?}", world.interface()), before, "the interface is unchanged");
    }
}
