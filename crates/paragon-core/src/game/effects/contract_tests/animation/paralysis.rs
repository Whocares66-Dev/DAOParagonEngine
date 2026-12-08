//! Paralysis flags, priority, and animation queueing.

use super::*;
use crate::game::effects::animation::PARALYZE_FLAGS;

/// A paralysis held with the priority and the flags it carried, temporary for 5 s.
fn paralysis_carrying(priority: i32, flags: i32) -> (World, u32) {
    held_paralysis(EffectData {
        priority,
        flags,
        duration_ms: 5000,
        ..held(TYPE_PARALYZE, DURATION_TEMPORARY, 0, 0, FIRST_ID)
    })
}

/// When a paralysis is applied, the effects manager shall immediately give it the rank 998, whatever priority it
/// carried. [ApplyParalyze 0x007A05B0, 0x007A05D0]
#[test]
fn a_paralysis_ranks_998() {
    for (case, priority) in [("carried 0", 0), ("carried 5", 5), ("carried 999", 999)] {
        let (w, c) = paralysis_carrying(priority, 0);
        let listed = &list_of(&w, c)[0];
        assert_eq!(listed.priority, PARALYZE_PRIORITY, "{case}");
        assert_eq!(animation_priority(listed), PARALYZE_PRIORITY, "{case}");
    }
}

/// When a paralysis is applied, the effects manager shall immediately set its flags to 0xFF, whatever it carried.
/// [ApplyParalyze 0x007A05B0, 0x007A05C9]
#[test]
fn a_paralysis_flags_are_all_set_in_the_low_byte() {
    for (case, carried) in [("carried 0", 0), ("carried 1", 1), ("carried 0x100", 0x100)] {
        let (w, c) = paralysis_carrying(0, carried);
        assert_eq!(list_of(&w, c)[0].flags, PARALYZE_FLAGS, "{case}");
    }
}

/// When a paralysis that carried priority 0 is applied, the execute-effect sub-action shall immediately queue one
/// execute-effect command for it. [ApplyParalyze 0x007A05B0: the slot 0x1C call at 0x007A05E4 after the priority is
/// written]
#[test]
fn a_paralysis_queues_its_execute_effect() {
    let (w, c) = paralysis_carrying(0, 0);
    assert!(animation_queued(&w, c));
    assert_eq!(execute_effects(&w, c), 1);
}

/// When a paralysis is applied, the effects manager shall immediately list it valid for its duration and never run
/// APPLY_EFFECT. [ApplyParalyze 0x007A05B0 answering 0 at 0x007A05E7; AddEffect 0x007A1920]
#[test]
fn a_paralysis_stands_with_no_apply_effect() {
    let mut w = World::default();
    w.clock_mut().now = 2.0;
    let c = drawn(&mut w, "keeper");
    let e = EffectData {
        duration_ms: 5000,
        ..held(TYPE_PARALYZE, DURATION_TEMPORARY, 0, c, FIRST_ID)
    };
    let told = hand(&mut w, None, c, e);
    assert!(!told.contains(&EVENT_APPLY.to_string()), "{told:?}");
    let listed = &list_of(&w, c)[0];
    assert!(!listed.invalid);
    assert_eq!((listed.duration_ms, listed.elapsed_ms), (5000, 0));
}
