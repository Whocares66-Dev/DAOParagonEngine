//! The script commands' handlers that make and destroy objects (CreateObject, DestroyObject, IsDestroyable, SetDestroyable), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::commands::script_commands;
use crate::game::items::inventory;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::destroy;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn destroy_object(&mut self, m: &mut Machine) -> Result<(), String> {
        // DestroyObject (0x006599E0, DAOLib dev/script_commands/objects.md): never inside
        // the calling script. Its slot +0x198 (0x00696A60) sets the destroy pending
        // (+0x2BD) and queues the engine event 0xB nDelay milliseconds on, which the
        // world's next events deliver (world::destroy::deliver: destroyable objects only, never
        // the hero); with one already pending it does nothing, so the first delay wins.
        // An item with no delay first leaves its holder at once, destroyable or not, pending or not
        // (CCItem's slot, 0x00752C90). Not for an area, the module or the party. Plot and
        // immortal are not consulted. A negative delay is due at once (AddEventDeltaTime 0x0064ACE0 compares
        // the milliseconds UNSIGNED against 0, objects.md, so a negative one is a huge delay queued by 0x0064A740;
        // the sum 0x00A35B90 makes of it a time in the past, [C] by the arithmetic: due at once; the exe's
        // due time is in the past).
        let o = m.pop_object()?;
        let delay = m.pop_int()?;
        let Some(x) = self.game.world.object(o) else {
            return Ok(());
        };
        // CCItem's slot (0x00752C90) takes the item out before the base slot tests the pending flag
        // (0x00752C9D, then the CALL at 0x00752CBB into the `CMP` at 0x00696A60): an item whose delayed
        // destroy is pending still leaves its holder on a later call with no delay.
        let item = x.kind == ObjectType::Item;
        // The pending flag's test and set are the base slot's (`destroy::queue`, 0x00696A60..0x00696A6F).
        let at = self.game.world.now + f64::from(delay.max(0)) / 1000.0;
        if item {
            inventory::for_script_destroy_object(&mut self.game, o, delay, at); // slot 0x198, CALL EDX at 0x00659A37
        } else {
            destroy::queue(self.game.world, o, at); // slot 0x198, CALL EDX at 0x00659A37
        }
        Ok(())
    }

    pub(crate) fn is_destroyable(&mut self, m: &mut Machine) -> Result<(), String> {
        // IsDestroyable (0x00659A50): the flag +0x2BC, as SetDestroyable or the template
        // set it, TRUE by default (Object::destroyable); FALSE for no object, an area, the
        // module or the party.
        let o = m.pop_object()?;
        let yes = self.game.world.get(o).is_some_and(|o| o.destroyable());
        m.push(Value::Int(yes.into()));
        Ok(())
    }

    pub(crate) fn set_destroyable(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetDestroyable (0x00659AB0): `bDestroyable != 0` into +0x2BC, which the destroy
        // event reads as it arrives (World::next_due_event); an object whose destroy is
        // already pending is not destroyed by a later DestroyObject all the same. Nothing
        // for an area, the module or the party.
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        if let Some(o) = self.game.world.object_mut(o) {
            o.removal.destroyable = v != 0;
        }
        Ok(())
    }

    pub(crate) fn create_object_command(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // CreateObject(nType, rTemplate, lLocation, sOverrideScript, bSpawnActive,
        // bNoPermDeath): the object made from its template as an area's spawn makes a
        // placed one (level.rs): its tag, script, VarTable, state, abilities, perception
        // range and appearance (Data::object_template), a creature's items equipped and in
        // its backpack, then a creature's or placeable's EVENT_TYPE_SPAWN queued. The override script, where
        // given, is its script in the template's place. A template that does not load, or a type other than a
        // creature or a placeable, makes nothing (create_object).
        // The exe's handler is 0x00669550 over CCArea::CreateObject 0x00687830 (objects.md, CreateObject): the
        // object is made at the location's position in the area of the CONTROLLED creature (the location's own
        // area is ignored), the type the mask's highest bit (create_object), its orientation from the location,
        // SetActive(bSpawnActive), the override script when not empty; the order of construction, template
        // load, SPAWN, orientation, active flag and override script is LOAD_EVENTS.md's "EVENT_TYPE_SPAWN (3)".
        // That the items come before SPAWN is [I].
        let kind = m.pop_int()?;
        let template = m.stack_pop_resource()?; // StackPopResource, 0x006695CF
        let l = script_commands::pop_location(self.game.world, m)?;
        let script = m.pop_string()?;
        let active = m.pop_int()? != 0;
        let no_perm_death = if args > 5 { m.pop_int()? } else { 0 }; // kept as +0xBD8 by a pooled creature only (0x00669550)
        let made = crate::world::objects::create::create_object(
            &mut self.game,
            kind,
            &template,
            l,
            &script,
            active,
            no_perm_death,
        ); // CALL 0x00687830 at 0x00669705
        m.push(Value::Object(made));
        Ok(())
    }
}

