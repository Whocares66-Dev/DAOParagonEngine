//! `CCCreature`'s small setters.

use crate::world::state::object::ObjectType;

/// `CCCreature::SetGender` (0x006A68C0, from SetCreatureGender 0x0065A470 at 0x0065A56E), after the gender is stored on the
/// creature's appearance (`CAppearance::SetGender` at 0x006A68CF, the "gender" state its caller wrote): where the creature is
/// the party's leader (party +0x1E8 against the creature's id, 0x006A68F2), the talk tables are ordered by its gender
/// (`CTlkTable::SetGender`, 0x006A6904 and 0x006A691A), female for 2, as `SetPartyLeader` orders them.
pub(crate) fn set_gender(world: &mut crate::world::World, o: u32) {
    if crate::game::party::membership::leader(world) != o {
        return; // JNZ at 0x006A68F5
    }
    let female = world.get(o).and_then(|c| c.state.get("gender")).copied() == Some(crate::gui::portrait::GENDER_FEMALE); // CMP [ECX + 0x50], 2 at 0x006A68FD
    world.party_state.talk_female = Some(female);
}

/// `CCCreature::SetIsStatue` (0x0069F4A0, from SetCreatureIsStatue 0x0066BE50): the statue byte (+0xC94, the state "statue") is
/// written first, whichever way (0x0069F4A9), with no test of the value it held. A creature made a statue has everything it was
/// doing ended, `ClearAllCommands(1, 1)` (0x0069F4B7, the hard clear: what is not static dropped, the command under way ended
/// as cleared, a static one too). Then its animation is paused (slot 0x4C at 0x0069F4C9), its next animation (`GetNextAnimation` 0x00695700, AnimBase +0x140)
/// played again from its start (slot 0xB0 `Play(anim, 1.0, -2.0, 1)` at 0x0069F4F1) and its speed set to 0 (slot 0x58 at
/// 0x0069F500); made a creature again, it is unpaused (0x0069F515) and its speed set back to 1 (0x0069F524). The clips are the
/// host's: the change is queued for it ([`crate::world::World::statues`]). The update's statue block, which a statue skips, is the turn's
/// [`crate::world_update::Turn::statue_block`]. Nothing for a thing that is not a creature.
pub fn set_is_statue(world: &mut crate::world::World, o: u32, statue: bool) {
    let Some(x) = world.get_mut(o).filter(|x| x.kind == ObjectType::Creature) else {
        return;
    };
    x.state.insert("statue", i32::from(statue)); // MOV byte [ESI + 0xC94], AL at 0x0069F4A9
    if statue {
        // PUSH 1 / PUSH 1 / CALL 0x0073C930 at 0x0069F4B3: hard and and_static, a static command under way ended too.
        world.clear_all_commands_with(o, true, true);
    }
    // Slot 0x4C, the creature's `SetAnimationPaused`: paused at 0x0069F4C9, unpaused at 0x0069F515.
    set_animation_paused(world, o, statue);
    world.statues.push((o, statue));
}

/// `CCCreature::SetAnimationPaused` (0x0069F590, the creature's slot 0x4C): the object's pause first (`CCObject::
/// SetAnimationPaused` 0x00695380, at 0x0069F599: the animation's time scale, `AnimBase::SetAnimationPaused` 0x00A5D820,
/// held as [`crate::game::combat::CreatureData::animation_paused`], which the host's clips read, and written to the root
/// motion record's second rate), then the
/// creature's look-at: disabled when it pauses (`LookAt::Disable` 0x006C9E60 at 0x0069F5AC), enabled when it resumes
/// (`LookAt::Enable` 0x006CAB00 at 0x0069F5B6). The look-at is the host's: each is queued for it in the order of the calls
/// ([`crate::world::World::look_at_switches`]), so a pause and a resume of one frame end as the later one.
pub fn set_animation_paused(world: &mut crate::world::World, o: u32, paused: bool) {
    if let Some(c) = world.get_mut(o) {
        c.creature.animation_paused = paused;
        c.creature.root_motion.set_paused(paused);
    }
    world.look_at_switches.push((o, !paused));
}

