use super::*;

#[test]
fn frame_delta_0x005502d0() {
    const SPEED: f64 = ANIMATION_SPEED;
    let nan = f32::NAN;
    for (flags, game, real, speed, delta) in [
        // Without flag 0x2000 the inverted bit is 1 (0x005502E3..0x005502E8), so `AnimationManager::GetFrameDelta`
        // gives the game clock's delta (+0x88, 0x00810347), the real one unread, and none while the game is paused.
        (0, 0.25, 0.5, SPEED, 0.25),
        (0, 0.0, 0.5, SPEED, 0.0),
        // With flag 0x2000 the bit is 0, so the real clock's delta (+0x80, 0x00810350) is given, the game one
        // unread: it goes on while the game is paused.
        (PAUSE_ANIMATE, 0.25, 0.5, SPEED, 0.5),
        (PAUSE_ANIMATE, 0.0, 0.5, SPEED, 0.5),
        // The delta is multiplied by the object's speed (`FMUL` of the double +0x2E8 at 0x005502F3): the
        // constructor's 1 gives the delta itself, a half gives half, 0 stops it, 2 doubles it, whichever clock was
        // picked.
        (0, 0.25, 0.5, 0.5, 0.125),
        (0, 0.25, 0.5, 0.0, 0.0),
        (PAUSE_ANIMATE, 0.25, 0.5, 2.0, 1.0),
        // `AnimationManager::GetFrameDelta` (0x00810340) asked with `game` true, as an object without flag 0x2000
        // asks it, loads the game clock (+0x88, 0x00810347), however the real clock stands.
        (0, 0.125, 0.0, SPEED, 0.125),
        (0, 0.125, 3.0, SPEED, 0.125),
        // Asked with `game` false, as an object with flag 0x2000 asks it, it loads the real clock (+0x80,
        // 0x00810350), however the game clock stands.
        (PAUSE_ANIMATE, 0.0, 0.125, SPEED, 0.125),
        (PAUSE_ANIMATE, 3.0, 0.125, SPEED, 0.125),
        // The clock picked comes back as held: no clamp of a long frame, a paused zero stays zero, and the clock
        // not picked is never read, so not even a NaN in it shows.
        (0, 5.0, 0.1, SPEED, 5.0),
        (PAUSE_ANIMATE, 0.1, 5.0, SPEED, 5.0),
        (0, 0.0, 5.0, SPEED, 0.0),
        (0, 0.25, nan, SPEED, 0.25),
        (PAUSE_ANIMATE, nan, 0.25, SPEED, 0.25),
    ] {
        assert_eq!(
            frame_delta(flags, game, real, speed),
            delta,
            "{flags:#x} {game} {real} {speed}"
        );
    }
}

/// `GetFlags` (0x0054F850) gives the whole word, unmasked, bits Paragon does not name included, and reading it
/// changes nothing.
#[test]
fn get_flags_returns_the_whole_word() {
    let f = ObjectFlags(0x8000_4023);
    assert_eq!(f.get_flags(), 0x8000_4023);
    assert_eq!(f.get_flags(), 0x8000_4023);
    assert_eq!(f, ObjectFlags(0x8000_4023));
}

/// `SetFlagBits` (0x00549640) ORs the mask into the word (0x00549648, 0x00549650): its bits go on and no bit
/// already on goes off, whatever the mask lacks.
#[test]
fn set_flag_bits_ors_the_mask_into_the_word() {
    let mut f = ObjectFlags(0x8000_0101);
    f.set_flag_bits(0x0000_0110);
    assert_eq!(f.get_flags(), 0x8000_0111);
    f.set_flag_bits(0);
    assert_eq!(f.get_flags(), 0x8000_0111);
}

fn changed(nodes_hidden: Option<bool>, sync_proxy: bool) -> FlagsChanged {
    FlagsChanged {
        nodes_hidden,
        sync_proxy,
    }
}

#[test]
fn set_flag_bits_0x00549640() {
    let all = SHOWN | SUPPRESSED | PROXY_ONLY;
    for (word, mask, asked, after) in [
        // `SetFlagBits` jumps to `OnFlagsChanged` (0x00549659) with no test of a change, and gives it the word from
        // before the OR: a mask whose bits are all on already asks it, and the answer is empty.
        (all, all, changed(None, false), all),
        // Setting flag 1 or 2 where it was off gives the nodes a verdict, read from the whole new word (hidden
        // unless it has 1 and lacks 2), and syncs the proxy.
        (0, SHOWN, changed(Some(false), true), SHOWN),
        (SUPPRESSED, SHOWN, changed(Some(true), true), SHOWN | SUPPRESSED),
        (SHOWN, SUPPRESSED, changed(Some(true), true), SHOWN | SUPPRESSED),
        // Setting only flag 0x4000, flags 1 and 2 as they were, syncs the proxy and gives the nodes no verdict.
        (SHOWN, PROXY_ONLY, changed(None, true), SHOWN | PROXY_ONLY),
    ] {
        let mut f = ObjectFlags(word);
        assert_eq!(f.set_flag_bits(mask), asked, "{word:#x} | {mask:#x}");
        assert_eq!(f.get_flags(), after);
    }
}

#[test]
fn on_flags_changed_0x005489a0() {
    for (old, new, asked) in [
        // 0x005489D0..0x005489E9: with 1 and 2 as they were, a change of 0x4000 syncs only the proxy.
        (0, PROXY_ONLY, changed(None, true)),
        (SHOWN | PROXY_ONLY, SHOWN, changed(None, true)),
        // The 0x4000 test is never reached once 1 or 2 changed: the proxy is synced once, with the nodes' verdict,
        // whether or not 0x4000 moved too.
        (0, SHOWN | PROXY_ONLY, changed(Some(false), true)),
        (PROXY_ONLY, SHOWN, changed(Some(false), true)),
        (SHOWN | PROXY_ONLY, SHOWN | SUPPRESSED, changed(Some(true), true)),
    ] {
        assert_eq!(on_flags_changed(old, new), asked, "{old:#x} to {new:#x}");
    }
}