/// `ScriptCommand::DESTROYOBJECT` (0x006599E0): the object and the delay popped, the object found by `GetObjectById`
/// (0x005D5BE0) asked to destroy itself through its slot 0x198 (`CCObject::ForScript_DestroyObject` 0x00696A60).
#[cfg(test)]
mod destroy_object_tests {
    use crate::game::items::{ItemData, ItemTemplate};
    use crate::math::Vec3;
    use crate::scripting::commands::names::DESTROY_OBJECT;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::destroy::{DESTROY_EVENT, due_at};
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// DestroyObject(o, ms) run by the hero.
    fn destroy_object(w: &mut World, o: u32, ms: i32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, DESTROY_OBJECT, &[Value::Object(o), Value::Int(ms)])
    }

    /// How many destroy events (0xB) are queued to the object.
    fn destroys_queued(w: &World, o: u32) -> usize {
        w.pending_events()
            .iter()
            .filter(|(to, q)| *to == o && q.event.plain == Some(DESTROY_EVENT))
            .count()
    }

    /// 0x00659A37 into 0x00696A6F and 0x00696A9B: a creature's, a placeable's and a waypoint's flag is set and event 0xB is
    /// queued to it, the delay in milliseconds on; it is still there until the event comes.
    #[test]
    fn destroy_object_marks_the_object_and_queues_its_event_the_delay_on() {
        let (mut w, area) = world();
        w.now = 10.0;
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
        for (o, ms) in [(c, 0), (p, 1500), (wp, 250)] {
            assert_eq!(destroy_object(&mut w, o, ms), []);
            let x = w.get(o).expect("not destroyed before its event");
            assert!(x.destroy_pending);
            assert_eq!(destroys_queued(&w, o), 1);
            let due = due_at(&w, o).unwrap();
            assert!((due - (10.0 + f64::from(ms) / 1000.0)).abs() < 1e-9, "{due}");
        }
    }

    /// 0x00696A60..0x00696A67: a destroy already pending queues nothing more, so the first delay wins.
    #[test]
    fn destroy_object_keeps_the_first_delay() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        destroy_object(&mut w, p, 3000);
        destroy_object(&mut w, p, 0);
        assert_eq!(destroys_queued(&w, p), 1);
        assert!((due_at(&w, p).unwrap() - 3.0).abs() < 1e-9);
    }

    /// A chest holding one item in its backpack.
    fn chest_with_item(w: &mut World, area: u32) -> (u32, u32) {
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "gem", "gem", area, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate::default());
        data.owner = chest;
        w.get_mut(item).unwrap().item = Some(data);
        w.get_mut(chest).unwrap().inventory.push(item);
        (chest, item)
    }

    /// Whether the chest still holds the item, by both ends: the chest's list and the item's owner.
    fn held(w: &World, chest: u32, item: u32) -> bool {
        let listed = w.get(chest).unwrap().inventory.contains(&item);
        let owned = w.get(item).unwrap().item.as_ref().unwrap().owner == chest;
        assert_eq!(listed, owned);
        listed
    }

    /// `CCItem::ForScript_DestroyObject` 0x00752C90, the slot 0x198 called at 0x00659A37 for an item: with a zero delay the
    /// item leaves its holder at once (0x00752CA7) and its destroy is queued (0x00752CBB); with a delay it stays held (the
    /// `JNZ` at 0x00752C9D) until its event.
    #[test]
    fn destroy_object_takes_an_item_from_its_holder_only_with_no_delay() {
        let (mut w, area) = world();
        let (chest, now) = chest_with_item(&mut w, area);
        let (chest_later, later) = chest_with_item(&mut w, area);
        destroy_object(&mut w, now, 0);
        destroy_object(&mut w, later, 500);
        assert!(!held(&w, chest, now));
        assert!(held(&w, chest_later, later));
        for item in [now, later] {
            assert!(w.get(item).unwrap().destroy_pending);
            assert_eq!(destroys_queued(&w, item), 1);
        }
    }

    /// 0x00752CA7 before 0x00752CBB: the item is removed before the base slot tests the pending flag (0x00696A60), so an item
    /// whose delayed destroy is pending still leaves its holder on a later call with no delay, and no second event is queued.
    #[test]
    fn destroy_object_takes_a_pending_item_from_its_holder_with_no_delay() {
        let (mut w, area) = world();
        let (chest, item) = chest_with_item(&mut w, area);
        destroy_object(&mut w, item, 3000);
        assert!(held(&w, chest, item));
        destroy_object(&mut w, item, 0);
        assert!(!held(&w, chest, item));
        assert_eq!(destroys_queued(&w, item), 1);
        assert!((due_at(&w, item).unwrap() - 3.0).abs() < 1e-9);
    }

    /// `CCItem::ForScript_DestroyObject` 0x00752C90 destroys nothing itself: an item with no delay is out of its holder but
    /// there until its event 0xB is delivered (0x00752CBB into 0x00696A9B), and that event destroys only a destroyable one
    /// (`CCObject::EventHandler` 0x00698A50, +0x2BC): one not destroyable stays, out of its holder.
    #[test]
    fn destroy_object_destroys_an_item_only_by_its_event_and_only_if_destroyable() {
        let (mut w, area) = world();
        let (chest, item) = chest_with_item(&mut w, area);
        let (kept_chest, kept) = chest_with_item(&mut w, area);
        w.get_mut(kept).unwrap().removal.destroyable = false;
        destroy_object(&mut w, item, 0);
        destroy_object(&mut w, kept, 0);
        assert!(w.get(item).is_some(), "still there until its event");
        w.destroy_due();
        assert!(w.get(item).is_none());
        assert!(!w.get(chest).unwrap().inventory.contains(&item));
        let x = w.get(kept).expect("not destroyable: kept");
        assert_eq!(x.item.as_ref().unwrap().owner, OBJECT_INVALID);
        assert!(!w.get(kept_chest).unwrap().inventory.contains(&kept));
    }

    /// `CCItem::ForScript_DestroyObject` 0x00752C90 with 0: a worn item is taken off its wearer at once (the holder's
    /// `Remove` through `ForScript_RemoveItem(item, -1)`, CALL 0x00752CA7) and is there, its destroy pending, until its event.
    #[test]
    fn destroy_object_takes_a_worn_item_off_its_wearer_with_no_delay() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "blade", "blade", area, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate::default());
        data.owner = c;
        w.get_mut(item).unwrap().item = Some(data);
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, item);
        destroy_object(&mut w, item, 0);
        assert!(w.get(c).unwrap().equipped.is_empty(), "00752ca7: off its wearer");
        let x = w.get(item).expect("not destroyed before its event");
        assert_eq!(x.item.as_ref().unwrap().owner, OBJECT_INVALID);
        assert!(x.destroy_pending);
        assert_eq!(destroys_queued(&w, item), 1);
    }

    /// `ForScript_RemoveItem` (0x00762100) removes nothing for an item no location holds (0x007621B6), and 0x00752CBB runs
    /// all the same: a loose item's destroy is queued due now, and its event destroys it.
    #[test]
    fn destroy_object_queues_the_destroy_of_an_item_with_no_holder() {
        let (mut w, area) = world();
        w.now = 4.0;
        let item = w.add(ObjectType::Item, "gem", "gem", area, Vec3::ZERO);
        w.get_mut(item).unwrap().item = Some(ItemData::of(&ItemTemplate::default()));
        destroy_object(&mut w, item, 0);
        assert!(w.get(item).expect("there until its event").destroy_pending);
        assert_eq!(destroys_queued(&w, item), 1);
        assert!((due_at(&w, item).unwrap() - 4.0).abs() < 1e-9);
        w.destroy_due();
        assert!(w.get(item).is_none());
    }

    /// `CCItem::EventHandler` (0x00753B10) calls the slot 0x198 with 0 for the last of a stack (CALL EDX at 0x00753B6C): the
    /// event 0xB that 0x00752CBB queues is due at once, and `AIMaster::UpdateState` (0x0064AE30) delivers while an event is
    /// pending, so the same drain that delivers the event 0x10 takes the item out of its holder and destroys it.
    #[test]
    fn destroy_queued_by_an_items_last_use_is_delivered_in_the_same_drain() {
        let (mut w, area) = world();
        let (chest, item) = chest_with_item(&mut w, area);
        w.get_mut(item).unwrap().item.as_mut().unwrap().stack = 1;
        let now = w.now;
        assert!(w.restore_plain_event(0x10, item, item, now));
        // The whole drain: what it hands on (the chest's INVENTORY_REMOVED) is the holder's, not this rule's, and the
        // event 0xB stands behind it in the queue.
        while w.next_due().is_some() {}
        assert!(w.get(item).is_none(), "its event 0xB came in the same drain");
        assert!(!w.get(chest).unwrap().inventory.contains(&item));
    }

    /// 0x00659A26: `GetObjectById` answers null for an area, the module and the party: no flag, no event.
    #[test]
    fn destroy_object_leaves_an_area_the_module_and_the_party_alone() {
        let (mut w, area) = world();
        let module = w.module();
        let party = w.add(ObjectType::Party, "party", "party", OBJECT_INVALID, Vec3::ZERO);
        for o in [area, module, party] {
            destroy_object(&mut w, o, 0);
            assert!(!w.get(o).unwrap().destroy_pending, "{o}");
            assert_eq!(destroys_queued(&w, o), 0, "{o}");
        }
    }

    /// 0x00659A39: an id not found changes nothing, and the call succeeds with nothing pushed.
    #[test]
    fn destroy_object_does_nothing_for_an_id_not_there() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let before = w.pending_events().len();
        assert_eq!(destroy_object(&mut w, c + 1000, 0), []);
        assert_eq!(w.pending_events().len(), before);
        assert!(!w.get(c).unwrap().destroy_pending);
    }

    /// 0x006599ED, 0x00659A0C: the object popped first, then the delay, nothing pushed, the stack below left alone; with the
    /// delay on top the object's pop fails and the call with it (0x006599F6).
    #[test]
    fn destroy_object_pops_the_object_then_the_delay_and_pushes_nothing() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let run = |w: &mut World, top: Value, under: Value| {
            let ops = vec![
                Op::Const(Value::Int(5)),
                Op::Const(under),
                Op::Const(top),
                Op::Action {
                    command: DESTROY_OBJECT,
                    args: 2,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = w.hero();
            let ran = machine.run(&script, &mut crate::scripting::delivery::functions(w));
            ran.map(|_| machine.stack().to_vec())
        };
        assert!(run(&mut w, Value::Int(0), Value::Object(p)).is_err());
        assert!(!w.get(p).unwrap().destroy_pending);
        let stack = run(&mut w, Value::Object(p), Value::Int(2000)).unwrap();
        assert_eq!(stack, [Value::Int(5)]);
        assert!((due_at(&w, p).unwrap() - (w.now + 2.0)).abs() < 1e-9);
    }
}