/// `CCCreature::ForScript_SetClassRank` (0x006B6120): the creature's class list (+0x544) walked in order for the first entry of
/// `class`: a `rank` of 0 takes it out where it stands (`RemoveAt`), any other sets its rank in place; with none found, a rank
/// other than 0 is added at the end (`push_back`) and 0 does nothing. Its callers: the script command `SetClassRank`
/// (0x0065F490) and the creature's load, once for each entry of SavegameCreatureClassRankList (`CCCreature::LoadFromStruct`
/// 0x006BE980, CALL 0x006BEF48). Anything not a creature: nothing.
pub fn set_class_rank(world: &mut crate::world::World, creature: u32, class: i32, rank: i32) {
    let Some(o) = world.get_mut(creature).filter(|o| o.kind == ObjectType::Creature) else {
        return;
    };
    let ranks = &mut o.creature.class_ranks;
    match ranks.iter().position(|&(c, _)| c == class) {
        Some(at) if rank == 0 => {
            ranks.remove(at);
        }
        Some(at) => ranks[at].1 = rank,
        None if rank != 0 => ranks.push((class, rank)),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::world::World;
    use crate::world::creature::tests_support::AddRows;
    use crate::world::creature::tests_support::ability_command;
    use crate::world::creature::tests_support::add;
    use crate::world::creature::tests_support::has;
    use crate::world::creature::tests_support::held;
    use crate::world::creature::tests_support::stranger;
    use crate::world::creature::tests_support::tree_orders;
    use crate::world::state::object::ObjectType;

    /// `ability` put straight in `o`'s list, past every command's gate.
    fn give(w: &mut World, o: u32, ability: i32) {
        w.get_mut(o)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, ability);
    }

    /// HasAbility (0x00669C21..0x00669C4F): one int pushed, 1 for an ability the creature holds (`HasAbility` 0x0071BEC0),
    /// 0 for one it does not.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_has_ability_pushes_one_int() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        assert_eq!(has(&mut w, c, 10), [I(1)]);
        assert_eq!(has(&mut w, c, 11), [I(0)]);
    }

    /// HasAbility pushes 0 for an ability not above 0 (`JLE` at 0x00669B57), though the creature's list holds it.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_has_ability_is_0_for_an_ability_not_above_0() {
        let mut w = World::default();
        let c = stranger(&mut w);
        for ability in [0, -5] {
            give(&mut w, c, ability);
            assert_eq!(has(&mut w, c, ability), [I(0)], "{ability}");
        }
    }

    /// HasAbility pushes 0 for an object no creature (`GetCreatureById` 0x005D58C0 null, `JZ` at 0x00669B5F), whatever
    /// its list holds, and for an id naming nothing.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_has_ability_is_0_for_no_creature() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        give(&mut w, p, 10);
        assert_eq!(has(&mut w, p, 10), [I(0)]);
        assert_eq!(has(&mut w, crate::scripting::value::OBJECT_INVALID, 10), [I(0)]);
    }

    /// HasAbility pushes 0 for an ability with no abi_base row (`CRules::GetInt` failing, `JZ` at 0x00669B67), though the
    /// creature's list holds it.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_has_ability_is_0_without_a_row() {
        let mut w = World::default();
        let c = stranger(&mut w);
        give(&mut w, c, 99);
        assert_eq!(has(&mut w, c, 99), [I(0)]);
    }

    /// AddAbility (`AddAbility` 0x0071EAC0 at 0x00669BCB) gives a creature an ability with a row, not an item's: HasAbility
    /// answers 1 after, and a second add keeps one entry.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_add_ability_gives_the_ability() {
        let mut w = World::default();
        let c = stranger(&mut w);
        assert_eq!(has(&mut w, c, 11), [I(0)]);
        add(&mut w, c, 11);
        add(&mut w, c, 11);
        assert_eq!(has(&mut w, c, 11), [I(1)]);
        assert_eq!(held(&w, c), [11]);
    }

    /// AddAbility refuses silently an ability not above 0, one with no row, an item's (type 4, `JZ` at 0x00669BB8) and any
    /// object no creature: nothing is added, no banner, the third argument set.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_add_ability_refuses_what_it_may_not_give() {
        let mut w = World::default();
        let hero = w.hero();
        for ability in [0, -3, 99, 13] {
            ability_command(
                &mut w,
                crate::scripting::commands::names::ADD_ABILITY,
                &[O(hero), I(ability), I(1)],
            )
            .unwrap();
            assert!(!held(&w, hero).contains(&ability), "{ability}");
        }
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        ability_command(
            &mut w,
            crate::scripting::commands::names::ADD_ABILITY,
            &[O(p), I(10), I(1)],
        )
        .unwrap();
        assert!(held(&w, p).is_empty());
        assert!(crate::gui::interface_queues::take_alert_requests(&mut w).is_empty());
    }

    /// AddAbility raises `AddUberAbilityAlert(creature, type, ability)` (0x006291C0 at 0x00669C12) only with its third
    /// argument set (0x00669BD0) and the creature in the party's pool (`IsInPartyPool` 0x006316F0 at 0x00669BE9), after the
    /// add, an ability already held raising it again.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_add_ability_banners_a_pool_member_when_asked() {
        use crate::gui::AlertRequest::UberAbility;
        let mut w = World::default();
        let hero = w.hero();
        add(&mut w, hero, 10);
        assert!(
            crate::gui::interface_queues::take_alert_requests(&mut w).is_empty(),
            "no banner without the flag"
        );
        let s = stranger(&mut w);
        ability_command(
            &mut w,
            crate::scripting::commands::names::ADD_ABILITY,
            &[O(s), I(11), I(1)],
        )
        .unwrap();
        assert!(
            crate::gui::interface_queues::take_alert_requests(&mut w).is_empty(),
            "none outside the pool"
        );
        assert!(held(&w, s).contains(&11), "given all the same");
        for _ in 0..2 {
            ability_command(
                &mut w,
                crate::scripting::commands::names::ADD_ABILITY,
                &[O(hero), I(11), I(1)],
            )
            .unwrap();
            let banners = crate::gui::interface_queues::take_alert_requests(&mut w);
            assert!(
                matches!(banners[..], [UberAbility { creature, ability: 11, kind: 2, .. }] if creature == hero),
                "{banners:?}"
            );
        }
    }

    /// RemoveAbility (`RemoveAbility` 0x0071EF00 at 0x00669BA2, mode 3) takes a held ability away, HasAbility answering 0
    /// after; an item's (type 4, 0x00669B8D), one with no row, one not above 0 and a non-creature's stay.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_remove_ability_takes_only_what_it_may() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        remove(&mut w, c, 10);
        assert_eq!(has(&mut w, c, 10), [I(0)]);
        for ability in [13, 99, 0, -2] {
            give(&mut w, c, ability);
            remove(&mut w, c, ability);
            assert!(held(&w, c).contains(&ability), "{ability}");
        }
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        give(&mut w, p, 10);
        remove(&mut w, p, 10);
        assert_eq!(held(&w, p), [10]);
    }

    /// A failed pop of the object (0x00669ACD), the ability (0x00669AF4) or AddAbility's third int (0x00669B17) fails
    /// the command (0xFFFFFD81, 0x00669ACF) and gives nothing.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_a_failed_pop_fails_and_changes_nothing() {
        let mut w = World::default();
        let c = stranger(&mut w);
        for args in [
            [I(1), I(10), I(0)],
            [O(c), Value::Float(10.0), I(0)],
            [O(c), I(10), Value::Float(0.0)],
        ] {
            assert!(ability_command(&mut w, crate::scripting::commands::names::ADD_ABILITY, &args).is_err());
            assert!(held(&w, c).is_empty());
        }
        assert!(
            ability_command(
                &mut w,
                crate::scripting::commands::names::HAS_ABILITY,
                &[O(c), Value::Float(10.0)]
            )
            .is_err()
        );
    }

    /// AddAbility and RemoveAbility push nothing (0x00669BA7 returns without `StackPushInteger`).
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_add_and_remove_push_nothing() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let added = ability_command(
            &mut w,
            crate::scripting::commands::names::ADD_ABILITY,
            &[O(c), I(10), I(0)],
        )
        .unwrap();
        assert!(added.is_empty(), "{added:?}");
        let removed = ability_command(
            &mut w,
            crate::scripting::commands::names::REMOVE_ABILITY,
            &[O(c), I(10)],
        )
        .unwrap();
        assert!(removed.is_empty(), "{removed:?}");
        assert!(held(&w, c).is_empty());
    }

    /// The script's RemoveAbility (254, the native 0x00669AB0 calling `RemoveAbility` 0x0071EF00 at 0x00669BA2, mode 3) of
    /// `ability` on `o`, with [`AddRows`].
    fn remove(w: &mut World, o: u32, ability: i32) {
        use crate::scripting::machine::{Machine, Op, Script};
        let ops = vec![
            Op::Const(I(ability)),
            Op::Const(O(o)),
            Op::Action {
                command: crate::scripting::commands::names::REMOVE_ABILITY,
                args: 2,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("t", ops));
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&AddRows);
        Machine::default().run(&script, &mut f).unwrap();
    }

    /// A use of `ability` put at the back of `o`'s queue.
    fn queue_use(w: &mut World, o: u32, ability: i32) {
        w.add_command(
            o,
            crate::game::commands::CommandData {
                kind: crate::game::commands::USE_ABILITY,
                ints: vec![ability],
                ..crate::game::commands::CommandData::default()
            },
        );
    }

    /// The abilities of `o`'s queued uses, in order.
    fn queued_uses(w: &World, o: u32) -> Vec<i32> {
        w.get(o)
            .unwrap()
            .commands
            .iter()
            .filter(|c| c.kind == crate::game::commands::USE_ABILITY)
            .filter_map(|c| c.ints.first().copied())
            .collect()
    }

    /// `o` given party data, with `slots` ((bar, slot), ability) on its bars; the current bar's number.
    fn with_slots(w: &mut World, o: u32, slots: &[((i32, i32), i32)]) -> i32 {
        crate::gui::quickbar::ensure_party_data(w, o);
        let bar = w.interface.quickbars.get_mut(&o).unwrap();
        for &(at, ability) in slots {
            bar.slots.insert(at, crate::gui::quickbar::QuickSlot::ability(ability));
        }
        bar.current
    }

    /// The (bar, slot)s of `o`'s quickbars that hold `ability`, sorted.
    fn slots_of(w: &World, o: u32, ability: i32) -> Vec<(i32, i32)> {
        let mut at: Vec<(i32, i32)> = w.interface.quickbars[&o]
            .slots
            .iter()
            .filter(|(_, s)| s.ability == ability)
            .map(|(k, _)| *k)
            .collect();
        at.sort_unstable();
        at
    }

    /// `RemoveAbility` 0x0071EF5B: an ability the creature does not hold returns before everything: the held ones, the
    /// trees, the quickbar's slots and the queued uses are as they were.
    #[test]
    fn remove_ability_0x0071ef00_changes_nothing_for_an_ability_not_held() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        let current = with_slots(&mut w, c, &[((0, 1), 11)]);
        assert_eq!(current, 0);
        queue_use(&mut w, c, 11);
        let orders = tree_orders(&w, c);
        remove(&mut w, c, 11);
        assert_eq!(held(&w, c), [10]);
        assert_eq!(tree_orders(&w, c), orders);
        assert_eq!(slots_of(&w, c, 11), [(0, 1)]);
        assert_eq!(queued_uses(&w, c), [11]);
    }

    /// `RemoveAbility` 0x0071EFD5 (`VectorRemoveValue` 0x004E9640): a held ability leaves the list, the others keeping
    /// their order.
    #[test]
    fn remove_ability_0x0071ef00_takes_a_held_ability_out_keeping_the_others_order() {
        let mut w = World::default();
        let c = stranger(&mut w);
        for a in [10, 11, 100_051] {
            add(&mut w, c, a);
        }
        remove(&mut w, c, 11);
        assert_eq!(held(&w, c), [10, 100_051]);
    }

    /// `RemoveAbility` mode 3 (the script's): `PartyData::RemoveAbility` 0x0062CF60 runs `RemoveQuickslotsFor` 0x0062BFA0 for
    /// an ability not an item's: the current bar's slots of the ability are emptied; its slots on another bar and the
    /// current bar's slots of other abilities stay.
    #[test]
    fn remove_ability_0x0071ef00_empties_the_current_bars_slots_of_the_ability() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        add(&mut w, c, 11);
        let current = with_slots(&mut w, c, &[((0, 0), 10), ((0, 2), 10), ((0, 1), 11), ((3, 0), 10)]);
        assert_eq!(current, 0);
        remove(&mut w, c, 10);
        assert_eq!(slots_of(&w, c, 10), [(3, 0)], "another bar's slot stays");
        assert_eq!(slots_of(&w, c, 11), [(0, 1)]);
    }

    /// `RemoveAbility` 0x0071F12C (`RemoveQueuedAbilityCommands` 0x0071E0D0): the queued uses of a held ability go, the
    /// uses of other abilities stay in their order.
    #[test]
    fn remove_ability_0x0071ef00_drops_the_abilitys_queued_uses() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        add(&mut w, c, 11);
        for a in [10, 11, 10, 100_051] {
            queue_use(&mut w, c, a);
        }
        remove(&mut w, c, 10);
        assert_eq!(queued_uses(&w, c), [11, 100_051]);
    }

    /// `RemoveAbility`'s erase (0x0071EFD5) then `AddAbility`'s append (0x0076B540): an ability given back goes after the
    /// others, not to its old place.
    #[test]
    fn remove_ability_0x0071ef00_an_ability_given_back_goes_last() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        add(&mut w, c, 14);
        remove(&mut w, c, 10);
        add(&mut w, c, 10);
        assert_eq!(held(&w, c), [14, 10], "the talents' list");
    }
}
