//! `GameModeExplore::UpdateSelectedTargetMarker`: the marker on the target the selection attacks.

use crate::game::party::selection::selection_filtered;
use crate::world::World;
use crate::world::game::Data;

/// The effects flag `GameModeExplore::UpdateSelectedTargetMarker` (0x00712700) leaves a selected member out for
/// (`CCParty::GetSelectionFiltered(0x80, ..)`, `PUSH 0x80` at 0x00712747).
pub const MARKER_FILTER: i32 = 0x80;

/// `GameModeExplore::AttackTarget` (0x0070B980): a creature's attack target (`[[creature+0xC60]+4]`), -1 (none here) for a dead one.
pub fn attack_target(world: &World, creature: u32) -> Option<u32> {
    if world.is_dead(creature) {
        None
    } else {
        world.creature(creature).and_then(|o| o.combat.attack_target())
    }
}

/// The target every selected member attacks, as `UpdateSelectedTargetMarker` (0x00712700) finds it: over the selection with the members
/// that [`MARKER_FILTER`] bars left out (0x00712747), the first member's `attack_target_unless_dead` (0x00712787), none (-1)
/// as soon as any other's differs (0x007127A6), a dead member's counting as -1 so that it breaks the agreement; none with no
/// member left or no party.
pub fn common_attack_target(world: &World, data: Option<&dyn Data>) -> Option<u32> {
    let members = selection_filtered(world, data.unwrap_or(&crate::game::NoTables), MARKER_FILTER);
    let first = attack_target(world, *members.first()?);
    if members.iter().all(|&m| attack_target(world, m) == first) {
        first
    } else {
        None
    }
}

/// `GameModeExplore::UpdateSelectedTargetMarker` (0x00712700), each explore (and combat) update: where the
/// [`common_attack_target`] is not the one marked before (the static `s_markedTargetId` 0x00C06798, `marked_target`,
/// 0x007127D8), the new one, where it names a creature (`GetCreatureById` 0x005D58C0), has its cursor-targeted byte set
/// (`SetCursorTargeted(1)` 0x006AAE00, +0xA10, 0x007127FE), then the old one, where it names a creature, has it cleared
/// (0x0071280B), and the new is kept (0x00712810). The byte holds while no explore update runs.
pub fn update_selected_target_marker(world: &mut World, data: Option<&dyn Data>) {
    let target = common_attack_target(world, data);
    let marked = world.interface.marked_target;
    if marked == target {
        return;
    }
    for (id, on) in [(target, true), (marked, false)] {
        if let Some(c) = id.and_then(|id| world.creature_mut(id)) {
            c.cursor_targeted = on;
        }
    }
    world.interface.marked_target = target;
}

#[cfg(test)]
// The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
// party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
// 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).
mod party_tests {
    use crate::game::party::selection::select_all;
    use crate::game::party::tests_support::party_of;
    use crate::math::Vec3;
    use crate::test_support::creature;