/// `ScriptCommand::ISDESTROYABLE` (0x00659A50): the object found by `GetObjectById` (0x005D5BE0), its byte +0x2BC pushed
/// as an int; 0 where none is found.
#[cfg(test)]
mod is_destroyable_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::{IS_DESTROYABLE, SET_DESTROYABLE};
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn is_destroyable(w: &mut World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, IS_DESTROYABLE, &[Value::Object(o)])
    }

    fn set_destroyable(w: &mut World, o: u32, v: i32) {
        let hero = w.hero();
        call(w, hero, SET_DESTROYABLE, &[Value::Object(o), Value::Int(v)]);
    }

    /// 0x00659A83: CCObject's constructor leaves +0x2BC at 1, so a creature, a placeable or a waypoint never set answers 1.
    #[test]
    fn is_destroyable_is_1_by_default() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
        for o in [c, p, wp] {
            assert_eq!(is_destroyable(&mut w, o), [Value::Int(1)], "{o}");
        }
    }

    /// 0x00659A8F: the byte SetDestroyable stored, zero-extended: FALSE reads 0, any non-zero 1.
    #[test]
    fn is_destroyable_reads_what_set_destroyable_stored() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        set_destroyable(&mut w, p, 0);
        assert_eq!(is_destroyable(&mut w, p), [Value::Int(0)]);
        set_destroyable(&mut w, p, 7);
        assert_eq!(is_destroyable(&mut w, p), [Value::Int(1)]);
        set_destroyable(&mut w, p, -1);
        assert_eq!(is_destroyable(&mut w, p), [Value::Int(1)]);
    }

    /// 0x00659A78, 0x00659A81: `GetObjectById` answers null for an area, the module and the party: 0.
    #[test]
    fn is_destroyable_is_0_for_an_area_the_module_and_the_party() {
        let (mut w, area) = world();
        let module = w.module();
        let party = w.add(ObjectType::Party, "party", "party", OBJECT_INVALID, Vec3::ZERO);
        for o in [area, module, party] {
            assert_eq!(is_destroyable(&mut w, o), [Value::Int(0)], "{o}");
        }
    }

    /// 0x00659A81: an id not found answers 0.
    #[test]
    fn is_destroyable_is_0_for_an_id_not_there() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(is_destroyable(&mut w, c + 1000), [Value::Int(0)]);
    }

    /// 0x00659A5B, 0x00659A93: one object popped and one int pushed, the stack below left alone; with an int on top the
    /// object's pop fails and the call with it (0x00659A64).
    #[test]
    fn is_destroyable_pops_one_object_and_pushes_one_int() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let run = |w: &mut World, top: Value| {
            let ops = vec![
                Op::Const(Value::Int(5)),
                Op::Const(top),
                Op::Action {
                    command: IS_DESTROYABLE,
                    args: 1,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = w.hero();
            let ran = machine.run(&script, &mut crate::scripting::delivery::functions(w));
            ran.map(|_| machine.stack().to_vec())
        };
        assert_eq!(run(&mut w, Value::Object(p)).unwrap(), [Value::Int(5), Value::Int(1)]);
        assert!(run(&mut w, Value::Int(3)).is_err());
    }
}

