//! The script commands' handlers that make and destroy objects (CreateObject, DestroyObject, IsDestroyable,
//! SetDestroyable), each a slot of the exe's `CVirtualMachineCommands` table.

use bevy_ecs::entity::Entity;

use crate::game::commands::script_commands;
use crate::game::items::inventory;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::destroy;
use crate::world::objects::create;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::standing::Standing;

impl Functions<'_> {
    fn script_object_entity(&self, id: u32) -> Option<Entity> {
        let world = &*self.game.world;
        let entity = world.entity_of(id)?;
        world.ecs().get::<Object>(entity)?.kind.is_object().then_some(entity)
    }

    pub(crate) fn destroy_object(&mut self, m: &mut Machine) -> Result<(), String> {
        // DestroyObject (0x006599E0, DAOLib dev/script_commands/objects.md): never inside
        // the calling script. Its slot +0x198 (0x00696A60) sets the destroy pending
        // (+0x2BD) and queues the engine event 0xB nDelay milliseconds on, which the
        // world's next events deliver (world::destroy::deliver: destroyable objects only, never
        // the hero); with one already pending it does nothing, so the first delay wins.
        // An item with no delay first leaves its holder at once, destroyable or not, pending or not
        // (CCItem's slot, 0x00752C90). Not for an area, the module or the party. Plot and
        // immortal are not consulted. A negative delay is due at once, and before the events due now: the raw int goes
        // to AddEventDeltaTime (0x0064ACE0), which tests it UNSIGNED against 0, so it is queued by AddEventLater
        // (0x0064A740) at the time `WorldTimer::AddTime` (0x00A35B90) makes of it, that far in the past.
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
        if item {
            inventory::for_script_destroy_object(&mut self.game, o, delay); // slot 0x198, CALL EDX at 0x00659A37
        } else {
            destroy::queue(self.game.world, o, delay); // slot 0x198, CALL EDX at 0x00659A37
        }
        Ok(())
    }

    pub(crate) fn is_destroyable(&self, m: &mut Machine) -> Result<(), String> {
        // IsDestroyable (0x00659A50): the flag +0x2BC, as SetDestroyable or the template
        // set it, TRUE by default (World::destroyable); FALSE for no object, an area, the
        // module or the party.
        let o = m.pop_object()?;
        let yes = self
            .script_object_entity(o)
            .and_then(|entity| self.game.world.ecs().get::<Standing>(entity))
            .is_some_and(|s| s.removal.destroyable);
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
        if let Some(entity) = self.script_object_entity(o)
            && let Some(mut o) = self.game.world.ecs_mut().get_mut::<Standing>(entity)
        {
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
        let l = script_commands::pop_location(m)?;
        let script = m.pop_string()?;
        let active = m.pop_int()? != 0;
        // kept as +0xBD8 by a pooled creature only (0x00669550)
        let no_perm_death = crate::scripting::commands::machine::helpers::opt_int(m, args, 6, 0)?;
        // CALL 0x00687830 at 0x00669705
        let made = create::create_object(&mut self.game, kind, &template, l, &script, active, no_perm_death);
        m.push(Value::Object(made));
        Ok(())
    }
}

/// `ScriptCommand::DESTROYOBJECT` (0x006599E0), `ISDESTROYABLE` (0x00659A50) and `SETDESTROYABLE` (0x00659AB0): the
/// object found by `GetObjectById` (0x005D5BE0), asked to destroy itself through its slot 0x198
/// (`CCObject::ForScript_DestroyObject` 0x00696A60), its byte +0x2BC read, or `bDestroyable != 0` stored into it.
#[cfg(test)]
mod tests {
    use super::super::locations::tests::{BENEATH, over};
    use crate::game::items::{ItemData, ItemTemplate};
    use crate::math::Vec3;
    use crate::scripting::commands::names::{DESTROY_OBJECT, IS_DESTROYABLE, SET_DESTROYABLE};
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::destroy::{DESTROY_EVENT, due_at};
    use crate::world::state::object::ObjectType;

