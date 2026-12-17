//! The creature's requirements: the world update, its parts and the blocks a creature's kind skips
//! (`CCCreature::Update`).

use super::*;
use crate::game::creature_update::HEARTBEAT2;

/// CCCreature::Update (0x006BE4B0) checks combatant type before perception (0x006BE77F) and
/// statue status before regeneration (0x006BE7A9). Heartbeat and command steps follow both gates
/// (0x006BE889, 0x006BE958). The event has the creature as creator, no target, and elapsed seconds
/// in float 0 (0x006BE901..0x006BE918).
#[test]
fn the_world_update_gates_perception_and_regeneration_but_always_beats_and_steps() {
    // (case, combatant type, statue, perceives friend, health after one regeneration period)
    for (case, combatant, statue, sees_friend, health) in [
        ("combatant", 0, 0, true, 53.0),
        ("statue", 0, 1, true, 50.0),
        ("non-combatant", 1, 0, false, 50.0),
    ] {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let friend = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
        perception_range(&mut w, c, 10.0);
        set(&mut w, c, HEALTH_REGEN, BASE, 3.0);
        template_field(&mut w, c, "creature.profile.combatant", combatant);
        template_field(&mut w, c, "creature.statue.is_statue", statue);
        w.creature_data_mut(c).heartbeat = Some(1.0);
        // The first frame starts the object timer (0x006FA1D0).
        let stepped = frames(&mut w, &Sight::default(), &[16.0, 3001.0]);
        assert_eq!(perceives(&mut w, c, friend), sees_friend, "{case}");
        assert_eq!(get(&mut w, c, HEALTH, CURRENT), health, "{case}");
        assert_eq!(
            stepped.iter().filter(|&&id| id == c).count(),
            2,
            "{case}: a step each frame"
        );

        let mut beats =
            std::iter::from_fn(|| w.next_given_to()).filter(|(to, q)| *to == c && q.event.kind == HEARTBEAT2);
        let (_, beat) = beats.next().unwrap_or_else(|| panic!("{case}: missing heartbeat"));
        assert!(beats.next().is_none(), "{case}: extra heartbeat");
        assert_eq!((beat.event.creator, beat.event.target), (c, OBJECT_INVALID), "{case}");
        let elapsed = beat.event.data.floats();
        assert_eq!(elapsed.len(), 1, "{case}");
        assert!((elapsed[0] - 3.001).abs() < 1e-6, "{case}: {elapsed:?}");
    }
}