    /// `GameModeExplore::UpdateSelectedTargetMarker` 0x00712700: the first selected member's target (0x00712787), none as soon as another's
    /// differs (0x007127A6), a dead member's counting as none (`AttackTarget` 0x0070B980), and none with no one selected.
    #[test]
    fn update_selected_target_marker_0x00712700_finds_the_target_every_selected_member_attacks() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let (hero, m) = (w.hero(), members[0]);
        let area = w.place(hero).unwrap().area;
        let foe = creature(&mut w, area, 0, Vec3::new(0.0, 30.0, 0.0));
        let other = creature(&mut w, area, 0, Vec3::new(5.0, 30.0, 0.0));
        select_all(&mut w);
        assert_eq!(
            crate::gui::explore_target_marker::common_attack_target(&w, None),
            None,
            "nobody attacks"
        );
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_attack_target(Some(foe));
        assert_eq!(
            crate::gui::explore_target_marker::common_attack_target(&w, None),
            None,
            "the other member has none"
        );
        crate::test_support::creature_data_mut(w.get_mut(m).unwrap())
            .combat
            .set_attack_target(Some(foe));
        assert_eq!(
            crate::gui::explore_target_marker::common_attack_target(&w, None),
            Some(foe)
        );
        crate::test_support::creature_data_mut(w.get_mut(m).unwrap())
            .combat
            .set_attack_target(Some(other));
        assert_eq!(
            crate::gui::explore_target_marker::common_attack_target(&w, None),
            None,
            "they differ"
        );
        // A dead member's target is none, so it breaks the agreement it would have made.
        crate::test_support::creature_data_mut(w.get_mut(m).unwrap())
            .combat
            .set_attack_target(Some(foe));
        crate::test_support::set_health(&mut w, m, 0.0);
        assert_eq!(crate::gui::explore_target_marker::attack_target(&w, m), None);
        assert_eq!(crate::gui::explore_target_marker::common_attack_target(&w, None), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::party::selection::set_selection_list;
    use crate::game::party::tests_support::party_of_three;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::state::object::ObjectType;

    /// A party of three with the hero and `a` selected, and two foes `x` and `y` in their area: (world, hero, a, b, x, y).
    fn marker_party() -> (World, u32, u32, u32, u32, u32) {
        let (mut w, hero, a, b) = party_of_three();
        let here = w.place(hero).unwrap().area;
        let x = w.add(ObjectType::Creature, "x", "", here, Vec3::ZERO);
        let y = w.add(ObjectType::Creature, "y", "", here, Vec3::ZERO);
        assert!(set_selection_list(&mut w, &[hero, a], true));
        (w, hero, a, b, x, y)
    }

    fn attack(w: &mut World, member: u32, target: u32) {
        crate::test_support::creature_data_mut(w.get_mut(member).unwrap())
            .combat
            .set_attack_target(Some(target));
    }

    fn marked(w: &World, c: u32) -> bool {
        w.get(c).unwrap().creature_data().is_some_and(|c| c.cursor_targeted)
    }

    /// 0x007127FE, 0x00712810: every selected member attacking one creature sets its +0xA10 and keeps it as the marked id.
    #[test]
    fn update_selected_target_marker_0x00712700_marks_the_common_target() {
        let (mut w, hero, a, _, x, y) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        assert!(marked(&w, x));
        assert!(!marked(&w, y));
        assert_eq!(w.interface.marked_target, Some(x));
    }

    /// 0x007127FE then 0x0071280B: a new common target is marked and the old one cleared.
    #[test]
    fn update_selected_target_marker_0x00712700_moves_the_mark_to_a_new_target() {
        let (mut w, hero, a, _, x, y) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        attack(&mut w, hero, y);
        attack(&mut w, a, y);
        update_selected_target_marker(&mut w, None);
        assert!(marked(&w, y));
        assert!(!marked(&w, x));
        assert_eq!(w.interface.marked_target, Some(y));
    }

    /// 0x007127BA (the targets differ): the common target is -1, the old mark is cleared and none is set.
    #[test]
    fn update_selected_target_marker_0x00712700_differing_targets_clear_the_mark() {
        let (mut w, hero, a, _, x, y) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        attack(&mut w, a, y);
        update_selected_target_marker(&mut w, None);
        assert!(!marked(&w, x) && !marked(&w, y), "they differ");
        assert_eq!(w.interface.marked_target, None);
    }

    /// 0x00712775 (no one selected): the common target is -1, the old mark is cleared and none is set.
    #[test]
    fn update_selected_target_marker_0x00712700_no_selection_clears_the_mark() {
        let (mut w, hero, a, _, x, _) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        assert!(marked(&w, x), "fixture: marked");
        w.party_state.selection.put(&[]);
        update_selected_target_marker(&mut w, None);
        assert!(!marked(&w, x), "no one selected");
        assert_eq!(w.interface.marked_target, None);
    }

    /// `AttackTarget` (0x0070B980): a dead member's target is -1, which breaks the agreement.
    #[test]
    fn update_selected_target_marker_0x00712700_a_dead_members_target_is_none() {
        let (mut w, hero, a, _, x, _) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        crate::test_support::set_health(&mut w, a, 0.0);
        update_selected_target_marker(&mut w, None);
        assert!(!marked(&w, x));
        assert_eq!(w.interface.marked_target, None);
    }

    /// `GetSelectionFiltered(MARKER_FILTER)` (0x00712750): a member whose effects carry the flag is left out, so the rest's
    /// target is marked though it attacks another.
    #[test]
    fn update_selected_target_marker_0x00712700_a_filtered_member_is_left_out() {
        let (mut w, hero, a, _, x, y) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, y);
        update_selected_target_marker(&mut w, None);
        assert!(!marked(&w, x), "fixture: they differ");
        w.effects_mut(a).unwrap().push(crate::game::effects::EffectData {
            flags: MARKER_FILTER,
            ..crate::game::effects::EffectData::default()
        });
        update_selected_target_marker(&mut w, None);
        assert!(marked(&w, x));
        assert!(!marked(&w, y));
    }

    /// 0x007127DA: the target already marked writes nothing, so a byte cleared elsewhere stays clear.
    #[test]
    fn update_selected_target_marker_0x00712700_the_same_target_writes_nothing() {
        let (mut w, hero, a, _, x, _) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        crate::test_support::creature_data_mut(w.get_mut(x).unwrap()).cursor_targeted = false;
        update_selected_target_marker(&mut w, None);
        assert!(!marked(&w, x));
        assert_eq!(w.interface.marked_target, Some(x));
    }

