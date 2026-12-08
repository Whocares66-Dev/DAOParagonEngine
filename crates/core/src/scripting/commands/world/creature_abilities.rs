//! The script commands' handlers of a creature's abilities, modal abilities, class ranks and equipped items, each a
//! slot of the exe's `CVirtualMachineCommands` table.

use crate::game::abilities::giving;
use crate::game::abilities::giving::{Acquisition, Removal};
use crate::game::abilities::held::{Abilities, AbilityType, ITEM};
use crate::game::combat::modal;
use crate::game::items::equipment;
use crate::game::party::membership;
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_int;
use crate::scripting::commands::names::{ADD_ABILITY, HAS_ABILITY};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::tables::abi_base;
use crate::world::creature::setters::set_class_rank;
use crate::world::state::object::{Object, ObjectType};

impl Functions<'_> {
    // Engine_SetModalAbilityGUI 0x00669E80: handler (DAOLib dev/script_commands)
    pub(crate) fn engine_set_modal_ability_gui(&mut self, m: &mut Machine) -> Result<(), String> {
        // Engine_SetModalAbilityGUI: the modal ability switched on or off, as the upkeep
        // effect's apply and removal (effect_upkeep_h) say (0x0071DA90, modal.rs).
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        let on = m.pop_int()? != 0;
        // `ScriptCommand::SETMODALABILITY` calls `Engine_SetModalAbilityGUI` (0x0071DA90) at 0x00669F0A with quiet 0,
        // which tells the interface through `SetAbilityGuiAttribute` (0x00719A40) at 0x0071DCA8. The object is found by
        // `GetCreatureById` (CALL 0x005D58C0 at 0x00669EE8): anything not a creature is none and nothing is done
        // (`JZ` at 0x00669EEF). The first int popped is the ability, the second the switch (pushed in that order
        // before the call, 0x00669EFB..0x00669EFC).
        if self.is_creature(o) {
            modal::set_modal_ability(&mut self.game, o, ability, on, false); // call at 0x00669F0A
        }
        Ok(())
    }

    // IsModalAbilityActive 0x0066DD80: handler (DAOLib dev/script_commands)
    pub(crate) fn is_modal_ability_active(&self, m: &mut Machine) -> Result<(), String> {
        // IsModalAbilityActive: as Engine_SetModalAbilityGUI set it. Without it the AI
        // switches a modal ability on again each time it may (the Rage demon's
        // MONSTER_AURA_FIRE, 90151, every frame).
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        // The object found by `GetCreatureById` (CALL 0x005D58C0 at 0x0066DDD5): anything not a creature is none and
        // the answer stays 0 (`JZ` at 0x0066DDDC); a creature's stats' modal list (+0xF8) is searched for the
        // ability (`VectorContains` 0x008663A0 at 0x0066DDFC).
        let on = self.game.world.creature(o).is_some_and(|c| c.modal.contains(&ability));
        m.push(Value::Int(on.into()));
        Ok(())
    }

    // GetItemInEquipSlot 0x00669C70: handler (DAOLib dev/script_commands)
    pub(crate) fn get_item_in_equip_slot(&self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetItemInEquipSlot (items.rs): the set -1, the active one.
        let slot = m.pop_int()?;
        let creature = m.pop_object()?;
        // GETITEMINEQUIPSLOT 0x00669C70: the set is popped for 3 or more arguments alone (`0x00669CB2 CMP argc,0x3`,
        // `0x00669CBB JL`), else -1.
        let set = opt_int(m, args, 3, -1)?;
        m.push(Value::Object(equipment::item_in_equip_slot(
            self.game.world,
            creature,
            slot,
            set,
        )));
        Ok(())
    }

    pub(crate) fn set_class_rank(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetClassRank (0x0065F490 into `CCCreature::ForScript_SetClassRank` 0x006B6120, DAOLib
        // dev/script_commands/placeables.md): a creature's class list (combat.rs's CreatureData) walked in order for
        // the first entry of the class: a rank of 0 takes it out where it stands (`RemoveAt`), any other sets its rank
        // in place; with none found, a rank other than 0 is added at the end (`push_back`) and 0 does nothing. Nothing
        // is recomputed and no event sent. Anything not a creature: nothing.
        let o = m.pop_object()?;
        let class = m.pop_int()?;
        let rank = m.pop_int()?;
        set_class_rank(self.game.world, o, class, rank); // CALL 0x0065F4F8
        Ok(())
    }

    pub(crate) fn get_class_rank(&self, m: &mut Machine) -> Result<(), String> {
        // GetClassRank (0x0065F510 into `CCCreature::ForScript_GetClassRank` 0x006B1560): the rank of the first entry
        // of the class in a creature's list (+0x544, walked in order), else 0. The list is a save's as loaded, then as
        // SetClassRank changes it.
        let o = m.pop_object()?;
        let class = m.pop_int()?;
        let rank = self
            .game
            .world
            .creature(o)
            .and_then(|o| o.class_ranks.iter().find(|&&(c, _)| c == class))
            .map_or(0, |&(_, rank)| rank);
        m.push(Value::Int(rank));
        Ok(())
    }

    /// HasAbility (252), AddAbility (253) and RemoveAbility (254): one handler in the exe
    /// (`ScriptCommand::HasAddOrRemoveAbility` 0x00669AB0; `ClientScriptCommand::ADDABILITY`, the same body, call
    /// 0x006D91BD), which pops for all three and then switches on the number. The object, the ability, and for more
    /// than 2 arguments a third int that AddAbility alone reads (its banner flag). All three do nothing for an ability
    /// not above 0, an object no creature (`GetCreatureById` 0x005D58C0) or an ability with no abi_base row
    /// (`CRules::GetInt(1, ability, AbilityType)`, the tests at 0x00669B57..0x00669B67); HasAbility then pushes 0
    /// (0x00669C4D).
    ///
    /// HasAbility: whether the creature holds it (`CCCreatureStats::HasAbility` 0x0071BEC0 at 0x00669C34).
    ///
    /// AddAbility: not an item's ability (type 4, refused silently); else the ability given
    /// ([`crate::game::abilities::giving`], `AddAbility` 0x0071EAC0 with no item at 0x00669BCB). Then, with the third
    /// argument set and the creature in the party's pool (`CCParty::IsInPartyPool`), the banner of an ability given
    /// (`Notifications::AddUberAbilityAlert` 0x006291C0).
    ///
    /// RemoveAbility: not an item's ability; else the ability taken whole (`RemoveAbility(ability, type, null, 3)`
    /// 0x0071EF00 at 0x00669BA2).
    pub(crate) fn has_add_or_remove_ability(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        let third = opt_int(m, args, 3, 0)?;
        let world = &*self.game.world;
        let creature = if ability > 0 {
            world
                .entity_of(o)
                .and_then(|entity| world.ecs().get_entity(entity).ok())
                .filter(|e| e.get::<Object>().is_some_and(|o| o.kind == ObjectType::Creature))
        } else {
            None
        };
        let kind = creature
            .as_ref()
            .and_then(|_| abi_base::ability_type(self.game.tables(), ability));
        if command == HAS_ABILITY {
            let has = kind.is_some()
                && creature
                    .and_then(|c| c.get::<Abilities>())
                    .is_some_and(|c| c.holds(ability));
            m.push(Value::Int(has.into()));
            return Ok(());
        }
        let Some(kind) = kind.filter(|&kind| kind != ITEM) else {
            return Ok(());
        };
        match command {
            ADD_ABILITY => {
                // CALL 0x0071EAC0 at 0x00669BCB
                giving::add_ability(&mut self.game, o, ability, None, Acquisition::Live);
                if third != 0 && membership::in_pool(self.game.world, o) {
                    crate::world::creature::alert_ability_given(self.game.world, self.game.tables(), o, ability, kind);
                }
            }
            _ => {
                if let Some(kind) = AbilityType::of_number(kind) {
                    // CALL 0x0071EF00 at 0x00669BA2
                    giving::remove_ability(&mut self.game, o, ability, kind, "", Removal::Whole);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::locations::tests::over;
    use crate::game::items::{SLOT_BITE, SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO};
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        ADD_ABILITY, GET_CLASS_RANK, GET_CREATURE_CAN_BE_TRACKED, GET_ITEM_IN_EQUIP_SLOT, RESET_REACTION,
        SET_CLASS_RANK, SET_CREATURE_CAN_BE_TRACKED, SET_GROUP_ID, SET_REACTION_OVERRIDE,
    };
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
    use crate::test_support::call;
    use crate::world::World;
    use crate::world::creature::tests_support::{ability_command, creature_with_ranks, held, ranks_of, stranger};
    use crate::world::state::object::ObjectType;

    /// `Notifications::AddUberAbilityAlert` 0x006291C0: no banner for an ability whose GUI record's GUIType is 12 (the
    /// JZ at 0x0062921D) or that has no record (0x00629209), the ability given all the same.
    #[test]
    fn add_uber_ability_alert_0x006291c0_none_for_a_hidden_or_missing_record() {
        let mut w = World::default();
        let hero = w.hero();
        ability_command(&mut w, ADD_ABILITY, &[O(hero), I(14), I(1)]).unwrap();
        assert!(held(&w, hero).contains(&14));
        assert!(crate::gui::interface_queues::take_alert_requests(&mut w).is_empty());
        ability_command(&mut w, ADD_ABILITY, &[O(hero), I(99), I(1)]).unwrap();
        assert!(crate::gui::interface_queues::take_alert_requests(&mut w).is_empty());
    }

    /// `Notifications::AddUberAbilityAlert` 0x006291C0: a shown ability's banner carries the creature, the ability, the
    /// record's name string (+0x1C8) and icon (+0xD0), and its AbilityType (+0x68) for the small alert after it.
    #[test]
    fn add_uber_ability_alert_0x006291c0_takes_the_records_name_and_icon() {
        use crate::gui::AlertRequest::UberAbility;
        let mut w = World::default();
        let hero = w.hero();
        ability_command(&mut w, ADD_ABILITY, &[O(hero), I(11), I(1)]).unwrap();
        let banners = crate::gui::interface_queues::take_alert_requests(&mut w);
        assert_eq!(
            banners,
            [UberAbility {
                creature: hero,
                ability: 11,
                kind: 2,
                name: 777,
                icon: "ico_11".to_owned(),
                ability_type: 2,
            }]
        );
    }

    #[test]
    fn class_ranks_reaction_and_tracking() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let hero = w.hero();
        // Ranks by class.
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(5)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(2)]), [I(5)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(1)]), [I(0)]);
        // A rank of 0 takes the class off; a placeable keeps no classes.
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(0)]);
        assert!(w.creature_data(c).class_ranks.is_empty());
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CLASS_RANK, &[O(p), I(2), I(5)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(p), I(2)]), [I(0)]);
        // Of another group (2, friendly: not hostile to the player's), overridden hostile, then
        // reset to its group's. Within the hero's own group an override counts for nothing.
        call(&mut w, c, SET_GROUP_ID, &[O(c), I(2)]);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
        assert!(crate::game::combat::hostile_to(&w, hero, c));
        call(&mut w, c, RESET_REACTION, &[O(c)]);
        assert!(!crate::game::combat::hostile_to(&w, hero, c));
        call(&mut w, c, SET_GROUP_ID, &[O(c), I(0)]);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
        assert!(!crate::game::combat::hostile_to(&w, hero, c));
        // Trackable until a script says not.
        assert_eq!(call(&mut w, c, GET_CREATURE_CAN_BE_TRACKED, &[O(c)]), [I(1)]);
        call(&mut w, c, SET_CREATURE_CAN_BE_TRACKED, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_CAN_BE_TRACKED, &[O(c)]), [I(0)]);
    }

    /// `ForScript_GetClassRank` (0x006B1560) answers the rank (+0x68) of the entry whose class (+0x58) is the one asked
    /// for (0x006B15BE, 0x006B15E3), wherever it stands in the list, walking it from its start and returning at the
    /// first match (0x006B15C2); 0 for a class no entry has (0x006B15D7), an empty list included (`JBE` at 0x006B1595).
    /// The int popped after the object is the class (pushed to it at 0x0065F55F), not a rank. It reads a copy of the
    /// list (0x006B1577) and writes nothing: the list keeps its entries and order.
    #[test]
    fn get_class_rank_0x006b1560_answers_the_rank_of_the_first_entry_of_the_class() {
        let mut w = World::default();
        for (ranks, class, rank) in [
            (&[(4, 3), (5, 7), (6, 9)][..], 4, 3),
            (&[(4, 3), (5, 7), (6, 9)], 5, 7),
            (&[(4, 3), (5, 7), (6, 9)], 6, 9),
            (&[(5, 2), (4, 3), (4, 8)], 4, 3),
            (&[(4, 3)], 5, 0),
            (&[], 4, 0),
            (&[(4, 9)], 9, 0),
        ] {
            let c = creature_with_ranks(&mut w, ranks);
            assert_eq!(
                call(&mut w, c, GET_CLASS_RANK, &[O(c), I(class)]),
                [I(rank)],
                "{ranks:?} {class}"
            );
            assert_eq!(ranks_of(&w, c), ranks);
        }
    }

    /// `GetClassRank` (0x0065F510): `GetCreatureById` answers null for anything not a creature and for an id naming
    /// nothing; the `JZ` at 0x0065F559 pushes the 0 set at 0x0065F550.
    #[test]
    fn getclassrank_0x0065f510_answers_0_for_a_non_creature_or_no_object() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(4, 3)]);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CLASS_RANK, &[O(p), I(4), I(3)]);
        let gone = creature_with_ranks(&mut w, &[(4, 3)]);
        w.destroy(gone);
        for o in [p, gone, gone + 100, OBJECT_INVALID] {
            assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(o), I(4)]), [I(0)], "{o}");
        }
    }

    /// `GetClassRank` (0x0065F510) reads the list `SetClassRank` (0x0065F490) writes: the rank set, a changed rank, and
    /// 0 once a rank of 0 has taken the class out. `SetClassRank` on a creature returns 0 at 0x0065F4FD with nothing
    /// pushed, as on anything else.
    #[test]
    fn getclassrank_0x0065f510_reads_what_setclassrank_wrote() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[]);
        for (rank, read) in [(5, 5), (6, 6), (0, 0)] {
            assert!(
                call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(rank)]).is_empty(),
                "{rank}"
            );
            assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(2)]), [I(read)]);
        }
    }

    /// `SetClassRank` (0x0065F490 into 0x006B6120): the first int popped is the class and the second the rank (pushed
    /// to `ForScript_SetClassRank` at 0x0065F4F5 and 0x0065F4F4), not the two swapped; a class the creature lacks is
    /// added at the end, one it has is given the new rank where it stands.
    #[test]
    fn setclassrank_0x0065f490_adds_a_new_class_last_and_sets_a_held_one_in_place() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(1, 2), (3, 4)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(5), I(6)]);
        assert_eq!(ranks_of(&w, c), [(1, 2), (3, 4), (5, 6)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(1), I(9)]);
        assert_eq!(ranks_of(&w, c), [(1, 9), (3, 4), (5, 6)]);
    }

    /// `SetClassRank` (0x0065F490 into 0x006B6120): a rank of 0 takes the class's entry out, the others kept in order;
    /// 0 for a class not held adds nothing.
    #[test]
    fn setclassrank_0x0065f490_a_rank_of_0_removes_the_class() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(1, 2), (3, 4), (5, 6)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(3), I(0)]);
        assert_eq!(ranks_of(&w, c), [(1, 2), (5, 6)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(8), I(0)]);
        assert_eq!(ranks_of(&w, c), [(1, 2), (5, 6)]);
    }

    /// `SetClassRank` (0x0065F490): `GetCreatureById` answers null for anything not a creature and for an id naming
    /// nothing, and the `JZ` at 0x0065F4EA skips the call: no creature's list is touched. It returns 0 at 0x0065F4FD
    /// with nothing pushed.
    #[test]
    fn setclassrank_0x0065f490_writes_nothing_for_a_non_creature_or_no_object() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(1, 2)]);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        let gone = creature_with_ranks(&mut w, &[]);
        w.destroy(gone);
        for o in [p, gone, gone + 100, OBJECT_INVALID] {
            assert!(call(&mut w, c, SET_CLASS_RANK, &[O(o), I(4), I(3)]).is_empty(), "{o}");
        }
        assert!(ranks_of(&w, p).is_empty());
        assert_eq!(ranks_of(&w, c), [(1, 2)]);
        assert!(w.get(gone).is_none());
    }

    /// An item of `c` in `slot` of its active set (`set` -1) or of the stowed set `set`, the engine's made ammunition
    /// where `made`.
    fn equip(w: &mut World, c: u32, slot: i32, set: i32, made: bool) -> u32 {
        let i = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
        let data = crate::game::items::ItemData {
            made,
            ..crate::game::items::ItemData::of(&Default::default())
        };
        w.insert_part(i, data);
        let held = w.holdings_mut(c).unwrap();
        if set < 0 {
            held.equipped.insert(slot, i);
        } else {
            held.weapon_sets.insert((set, slot), i);
        }
        i
    }

    /// GetItemInEquipSlot (401) of `slot` on `o` in `set`.
    fn in_equip_slot(w: &mut World, o: u32, slot: i32, set: i32) -> Vec<crate::scripting::value::Value> {
        call(w, o, GET_ITEM_IN_EQUIP_SLOT, &[I(slot), O(o), I(set)])
    }

    /// `GETITEMINEQUIPSLOT` (0x00669C70): one object pushed, the item in the slot (`GetItemAt` 0x00761260 at
    /// 0x00669D99).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_answers_the_item_in_the_slot() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let boots = equip(&mut w, c, 6, -1, false);
        assert_eq!(in_equip_slot(&mut w, c, 6, -1), [O(boots)]);
    }

    /// The equipment set is popped only for more than 2 arguments (`CMP 3`, 0x00669CB2; the pop skipped at 0x00669CBB):
    /// with 2 the set is -1 (`OR ESI,-1` at 0x00669CAF), the active set, as is a set number not below the count;
    /// nothing else popped and one object answered.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_set_minus_one_is_the_active_set() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let worn = equip(&mut w, c, SLOT_MAIN, -1, false);
        equip(&mut w, c, SLOT_MAIN, 1, false);
        assert_eq!(
            call(&mut w, c, GET_ITEM_IN_EQUIP_SLOT, &[I(SLOT_MAIN), O(c)]),
            [O(worn)]
        );
        assert_eq!(in_equip_slot(&mut w, c, SLOT_MAIN, -1), [O(worn)]);
        assert_eq!(in_equip_slot(&mut w, c, SLOT_MAIN, 5), [O(worn)]);
    }

    /// A stowed set's number answers that set's weapon slot, not the active set's.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_a_stowed_set_answers_its_own_item() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let worn = equip(&mut w, c, SLOT_OFFHAND, -1, false);
        let stowed = equip(&mut w, c, SLOT_OFFHAND, 1, false);
        assert_eq!(in_equip_slot(&mut w, c, SLOT_OFFHAND, 1), [O(stowed)]);
        assert_eq!(in_equip_slot(&mut w, c, SLOT_OFFHAND, 0), [O(worn)]);
    }

    /// For slot 0 the bite (slot 13, set -1, the key at 0x00669D43) answers first, the main hand held or not, the set
    /// asked for not counted; with no bite the main hand of the set asked for answers (the fall-through at 0x00669D6B).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_the_bite_answers_for_the_main_hand() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let sword = equip(&mut w, c, SLOT_MAIN, -1, false);
        let stowed = equip(&mut w, c, SLOT_MAIN, 1, false);
        assert_eq!(in_equip_slot(&mut w, c, SLOT_MAIN, -1), [O(sword)]);
        assert_eq!(in_equip_slot(&mut w, c, SLOT_MAIN, 1), [O(stowed)]);
        let bite = equip(&mut w, c, SLOT_BITE, -1, false);
        assert_eq!(in_equip_slot(&mut w, c, SLOT_MAIN, -1), [O(bite)]);
        assert_eq!(in_equip_slot(&mut w, c, SLOT_MAIN, 1), [O(bite)]);
    }

    /// The bite is asked for slot 0 alone (`JNZ` at 0x00669D38): another slot answers its own item, a bite held. An
    /// empty slot answers OBJECT_INVALID (`JZ` at 0x00669DA2), slot 0 with neither bite nor main hand too.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_the_bite_is_asked_for_slot_0_alone() {
        let mut w = World::default();
        let c = stranger(&mut w);
        assert_eq!(in_equip_slot(&mut w, c, 6, -1), [O(OBJECT_INVALID)]);
        assert_eq!(in_equip_slot(&mut w, c, SLOT_MAIN, -1), [O(OBJECT_INVALID)]);
        equip(&mut w, c, SLOT_BITE, -1, false);
        let shield = equip(&mut w, c, SLOT_OFFHAND, -1, false);
        assert_eq!(in_equip_slot(&mut w, c, SLOT_OFFHAND, -1), [O(shield)]);
        assert_eq!(in_equip_slot(&mut w, c, 6, -1), [O(OBJECT_INVALID)]);
    }

    /// Made ammunition (+0x5D0, 0x00669DAA) answers OBJECT_INVALID; a made bite answers it for slot 0 without falling
    /// through to the main hand (0x00669D6B jumps past the second lookup).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_made_ammunition_is_invalid() {
        let mut w = World::default();
        let c = stranger(&mut w);
        equip(&mut w, c, SLOT_RANGEDAMMO, -1, true);
        equip(&mut w, c, SLOT_BITE, -1, true);
        equip(&mut w, c, SLOT_MAIN, -1, false);
        assert_eq!(in_equip_slot(&mut w, c, SLOT_RANGEDAMMO, -1), [O(OBJECT_INVALID)]);
        assert_eq!(in_equip_slot(&mut w, c, SLOT_MAIN, -1), [O(OBJECT_INVALID)]);
    }

    /// An id naming nothing, or an object no creature, answers OBJECT_INVALID (0x00669D04, 0x00669D17).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_no_creature_is_invalid() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        let c = stranger(&mut w);
        assert_eq!(in_equip_slot(&mut w, p, 6, -1), [O(OBJECT_INVALID)]);
        let none = call(&mut w, c, GET_ITEM_IN_EQUIP_SLOT, &[I(6), O(OBJECT_INVALID), I(-1)]);
        assert_eq!(none, [O(OBJECT_INVALID)]);
    }

    /// A failed pop of the slot (0x00669C8D), the object (0x00669CAC) or a given set (0x00669CCF) fails the command
    /// (0xFFFFFD81).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_a_failed_pop_fails() {
        let mut w = World::default();
        let c = stranger(&mut w);
        for cells in [[F(0.0), O(c), I(-1)], [I(0), I(5), I(-1)], [I(0), O(c), F(1.0)]] {
            assert!(over(&mut w, GET_ITEM_IN_EQUIP_SLOT, 3, &cells).is_none(), "{cells:?}");
        }
    }
}