    /// DestroyObject(o, ms) run by the hero.
    fn destroy_object(w: &mut World, o: u32, ms: i32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, DESTROY_OBJECT, &[O(o), I(ms)])
    }

    fn is_destroyable(w: &mut World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, IS_DESTROYABLE, &[O(o)])
    }

    fn set_destroyable(w: &mut World, o: u32, v: i32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, SET_DESTROYABLE, &[O(o), I(v)])
    }

    /// How many destroy events (0xB) are queued to the object.
    fn destroys_queued(w: &World, o: u32) -> usize {
        w.pending_events()
            .iter()
            .filter(|(to, q)| *to == o && q.event.plain == Some(DESTROY_EVENT))
            .count()
    }

    /// An area, the module and a party object: the objects `GetObjectById` answers null for.
    fn not_found_by_id(w: &mut World, area: u32) -> [u32; 3] {
        let party = w.add(ObjectType::Party, "party", "party", OBJECT_INVALID, Vec3::ZERO);
        [area, w.module(), party]
    }

    /// 0x00659A37 into 0x00696A6F and 0x00696A9B: a creature's, a placeable's and a waypoint's flag is set and event
    /// 0xB is queued to it, the delay in milliseconds on; it is still there until the event comes.
    #[test]
    fn destroy_object_marks_the_object_and_queues_its_event_the_delay_on() {
        let (mut w, area) = world();
        w.clock_mut().now = 10.0;
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
        for (o, ms) in [(c, 0), (p, 1500), (wp, 250)] {
            assert_eq!(destroy_object(&mut w, o, ms), []);
            let x = w.activity(o).expect("not destroyed before its event");
            assert!(x.destroy_pending);
            assert_eq!(destroys_queued(&w, o), 1);
            let due = due_at(&w, o).unwrap();
            assert_eq!(due, w.world_ms() + i64::from(ms));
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
        assert_eq!(due_at(&w, p), Some(w.world_ms() + 3000));
    }

    /// An item of `holder`, in its backpack, or worn in the main hand where `worn`.
    fn held_item(w: &mut World, holder: u32, worn: bool) -> u32 {
        let area = w.place(holder).unwrap().area;
        let item = w.add(ObjectType::Item, "gem", "gem", area, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate::default());
        data.owner = holder;
        w.insert_part(item, data);
        let held = w.holdings_mut(holder).unwrap();
        if worn {
            held.equipped.insert(crate::game::items::SLOT_MAIN, item);
        } else {
            held.inventory.push(item);
        }
        item
    }

    /// A chest holding one item in its backpack.
    fn chest_with_item(w: &mut World, area: u32) -> (u32, u32) {
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        (chest, held_item(w, chest, false))
    }

    /// Whether the chest still holds the item, by both ends: the chest's list and the item's owner.
    fn held(w: &World, chest: u32, item: u32) -> bool {
        let listed = w.holdings(chest).unwrap().inventory.contains(&item);
        let owned = w.item(item).unwrap().owner == chest;
        assert_eq!(listed, owned);
        listed
    }

    /// `CCItem::ForScript_DestroyObject` 0x00752C90, the slot 0x198 called at 0x00659A37 for an item: with a zero delay
    /// the item leaves its holder at once (0x00752CA7) and its destroy is queued (0x00752CBB); with a delay it stays
    /// held (the `JNZ` at 0x00752C9D) until its event.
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
            assert!(w.activity(item).unwrap().destroy_pending);
            assert_eq!(destroys_queued(&w, item), 1);
        }
    }

    /// 0x00752CA7 before 0x00752CBB: the item is removed before the base slot tests the pending flag (0x00696A60), so
    /// an item whose delayed destroy is pending still leaves its holder on a later call with no delay, and no second
    /// event is queued.
    #[test]
    fn destroy_object_takes_a_pending_item_from_its_holder_with_no_delay() {
        let (mut w, area) = world();
        let (chest, item) = chest_with_item(&mut w, area);
        destroy_object(&mut w, item, 3000);
        assert!(held(&w, chest, item));
        destroy_object(&mut w, item, 0);
        assert!(!held(&w, chest, item));
        assert_eq!(destroys_queued(&w, item), 1);
        assert_eq!(due_at(&w, item), Some(w.world_ms() + 3000));
    }

    /// `CCItem::ForScript_DestroyObject` 0x00752C90 destroys nothing itself: an item with no delay is out of its holder
    /// but there until its event 0xB is delivered (0x00752CBB into 0x00696A9B), and that event destroys only a
    /// destroyable one (`CCObject::EventHandler` 0x00698A50, +0x2BC): one not destroyable stays, out of its holder.
    #[test]
    fn destroy_object_destroys_an_item_only_by_its_event_and_only_if_destroyable() {
        let (mut w, area) = world();
        let (chest, item) = chest_with_item(&mut w, area);
        let (kept_chest, kept) = chest_with_item(&mut w, area);
        w.standing_mut(kept).unwrap().removal.destroyable = false;
        destroy_object(&mut w, item, 0);
        destroy_object(&mut w, kept, 0);
        assert!(w.get(item).is_some(), "still there until its event");
        w.destroy_due();
        assert!(w.get(item).is_none());
        assert!(!w.holdings(chest).unwrap().inventory.contains(&item));
        w.get(kept).expect("not destroyable: kept");
        assert_eq!(w.item(kept).unwrap().owner, OBJECT_INVALID);
        assert!(!w.holdings(kept_chest).unwrap().inventory.contains(&kept));
    }

    /// `CCItem::ForScript_DestroyObject` 0x00752C90 with 0: a worn item is taken off its wearer at once (the holder's
    /// `Remove` through `ForScript_RemoveItem(item, -1)`, CALL 0x00752CA7) and is there, its destroy pending, until its
    /// event.
    #[test]
    fn destroy_object_takes_a_worn_item_off_its_wearer_with_no_delay() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let item = held_item(&mut w, c, true);
        destroy_object(&mut w, item, 0);
        assert!(w.holdings(c).unwrap().equipped.is_empty(), "00752ca7: off its wearer");
        w.get(item).expect("not destroyed before its event");
        assert_eq!(w.item(item).unwrap().owner, OBJECT_INVALID);
        assert!(w.activity(item).unwrap().destroy_pending);
        assert_eq!(destroys_queued(&w, item), 1);
    }

    /// `ForScript_RemoveItem` (0x00762100) removes nothing for an item no location holds (0x007621B6), and 0x00752CBB
    /// runs all the same: a loose item's destroy is queued due now, and its event destroys it.
    #[test]
    fn destroy_object_queues_the_destroy_of_an_item_with_no_holder() {
        let (mut w, area) = world();
        w.clock_mut().now = 4.0;
        let item = w.add(ObjectType::Item, "gem", "gem", area, Vec3::ZERO);
        w.insert_part(item, ItemData::of(&ItemTemplate::default()));
        destroy_object(&mut w, item, 0);
        assert!(w.activity(item).expect("there until its event").destroy_pending);
        assert_eq!(destroys_queued(&w, item), 1);
        assert_eq!(due_at(&w, item), Some(crate::test_support::ms_at(&w, 4.0)));
        w.destroy_due();
        assert!(w.get(item).is_none());
    }

    /// `CCItem::EventHandler` (0x00753B10) calls the slot 0x198 with 0 for the last of a stack (CALL EDX at
    /// 0x00753B6C): the event 0xB that 0x00752CBB queues is due at once, and `AIMaster::UpdateState` (0x0064AE30)
    /// delivers while an event is pending, so the same drain that delivers the event 0x10 takes the item out of its
    /// holder and destroys it.
    #[test]
    fn destroy_queued_by_an_items_last_use_is_delivered_in_the_same_drain() {
        let (mut w, area) = world();
        let (chest, item) = chest_with_item(&mut w, area);
        w.item_mut(item).unwrap().stack = 1;
        let now = w.world_ms();
        assert!(w.restore_plain_event(0x10, item, item, now));
        // The whole drain: what it hands on (the chest's INVENTORY_REMOVED) is the holder's, not this rule's, and the
        // event 0xB stands behind it in the queue.
        while w.next_due().is_some() {}
        assert!(w.get(item).is_none(), "its event 0xB came in the same drain");
        assert!(!w.holdings(chest).unwrap().inventory.contains(&item));
    }

    /// 0x00659A26: `GetObjectById` answers null for an area, the module and the party: no flag, no event; and an id not
    /// found changes nothing (0x00659A39), the call succeeding with nothing pushed.
    #[test]
    fn destroy_object_leaves_an_area_the_module_the_party_and_an_id_not_there_alone() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for o in not_found_by_id(&mut w, area) {
            destroy_object(&mut w, o, 0);
            assert!(!w.activity(o).unwrap().destroy_pending, "{o}");
            assert_eq!(destroys_queued(&w, o), 0, "{o}");
        }
        let before = w.pending_events().len();
        assert_eq!(destroy_object(&mut w, c + 1000, 0), []);
        assert_eq!(w.pending_events().len(), before);
        assert!(!w.activity(c).unwrap().destroy_pending);
    }

    /// 0x006599ED, 0x00659A0C: the object popped first, then the delay, nothing pushed, the stack below left alone;
    /// with the delay on top the object's pop fails and the call with it (0x006599F6).
    #[test]
    fn destroy_object_pops_the_object_then_the_delay_and_pushes_nothing() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert!(over(&mut w, DESTROY_OBJECT, 2, &[I(0), O(p)]).is_none());
        assert!(!w.activity(p).unwrap().destroy_pending);
        assert_eq!(
            over(&mut w, DESTROY_OBJECT, 2, &[O(p), I(2000)]),
            Some(vec![I(BENEATH)])
        );
        assert_eq!(due_at(&w, p), Some(w.world_ms() + 2000));
    }

    /// IsDestroyable: CCObject's constructor leaves +0x2BC at 1 (0x00659A83), so a creature, a placeable or a waypoint
    /// never set answers 1; `GetObjectById` answers null for an area, the module and the party, and an id not found
    /// answers 0 (0x00659A78, 0x00659A81).
    #[test]
    fn is_destroyable_0x00659a50_is_1_by_default_and_0_for_what_get_object_by_id_does_not_find() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
        for o in [c, p, wp] {
            assert_eq!(is_destroyable(&mut w, o), [I(1)], "{o}");
        }
        for o in not_found_by_id(&mut w, area).into_iter().chain([c + 1000]) {
            assert_eq!(is_destroyable(&mut w, o), [I(0)], "{o}");
        }
    }

    /// 0x00659A5B, 0x00659A93: one object popped and one int pushed, the stack below left alone; with an int on top the
    /// object's pop fails and the call with it (0x00659A64).
    #[test]
    fn is_destroyable_0x00659a50_pops_one_object_and_pushes_one_int() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert_eq!(over(&mut w, IS_DESTROYABLE, 1, &[O(p)]), Some(vec![I(BENEATH), I(1)]));
        assert!(over(&mut w, IS_DESTROYABLE, 1, &[I(3)]).is_none());
    }

    /// SetDestroyable stores whether the int is not 0 (`CMP 0; SETNZ` at 0x00659AF8..0x00659AFD, the store at
    /// 0x00659B00) into a creature's or a placeable's +0x2BC, nothing pushed; IsDestroyable reads the byte
    /// zero-extended (0x00659A8F): FALSE 0, TRUE again over it 1, any non-zero 1.
    #[test]
    fn set_destroyable_0x00659ab0_stores_whether_the_int_is_not_0() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p] {
            for v in [0, 1, 0, 7, 0, -1, 0, i32::MIN] {
                assert_eq!(set_destroyable(&mut w, o, v), []);
                assert_eq!(is_destroyable(&mut w, o), [I((v != 0).into())], "{o} {v}");
            }
        }
    }

    /// The destroy event (0x00698A50) reads +0x2BC as it arrives, not when DestroyObject queues it: an object made
    /// indestructible survives DestroyObject, and one set TRUE again in between goes.
    #[test]
    fn set_destroyable_0x00659ab0_is_read_when_the_destroy_event_arrives() {
        let (mut w, area) = world();
        let kept = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let gone = w.add(ObjectType::Placeable, "q", "q", area, Vec3::ZERO);
        for o in [kept, gone] {
            set_destroyable(&mut w, o, 0);
            destroy_object(&mut w, o, 0);
        }
        set_destroyable(&mut w, gone, 1);
        w.destroy_due();
        assert!(w.get(kept).is_some());
        assert!(w.get(gone).is_none());
    }

    /// 0x00659AF6 to 0x00659B06: `GetObjectById` answers null for an area, the module and the party, and an id not
    /// found is none: nothing stored, no error, nothing pushed.
    #[test]
    fn set_destroyable_0x00659ab0_leaves_an_area_the_module_the_party_and_an_id_not_there_alone() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for o in not_found_by_id(&mut w, area) {
            assert_eq!(set_destroyable(&mut w, o, 0), [], "{o}");
            assert!(w.standing(o).unwrap().removal.destroyable, "{o}");
        }
        assert_eq!(set_destroyable(&mut w, c + 1000, 0), []);
        assert_eq!(is_destroyable(&mut w, c), [I(1)]);
    }

    /// 0x00659ABD, 0x00659ADC: the object popped first, then the int, nothing pushed, the stack below left alone; with
    /// the int on top the object's pop fails and the call with it (0x00659AC4).
    #[test]
    fn set_destroyable_0x00659ab0_pops_the_object_then_the_int() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert!(over(&mut w, SET_DESTROYABLE, 2, &[I(0), O(p)]).is_none());
        assert_eq!(is_destroyable(&mut w, p), [I(1)]);
        assert_eq!(over(&mut w, SET_DESTROYABLE, 2, &[O(p), I(0)]), Some(vec![I(BENEATH)]));
        assert_eq!(is_destroyable(&mut w, p), [I(0)]);
    }
}