    /// 0x007127F8 (`GetCreatureById` null): a placeable target sets no byte but is kept as the marked id, the creature
    /// before cleared; back to that creature, it is marked again.
    #[test]
    fn update_selected_target_marker_0x00712700_a_placeable_target_is_kept_but_not_marked() {
        let (mut w, hero, a, _, x, _) = marker_party();
        let here = w.place(hero).unwrap().area;
        let chest = w.add(ObjectType::Placeable, "chest", "", here, Vec3::ZERO);
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        attack(&mut w, hero, chest);
        attack(&mut w, a, chest);
        update_selected_target_marker(&mut w, None);
        assert!(!marked(&w, x));
        assert!(!marked(&w, chest));
        assert_eq!(w.interface.marked_target, Some(chest));
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        assert!(marked(&w, x));
    }

    /// The byte is written only by the update (0x007127FE, 0x0071280B): between updates it holds, though the targets change.
    #[test]
    fn update_selected_target_marker_0x00712700_the_mark_holds_between_updates() {
        let (mut w, hero, a, _, x, y) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        attack(&mut w, hero, y);
        attack(&mut w, a, y);
        assert!(marked(&w, x));
        assert!(!marked(&w, y));
    }

    /// A living creature and a foe in one area, the creature's attack target set to the foe.
    fn attacker_and_foe() -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.module();
        let attacker = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        let foe = w.add(ObjectType::Creature, "f", "", area, Vec3::ZERO);
        w.set_dead_for_test(attacker, false);
        w.set_dead_for_test(foe, false);
        crate::test_support::creature_data_mut(w.get_mut(attacker).unwrap())
            .combat
            .set_attack_target(Some(foe));
        (w, attacker, foe)
    }

    /// `GameModeExplore::AttackTargetById` 0x0070C970: an id `GetCreatureById` (0x005D58C0) finds nothing for answers -1,
    /// none (the JZ at 0x0070C985 to `OR EAX,-1` at 0x0070C993).
    #[test]
    fn attack_target_by_id_0x0070c970_answers_none_for_no_object() {
        let (mut w, attacker, _) = attacker_and_foe();
        assert_eq!(attack_target(&w, OBJECT_INVALID), None);
        w.destroy(attacker);
        assert_eq!(attack_target(&w, attacker), None);
    }

    /// 0x0070C970: a living creature's id answers its attack target, the combat data's +4 (`AttackTarget` 0x0070B980, called
    /// at 0x0070C98A).
    #[test]
    fn attack_target_by_id_0x0070c970_answers_a_living_creatures_attack_target() {
        let (w, attacker, foe) = attacker_and_foe();
        assert_eq!(attack_target(&w, attacker), Some(foe));
    }

    /// 0x0070C970: a dead creature answers -1 whatever attack target it last had (`AttackTarget` 0x0070B980).
    #[test]
    fn attack_target_by_id_0x0070c970_answers_none_for_a_dead_creature() {
        let (mut w, attacker, _) = attacker_and_foe();
        w.set_dead_for_test(attacker, true);
        assert_eq!(attack_target(&w, attacker), None);
    }

    /// 0x0070C970: a living creature with no attack target (the combat data's +4 at -1) answers -1.
    #[test]
    fn attack_target_by_id_0x0070c970_answers_none_with_no_attack_target() {
        let (mut w, attacker, _) = attacker_and_foe();
        crate::test_support::creature_data_mut(w.get_mut(attacker).unwrap())
            .combat
            .set_attack_target(None);
        assert_eq!(attack_target(&w, attacker), None);
    }

    /// `GameModeExplore::AttackTarget` 0x0070B980: a living creature (slot 0x1D0 answering 0, the JZ at 0x0070B993) answers
    /// its combat data's +4 (0x0070B99C-0x0070B9A2), and none where that holds none.
    #[test]
    fn attack_target_0x0070b980_answers_a_living_creatures_combat_target() {
        let (mut w, attacker, foe) = attacker_and_foe();
        assert_eq!(attack_target(&w, attacker), Some(foe));
        crate::test_support::creature_data_mut(w.get_mut(attacker).unwrap())
            .combat
            .set_attack_target(None);
        assert_eq!(attack_target(&w, attacker), None);
    }

    /// 0x0070B980: a dead creature (slot 0x1D0 answering nonzero) answers -1 (`OR EAX,-1` at 0x0070B995) though its combat
    /// data still holds a target, and that target is its answer again once it lives.
    #[test]
    fn attack_target_0x0070b980_answers_none_for_a_dead_creature() {
        let (mut w, attacker, foe) = attacker_and_foe();
        w.set_dead_for_test(attacker, true);
        assert_eq!(attack_target(&w, attacker), None);
        w.set_dead_for_test(attacker, false);
        assert_eq!(attack_target(&w, attacker), Some(foe));
    }

    /// 0x0070B980 tests only the creature asked about: a dead target is still answered, as the combat data holds it.
    #[test]
    fn attack_target_0x0070b980_does_not_judge_the_target() {
        let (mut w, attacker, foe) = attacker_and_foe();
        w.set_dead_for_test(foe, true);
        assert_eq!(attack_target(&w, attacker), Some(foe));
    }
}