/// `ScriptCommand::SETDESTROYABLE` (0x00659AB0): the object and the int popped, the object found by `GetObjectById`
/// (0x005D5BE0), `bDestroyable != 0` stored into its byte +0x2BC; nothing pushed, 0 answered either way.
#[cfg(test)]
mod set_destroyable_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::{DESTROY_OBJECT, IS_DESTROYABLE, SET_DESTROYABLE};
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn set_destroyable(w: &mut World, o: u32, v: i32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, SET_DESTROYABLE, &[Value::Object(o), Value::Int(v)])
    }

    fn is_destroyable(w: &mut World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, IS_DESTROYABLE, &[Value::Object(o)])
    }

    fn destroy_object(w: &mut World, o: u32) {
        let hero = w.hero();
        call(w, hero, DESTROY_OBJECT, &[Value::Object(o), Value::Int(0)]);
    }

    /// 0x00659B00: FALSE stored into +0x2BC of a creature or a placeable, which IsDestroyable then reads as 0.
    #[test]
    fn set_destroyable_false_clears_the_flag() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p] {
            assert_eq!(set_destroyable(&mut w, o, 0), []);
            assert_eq!(is_destroyable(&mut w, o), [Value::Int(0)], "{o}");
        }
    }

    /// 0x00659B00: TRUE stores 1 again over a cleared flag.
    #[test]
    fn set_destroyable_true_sets_the_flag_again() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        set_destroyable(&mut w, p, 0);
        set_destroyable(&mut w, p, 1);
        assert_eq!(is_destroyable(&mut w, p), [Value::Int(1)]);
    }

    /// 0x00659AF8..0x00659AFD: `CMP 0; SETNZ`, so any non-zero int stores the byte 1.
    #[test]
    fn set_destroyable_takes_any_non_zero_as_true() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for v in [5, -1, i32::MIN] {
            set_destroyable(&mut w, p, 0);
            set_destroyable(&mut w, p, v);
            assert_eq!(is_destroyable(&mut w, p), [Value::Int(1)], "{v}");
        }
    }

    /// The destroy event (0x00698A50) reads +0x2BC as it arrives: an object made indestructible survives DestroyObject.
    #[test]
    fn set_destroyable_false_keeps_the_object_from_destroy_object() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        set_destroyable(&mut w, p, 0);
        destroy_object(&mut w, p);
        w.destroy_due();
        assert!(w.get(p).is_some());
    }

    /// The flag is read when the event arrives, not when DestroyObject queues it: set TRUE in between, the object goes.
    #[test]
    fn set_destroyable_true_before_the_event_lets_the_object_be_destroyed() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        set_destroyable(&mut w, p, 0);
        destroy_object(&mut w, p);
        set_destroyable(&mut w, p, 1);
        w.destroy_due();
        assert!(w.get(p).is_none());
    }

    /// 0x00659AF6: `GetObjectById` answers null for an area, the module and the party; nothing stored, no error.
    #[test]
    fn set_destroyable_leaves_an_area_the_module_and_the_party_alone() {
        let (mut w, area) = world();
        let module = w.module();
        let party = w.add(ObjectType::Party, "party", "party", OBJECT_INVALID, Vec3::ZERO);
        for o in [area, module, party] {
            assert_eq!(set_destroyable(&mut w, o, 1), [], "{o}");
            assert!(w.get(o).unwrap().removal.destroyable, "{o}");
            assert_eq!(is_destroyable(&mut w, o), [Value::Int(0)], "{o}");
        }
    }

    /// 0x00659AF6 to 0x00659B06: an id not found changes nothing and the call succeeds with nothing pushed.
    #[test]
    fn set_destroyable_does_nothing_for_an_id_not_there() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(set_destroyable(&mut w, c + 1000, 0), []);
        assert_eq!(is_destroyable(&mut w, c), [Value::Int(1)]);
    }

    /// 0x00659ABD, 0x00659ADC: the object popped first, then the int, nothing pushed, the stack below left alone; with
    /// the int on top the object's pop fails and the call with it (0x00659AC4).
    #[test]
    fn set_destroyable_pops_the_object_then_the_int() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let run = |w: &mut World, top: Value, under: Value| {
            let ops = vec![
                Op::Const(Value::Int(5)),
                Op::Const(under),
                Op::Const(top),
                Op::Action {
                    command: SET_DESTROYABLE,
                    args: 2,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = w.hero();
            let ran = machine.run(&script, &mut crate::scripting::delivery::functions(w));
            ran.map(|_| machine.stack().to_vec())
        };
        assert!(run(&mut w, Value::Int(0), Value::Object(p)).is_err());
        assert_eq!(is_destroyable(&mut w, p), [Value::Int(1)]);
        let stack = run(&mut w, Value::Object(p), Value::Int(0)).unwrap();
        assert_eq!(stack, [Value::Int(5)]);
        assert_eq!(is_destroyable(&mut w, p), [Value::Int(0)]);
    }
}
