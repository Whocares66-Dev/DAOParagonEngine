//! The script commands' handlers of a creature's abilities, modal abilities, class ranks and equipped items, each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::creature::setters::{remove_ability, set_class_rank};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn has_ability(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // HasAbility (0x00669AB0, case 252): 0 for an ability not above 0, an object no creature
        // (`GetCreatureById` 0x005D58C0) or an ability with no abi_base row (`CRules::GetInt(1, ability,
        // AbilityType)`, the tests at 0x00669B57..0x00669B67, then 0 pushed at 0x00669C4D); else
        // `CCCreatureStats::HasAbility(ability, type)` (0x0071BEC0 at 0x00669C34), whether the ability is in
        // its type's vector, which the one list in the order given holds (abilities.rs). With no tables at
        // hand the row is not asked for (as AddAbility).
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        if args > 2 {
            m.pop_int()?; // 0x00669AB0's third pop, read by AddAbility alone
        }
        let row = self
            .data
            .is_none_or(|d| d.m2da_int(1, "AbilityType", ability, "").is_some());
        let has = ability > 0
            && row
            && self
                .world
                .get(o)
                .is_some_and(|c| c.kind == ObjectType::Creature && c.abilities.contains(&ability));
        m.push(Value::Int(has.into()));
        Ok(())
    }

    // Engine_SetModalAbilityGUI 0x00669E80: handler (DAOLib dev/script_commands)
    pub(crate) fn engine_set_modal_ability_gui(&mut self, m: &mut Machine) -> Result<(), String> {
        // Engine_SetModalAbilityGUI: the modal ability switched on or off, as the upkeep
        // effect's apply and removal (effect_upkeep_h) say (0x0071DA90, modal.rs).
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        let on = m.pop_int()? != 0;
        // `ScriptCommand::SETMODALABILITY` calls `Engine_SetModalAbilityGUI` (0x0071DA90) at 0x00669F0A with quiet 0, which
        // tells the interface through `SetAbilityGuiAttribute` (0x00719A40) at 0x0071DCA8. The object is found by
        // `GetCreatureById` (CALL 0x005D58C0 at 0x00669EE8): anything not a creature is none and nothing is done
        // (`JZ` at 0x00669EEF). The first int popped is the ability, the second the switch (pushed in that order
        // before the call, 0x00669EFB..0x00669EFC).
        if self.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature) {
            self.set_modal_ability(o, ability, on, false); // call at 0x00669F0A
        }
        Ok(())
    }

    // IsModalAbilityActive 0x0066DD80: handler (DAOLib dev/script_commands)
    pub(crate) fn is_modal_ability_active(&mut self, m: &mut Machine) -> Result<(), String> {
        // IsModalAbilityActive: as Engine_SetModalAbilityGUI set it. Without it the AI
        // switches a modal ability on again each time it may (the Rage demon's
        // MONSTER_AURA_FIRE, 90151, every frame).
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        // The object found by `GetCreatureById` (CALL 0x005D58C0 at 0x0066DDD5): anything not a creature is none and
        // the answer stays 0 (`JZ` at 0x0066DDDC); a creature's stats' modal list (+0xF8) is searched for the
        // ability (`VectorContains` 0x008663A0 at 0x0066DDFC).
        let on = self
            .world
            .get(o)
            .is_some_and(|o| o.kind == ObjectType::Creature && o.creature.modal.contains(&ability));
        m.push(Value::Int(on.into()));
        Ok(())
    }

    pub(crate) fn add_ability(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // AddAbility (0x00669AB0, case 253; ClientScriptCommand::ADDABILITY, the same body, call 0x006D91BD): a creature, an
        // ability above 0 with an abi_base row (`CRules::GetInt(1, ability, AbilityType)`), and not type 4, an item's
        // ability (refused silently); with no tables at hand the row is not asked for (as RemoveAbility).
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        let uber = (if args > 2 { m.pop_int()? } else { 0 }) != 0;
        let kind = self.data.map(|d| d.m2da_int(1, "AbilityType", ability, ""));
        let allowed = ability > 0 && !matches!(kind, Some(None) | Some(Some(4)));
        if !allowed || !self.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature) {
            return Ok(());
        }
        // `CCCreatureStats::AddAbility` (0x0071EAC0, called with item -1 at 0x00669BCB) reads the type again
        // (`GetAbilityType` 0x00719990) and returns at once for type 0 (`JZ` at 0x0071EB07): nothing is added.
        let typed = kind.is_none_or(|k| crate::game::combat::abilities::list_of(k).is_some());
        let added = typed && self.world.get_mut(o).is_some_and(|c| c.abilities.add_ability(ability));
        // The third argument set and the creature in the party's pool (`CCParty::IsInPartyPool`):
        // `Notifications::AddUberAbilityAlert(creature, type, ability)` (0x006291C0), the banner of an ability given.
        if uber && crate::game::party::membership::in_pool(self.world, o) {
            self.alert_ability_given(o, ability, kind.flatten().unwrap_or(0));
        }
        // Its passive on the creature's properties (properties.rs).
        self.sync_passives(o);
        // The command native 0x00669AB0 calls AddAbility (0x0071EAC0, at 0x00669BCB), which works the party's
        // tracking out again (0x0071EB7F) for a creature in the party (`CCParty::IsInParty`, tested at 0x0071EB71);
        // it returns early for an ability already held (type 4 excepted, 0x0071EB1C), so only an ability newly given
        // refreshes.
        if added && crate::game::party::membership::in_party(self.world, o) {
            self.refresh_survival();
        }
        Ok(())
    }

    pub(crate) fn remove_ability(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // RemoveAbility (0x00669AB0, case 254; DAOLib dev/script_commands/stats.md): on a
        // creature, an ability above 0 with an abi_base row whose AbilityType is not 4: an
        // item ability is silently kept, as AddAbility refuses one. No event. With no
        // tables at hand the row is not asked for. Its passive and animation tree go off with it
        // (properties.rs `sync_passives`), its slots on the current quickbar are emptied and its queued uses dropped;
        // its cooldown stays (see below).
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        if args > 2 {
            m.pop_int()?; // 0x00669AB0's third pop, read by AddAbility alone
        }
        let kind = self.data.map(|d| d.m2da_int(1, "AbilityType", ability, ""));
        let removable = ability > 0 && !matches!(kind, Some(None) | Some(Some(4)));
        if self.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature) && removable {
            remove_ability(self, o, ability); // CALL 0x0071EF00 at 0x00669BA2
        }
        Ok(())
    }

    // GetItemInEquipSlot 0x00669C70: handler (DAOLib dev/script_commands)
    pub(crate) fn get_item_in_equip_slot(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetItemInEquipSlot (items.rs): the set -1, the active one.
        let slot = m.pop_int()?;
        let creature = m.pop_object()?;
        // GETITEMINEQUIPSLOT 0x00669C70: the set is popped for 3 or more arguments alone (`0x00669CB2 CMP argc,0x3`,
        // `0x00669CBB JL`), else -1.
        let set = if args >= 3 { m.pop_int()? } else { -1 };
        m.push(Value::Object(self.item_in_equip_slot(creature, slot, set)));
        Ok(())
    }

    pub(crate) fn set_class_rank(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetClassRank (0x0065F490 into `CCCreature::ForScript_SetClassRank` 0x006B6120, DAOLib dev/script_commands/placeables.md): a creature's
        // class list (combat.rs's CreatureData) walked in order for the first entry of the class: a rank of 0 takes it out
        // where it stands (`RemoveAt`), any other sets its rank in place; with none found, a rank other than 0 is added at
        // the end (`push_back`) and 0 does nothing. Nothing is recomputed and no event sent. Anything not a creature: nothing.
        let o = m.pop_object()?;
        let class = m.pop_int()?;
        let rank = m.pop_int()?;
        set_class_rank(self.world, o, class, rank); // CALL 0x0065F4F8
        Ok(())
    }

    pub(crate) fn get_class_rank(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetClassRank (0x0065F510 into `CCCreature::ForScript_GetClassRank` 0x006B1560): the rank of the first entry of the
        // class in a creature's list (+0x544, walked in order), else 0. The list is a save's as loaded, then as SetClassRank
        // changes it.
        let o = m.pop_object()?;
        let class = m.pop_int()?;
        let rank = self
            .world
            .get(o)
            .and_then(|o| o.creature.class_ranks.iter().find(|&&(c, _)| c == class))
            .map_or(0, |&(_, rank)| rank);
        m.push(Value::Int(rank));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::names::GET_ITEM_IN_EQUIP_SLOT;
    use crate::scripting::commands::names::{
        ENGINE_SET_MODAL_ABILITY_GUI, GET_CLASS_RANK, GET_CREATURE_CAN_BE_TRACKED, IS_MODAL_ABILITY_ACTIVE,
        RESET_REACTION, SET_CLASS_RANK, SET_CREATURE_CAN_BE_TRACKED, SET_GROUP_ID, SET_REACTION_OVERRIDE,
    };
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::world::World;
    use crate::world::creature::tests_support::ability_command;
    use crate::world::creature::tests_support::add;
    use crate::world::creature::tests_support::creature_with_ranks;
    use crate::world::creature::tests_support::held;
    use crate::world::creature::tests_support::ranks_of;
    use crate::world::creature::tests_support::stranger;
    use crate::world::creature::tests_support::tree_orders;
    use crate::world::state::object::ObjectType;

    /// `Notifications::AddUberAbilityAlert` 0x006291C0: no banner for an ability whose GUI record's GUIType is 12 (the JZ
    /// at 0x0062921D) or that has no record (0x00629209), the ability given all the same.
    #[test]
    fn add_uber_ability_alert_0x006291c0_none_for_a_hidden_or_missing_record() {
        let mut w = World::default();
        let hero = w.hero();
        ability_command(
            &mut w,
            crate::scripting::commands::names::ADD_ABILITY,
            &[O(hero), I(14), I(1)],
        )
        .unwrap();
        assert!(held(&w, hero).contains(&14));
        assert!(crate::gui::interface_queues::take_alert_requests(&mut w).is_empty());
        ability_command(
            &mut w,
            crate::scripting::commands::names::ADD_ABILITY,
            &[O(hero), I(99), I(1)],
        )
        .unwrap();
        assert!(crate::gui::interface_queues::take_alert_requests(&mut w).is_empty());
    }

    /// `Notifications::AddUberAbilityAlert` 0x006291C0: a shown ability's banner carries the creature, the ability, the
    /// record's name string (+0x1C8) and icon (+0xD0), and its AbilityType (+0x68) for the small alert after it.
    #[test]
    fn add_uber_ability_alert_0x006291c0_takes_the_records_name_and_icon() {
        use crate::gui::AlertRequest::UberAbility;
        let mut w = World::default();
        let hero = w.hero();
        ability_command(
            &mut w,
            crate::scripting::commands::names::ADD_ABILITY,
            &[O(hero), I(11), I(1)],
        )
        .unwrap();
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

    fn survival_rank(w: &World) -> i32 {
        crate::game::combat::perception::survival(w).rank
    }

    /// `AddAbility` 0x0071EB07: `GetAbilityType` (0x00719990) answering 0 returns at once: a type-0 ability is not held
    /// afterwards and asks no tree.
    #[test]
    fn add_ability_0x0071eac0_does_not_add_a_type_0_ability() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 12);
        assert!(held(&w, c).is_empty());
        assert!(tree_orders(&w, c).is_empty());
    }

    /// `AddAbility` 0x0071EB52 (`FindOrAppend` 0x0076B540): an ability not held is appended, after those already held.
    #[test]
    fn add_ability_0x0071eac0_appends_a_new_ability_after_those_held() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 11);
        add(&mut w, c, 10);
        assert_eq!(held(&w, c), [11, 10]);
    }

    /// `AddAbility` 0x0071EB1C: an ability already held (`HasAbility` 0x0071BEC0) is not added again: the list keeps its
    /// length and order.
    #[test]
    fn add_ability_0x0071eac0_does_not_add_a_held_ability_again() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        add(&mut w, c, 11);
        add(&mut w, c, 10);
        assert_eq!(held(&w, c), [10, 11]);
    }

    /// `AddAbility` 0x0071EB21, 0x0071EB2E: an ability already held, not an item's, returns before everything: no tree
    /// asked again and the party's tracking not worked out again (a rank given behind its back stays unseen).
    #[test]
    fn add_ability_0x0071eac0_a_held_ability_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        add(&mut w, hero, 10);
        let orders = tree_orders(&w, hero);
        add(&mut w, hero, 10);
        assert_eq!(tree_orders(&w, hero), orders);
        assert_eq!(held(&w, hero).iter().filter(|a| **a == 10).count(), 1);
        w.get_mut(hero).unwrap().abilities.add_ability(100_051);
        add(&mut w, hero, 10);
        assert_eq!(survival_rank(&w), 0, "the tracking was not worked out again");
    }

    /// `AddAbility` 0x0071EB71-0x0071EB7F: a new ability on a creature in the party (`CCParty::IsInParty` 0x00631830) works
    /// the party's tracking out again: a Survival rank given to the hero is tracked at once.
    #[test]
    fn add_ability_0x0071eac0_a_party_members_new_ability_works_the_tracking_out_again() {
        let mut w = World::default();
        let hero = w.hero();
        add(&mut w, hero, 100_052);
        assert_eq!(survival_rank(&w), 2);
    }

    /// `AddAbility` 0x0071EB73: a new ability on a creature not in the party skips `CCParty::UpdateSurvival`: a rank the
    /// hero was given behind the tracking's back stays unseen until a party member's add works it out.
    #[test]
    fn add_ability_0x0071eac0_a_new_ability_outside_the_party_leaves_the_tracking() {
        let mut w = World::default();
        let hero = w.hero();
        w.get_mut(hero).unwrap().abilities.add_ability(100_051);
        let s = stranger(&mut w);
        add(&mut w, s, 10);
        assert!(held(&w, s).contains(&10));
        assert_eq!(survival_rank(&w), 0, "not worked out for a stranger's add");
        add(&mut w, hero, 11);
        assert_eq!(survival_rank(&w), 1);
    }

    /// `AddAbility` 0x0071EBCB-0x0071EBFE: a new ability's tree (abi_base GUIType -> guitypes BlendTree) is applied, kind 0,
    /// for the first ability wanting it, and counted.
    #[test]
    fn add_ability_0x0071eac0_applies_a_new_abilitys_tree_for_the_first_that_wants_it() {
        use crate::world::properties::TreeOrder;
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        assert_eq!(
            tree_orders(&w, c),
            [TreeOrder::Apply {
                kind: 0,
                name: "tree_a".to_owned()
            }]
        );
        assert_eq!(w.get(c).unwrap().creature.tree_counts.get("tree_a"), Some(&1));
    }

    /// `AddAbility` 0x0071EBDF: a second ability wanting a tree already counted raises the count only; the tree is not
    /// applied again.
    #[test]
    fn add_ability_0x0071eac0_a_second_ability_of_a_tree_only_counts_it() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        add(&mut w, c, 11);
        assert_eq!(tree_orders(&w, c).len(), 1);
        assert_eq!(w.get(c).unwrap().creature.tree_counts.get("tree_a"), Some(&2));
    }

    /// SetModalAbility (0x00669E80, into `Engine_SetModalAbilityGUI` 0x0071DA90 at 0x00669F0A): on a creature, switch 1 adds
    /// the ability to its modal list and 0 takes it out, as IsModalAbilityActive then reads (the Rage demon's MONSTER_AURA_FIRE).
    #[test]
    fn a_modal_ability_switched_on_and_off() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(90151)]), [I(0)]);
        call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(90151), I(1)]);
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(90151)]), [I(1)]);
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(90152)]), [I(0)]);
        call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(90151), I(0)]);
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(90151)]), [I(0)]);
    }

    /// SetModalAbility (0x00669E80) hands the switch on to `Engine_SetModalAbilityGUI` (0x0071DA90) as given, which removes
    /// only for 0: any other int, 2 among them, switches the mode on.
    #[test]
    fn set_modal_ability_0x00669e80_any_switch_but_0_is_on() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(7), I(2)]);
        assert_eq!(w.get(c).unwrap().creature.modal, [7]);
        call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(9), I(-1)]);
        assert_eq!(w.get(c).unwrap().creature.modal, [7, 9]);
    }

    /// The first int popped (into [ESP+8], 0x00669EB6) is the ability and the second ([ESP+4], 0x00669ED0) the switch, pushed
    /// as the callee's first and second arguments (0x00669EFB..0x00669EFC).
    #[test]
    fn set_modal_ability_0x00669e80_pops_the_ability_then_the_switch() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(5), I(1)]);
        assert_eq!(w.get(c).unwrap().creature.modal, [5]);
        // Switch 0 for ability 1: ability 1 is not listed, so nothing changes; were the two swapped, the first call would
        // have listed ability 1 and this one would add ability 0.
        call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(1), I(0)]);
        assert_eq!(w.get(c).unwrap().creature.modal, [5]);
    }

    /// The object is found by `GetCreatureById` (CALL 0x005D58C0 at 0x00669EE8): a placeable, or an id with no object, is
    /// none and nothing is done (`JZ` at 0x00669EEF): no mode listed and no ability GUI change recorded.
    #[test]
    fn set_modal_ability_0x00669e80_does_nothing_for_an_object_not_a_creature() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        assert!(call(&mut w, p, ENGINE_SET_MODAL_ABILITY_GUI, &[O(p), I(7), I(1)]).is_empty());
        let o = w.get(p).unwrap();
        assert!(o.creature.modal.is_empty());
        assert!(o.creature.ability_gui.is_empty());
        let none = p + 1000;
        assert!(call(&mut w, p, ENGINE_SET_MODAL_ABILITY_GUI, &[O(none), I(7), I(1)]).is_empty());
        assert!(w.get(none).is_none());
    }

    /// The handler returns 0 with nothing pushed (`XOR EAX, EAX` at 0x00669F0F): the script's stack is left empty, on as off.
    #[test]
    fn set_modal_ability_0x00669e80_pushes_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert!(call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(7), I(1)]).is_empty());
        assert!(call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(7), I(0)]).is_empty());
    }

    /// IsModalAbilityActive (0x0066DD80) pops the object first (0x0066DDA1), then the ability (0x0066DDC1): a creature whose
    /// stats' list holds the ability answers 1, one whose list does not answers 0.
    #[test]
    fn is_modal_ability_active_pops_the_object_then_the_ability() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().creature.modal = vec![7, 9];
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(9)]), [I(1)]);
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(8)]), [I(0)]);
    }

    /// A creature whose modal list does not hold the ability answers 0 (`VectorContains` 0x008663A0 at 0x0066DDFC answering
    /// 0), with other abilities in the list or with none.
    #[test]
    fn is_modal_ability_active_is_0_for_an_ability_not_in_the_list() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(9)]), [I(0)]);
        w.get_mut(c).unwrap().creature.modal = vec![7, 10];
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(9)]), [I(0)]);
    }

    /// The object is found by `GetCreatureById` (CALL 0x005D58C0 at 0x0066DDD5): an object not a creature answers 0
    /// (`JZ` at 0x0066DDDC) whatever its list holds.
    #[test]
    fn is_modal_ability_active_is_0_for_an_object_not_a_creature() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        w.get_mut(p).unwrap().creature.modal = vec![9];
        assert_eq!(call(&mut w, p, IS_MODAL_ABILITY_ACTIVE, &[O(p), I(9)]), [I(0)]);
    }

    /// An id naming no object answers 0, the answer the handler starts with (`XOR ESI, ESI` at 0x0066DD9F).
    #[test]
    fn is_modal_ability_active_is_0_for_no_object() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c + 1000), I(9)]), [I(0)]);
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
        assert!(w.get(c).unwrap().creature.class_ranks.is_empty());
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

    /// `ForScript_GetClassRank` (0x006B1560) answers the rank (+0x68) of the entry whose class (+0x58) is the one asked for
    /// (0x006B15BE, 0x006B15E3), wherever it stands in the list.
    #[test]
    fn get_class_rank_0x006b1560_answers_the_rank_of_the_class() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(4, 3), (5, 7), (6, 9)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(4)]), [I(3)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(5)]), [I(7)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(6)]), [I(9)]);
    }

    /// `ForScript_GetClassRank` (0x006B1560) walks the list from its start and returns at the first match (0x006B15C2): of two
    /// entries of one class, the first's rank.
    #[test]
    fn get_class_rank_0x006b1560_answers_the_first_entry_of_the_class() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(5, 2), (4, 3), (4, 8)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(4)]), [I(3)]);
    }

    /// `ForScript_GetClassRank` (0x006B1560) answers 0 for a class no entry has (0x006B15D7), an empty list included
    /// (`JBE` at 0x006B1595).
    #[test]
    fn get_class_rank_0x006b1560_answers_0_for_a_class_not_held() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(4, 3)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(5)]), [I(0)]);
        let empty = creature_with_ranks(&mut w, &[]);
        assert_eq!(call(&mut w, empty, GET_CLASS_RANK, &[O(empty), I(4)]), [I(0)]);
    }

    /// `ForScript_GetClassRank` (0x006B1560) reads a copy of the list (0x006B1577) and writes nothing: the list keeps its
    /// entries and order.
    #[test]
    fn get_class_rank_0x006b1560_leaves_the_list_as_it_was() {
        let ranks = [(5, 2), (4, 3), (4, 8)];
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &ranks);
        call(&mut w, c, GET_CLASS_RANK, &[O(c), I(4)]);
        call(&mut w, c, GET_CLASS_RANK, &[O(c), I(9)]);
        assert_eq!(w.get(c).unwrap().creature.class_ranks, ranks);
    }

    /// `GetClassRank` (0x0065F510): the int popped after the object is the class (pushed to `ForScript_GetClassRank` at
    /// 0x0065F55F), not a rank: asking for the number a rank holds answers 0.
    #[test]
    fn getclassrank_0x0065f510_the_int_is_the_class_asked() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(4, 9)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(4)]), [I(9)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(9)]), [I(0)]);
    }

    /// `GetClassRank` (0x0065F510): `GetCreatureById` answers null for anything not a creature and for an id naming nothing;
    /// the `JZ` at 0x0065F559 pushes the 0 set at 0x0065F550.
    #[test]
    fn getclassrank_0x0065f510_answers_0_for_a_non_creature_or_no_object() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(4, 3)]);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CLASS_RANK, &[O(p), I(4), I(3)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(p), I(4)]), [I(0)]);
        let gone = creature_with_ranks(&mut w, &[(4, 3)]);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(o), I(4)]), [I(0)], "{o}");
        }
    }

    /// `GetClassRank` (0x0065F510) reads the list `SetClassRank` (0x0065F490) writes: the rank set, a changed rank, and 0 once a
    /// rank of 0 has taken the class out.
    #[test]
    fn getclassrank_0x0065f510_reads_what_setclassrank_wrote() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(5)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(2)]), [I(5)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(6)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(2)]), [I(6)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(0)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(2)]), [I(0)]);
    }

    /// `SetClassRank` (0x0065F490): the first int popped is the class and the second the rank (pushed to
    /// `ForScript_SetClassRank` at 0x0065F4F5 and 0x0065F4F4), not the two swapped.
    #[test]
    fn setclassrank_0x0065f490_takes_the_class_then_the_rank() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(7)]);
        assert_eq!(ranks_of(&w, c), [(2, 7)]);
    }

    /// `SetClassRank` (0x0065F490 into 0x006B6120): a class the creature lacks is added at the end, one it has is given the new
    /// rank where it stands.
    #[test]
    fn setclassrank_0x0065f490_adds_a_new_class_last_and_sets_a_held_one_in_place() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(1, 2), (3, 4)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(5), I(6)]);
        assert_eq!(ranks_of(&w, c), [(1, 2), (3, 4), (5, 6)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(1), I(9)]);
        assert_eq!(ranks_of(&w, c), [(1, 9), (3, 4), (5, 6)]);
    }

    /// `SetClassRank` (0x0065F490 into 0x006B6120): a rank of 0 takes the class's entry out, the others kept in order; 0 for a
    /// class not held adds nothing.
    #[test]
    fn setclassrank_0x0065f490_a_rank_of_0_removes_the_class() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(1, 2), (3, 4), (5, 6)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(3), I(0)]);
        assert_eq!(ranks_of(&w, c), [(1, 2), (5, 6)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(8), I(0)]);
        assert_eq!(ranks_of(&w, c), [(1, 2), (5, 6)]);
    }

    /// `SetClassRank` (0x0065F490): `GetCreatureById` answers null for anything not a creature and for an id naming nothing,
    /// and the `JZ` at 0x0065F4EA skips the call: no creature's list is touched.
    #[test]
    fn setclassrank_0x0065f490_writes_nothing_for_a_non_creature_or_no_object() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(1, 2)]);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CLASS_RANK, &[O(p), I(4), I(3)]);
        assert!(ranks_of(&w, p).is_empty());
        let gone = creature_with_ranks(&mut w, &[]);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            call(&mut w, c, SET_CLASS_RANK, &[O(o), I(4), I(3)]);
        }
        assert_eq!(ranks_of(&w, c), [(1, 2)]);
        assert!(w.get(gone).is_none());
    }

    /// `SetClassRank` (0x0065F490) returns 0 at 0x0065F4FD with nothing pushed.
    #[test]
    fn setclassrank_0x0065f490_pushes_nothing() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[]);
        assert!(call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(3)]).is_empty());
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        assert!(call(&mut w, c, SET_CLASS_RANK, &[O(p), I(2), I(3)]).is_empty());
    }

    /// `GETITEMINEQUIPSLOT` (0x00669C70): the equipment set is popped only for more than 2 arguments (`CMP 3`, 0x00669CB2);
    /// with 2 the set is -1, so a call with the slot and the creature alone leaves nothing else popped and one object answered.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_takes_set_minus_one_for_two_arguments() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let out = crate::test_support::call(
            &mut w,
            hero,
            GET_ITEM_IN_EQUIP_SLOT,
            &[Value::Int(0), Value::Object(hero)],
        );
        assert_eq!(out.len(), 1, "no extra pop: {out:?}");
    }

    /// An item in a new world, the engine's made ammunition where `made`.
    fn equip_item(w: &mut World, made: bool) -> u32 {
        let i = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
        w.get_mut(i).unwrap().item = Some(crate::game::items::ItemData {
            made,
            ..crate::game::items::ItemData::of(&Default::default())
        });
        i
    }

    /// GetItemInEquipSlot (401) of `slot` on `o` in `set`.
    fn in_equip_slot(w: &mut World, o: u32, slot: i32, set: i32) -> Vec<Value> {
        call(w, o, GET_ITEM_IN_EQUIP_SLOT, &[I(slot), O(o), I(set)])
    }

    /// `GETITEMINEQUIPSLOT` (0x00669C70): one object pushed, the item in the slot (`GetItemAt` 0x00761260 at 0x00669D99).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_answers_the_item_in_the_slot() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let boots = equip_item(&mut w, false);
        w.get_mut(c).unwrap().equipped.insert(6, boots);
        assert_eq!(in_equip_slot(&mut w, c, 6, -1), [O(boots)]);
    }

    /// With 2 arguments the set is -1 (`OR ESI,-1` at 0x00669CAF, the pop skipped at 0x00669CBB), the active set, as is a
    /// set number not below the count.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_set_minus_one_is_the_active_set() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let (worn, stowed) = (equip_item(&mut w, false), equip_item(&mut w, false));
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, worn);
        w.get_mut(c)
            .unwrap()
            .weapon_sets
            .insert((1, crate::game::items::SLOT_MAIN), stowed);
        assert_eq!(
            call(
                &mut w,
                c,
                GET_ITEM_IN_EQUIP_SLOT,
                &[I(crate::game::items::SLOT_MAIN), O(c)]
            ),
            [O(worn)]
        );
        assert_eq!(in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, -1), [O(worn)]);
        assert_eq!(in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, 5), [O(worn)]);
    }

    /// A stowed set's number answers that set's weapon slot, not the active set's.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_a_stowed_set_answers_its_own_item() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let (worn, stowed) = (equip_item(&mut w, false), equip_item(&mut w, false));
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_OFFHAND, worn);
        w.get_mut(c)
            .unwrap()
            .weapon_sets
            .insert((1, crate::game::items::SLOT_OFFHAND), stowed);
        assert_eq!(
            in_equip_slot(&mut w, c, crate::game::items::SLOT_OFFHAND, 1),
            [O(stowed)]
        );
        assert_eq!(in_equip_slot(&mut w, c, crate::game::items::SLOT_OFFHAND, 0), [O(worn)]);
    }

    /// For slot 0 the bite (slot 13, set -1, the key at 0x00669D43) answers first, the main hand held or not, the set
    /// asked for not counted.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_the_bite_answers_for_the_main_hand() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let (bite, sword, stowed) = (
            equip_item(&mut w, false),
            equip_item(&mut w, false),
            equip_item(&mut w, false),
        );
        let o = w.get_mut(c).unwrap();
        o.equipped.insert(crate::game::items::SLOT_BITE, bite);
        o.equipped.insert(crate::game::items::SLOT_MAIN, sword);
        o.weapon_sets.insert((1, crate::game::items::SLOT_MAIN), stowed);
        assert_eq!(in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, -1), [O(bite)]);
        assert_eq!(in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, 1), [O(bite)]);
    }

    /// For slot 0 with no bite the main hand of the set asked for answers (the fall-through at 0x00669D6B).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_no_bite_answers_the_main_hand() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let (sword, stowed) = (equip_item(&mut w, false), equip_item(&mut w, false));
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, sword);
        w.get_mut(c)
            .unwrap()
            .weapon_sets
            .insert((1, crate::game::items::SLOT_MAIN), stowed);
        assert_eq!(in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, -1), [O(sword)]);
        assert_eq!(in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, 1), [O(stowed)]);
    }

    /// The bite is asked for slot 0 alone (`JNZ` at 0x00669D38): another slot answers its own item, a bite held.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_the_bite_is_asked_for_slot_0_alone() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let (bite, shield) = (equip_item(&mut w, false), equip_item(&mut w, false));
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_BITE, bite);
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_OFFHAND, shield);
        assert_eq!(
            in_equip_slot(&mut w, c, crate::game::items::SLOT_OFFHAND, -1),
            [O(shield)]
        );
        assert_eq!(
            in_equip_slot(&mut w, c, 6, -1),
            [O(crate::scripting::value::OBJECT_INVALID)]
        );
    }

    /// An empty slot answers OBJECT_INVALID (`JZ` at 0x00669DA2), slot 0 with neither bite nor main hand too.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_an_empty_slot_is_invalid() {
        let mut w = World::default();
        let c = stranger(&mut w);
        assert_eq!(
            in_equip_slot(&mut w, c, 6, -1),
            [O(crate::scripting::value::OBJECT_INVALID)]
        );
        assert_eq!(
            in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, -1),
            [O(crate::scripting::value::OBJECT_INVALID)]
        );
    }

    /// Made ammunition (+0x5D0, 0x00669DAA) answers OBJECT_INVALID; a made bite answers it for slot 0 without falling
    /// through to the main hand (0x00669D6B jumps past the second lookup).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_made_ammunition_is_invalid() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let (ammo, bite, sword) = (
            equip_item(&mut w, true),
            equip_item(&mut w, true),
            equip_item(&mut w, false),
        );
        let o = w.get_mut(c).unwrap();
        o.equipped.insert(crate::game::items::SLOT_RANGEDAMMO, ammo);
        o.equipped.insert(crate::game::items::SLOT_BITE, bite);
        o.equipped.insert(crate::game::items::SLOT_MAIN, sword);
        assert_eq!(
            in_equip_slot(&mut w, c, crate::game::items::SLOT_RANGEDAMMO, -1),
            [O(crate::scripting::value::OBJECT_INVALID)]
        );
        assert_eq!(
            in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, -1),
            [O(crate::scripting::value::OBJECT_INVALID)]
        );
    }

    /// An id naming nothing, or an object no creature, answers OBJECT_INVALID (0x00669D04, 0x00669D17).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_no_creature_is_invalid() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        let c = stranger(&mut w);
        assert_eq!(
            in_equip_slot(&mut w, p, 6, -1),
            [O(crate::scripting::value::OBJECT_INVALID)]
        );
        assert_eq!(
            call(
                &mut w,
                c,
                GET_ITEM_IN_EQUIP_SLOT,
                &[I(6), O(crate::scripting::value::OBJECT_INVALID), I(-1)]
            ),
            [O(crate::scripting::value::OBJECT_INVALID)]
        );
    }

    /// A failed pop of the slot (0x00669C8D), the object (0x00669CAC) or a given set (0x00669CCF) fails the command
    /// (0xFFFFFD81).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_a_failed_pop_fails() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = stranger(&mut w);
        for args in [
            vec![Value::Float(0.0), O(c), I(-1)],
            vec![I(0), I(5), I(-1)],
            vec![I(0), O(c), Value::Float(1.0)],
        ] {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: GET_ITEM_IN_EQUIP_SLOT,
                args: args.len() as u8,
            });
            ops.push(Op::Retn);
            let script = std::sync::Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::commands::Functions::new(&mut w))
                    .is_err(),
                "{args:?}"
            );
        }
    }
}
