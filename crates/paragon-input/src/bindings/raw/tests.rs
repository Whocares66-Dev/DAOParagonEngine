use super::*;
use crate::tables::Trigger::{Press, Release, Scroll};

fn events(raw: &mut RawInput, records: &[Record], swapped: bool) -> Vec<(u32, Trigger)> {
    raw.poll(records, swapped, (false, false), 10_000)
        .into_iter()
        .map(|event| (event.word.0, event.trigger))
        .collect()
}

/// Poll (0x008804F0) processes keyboard records first. A second Shift record still replays
/// held keys even though the mask stays constant. Mouse replay uses the previous mouse mask.
#[test]
fn poll_replays_refreshed_keys_and_buttons_in_device_order() {
    let mut raw = RawInput::default();
    raw.refresh_device_states([0x30, u16::MAX, 0x1E, 0x1E, 0x2A], [0x0D, 0x0C, 0x0C]);
    let records = [
        Record::Key {
            code: 0x1E,
            down: false,
        },
        Record::Key { code: 0x36, down: true },
    ];
    assert_eq!(
        events(&mut raw, &records, true),
        [
            (0x1010_001E, Release),
            (0x1010_0030, Release),
            (0x1010_0030, Press),
            (0x2000_000D, Release),
            (0x2000_000C, Release),
            (0x2010_000D, Press),
            (0x2010_000C, Press),
        ]
    );
    raw.refresh_device_states([], []);
    assert!(events(&mut raw, &[], true).is_empty());
}

/// EmitMouseButtonReleases (0x0087F330) and EmitMouseButtonPresses (0x0087F5E0)
/// visit only rgbButtons[0..8], corresponding to offsets 0x0C through 0x13.
#[test]
fn mouse_replay_is_limited_to_eight_buttons() {
    let mut raw = RawInput::default();
    raw.refresh_device_states([0x2A], [0x0C, u16::MAX]);
    assert_eq!(
        events(&mut raw, &[], false),
        [(0x2000_000C, Release), (0x2010_000C, Press)]
    );
}

/// ReadMouse (0x0087FF40) divides each individual record by WHEEL_DELTA (120).
#[test]
fn wheel_records_discard_fractional_notches_independently() {
    let mut raw = RawInput::default();
    let up = (0x2000_0016, Scroll);
    let down = (0x2000_0017, Scroll);
    for (data, want) in [
        (&[120][..], &[up][..]),
        (&[-120], &[down]),
        (&[60], &[]),
        (&[60, 60], &[]),
        (&[300], &[up, up]),
        (&[-300], &[down, down]),
    ] {
        let records: Vec<_> = data.iter().copied().map(Record::Wheel).collect();
        assert_eq!(events(&mut raw, &records, false), want, "{data:?}");
    }
}

/// PollKeyboard (0x0087FCF0) replays every held non-modifier in scancode order, first
/// releasing them all under the old mask (0x0087F210), then pressing under the new (0x0087F2A0).
#[test]
fn modifier_changes_replay_held_keys_in_scancode_order() {
    let mut raw = RawInput::default();
    for (held, code, old, new, expected) in [
        (
            &[0x30, 0x1E][..],
            0x2A,
            0x1000_0000u32,
            0x1010_0000u32,
            &[0x1Eu32, 0x30][..],
        ),
        (
            &[0xC8, 0x1E, 0x1D, 0x30],
            0x36,
            0x1020_0000,
            0x1030_0000,
            &[0x1E, 0x30, 0xC8],
        ),
        (
            &[0xD1, 2, 0x30, 0x9C, 0x1E],
            0x38,
            0x1000_0000,
            0x1040_0000,
            &[2, 0x1E, 0x30, 0x9C, 0xD1],
        ),
        (
            &[0xD1, 0x30, 2, 0x1E, 0x30, 0x1E],
            0x1D,
            0x1000_0000,
            0x1020_0000,
            &[2, 0x1E, 0x30, 0xD1],
        ),
        (&[], 0x2A, 0x1000_0000, 0x1010_0000, &[]),
        (
            &[0x1C, 0x1E, 0x29, 0x2B, 0x37, 0x39],
            0x9D,
            0x1000_0000,
            0x1020_0000,
            &[0x1C, 0x1E, 0x29, 0x2B, 0x37, 0x39],
        ),
        (
            &[0x36, 0x2A, 0xB8, 0x38, 0x9D, 0x1D],
            0x36,
            0x1070_0000,
            0x1070_0000,
            &[],
        ),
        (
            &[0x36, 0x2A, 0xB8, 0x38, 0x9D, 0x1D, 0x1E],
            0x36,
            0x1070_0000,
            0x1070_0000,
            &[0x1E],
        ),
    ] {
        raw.refresh_device_states(held.iter().copied(), []);
        let got = events(&mut raw, &[Record::Key { code, down: true }], false);
        let mut want: Vec<_> = expected.iter().map(|key| (old | key, Release)).collect();
        want.extend(expected.iter().map(|key| (new | key, Press)));
        assert_eq!(got, want, "{held:?}");
    }
}

