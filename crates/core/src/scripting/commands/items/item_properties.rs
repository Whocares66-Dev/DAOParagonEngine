//! The item property script commands' handlers (AddItemProperty, RemoveItemProperty, GetItemPropertyPower, GetItemProperties), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

impl Functions<'_> {
    /// AddItemProperty (`ScriptCommand::ADDITEMPROPERTY` 0x00665290): the item, the property and its power popped;
    /// on an item (`GetItemById`), with both above 0, the property is added (`CCItem::AddProperty`, and the wearer's
    /// `ForScript_AddItemProperty` where a creature wears it): [`add_item_property`](crate::game::items::item_props::add_item_property).
    pub(crate) fn add_item_property_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let item = m.pop_object()?;
        let (id, power) = (m.pop_int()?, m.pop_int()?);
        crate::game::items::item_props::add_item_property(&mut self.game, item, id, power);
        Ok(())
    }

    /// RemoveItemProperty (`ScriptCommand::REMOVEITEMPROPERTY` 0x00665370): the item and the property popped; on an
    /// item the property is removed (`CCItem::RemoveProperty`, and the wearer's `ForScript_RemoveItemProperty`):
    /// [`remove_item_property`](crate::game::items::item_props::remove_item_property).
    pub(crate) fn remove_item_property_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let item = m.pop_object()?;
        let id = m.pop_int()?;
        crate::game::items::item_props::remove_item_property(&mut self.game, item, id);
        Ok(())
    }

    /// GetItemPropertyPower (`ScriptCommand::GETITEMPROPERTYPOWER` 0x00665570): the item, the property and the
    /// sub-items flag popped; the property's power summed over the item (`CCItem::SumPropertyPower`), its runes too
    /// where the flag is not 0; 0 for no item.
    pub(crate) fn get_item_property_power(&mut self, m: &mut Machine) -> Result<(), String> {
        let item = m.pop_object()?;
        let id = m.pop_int()?;
        let sub_items = m.pop_int()? != 0;
        let power = crate::game::items::item_props::item_property_power(self.game.world, item, id, sub_items);
        m.push(Value::Int(power));
        Ok(())
    }

    /// GetItemProperties (`ScriptCommand::GETITEMPROPERTIES` 0x00674260): the item and the sub-items flag popped;
    /// the item's property ids as an int array, its runes' too where the flag is not 0.
    pub(crate) fn get_item_properties(&mut self, m: &mut Machine) -> Result<(), String> {
        let item = m.pop_object()?;
        let sub_items = m.pop_int()? != 0;
        let ids = crate::game::items::item_props::item_property_ids(self.game.world, item, sub_items)
            .into_iter()
            .map(Value::Int)
            .collect();
        m.push(Value::array(0x40, ids));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::scripting::machine::Host;

    use crate::game::effects::DURATION_EQUIPPED;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::items::item_props_tests_support::tests::{
        MODIFY_PROPERTY, Tables, made_by, power_of, rune, shown, unworn, worn,
    };
    use crate::scripting::commands::names::{ADD_ITEM_PROPERTY, GET_ITEM_PROPERTY_POWER, REMOVE_ITEM_PROPERTY};
    use crate::scripting::machine::Machine;
    use crate::scripting::value::Value;
    use crate::world::World;

    /// The ids of the wearer's valid effects (an ended one stays listed, invalid, until the wearer's update).
    fn on_hero(w: &World, hero: u32) -> Vec<i32> {
        let listed = &w.get(hero).unwrap().effects;
        listed.iter().filter(|e| !e.invalid).map(|e| e.id).collect()
    }

    /// An id the item does not have: IndexOf is -1 (0x006B35B9) and nothing is touched.
    #[test]
    fn remove_item_property_of_an_id_the_item_lacks_changes_nothing() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(10, 3), (12, 1)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        crate::game::effects::property_vfx::apply_property_vfx(&mut f.game, item, item, 0, 10, 3);
        assert!(!crate::game::items::item_props::remove_item_property(
            &mut f.game,
            item,
            11
        ));
        assert_eq!(
            crate::game::items::item_props::item_properties(f.game.world, item),
            [(10, 3), (12, 1)]
        );
        assert_eq!(
            crate::game::items::inventory::item(f.game.world, item)
                .unwrap()
                .props
                .property_effects,
            [100, 101]
        );
        assert_eq!(on_hero(f.game.world, hero), [100, 101]);
        assert_eq!(shown(f.game.world, item), [10]);
        assert!(crate::game::effects::property_vfx::is_current_vfx_property(
            f.game.world,
            item,
            10
        ));
    }

    /// `RemovePropertyEffects` (0x00757CF0) takes the effect kept at the property's index off the wearer, by its id
    /// (0x00757D81), the others staying.
    #[test]
    fn remove_item_property_takes_its_kept_effect_off_the_wearer() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(13, 1), (12, 2)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        assert!(crate::game::items::item_props::remove_item_property(
            &mut f.game,
            item,
            12
        ));
        assert_eq!(on_hero(f.game.world, hero), [100]);
        assert_eq!(
            crate::game::items::inventory::item(f.game.world, item)
                .unwrap()
                .props
                .property_effects,
            [100]
        );
    }

    /// The property's own visual (+0x6CC at its index) comes off the item (0x00757E08); the shown on-hit one stays.
    #[test]
    fn remove_item_property_takes_its_own_visual_off_the_item() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, &[(12, 1), (10, 3)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        crate::game::effects::property_vfx::apply_passive_property_vfx(&mut f.game, item, item, 0, 12);
        crate::game::effects::property_vfx::apply_property_vfx(&mut f.game, item, item, 1, 10, 3);
        assert_eq!(shown(f.game.world, item), [12, 10]);
        let kept = crate::game::effects::property_vfx::property_vfx_id(f.game.world, item, 1);
        assert!(crate::game::items::item_props::remove_item_property(
            &mut f.game,
            item,
            12
        ));
        assert_eq!(shown(f.game.world, item), [10]);
        assert_eq!(
            crate::game::effects::property_vfx::property_vfx_id(f.game.world, item, 0),
            kept,
            "the shown one's id moves up with its entry"
        );
        assert!(crate::game::effects::property_vfx::is_current_vfx_property(
            f.game.world,
            item,
            10
        ));
    }

    /// `RemoveProperty` (0x007562E0) takes the first entry with the id: the later ones move up, and a second entry of the
    /// id stays, with its own effect on the wearer.
    #[test]
    fn remove_item_property_removes_only_the_first_entry_with_the_id() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(13, 1), (12, 2), (13, 3)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        assert!(crate::game::items::item_props::remove_item_property(
            &mut f.game,
            item,
            13
        ));
        assert_eq!(
            crate::game::items::item_props::item_properties(f.game.world, item),
            [(12, 2), (13, 3)]
        );
        assert_eq!(
            crate::game::items::inventory::item(f.game.world, item)
                .unwrap()
                .props
                .property_effects,
            [101, 102]
        );
        assert_eq!(on_hero(f.game.world, hero), [101, 102]);
    }

    /// The property was the one shown (IsCurrentVfxProperty, asked before the removal at 0x006B35C1): its visual goes and
    /// the last on-hit property left is shown in its place (0x00759880, at 0x006B35E5), though it is weaker.
    #[test]
    fn remove_item_property_of_the_shown_one_shows_the_last_on_hit_left() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, &[(10, 3), (11, 2)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        crate::game::effects::property_vfx::apply_property_vfx(&mut f.game, item, item, 0, 10, 3);
        assert_eq!(shown(f.game.world, item), [10]);
        assert!(crate::game::items::item_props::remove_item_property(
            &mut f.game,
            item,
            10
        ));
        assert_eq!(shown(f.game.world, item), [11]);
        assert!(crate::game::effects::property_vfx::is_current_vfx_property(
            f.game.world,
            item,
            11
        ));
        assert!(crate::game::effects::property_vfx::property_vfx_id(f.game.world, item, 0) > 0);
    }

    /// A property that was not the shown one: the shown visual stays and no other is put on (the JZ at 0x006B35E0).
    #[test]
    fn remove_item_property_of_another_leaves_the_shown_visual() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, &[(11, 2), (10, 3), (13, 1)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        crate::game::effects::property_vfx::apply_property_vfx(&mut f.game, item, item, 1, 10, 3);
        let kept = crate::game::effects::property_vfx::property_vfx_id(f.game.world, item, 1);
        assert!(crate::game::items::item_props::remove_item_property(
            &mut f.game,
            item,
            13
        ));
        assert_eq!(shown(f.game.world, item), [10]);
        assert!(crate::game::effects::property_vfx::is_current_vfx_property(
            f.game.world,
            item,
            10
        ));
        assert_eq!(
            crate::game::effects::property_vfx::property_vfx_id(f.game.world, item, 1),
            kept
        );
        assert_eq!(
            crate::game::effects::property_vfx::property_vfx_id(f.game.world, item, 0),
            -1,
            "property 11 is given no visual"
        );
    }

    /// The script's `AddItemProperty(oItem, nProperty, nPower)`: the command pops the object, then the id, then the power
    /// (0x006652B6, 0x006652D5, 0x006652E8), so they are pushed the other way round.
    fn add(f: &mut Functions<'_>, item: u32, id: i32, power: i32) {
        let mut m = Machine::default();
        m.push(Value::Int(power));
        m.push(Value::Int(id));
        m.push(Value::Object(item));
        f.call(&mut m, ADD_ITEM_PROPERTY, 0).unwrap();
    }

    /// `ADDITEMPROPERTY` 0x00665290 on an item with no wearer: `CCItem::AddProperty` (0x00665357) appends the id and its
    /// power to the item's lists.
    #[test]
    fn add_item_property_0x00665290_stores_the_id_and_power_on_an_unworn_item() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(12, 1)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        add(&mut f, item, 14, 5);
        assert_eq!(
            crate::game::items::item_props::item_properties(f.game.world, item),
            [(12, 1), (14, 5)]
        );
        assert_eq!(
            crate::game::items::item_props::item_property_power(f.game.world, item, 14, false),
            5
        );
    }

    /// With no wearer (`GetCreatureById` of +0x4A8 null, the JZ at 0x0066532A) only AddProperty runs: nothing is applied,
    /// no effect is made and the new entry keeps no effect id.
    #[test]
    fn add_item_property_0x00665290_applies_nothing_for_an_unworn_item() {
        let mut w = World::default();
        let (hero, item) = unworn(&mut w, &[]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        add(&mut f, item, 14, 5);
        assert!(f.game.world.get(hero).unwrap().effects.is_empty());
        assert_eq!(
            crate::game::items::inventory::item(f.game.world, item)
                .unwrap()
                .props
                .property_effects,
            [-1]
        );
    }

    /// A worn item: `ForScript_AddItemProperty` (0x006AC9A0) adds and applies the new last entry to the wearer, created by
    /// the item (`ApplyProperty` 0x00759190), its effect id kept at the entry; the older entries are not applied again.
    #[test]
    fn add_item_property_0x00665290_applies_the_new_property_to_the_wearer_at_once() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(12, 1), (13, 2)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        add(&mut f, item, 14, 5);
        assert_eq!(
            crate::game::items::item_props::item_properties(f.game.world, item),
            [(12, 1), (13, 2), (14, 5)]
        );
        let made = made_by(f.game.world, hero, item);
        assert_eq!(made.len(), 3, "{made:?}");
        assert_eq!(made[..2], [100, 101]);
        assert_eq!(
            crate::game::items::inventory::item(f.game.world, item)
                .unwrap()
                .props
                .property_effects,
            [100, 101, made[2]]
        );
        let e = f
            .game
            .world
            .get(hero)
            .unwrap()
            .effects
            .iter()
            .find(|e| e.id == made[2])
            .unwrap();
        assert_eq!(e.kind, MODIFY_PROPERTY);
        assert_eq!(e.script.ints(), [3, 0]);
    }

    /// An id not above 0 adds nothing (the JLE at 0x0066530D), on a worn item or not.
    #[test]
    fn add_item_property_0x00665290_of_an_id_not_above_zero_adds_nothing() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(12, 1)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        add(&mut f, item, 0, 5);
        add(&mut f, item, -14, 5);
        assert_eq!(
            crate::game::items::item_props::item_properties(f.game.world, item),
            [(12, 1)]
        );
        assert_eq!(on_hero(f.game.world, hero), [100]);
    }

    /// A power not above 0 adds nothing (the JLE at 0x00665314), on a worn item or not.
    #[test]
    fn add_item_property_0x00665290_of_a_power_not_above_zero_adds_nothing() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(12, 1)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        add(&mut f, item, 14, 0);
        add(&mut f, item, 14, -1);
        assert_eq!(
            crate::game::items::item_props::item_properties(f.game.world, item),
            [(12, 1)]
        );
        assert_eq!(on_hero(f.game.world, hero), [100]);
    }

    /// An id the item has: AddProperty's Contains on +0x680 refuses it, so the old power stays, and on a worn item
    /// ForScript_AddItemProperty applies nothing (it applies only when AddProperty returned true, 0x006AC9BD).
    #[test]
    fn add_item_property_0x00665290_of_an_id_the_item_has_keeps_the_old_power_and_applies_nothing() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(14, 2)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        add(&mut f, item, 14, 9);
        assert_eq!(
            crate::game::items::item_props::item_properties(f.game.world, item),
            [(14, 2)]
        );
        assert_eq!(on_hero(f.game.world, hero), [100]);
        assert_eq!(
            crate::game::items::inventory::item(f.game.world, item)
                .unwrap()
                .props
                .property_effects,
            [100]
        );
    }

    /// An object that is not an item (`GetItemById` null, the JZ at 0x00665306) changes nothing: the hero given in its place
    /// keeps its effects, and the item it wears its properties.
    #[test]
    fn add_item_property_0x00665290_on_an_object_that_is_not_an_item_changes_nothing() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(12, 1)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        add(&mut f, hero, 14, 5);
        assert!(crate::game::items::inventory::item(f.game.world, hero).is_none());
        assert_eq!(on_hero(f.game.world, hero), [100]);
        assert_eq!(
            crate::game::items::item_props::item_properties(f.game.world, item),
            [(12, 1)]
        );
    }

    /// The script's `RemoveItemProperty(oItem, nProperty)`: the command pops the object, then the id (0x0066538E,
    /// 0x006653AC).
    fn remove(f: &mut Functions<'_>, item: u32, id: i32) {
        let mut m = Machine::default();
        m.push(Value::Int(id));
        m.push(Value::Object(item));
        f.call(&mut m, REMOVE_ITEM_PROPERTY, 0).unwrap();
    }

    /// `REMOVEITEMPROPERTY` 0x00665370 on an item with no wearer: `CCItem::RemoveProperty` (0x006653FF) takes the first
    /// entry with the id out of the lists, its power with it, and the later ones move up.
    #[test]
    fn remove_item_property_0x00665370_takes_the_first_entry_off_an_unworn_item() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(13, 1), (12, 2), (13, 3), (14, 4)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        remove(&mut f, item, 13);
        assert_eq!(
            crate::game::items::item_props::item_properties(f.game.world, item),
            [(12, 2), (13, 3), (14, 4)]
        );
        remove(&mut f, item, 12);
        assert_eq!(
            crate::game::items::item_props::item_properties(f.game.world, item),
            [(13, 3), (14, 4)]
        );
        assert_eq!(
            crate::game::items::inventory::item(f.game.world, item)
                .unwrap()
                .props
                .property_effects,
            [102, 103]
        );
    }

    /// With no wearer (the JZ at 0x006653E0) neither `RemovePropertyEffects` nor `ApplyLastOnHitPropertyVfx` runs: the
    /// visuals on the item stay, the shown on-hit one's too, and the on-hit property left is not shown in its place.
    #[test]
    fn remove_item_property_0x00665370_leaves_an_unworn_items_visuals() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(12, 1), (10, 3), (11, 2)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        crate::game::effects::property_vfx::apply_passive_property_vfx(&mut f.game, item, item, 0, 12);
        crate::game::effects::property_vfx::apply_property_vfx(&mut f.game, item, item, 1, 10, 3);
        assert_eq!(shown(f.game.world, item), [12, 10]);
        f.game.world.get_mut(hero).unwrap().equipped.clear();
        remove(&mut f, item, 12);
        remove(&mut f, item, 10);
        assert_eq!(
            crate::game::items::item_props::item_properties(f.game.world, item),
            [(11, 2)]
        );
        assert_eq!(shown(f.game.world, item), [12, 10]);
        assert_eq!(
            on_hero(f.game.world, hero),
            [100, 101, 102],
            "no wearer, no effect taken off"
        );
    }

    /// Through the command on a worn item: `ForScript_RemoveItemProperty` (0x006B35EA) takes the entry's effect off the
    /// wearer and its visual off the item, and the other entries' effects stay.
    #[test]
    fn remove_item_property_0x00665370_on_a_worn_item_takes_its_effect_and_visual_off() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(13, 1), (12, 2), (14, 3)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        crate::game::effects::property_vfx::apply_passive_property_vfx(&mut f.game, item, item, 1, 12);
        assert_eq!(shown(f.game.world, item), [12]);
        remove(&mut f, item, 12);
        assert_eq!(
            crate::game::items::item_props::item_properties(f.game.world, item),
            [(13, 1), (14, 3)]
        );
        assert_eq!(on_hero(f.game.world, hero), [100, 102]);
        assert!(shown(f.game.world, item).is_empty());
    }

    /// An object that is not an item (`GetItemById` null, the JZ at 0x006653CA) changes nothing: the hero given in its
    /// place keeps its effects, and the item it wears its properties.
    #[test]
    fn remove_item_property_0x00665370_on_an_object_that_is_not_an_item_changes_nothing() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(12, 1)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        remove(&mut f, hero, 12);
        assert_eq!(on_hero(f.game.world, hero), [100]);
        assert_eq!(
            crate::game::items::item_props::item_properties(f.game.world, item),
            [(12, 1)]
        );
    }

    /// `CCCreature::ForScript_AddItemProperty` 0x006AC9A0: `AddProperty` (0x006AC9B8) appends the entry with no effect or
    /// visual id (-1, -1); a property whose row makes neither keeps both at -1 after the apply.
    #[test]
    fn for_script_add_item_property_0x006ac9a0_appends_the_entry_with_no_ids() {
        let mut w = World::default();
        let (_, item) = worn(&mut w, &[(14, 2)]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        assert!(crate::game::items::item_props::add_item_property(
            &mut f.game,
            item,
            13,
            4
        ));
        assert_eq!(
            crate::game::items::item_props::item_properties(f.game.world, item),
            [(14, 2), (13, 4)]
        );
        assert_eq!(
            crate::game::items::inventory::item(f.game.world, item)
                .unwrap()
                .props
                .property_effects,
            [100, -1]
        );
        assert_eq!(
            crate::game::effects::property_vfx::property_vfx_id(f.game.world, item, 1),
            -1
        );
    }

    /// Only the new last entry is applied (`ApplyProperty` 0x00759190 at count - 1, 0x006AC9F1): an earlier entry whose
    /// effect is gone from the wearer does not get it back, and the new one's visual goes on the item.
    #[test]
    fn for_script_add_item_property_0x006ac9a0_applies_only_the_new_last_entry() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[(14, 2)]);
        w.get_mut(hero).unwrap().effects.clear();
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        assert!(crate::game::items::item_props::add_item_property(
            &mut f.game,
            item,
            12,
            1
        ));
        assert!(f.game.world.get(hero).unwrap().effects.is_empty());
        assert_eq!(shown(f.game.world, item), [12]);
        assert!(crate::game::effects::property_vfx::property_vfx_id(f.game.world, item, 1) > 0);
        assert_eq!(
            crate::game::items::inventory::item(f.game.world, item)
                .unwrap()
                .props
                .property_effects,
            [100, -1]
        );
    }

    /// The item is the outer item (`PUSH ESI` at 0x006AC9F5): the effect on the wearer is created by the item, kept while
    /// it is worn (duration type 4), and its id is kept at the new entry.
    #[test]
    fn for_script_add_item_property_0x006ac9a0_makes_the_item_the_effects_creator() {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, &[]);
        let data = Tables;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        assert!(crate::game::items::item_props::add_item_property(
            &mut f.game,
            item,
            14,
            3
        ));
        let effects = &f.game.world.get(hero).unwrap().effects;
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].creator, item);
        assert_eq!(effects[0].duration_type, DURATION_EQUIPPED);
        let id = effects[0].id;
        assert_eq!(
            crate::game::items::inventory::item(f.game.world, item)
                .unwrap()
                .props
                .property_effects,
            [id]
        );
    }

    /// `ScriptBackend::ForScript_GetItemPropertyPower` 0x007556D0: every entry with the id adds its power (the loop goes on
    /// after a match, 0x0075575F); the other ids' are not counted.
    #[test]
    fn for_script_get_item_property_power_0x007556d0_sums_every_entry_with_the_id() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(13, 2), (12, 7), (13, 5)]);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            crate::game::items::item_props::item_property_power(f.game.world, item, 13, false),
            7
        );
        assert_eq!(
            crate::game::items::item_props::item_property_power(f.game.world, item, 12, false),
            7
        );
    }

    /// An id the item lacks adds nothing to the caller's 0.
    #[test]
    fn for_script_get_item_property_power_0x007556d0_of_an_id_the_item_lacks_is_zero() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(13, 2)]);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            crate::game::items::item_props::item_property_power(f.game.world, item, 14, false),
            0
        );
    }

    /// Without sub-items the runes are not walked (the CMP with 1 at 0x00755767).
    #[test]
    fn for_script_get_item_property_power_0x007556d0_without_sub_items_leaves_the_runes_out() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(13, 2)]);
        rune(&mut w, item, &[(13, 4)]);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            crate::game::items::item_props::item_property_power(f.game.world, item, 13, false),
            2
        );
    }

    /// With sub-items each rune's power for the id is added, a rune's own runes' too (the recursion passes 1, 0x007557C9).
    #[test]
    fn for_script_get_item_property_power_0x007556d0_with_sub_items_adds_the_runes_recursively() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(13, 2)]);
        let first = rune(&mut w, item, &[(13, 4), (12, 100)]);
        rune(&mut w, first, &[(13, 8)]);
        rune(&mut w, item, &[(13, 16)]);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            crate::game::items::item_props::item_property_power(f.game.world, item, 13, true),
            30
        );
        assert_eq!(
            crate::game::items::item_props::item_property_power(f.game.world, first, 13, true),
            12
        );
    }

    /// A rune slot whose id is no item adds nothing (`GetItemById` null, the JZ at 0x007557BF); the runes after it count.
    #[test]
    fn for_script_get_item_property_power_0x007556d0_passes_over_a_rune_that_is_no_item() {
        let mut w = World::default();
        let (hero, item) = unworn(&mut w, &[(13, 2)]);
        w.get_mut(item).unwrap().item.as_mut().unwrap().runes.push(hero);
        rune(&mut w, item, &[(13, 4)]);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            crate::game::items::item_props::item_property_power(f.game.world, item, 13, true),
            6
        );
    }

    /// Through the command: any non-zero flag includes the runes (`local_10 != 0`), and an object that is no item gets the
    /// command's 0 pushed (the call skipped).
    #[test]
    fn for_script_get_item_property_power_0x007556d0_through_the_command() {
        let mut w = World::default();
        let (hero, item) = unworn(&mut w, &[(13, 2)]);
        rune(&mut w, item, &[(13, 4)]);
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(power_of(&mut f, item, 13, 0), 2);
        assert_eq!(power_of(&mut f, item, 13, 1), 6);
        assert_eq!(power_of(&mut f, item, 13, 3), 6);
        assert_eq!(power_of(&mut f, hero, 13, 1), 0);
    }

    /// GETITEMPROPERTYPOWER 0x00665570 pops the object (0x0066558E), then the id (0x006655AD), then the flag
    /// (0x006655C0): an id of 13 below a flag of 0 is read as the id, not the flag, and nothing is left on the stack.
    #[test]
    fn getitempropertypower_0x00665570_pops_object_then_id_then_flag() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(13, 2), (1, 50)]);
        rune(&mut w, item, &[(13, 4)]);
        let mut f = crate::scripting::delivery::functions(&mut w);
        let mut m = Machine::default();
        m.push(Value::Int(0));
        m.push(Value::Int(13));
        m.push(Value::Object(item));
        f.call(&mut m, GET_ITEM_PROPERTY_POWER, 0).unwrap();
        assert_eq!(m.pop_int().unwrap(), 2);
        assert!(m.pop().is_err());
    }

    /// The script's `GetItemProperties(oItem, bIncludeSubItems)`: the command pops the object, then the flag (0x00674297,
    /// 0x006742C3), and pushes an int array of the ids.
    fn properties_of(f: &mut Functions<'_>, item: u32, sub_items: i32) -> Vec<i32> {
        use crate::scripting::commands::names::GET_ITEM_PROPERTIES;
        let mut m = Machine::default();
        m.push(Value::Int(sub_items));
        m.push(Value::Object(item));
        f.call(&mut m, GET_ITEM_PROPERTIES, 0).unwrap();
        match m.pop().unwrap() {
            Value::Array(0x40, ids) => ids.to_vec().iter().map(|v| v.int().unwrap()).collect(),
            v => panic!("an int array wanted, {v:?} found"),
        }
    }

    /// `GETITEMPROPERTIES` 0x00674260: `ForScript_GetItemProperties` (0x00756950) lists the item's ids (+0x680) in their
    /// order, no powers.
    #[test]
    fn get_item_properties_0x00674260_lists_the_ids_in_order() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(14, 7), (10, 3), (12, 9)]);
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(properties_of(&mut f, item, 0), [14, 10, 12]);
    }

    /// An id the item has twice is listed once, at its first place (`VectorIndexOf` -1 before the push, 0x007569AB).
    #[test]
    fn get_item_properties_0x00674260_lists_a_repeated_id_once() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(13, 1), (12, 2), (13, 3)]);
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(properties_of(&mut f, item, 0), [13, 12]);
    }

    /// With bIncludeSubItems 0 the runes are not walked (the CMP with 1 at 0x007569C6).
    #[test]
    fn get_item_properties_0x00674260_without_sub_items_leaves_the_runes_out() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(10, 1)]);
        rune(&mut w, item, &[(11, 1)]);
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(properties_of(&mut f, item, 0), [10]);
    }

    /// With bIncludeSubItems any non-zero int (the SETNZ at 0x006742FC), the runes' ids follow the item's, rune by rune, a
    /// rune's own runes included (the recursion with 1 at 0x00756A2A).
    #[test]
    fn get_item_properties_0x00674260_with_sub_items_adds_the_runes_ids_recursively() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(10, 1)]);
        let first = rune(&mut w, item, &[(11, 1)]);
        rune(&mut w, first, &[(13, 1)]);
        rune(&mut w, item, &[(12, 1)]);
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(properties_of(&mut f, item, 1), [10, 11, 13, 12]);
        assert_eq!(properties_of(&mut f, item, 2), [10, 11, 13, 12]);
    }

    /// A rune's id that the item or an earlier rune has is not listed again: the recursion fills the one list
    /// (`VectorIndexOf` at 0x007569A6).
    #[test]
    fn get_item_properties_0x00674260_lists_a_runes_id_the_list_has_once() {
        let mut w = World::default();
        let (_, item) = unworn(&mut w, &[(10, 1), (11, 1)]);
        rune(&mut w, item, &[(11, 5), (12, 1)]);
        rune(&mut w, item, &[(12, 2), (10, 3), (13, 1)]);
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(properties_of(&mut f, item, 1), [10, 11, 12, 13]);
    }

    /// An object that is not an item (`GetItemById` null, 0x006742F1) still gets an array pushed, empty.
    #[test]
    fn get_item_properties_0x00674260_of_an_object_that_is_not_an_item_is_empty() {
        let mut w = World::default();
        let (hero, _) = worn(&mut w, &[(12, 1)]);
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert!(properties_of(&mut f, hero, 1).is_empty());
    }

    /// A rune slot whose id is no item is passed over (`GetItemById` null, the JZ at 0x00756A1F); the later runes are
    /// still listed.
    #[test]
    fn get_item_properties_0x00674260_passes_over_a_rune_that_is_no_item() {
        let mut w = World::default();
        let (hero, item) = unworn(&mut w, &[(10, 1)]);
        w.get_mut(item).unwrap().item.as_mut().unwrap().runes.push(hero);
        rune(&mut w, item, &[(12, 1)]);
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(properties_of(&mut f, item, 1), [10, 12]);
    }
}