/// PollKeyboard (0x0087FCF0) applies each modifier record to the state left by the previous one.
#[test]
fn consecutive_modifier_changes_replay_intermediate_masks() {
    let mut raw = RawInput::default();
    raw.refresh_device_states([0x1E, 0x1D, 0xB8], []);
    let records = [
        Record::Key {
            code: 0x1D,
            down: false,
        },
        Record::Key { code: 0x2A, down: true },
    ];
    assert_eq!(
        events(&mut raw, &records, false),
        [
            (0x1060_001E, Release),
            (0x1040_001E, Press),
            (0x1040_001E, Release),
            (0x1050_001E, Press),
        ]
    );
}

/// ReadMouse (0x0087FF40) replays buttons in device order, swapping the first two codes
/// only. All releases under the old modifiers precede the presses under the new modifiers.
#[test]
fn mouse_replay_applies_the_swap_after_ordering_the_buttons() {
    for (swapped, held, codes) in [
        (false, &[][..], &[][..]),
        (false, &[0x0C], &[0x0Cu32]),
        (false, &[0x0C, 0x0D], &[0x0C, 0x0D]),
        (
            false,
            &[12, 13, 14, 15, 16, 17, 18, 19],
            &[12, 13, 14, 15, 16, 17, 18, 19],
        ),
        (
            true,
            &[12, 13, 14, 15, 16, 17, 18, 19],
            &[13, 12, 14, 15, 16, 17, 18, 19],
        ),
    ] {
        let mut raw = RawInput::default();
        for (keys, old, new) in [
            (&[0x38][..], 0x2000_0000u32, 0x2040_0000u32),
            (&[0x1D], 0x2040_0000, 0x2020_0000),
            (&[], 0x2020_0000, 0x2000_0000),
            (&[0x2A], 0x2000_0000, 0x2010_0000),
            (&[], 0x2010_0000, 0x2000_0000),
        ] {
            raw.refresh_device_states(keys.iter().copied(), held.iter().copied());
            let mut want: Vec<_> = codes.iter().map(|code| (old | code, Release)).collect();
            want.extend(codes.iter().map(|code| (new | code, Press)));
            assert_eq!(events(&mut raw, &[], swapped), want, "{swapped} {held:?}");
        }
    }
}

/// ReleaseHeldKeys (0x0087EE80) emits releases in scancode order under the held modifier mask and clears only
/// non-modifier keys so ReleaseHeldMouseButtons (0x0087EF30) emits button releases under the same modifier mask,
/// respecting SwapMouseButtons, and clears the button state so a second call emits nothing.
#[test]
fn release_held_emits_keys_and_swapped_mouse_buttons_under_held_modifiers() {
    let mut raw = RawInput::default();
    // Tab (0x0F), B (0x30), Left Shift (0x2A); mouse left (0x0C), right (0x0D), middle (0x0E).
    raw.refresh_device_states([0x30, 0x0F, 0x2A, u16::MAX], [0x0D, 0x0C, 0x0E]);
    let released: Vec<_> = raw
        .release_held(true)
        .into_iter()
        .map(|event| (event.word.0, event.trigger))
        .collect();
    assert_eq!(
        released,
        [
            (0x1010_000F, Release),
            (0x1010_0030, Release),
            (0x2010_000D, Release),
            (0x2010_000C, Release),
            (0x2010_000E, Release),
        ]
    );
    assert!(
        raw.release_held(true).is_empty(),
        "held non-modifier keys and buttons are cleared after release"
    );
}
