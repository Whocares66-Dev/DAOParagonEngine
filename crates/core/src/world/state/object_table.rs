//! `WorldDatabase` with its `IdPool`s and `CGameObjectArray`: an object made, found by its id, given another id,
//! destroyed.

use crate::math::Vec3;
use crate::rendering::model_lod_level::LOD_CLASS_CONSTRUCTED;
use crate::rendering::model_lod_level::NO_MODEL_LEVEL;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::Object;
use crate::world::state::object::ObjectType;
use crate::world::state::script_variables::Locals;
use std::collections::HashMap;
use std::collections::VecDeque;

impl World {
    /// Adds an object and returns its id. Ids start at 2: the compiler's `OBJECT_SELF` and
    /// `OBJECT_INVALID` constants are 0 and 1 (NWN's).
    pub fn add(&mut self, kind: ObjectType, tag: &str, resref: &str, area: u32, position: Vec3) -> u32 {
        self.add_as(None, kind, tag, resref, area, position)
    }

    /// Adds an object under the id a save kept for it (issue #20), else the next free one (`WorldDatabase::AddObject` 0x004D6760,
    /// `AddObjectWithId` 0x004D6610: [`area_index::WorldIds::take`]): the pool's cursor moves up to a saved id, so what is made
    /// later never takes it.
    pub fn add_as(
        &mut self,
        wanted: Option<u32>,
        kind: ObjectType,
        tag: &str,
        resref: &str,
        area: u32,
        position: Vec3,
    ) -> u32 {
        let objects = &self.objects;
        let Some(id) = self.ids.take(wanted, |i| objects.contains_key(&i)) else {
            return OBJECT_INVALID;
        };
        let list = if kind == ObjectType::Area {
            self.list_named(resref)
                .or_else(|| self.list_named(tag))
                .unwrap_or_default()
        } else {
            String::new()
        };
        self.objects.insert(
            id,
            Object {
                id,
                kind,
                tag: tag.to_owned(),
                resref: resref.to_owned(),
                area,
                position,
                orientation: Vec3::new(0.0, 1.0, 0.0),
                rotation: crate::math::Quat::IDENTITY,
                active: true,
                deactivating: false,
                sub_actions: Default::default(),
                list,
                script: String::new(),
                locals: Locals::default(),
                commands: VecDeque::new(),
                current: None,
                previous: None,
                command_result: 0,
                appearance: 0,
                lod_class: LOD_CLASS_CONSTRUCTED,
                unavailable_levels: 0,
                saved_unavailable_levels: 0,
                saved_model_level: NO_MODEL_LEVEL,
                scene: Default::default(),
                state: HashMap::new(),
                roam: None,
                roam_radius: 0.0,
                gore: 0.0,
                fade_scale: 1.0,
                shown_in_room: false,
                shown_automatic: true,
                highlighted: false,
                progress: Default::default(),
                interaction_radius: 0.0,
                abilities: Default::default(),
                effects: Default::default(),
                timer: Default::default(),
                disabled_events: Default::default(),
                current_event: None,
                properties: crate::world::properties::set::CreatureProperties::new(self.property_definitions.clone()),
                strings: HashMap::new(),
                destroy_pending: false,
                creature: Default::default(),
                item: None,
                equipped: Default::default(),
                weapon_sets: Default::default(),
                inventory: Vec::new(),
                recipes: Vec::new(),
                projectile: None,
                store: (kind == ObjectType::Store).then(Default::default),
                aoe: (kind == ObjectType::AreaOfEffect).then(Default::default),
                placeable: (kind == ObjectType::Placeable).then(Default::default),
            },
        );
        if kind.is_object() {
            self.visible_order.push(id);
        }
        // Registered under its tag as it is made (`CGameObjectArray::AddObject`), and in the lists of the area it is made in.
        self.register(id);
        self.join_lists(id, area);
        if kind == ObjectType::Placeable
            && let Some(p) = self.objects.get_mut(&id)
        {
            crate::world::objects::placeables::init_fields(&mut p.state);
        }
        // `AIMaster::SetAILevel(this, 0)` as each is made (`CCPlaceable::InitFields` at 0x0074EF7A, `CCTrigger::CCTrigger` at
        // 0x0079B20B, `CCAreaOfEffectObject::CCAreaOfEffectObject` at 0x007E6085): on list 0 from now, behind those listed
        // before it (`LevelList::AddUnique` 0x0064B2B0).
        if matches!(
            kind,
            ObjectType::Placeable | ObjectType::Trigger | ObjectType::AreaOfEffect
        ) {
            self.slice.move_level(id, -1, 0);
        }
        // A creature entering an area is placed (SetLocation 0x00696F90 runs UpdateAILevel), and is in its area's scene at once
        // (a controller made with it joins the scene's list then, not at the next frame's rebuild).
        if kind == ObjectType::Creature {
            self.scene_creatures.join(area, id);
            crate::ai::ai_level::update_ai_level(self, id);
        }
        id
    }

    /// An object as `CClientExoApp::GetObjectById` (0x005D5BE0) finds it: none for an id naming no object (0x005D5C03,
    /// 0x005D5C0A) and for the module, an area, the party, a world map or a pin (`ObjectType::is_object`).
    pub fn object(&self, id: u32) -> Option<&Object> {
        self.get(id).filter(|o| o.kind.is_object())
    }

    /// [`World::object`], to change it.
    pub fn object_mut(&mut self, id: u32) -> Option<&mut Object> {
        self.get_mut(id).filter(|o| o.kind.is_object())
    }

    /// An object given another id, as a load puts the hero and the party under the ids the save
    /// kept; the world's references to it follow. Meant for a world just made, before anything
    /// holds its old id.
    pub fn rekey(&mut self, old: u32, new: u32) {
        if old == new || new <= 1 || self.objects.contains_key(&new) {
            return;
        }
        let Some(mut o) = self.objects.remove(&old) else {
            return;
        };
        o.id = new;
        self.objects.insert(new, o);
        self.ids.reserve(new);
        self.slice.rekey(old, new);
        self.tag_index.rekey(old, new);
        self.rekey_in_area(old, new);
        for slot in [&mut self.hero, &mut self.module, &mut self.party] {
            if *slot == old {
                *slot = new;
            }
        }
        let p = &mut self.party_state;
        p.membership.rekey(old, new);
        p.selection.rekey(old, new);
        if p.leader == old {
            p.leader = new;
        }
    }

    /// Puts the first id pool's cursor to the save's, where the game numbered its last object (`IdPool::Load` 0x004D5CD0).
    pub fn number_from(&mut self, id: u32) {
        self.ids.load(0, id.saturating_sub(1));
    }

    /// The id pools' cursors as a save writes them (`WorldDatabase::WriteToSave` 0x004D5AD0), pools 0 to 2.
    pub fn id_cursors(&self) -> [u32; 3] {
        self.ids.cursors()
    }

    /// The save's id pool list (`WorldDatabase::WriteToSave` 0x004D5AD0): three entries, each a pool's number and its
    /// cursor, in the exe's order: pool 1, pool 0, pool 2.
    pub fn world_database_write_to_save(&self) -> [(u32, u32); 3] {
        self.ids.write_to_save()
    }

    /// A save's id pool put back (`WorldDatabase::ReadFromSave` 0x004D5D00).
    pub fn load_id_pool(&mut self, pool: u32, cursor: u32) {
        self.ids.load(pool, cursor);
    }

    /// Every object's id, in ascending order: the objects are kept in an ordered map, so every pass over them takes the
    /// same order each run.
    pub fn ids(&self) -> Vec<u32> {
        self.objects.keys().copied().collect()
    }

    pub fn get(&self, id: u32) -> Option<&Object> {
        self.objects.get(&id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Object> {
        self.objects.get_mut(&id)
    }

    /// An area's objects let go (the party left it; the host wrote them to the save tree first): destroyed with what they
    /// hold. The queue is left alone, as the engine's is (lib-agent-2): AIMaster's one global queue (app+0x1AC) is
    /// neither purged nor saved by an area swap (0x00683C80 writes no events); an event is delivered by target id,
    /// and ProcessEvent (0x0064A8C0) frees it silently when no object answers (0x0064A9B5, `dispatch`). So one not
    /// yet due reaches the object rebuilt under the same id, and one that falls due while the object is absent is
    /// dropped. A creator is never resolved, only passed through. The perception lists keep the dead ids until the
    /// perceiver's next update drops them by lookup (perception.rs). What the host keeps by object id (the
    /// not-yet-delivered CREATURE_SPAWN_DEAD, path blockers, the additive animations, the walkers' motion) is
    /// dropped here, and the melee rings: released as the attacker's command ends (0x006A3610, 0x007CC060). A destroyed creature's
    /// command ends before it goes: `CCCreature::~CCCreature` (0x006BAFE0) and event 0xB's handler (`CCObject::EventHandler`
    /// 0x00698A50, slot 0xFC) both run `CCCreature::RemoveFromArea` (0x006B6E60), which calls `ClearAllCommands(1, 0)`
    /// (0x0073C930), whose `ClearCurrentCommand` (0x0073C730) ends the current command through `Commands::End`: `EndShared`
    /// (0x00746900, at 0x00746A65) releases the claim on the target's rings. So the claims go with the attacker, here at once (a claim by
    /// a missing id would otherwise mark a place taken, `MeleeRing::MarkPerceivedBody` 0x007CC870).
    pub fn unload(&mut self, ids: &[u32]) {
        let gone: std::collections::HashSet<u32> = ids.iter().copied().collect();
        for id in ids {
            self.destroy(*id);
        }
        self.spawn_dead_pending.retain(|o| !gone.contains(o));
        self.release_shown.retain(|(o, _, _)| !gone.contains(o));
        self.path_blockers.retain(|k, v| !gone.contains(k) && !gone.contains(v));
        self.additive_animations.retain(|(o, ..)| !gone.contains(o));
        self.party_state.motion.retain(|o, _| !gone.contains(o));
        self.party_state.membership.forget_unloaded(&gone);
        for id in ids {
            self.melee.forget(*id);
        }
    }

    /// Removes an object, and says so in `destroyed`. An item leaves whoever holds it (items.rs);
    /// the items an object holds go with it.
    pub fn destroy(&mut self, id: u32) -> Option<Object> {
        // A creature destroyed in an area is taken out of it first (`~CCCreature` 0x006BAFE0 calls `RemoveFromArea` 0x006B6E60 where
        // `CCObject::GetArea` 0x00695CD0 finds one): its regions left with EXIT to each (0x006AE100 with an empty
        // set, aoe.rs), its areas of effect removed from the area, its commands cleared.
        let creature = self.objects.get(&id).is_some_and(|o| o.kind == ObjectType::Creature);
        // Before that it leaves the party (`CCParty::Remove` and `RemoveFromPartyPool` forced, 0x006BB120 and 0x006BB131).
        if creature {
            crate::game::party::membership::remove_destroyed(self, id);
        }
        let in_area = creature
            && self
                .objects
                .get(&id)
                .is_some_and(|o| self.objects.get(&o.area).is_some_and(|a| a.kind == ObjectType::Area));
        if in_area {
            crate::game::commands::script_commands::remove_from_area(
                &mut crate::scripting::commands::Functions::new(self),
                id,
            ); // CALL 0x006BB143
        }
        if creature {
            // Off the corpses waiting to decay (`VectorRemoveValue` on 0x00C3552C, 0x006BB15D), the list's only remover
            // besides the decay's own end.
            self.decay.forget(id);
            // Off its AI level's list (`AIMaster::ClearAILevel` 0x0064B240, CALL 0x006BB20F, with the AI master app+0x1AC).
            crate::ai::ai_level::clear_ai_level(self, id);
        }
        // An item's destructor (`CCItem::~CCItem` 0x00755F60) clears its AI level too (`AIMaster::ClearAILevel` 0x0064B240,
        // CALL 0x0075607A): an item holds none (-1) unless a script gave it one (`ForScript_SetAILevel` 0x0064B480), and
        // then it leaves that level's list as it is destroyed. Its other steps leave nothing here: the tag index entry it
        // drops (0x00600270) is `tagged`'s filter over the objects there are, its `RemoveFromArea` (0x00697060, where its
        // possessor has an area, `CCItem::GetArea` 0x00753030) takes it off lists the object's removal below ends, and its
        // animation's release (0x00752B80) is the host's.
        // So do a placeable's, a trigger's and an area of effect's (`AIMaster::ClearAILevel` called by `CCPlaceable`'s
        // 0x00751160, `CCTrigger`'s 0x0079ADD0 and `CCAreaOfEffectObject`'s 0x007E5770): off list 0, or the list a script
        // moved it to.
        if self.objects.get(&id).is_some_and(|o| {
            matches!(
                o.kind,
                ObjectType::Item | ObjectType::Placeable | ObjectType::Trigger | ObjectType::AreaOfEffect
            )
        }) {
            crate::ai::ai_level::clear_ai_level(self, id);
        }
        // An object's destructor ends all its effects with the script events off (the effects holder's 0x007A16F0, called
        // from the object destructors at 0x0069A297 and 0x0068AADF: each valid effect through EndEffect 0x007A0A90): no
        // REMOVE_EFFECT is raised, but a native type's remove handler runs. The area of effect an EFFECT_TYPE_AOE effect
        // made (0x007A0520) is asked to be destroyed. The other native handlers (visuals, movement rate, alpha) leave
        // nothing in this world once their holder is gone.
        let areas: Vec<u32> = self.objects.get(&id).map_or_else(Vec::new, |o| {
            o.effects
                .valid()
                .filter(|e| e.kind == crate::game::effects::TYPE_AOE)
                .filter_map(|e| e.script.objects.first().copied())
                .collect()
        });
        for aoe in areas {
            crate::game::combat::aoe::area_of_effect_effect_ended(self, aoe);
        }
        // A placeable's destructor takes it out of its area first (`~CCPlaceable` 0x00751160 -> `CCPlaceable::RemoveFromArea`
        // 0x00750A60): its patch lifted from the grid.
        if self.objects.get(&id).is_some_and(|o| o.kind == ObjectType::Placeable) {
            self.apply_current_walk_patch(id, crate::world::objects::walk_patch::PatchWrite::Lift);
        }
        // Out of the module's tag index and its area's lists (`~CCObject` 0x0069A140: 0x00600270, `RemoveFromArea`).
        self.unregister(id);
        self.forget_in_area(id);
        let o = self.objects.remove(&id)?;
        self.destroyed.push(id);
        // ~CCObject (0x0069A140) ends every bark the object owns or takes part in, its voice's fade cut (`Clear(id, 0, 1)`).
        let clear = crate::conversation::ambient::BarkClear::of(id, true);
        if !self.bark_clears.contains(&clear) {
            self.bark_clears.push(clear);
        }
        // Its floaties go with it (`RemoveFloatiesOfOwner` 0x0063DD70, the floaty layer's `markers` for an object gone), and its
        // visual effects are stopped gracefully (`RemoveEffectsOfObject(id, true)` 0x0079EC20, ~CCObject's at 0x0069A440). A
        // creature's are destroyed at once before that (`~CCCreature` passes false, `PUSH EBX` at 0x006BB373, CALL 0x006BB37C).
        self.vfx_removals.push((id, o.kind != ObjectType::Creature));
        // A creature that has a sound set (+0x980, its name's length, tested at 0x006BB3CD) lets its project go
        // (`SoundManager::UnloadProject` 0x005B8630, CALL 0x006BB3E4).
        if o.kind == ObjectType::Creature
            && let Some(set) = o
                .strings
                .get(crate::world::creature::set_sound_set::SOUND_SET)
                .filter(|s| !s.is_empty())
        {
            self.sound_set_unloads.push((self.sound_set_loads.len(), set.clone()));
        }
        self.visible_order.retain(|&v| v != id);
        // ~CCObject (0x0069A140): each object attached to it (the +0x108 list, an area of effect an effect of another made)
        // has its link to its owner (+0x118) set to -1; it is taken off its own owner's list, which is derived from the
        // links here (`carry_attached`) and so needs no step.
        for x in self.objects.values_mut() {
            if let Some(a) = x.aoe.as_mut().filter(|a| a.owner == id) {
                a.owner = OBJECT_INVALID;
            }
        }
        // An area of effect gone leaves no creature listed in it (the engine's creature drops the id at its next
        // crossing, GetObjectById answering none).
        if o.kind == ObjectType::AreaOfEffect {
            for c in self.objects.values_mut() {
                c.creature.regions.retain(|&a| a != id);
            }
        }
        if let Some(item) = &o.item {
            crate::game::items::release(self, id, &o.tag, item);
        }
        // An item's destructor (CCItem 0x00755F60) deletes each rune in its slots (+0x4BC) with it.
        let runes = o
            .item
            .iter()
            .flat_map(|i| i.runes.iter().copied())
            .filter(|&r| r != crate::scripting::value::OBJECT_INVALID);
        let held: Vec<u32> = o
            .equipped
            .values()
            .chain(o.weapon_sets.values())
            .chain(&o.inventory)
            .copied()
            .chain(runes)
            .collect();
        for item in held {
            self.destroy(item);
        }
        // A creature's destructor (0x006BAFE0) destroys its body bag (+0x790) with it only while the bag is still a body bag
        // (+0x600 != 0, 0x006BB17F; JZ 0x006BB185 skips it): the decay's `InitBodyBagFromCreature` (0x007526F0) clears that
        // flag, so a decayed corpse's bag stays, its link (+0x664) left as it was.
        if o.kind == ObjectType::Creature
            && let Some(&bag) = o.state.get("body_bag")
            && self.get(bag as u32).is_some_and(|b| {
                b.kind == ObjectType::Placeable
                    && b.state
                        .get(crate::world::objects::placeables::IS_BODY_BAG)
                        .is_some_and(|&f| f != 0)
            })
        {
            self.destroy(bag as u32);
        }
        Some(o)
    }
}

#[cfg(test)]
mod id_pool_tests {
    use super::*;

    /// Fixture: the saved last ids of the three pools, each in its own range (0x004D5CD0 keeps one only within it).
    const FIXTURE_CURSORS: [u32; 3] = [9_000, 0x4000_0100, 0x8000_0200];
    /// Fixture: a pool number past the three.
    const FIXTURE_NO_POOL: u32 = 3;

    /// `WorldDatabase::ReadFromSave` (0x004D5D00) puts each saved pool back into the pool its number picks, 0, 1 or 2
    /// (0x004D5D88, 0x004D5D91, 0x004D5DA0), so the ids made after a load go on from all three cursors.
    #[test]
    fn world_database_read_from_save_loads_all_three_pools() {
        let mut w = World::default();
        for (pool, cursor) in FIXTURE_CURSORS.into_iter().enumerate() {
            w.load_id_pool(pool as u32, cursor);
        }
        assert_eq!(w.id_cursors(), FIXTURE_CURSORS);
        w.load_id_pool(FIXTURE_NO_POOL, FIXTURE_CURSORS[0]);
        assert_eq!(w.id_cursors(), FIXTURE_CURSORS, "another pool number is ignored");
    }

    /// `WorldDatabase::WriteToSave` (0x004D5AD0) writes the world's three pools as pool 1, pool 0, pool 2, each with its own
    /// cursor, and `ReadFromSave` (0x004D5D00) puts that list back into another world's pools.
    #[test]
    fn world_database_write_to_save_0x004d5ad0_writes_the_worlds_pools_for_a_load() {
        let mut w = World::default();
        for (pool, cursor) in FIXTURE_CURSORS.into_iter().enumerate() {
            w.load_id_pool(pool as u32, cursor);
        }
        let written = w.world_database_write_to_save();
        assert_eq!(
            written,
            [
                (1, FIXTURE_CURSORS[1]),
                (0, FIXTURE_CURSORS[0]),
                (2, FIXTURE_CURSORS[2])
            ]
        );
        let mut back = World::default();
        for (pool, cursor) in written {
            back.load_id_pool(pool, cursor);
        }
        assert_eq!(back.id_cursors(), FIXTURE_CURSORS);
    }

    /// `WorldDatabase::AddObject` (0x004D6760) returns the id it gave (MOV EAX, EDI at 0x004D6694) and the object is stored
    /// under it, an asked -1 taking the next free id like none asked.
    #[test]
    fn world_database_add_object_0x004d6760_stores_the_object_under_the_id_returned() {
        let mut w = World::default();
        let asked = w.add_as(Some(700), ObjectType::Waypoint, "a", "a", 0, Vec3::ZERO);
        assert_eq!(asked, 700);
        assert_eq!(w.get(asked).map(|o| o.id), Some(700));
        let unasked = w.add_as(Some(OBJECT_INVALID), ObjectType::Waypoint, "b", "b", 0, Vec3::ZERO);
        assert_eq!(unasked, 701);
        assert_eq!(w.get(unasked).map(|o| o.tag.as_str()), Some("b"));
        assert!(w.get(OBJECT_INVALID).is_none());
    }

    /// TakeId refused at 0x004D6660, then TakeNextId (0x004D6669) and the map insert (0x004D668F) under EDI: an asked id the
    /// world already holds leaves its object alone, and the new one is stored under its pool's next id, which is returned.
    #[test]
    fn world_database_add_object_with_id_0x004d6610_a_held_id_stores_the_new_object_under_the_next() {
        let mut w = World::default();
        let first = w.add_as(Some(700), ObjectType::Waypoint, "a", "a", 0, Vec3::ZERO);
        let second = w.add_as(Some(700), ObjectType::Waypoint, "b", "b", 0, Vec3::ZERO);
        assert_eq!((first, second), (700, 701));
        assert_eq!(w.get(700).map(|o| o.tag.as_str()), Some("a"));
        assert_eq!(w.get(701).map(|o| (o.id, o.tag.as_str())), Some((701, "b")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `CClientExoApp::GetObjectById` (0x005D5BE0): an id naming a `CCObject` gives that object, its slot +0x18 cast
    /// (0x005D5C11) answering itself.
    #[test]
    fn get_object_by_id_0x005d5be0_gives_a_ccobject() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        for kind in [
            ObjectType::Creature,
            ObjectType::Placeable,
            ObjectType::Item,
            ObjectType::Trigger,
            ObjectType::Waypoint,
            ObjectType::Store,
            ObjectType::Sound,
            ObjectType::Projectile,
            ObjectType::AreaOfEffect,
        ] {
            let id = w.add(kind, "o", "o", area, Vec3::ZERO);
            assert_eq!(w.object(id).map(|o| o.kind), Some(kind), "{kind:?}");
            assert!(w.object_mut(id).is_some(), "{kind:?}");
        }
    }

    /// `CClientExoApp::GetObjectById` (0x005D5BE0): the module, an area, the party, a world map and a pin are found by the
    /// array but are no `CCObject`; their slot +0x18 cast (0x005D5C11) answers null, so none.
    #[test]
    fn get_object_by_id_0x005d5be0_gives_none_for_what_is_no_ccobject() {
        let mut w = World::default();
        let module = w.module();
        let area = w.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let party = w.party();
        let map = w.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = w.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for id in [module, area, party, map, pin] {
            assert!(w.get(id).is_some(), "{id:#x}: in the array");
            assert!(w.object(id).is_none(), "{id:#x}");
            assert!(w.object_mut(id).is_none(), "{id:#x}");
        }
    }

    /// `CClientExoApp::GetObjectById` (0x005D5BE0, `JNZ` at 0x005D5C03, `JZ` at 0x005D5C0A): an id naming no object,
    /// OBJECT_INVALID or one never given, gives none.
    #[test]
    fn get_object_by_id_0x005d5be0_gives_none_for_an_id_naming_no_object() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for id in [OBJECT_INVALID, c + 1000] {
            assert!(w.object(id).is_none(), "{id:#x}");
            assert!(w.object_mut(id).is_none(), "{id:#x}");
        }
    }

    /// An item object with its item data, held by `owner` (OBJECT_INVALID for none).
    fn cc_item(w: &mut World, tag: &str, owner: u32) -> u32 {
        let id = w.add(ObjectType::Item, tag, "", OBJECT_INVALID, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate::default());
        data.owner = owner;
        w.get_mut(id).unwrap().item = Some(data);
        id
    }

    fn set_runes(w: &mut World, item: u32, runes: Vec<u32>) {
        w.get_mut(item).unwrap().item.as_mut().unwrap().runes = runes;
    }

    /// `~CCItem` 0x00755F60: `AIMaster::ClearAILevel` (CALL 0x0075607A) takes an item a script gave a level off that
    /// level's list, the others keeping their order.
    #[test]
    fn cc_item_destructor_0x00755f60_takes_the_item_off_its_ai_level_list() {
        let mut w = World::default();
        let ids: Vec<u32> = (0..3)
            .map(|i| cc_item(&mut w, &format!("i{i}"), OBJECT_INVALID))
            .collect();
        for &id in &ids {
            crate::ai::ai_level::set_ai_level(&mut w, id, 2);
        }
        assert_eq!(w.slice.list(2), ids.as_slice(), "fixture: listed");
        w.destroy(ids[1]);
        assert_eq!(w.slice.list(2), &[ids[0], ids[2]]);
    }

    /// `~CCItem` 0x00755F60: an item holding no level (-1) changes no list (`ClearAILevel` 0x0064B240 does nothing for a
    /// level outside 0 to 4, 0x0064B24D).
    #[test]
    fn cc_item_destructor_0x00755f60_an_unlevelled_item_changes_no_list() {
        let mut w = World::default();
        let listed = cc_item(&mut w, "listed", OBJECT_INVALID);
        crate::ai::ai_level::set_ai_level(&mut w, listed, 0);
        let lists: Vec<Vec<u32>> = (0..5).map(|l| w.slice.list(l).to_vec()).collect();
        let plain = cc_item(&mut w, "plain", OBJECT_INVALID);
        w.destroy(plain);
        let after: Vec<Vec<u32>> = (0..5).map(|l| w.slice.list(l).to_vec()).collect();
        assert_eq!(after, lists);
    }

    /// `~CCItem` 0x00755F60: each rune in the item's slots (+0x4BC) is destroyed with it, in slot order (the loop
    /// 0x00756016 to 0x00756059).
    #[test]
    fn cc_item_destructor_0x00755f60_destroys_its_runes_in_slot_order() {
        let mut w = World::default();
        let sword = cc_item(&mut w, "sword", OBJECT_INVALID);
        let (a, b) = (
            cc_item(&mut w, "a", OBJECT_INVALID),
            cc_item(&mut w, "b", OBJECT_INVALID),
        );
        set_runes(&mut w, sword, vec![b, a]);
        w.destroyed.clear();
        w.destroy(sword);
        assert!(w.get(a).is_none() && w.get(b).is_none());
        let at = |id: u32| w.destroyed.iter().position(|&d| d == id).unwrap();
        assert!(at(b) < at(a));
    }

    /// `~CCItem` 0x00755F60: a rune slot holding -1 is skipped (`CMP EAX,-1 / JZ` at 0x00756035), the runes after it still
    /// destroyed.
    #[test]
    fn cc_item_destructor_0x00755f60_skips_an_empty_rune_slot() {
        let mut w = World::default();
        let sword = cc_item(&mut w, "sword", OBJECT_INVALID);
        let rune = cc_item(&mut w, "rune", OBJECT_INVALID);
        let other = cc_item(&mut w, "other", OBJECT_INVALID);
        set_runes(&mut w, sword, vec![OBJECT_INVALID, rune]);
        w.destroyed.clear();
        w.destroy(sword);
        assert!(w.get(rune).is_none());
        assert!(w.get(other).is_some());
        let mut gone = w.destroyed.clone();
        gone.sort_unstable();
        let mut want = vec![sword, rune];
        want.sort_unstable();
        assert_eq!(gone, want);
    }

    /// `~CCItem` 0x00755F60: a rune id naming no object is skipped (`GetItemById` null, `TEST EAX,EAX / JZ` at 0x00756046).
    #[test]
    fn cc_item_destructor_0x00755f60_skips_a_rune_id_naming_nothing() {
        let mut w = World::default();
        let sword = cc_item(&mut w, "sword", OBJECT_INVALID);
        let gone = cc_item(&mut w, "gone", OBJECT_INVALID);
        let rune = cc_item(&mut w, "rune", OBJECT_INVALID);
        w.destroy(gone);
        set_runes(&mut w, sword, vec![gone, rune]);
        w.destroyed.clear();
        assert!(w.destroy(sword).is_some());
        assert!(w.get(rune).is_none());
        assert!(!w.destroyed.contains(&gone));
    }

    /// `~CCItem` 0x00755F60: the item leaves the module's tag index (0x00600270, CALL 0x00755FEB): its tag finds nothing.
    #[test]
    fn cc_item_destructor_0x00755f60_the_item_is_no_longer_found_by_tag() {
        let mut w = World::default();
        let item = cc_item(&mut w, "lonely_tag", OBJECT_INVALID);
        assert_eq!(w.by_tag("lonely_tag", 0), Some(item), "fixture: found");
        w.destroy(item);
        assert_eq!(w.by_tag("lonely_tag", 0), None);
    }

    /// `~CCItem` 0x00755F60: 0x00600270 removes the entry matching the item's id (0x00600332): the others of its tag stay
    /// found, in their order.
    #[test]
    fn cc_item_destructor_0x00755f60_other_objects_of_its_tag_stay_found() {
        let mut w = World::default();
        let ids: Vec<u32> = (0..3).map(|_| cc_item(&mut w, "same", OBJECT_INVALID)).collect();
        let before = w.tagged("same");
        w.destroy(ids[1]);
        let want: Vec<u32> = before.into_iter().filter(|&i| i != ids[1]).collect();
        assert_eq!(w.tagged("same"), want);
    }

    /// `~CCItem` 0x00755F60 ends in `~CCObject` (0x0069A140, CALL 0x00756251): the item is gone and reported destroyed.
    #[test]
    fn cc_item_destructor_0x00755f60_the_item_is_gone_and_reported() {
        let mut w = World::default();
        let item = cc_item(&mut w, "x", OBJECT_INVALID);
        w.destroyed.clear();
        assert!(w.destroy(item).is_some());
        assert!(w.get(item).is_none());
        assert_eq!(w.destroyed, [item]);
    }

    /// `~CCItem` 0x00755F60: a held item destroyed leaves its holder (the possessor link +0x4E8 `CCItem::GetArea`
    /// 0x00753030 reads): out of the inventory and out of its slot.
    #[test]
    fn cc_item_destructor_0x00755f60_a_held_item_leaves_its_holder() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, Vec3::ZERO);
        let packed = cc_item(&mut w, "packed", c);
        let worn = cc_item(&mut w, "worn", c);
        let kept = cc_item(&mut w, "kept", c);
        let o = w.get_mut(c).unwrap();
        o.inventory = vec![packed, kept];
        o.equipped.insert(crate::game::items::SLOT_MAIN, worn);
        w.destroy(packed);
        w.destroy(worn);
        let o = w.get(c).unwrap();
        assert_eq!(o.inventory, [kept]);
        assert!(!o.equipped.values().any(|&i| i == worn));
    }

    /// `CClientExoApp::GetGameObjectById` (0x005D5840): an id the world holds gives that object itself, the pointer
    /// `GetGameObject` (0x00A58190) stored at 0x00A581CA and the `AND` at 0x005D5869 keeps.
    #[test]
    fn get_game_object_by_id_0x005d5840_gives_the_object_the_id_names() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "a", OBJECT_INVALID, Vec3::new(1.0, 2.0, 3.0));
        let b = w.add(ObjectType::Placeable, "b", "b", OBJECT_INVALID, Vec3::ZERO);
        let found = w.get(a).expect("a creature the world holds");
        assert_eq!(
            (found.id, found.kind, found.tag.as_str()),
            (a, ObjectType::Creature, "a")
        );
        assert_eq!(found.position, Vec3::new(1.0, 2.0, 3.0));
        let found = w.get(b).expect("a placeable the world holds");
        assert_eq!(
            (found.id, found.kind, found.tag.as_str()),
            (b, ObjectType::Placeable, "b")
        );
    }

    /// 0x005D5840 does not cast through slot +0x18: the module, an area and the party are game objects and are found,
    /// where `GetObjectById` (0x005D5BE0, `World::object`) finds none of them.
    #[test]
    fn get_game_object_by_id_0x005d5840_finds_the_module_an_area_and_the_party() {
        let mut w = World::default();
        let module = w.add(ObjectType::Module, "m", "m", OBJECT_INVALID, Vec3::ZERO);
        let area = w.add(ObjectType::Area, "ar", "ar", module, Vec3::ZERO);
        let party = w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
        for (id, kind) in [
            (module, ObjectType::Module),
            (area, ObjectType::Area),
            (party, ObjectType::Party),
        ] {
            assert_eq!(w.get(id).map(|o| (o.id, o.kind)), Some((id, kind)), "{kind:?}");
            assert!(w.object(id).is_none(), "GetObjectById's cast leaves out {kind:?}");
        }
    }

    /// An id the world does not hold gives null: the out slot cleared (0x005D5850, 0x00A5819C) and the `FindObject` miss
    /// (`JZ` at 0x00A581B4) masked to 0 (0x005D585D..0x005D5869). OBJECT_INVALID and 0 name no object either.
    #[test]
    fn get_game_object_by_id_0x005d5840_gives_nothing_for_an_id_not_held() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "a", OBJECT_INVALID, Vec3::ZERO);
        assert!(w.get(a).is_some());
        for id in [0x0012_3456, OBJECT_INVALID, 0, a + 1000] {
            assert!(w.get(id).is_none(), "id {id:#x}");
        }
    }

    /// The lookup changes nothing: the object `FindObject` takes is handed back (`ReleaseObjectPtr` 0x004D68B0 at
    /// 0x00A581D8), so the same id is found again, the same object, and the world holds as many objects as before.
    #[test]
    fn get_game_object_by_id_0x005d5840_leaves_the_object_to_be_found_again() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "a", OBJECT_INVALID, Vec3::new(4.0, 5.0, 6.0));
        let count = w.objects.len();
        let first = w.get(a).map(|o| (o.id, o.kind, o.position));
        let second = w.get(a).map(|o| (o.id, o.kind, o.position));
        assert_eq!(first, Some((a, ObjectType::Creature, Vec3::new(4.0, 5.0, 6.0))));
        assert_eq!(first, second);
        assert_eq!(w.objects.len(), count);
    }

    /// `CClientExoApp::GetPlaceableById` (0x005D5B40) as its callers read it: the object `World::get` finds, kept only when
    /// its type byte is the placeable's (0x005D5B6F against 0x00B59400).
    fn placeable_by_id(w: &World, id: u32) -> Option<&Object> {
        w.get(id).filter(|o| o.kind == ObjectType::Placeable)
    }

    /// 0x005D5B40: an id naming a placeable gives that placeable itself (slot +0x24 at 0x005D5B7C, the `CCPlaceable` cast,
    /// answers the object). The type byte it compares, 10 (0x00B59400), is `OBJECT_TYPE_PLACEABLE`'s bit 1 << (10 - 1),
    /// as the module's 3 and an area's 4 are 4 and 8.
    #[test]
    fn get_placeable_by_id_0x005d5b40_gives_the_placeable_the_id_names() {
        assert_eq!(ObjectType::Placeable.bit(), 1 << (10 - 1));
        assert_eq!(ObjectType::Module.bit(), 1 << (3 - 1));
        assert_eq!(ObjectType::Area.bit(), 1 << (4 - 1));
        let mut w = World::default();
        let p = w.add(
            ObjectType::Placeable,
            "chest",
            "chest",
            OBJECT_INVALID,
            Vec3::new(1.0, 2.0, 3.0),
        );
        let found = placeable_by_id(&w, p).expect("a placeable the world holds");
        assert_eq!(
            (found.id, found.kind, found.tag.as_str()),
            (p, ObjectType::Placeable, "chest")
        );
        assert_eq!(found.position, Vec3::new(1.0, 2.0, 3.0));
    }

    /// 0x005D5B40: an id the world does not hold gives null (`GetGameObject` fails, `JNZ` at 0x005D5B63, EAX cleared at
    /// 0x005D5B82); OBJECT_INVALID and 0 too.
    #[test]
    fn get_placeable_by_id_0x005d5b40_gives_nothing_for_an_id_not_held() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "chest", "chest", OBJECT_INVALID, Vec3::ZERO);
        for id in [0x0012_3456, OBJECT_INVALID, 0, p + 1000] {
            assert!(placeable_by_id(&w, id).is_none(), "id {id:#x}");
        }
    }

    /// 0x005D5B40: any object whose type byte is not the placeable's gives null (the `JNZ` at 0x005D5B75): the module, an
    /// area and the party, which `GetGameObjectById` (0x005D5840) does find, as much as any `CCObject` of another kind.
    #[test]
    fn get_placeable_by_id_0x005d5b40_gives_nothing_for_another_kind() {
        let mut w = World::default();
        for kind in [
            ObjectType::Module,
            ObjectType::Area,
            ObjectType::Party,
            ObjectType::Store,
            ObjectType::Creature,
            ObjectType::Item,
            ObjectType::Trigger,
            ObjectType::Waypoint,
            ObjectType::Sound,
            ObjectType::Projectile,
            ObjectType::AreaOfEffect,
            ObjectType::Map,
            ObjectType::MapPatch,
        ] {
            let id = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            assert!(w.get(id).is_some(), "{kind:?} is a game object");
            assert!(placeable_by_id(&w, id).is_none(), "{kind:?} is no placeable");
        }
    }

    /// `CClientExoApp::GetItemById` (0x005D5870) as its callers read it: the object `World::get` finds, kept only when its
    /// type byte is the item's (0x005D589F against 0x00B593FD); the slot +0x14 cast (0x005D58AC) answers the object.
    fn item_by_id(w: &World, id: u32) -> Option<&Object> {
        w.get(id).filter(|o| o.kind == ObjectType::Item)
    }

    /// An item as the template path makes it (`CreateFromTemplate`, items/inventory.rs): of type item, with its values.
    fn add_item(w: &mut World, tag: &str, owner: u32) -> u32 {
        let id = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate::default());
        data.owner = owner;
        w.get_mut(id).unwrap().item = Some(data);
        id
    }

    /// 0x005D5870: an id naming an item gives that item itself (both `JNZ`s, 0x005D5893 and 0x005D58A5, not taken). The
    /// type byte it compares, 7 (0x00B593FD), is `OBJECT_TYPE_ITEM`'s bit 1 << (7 - 1).
    #[test]
    fn get_item_by_id_0x005d5870_gives_the_item_the_id_names() {
        assert_eq!(ObjectType::Item.bit(), 1 << (7 - 1));
        let mut w = World::default();
        let i = add_item(&mut w, "gen_im_potion", OBJECT_INVALID);
        let found = item_by_id(&w, i).expect("an item the world holds");
        assert_eq!(
            (found.id, found.kind, found.tag.as_str()),
            (i, ObjectType::Item, "gen_im_potion")
        );
        assert!(found.item.is_some(), "the item carries its values");
    }

    /// 0x005D5870: an id the world does not hold gives null (`GetGameObject` fails, `JNZ` at 0x005D5893, EAX cleared at
    /// 0x005D58B2); OBJECT_INVALID and 0 too.
    #[test]
    fn get_item_by_id_0x005d5870_gives_nothing_for_an_id_not_held() {
        let mut w = World::default();
        let i = add_item(&mut w, "sword", OBJECT_INVALID);
        for id in [0x0012_3456, OBJECT_INVALID, 0, i + 1000] {
            assert!(item_by_id(&w, id).is_none(), "id {id:#x}");
            assert!(w.get(id).and_then(|o| o.item.as_ref()).is_none(), "id {id:#x}");
        }
    }

    /// 0x005D5870: any object whose type byte is not the item's gives null (the `JNZ` at 0x005D58A5): the module, an area
    /// and the party, which `GetGameObjectById` (0x005D5840) does find, as much as any `CCObject` of another kind.
    #[test]
    fn get_item_by_id_0x005d5870_gives_nothing_for_another_kind() {
        let mut w = World::default();
        for kind in [
            ObjectType::Module,
            ObjectType::Area,
            ObjectType::Party,
            ObjectType::Store,
            ObjectType::Creature,
            ObjectType::Placeable,
            ObjectType::Trigger,
            ObjectType::Waypoint,
            ObjectType::Sound,
            ObjectType::Projectile,
            ObjectType::AreaOfEffect,
            ObjectType::Map,
            ObjectType::MapPatch,
        ] {
            let id = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            assert!(w.get(id).is_some(), "{kind:?} is a game object");
            assert!(item_by_id(&w, id).is_none(), "{kind:?} is no item");
            assert!(
                w.get(id).and_then(|o| o.item.as_ref()).is_none(),
                "{kind:?} carries no item values"
            );
        }
    }

    /// A caller: UseAbility's given object 1 is fetched with `GetItemById` alone (0x0074413A): any item that exists,
    /// whoever holds it, is the one used; a creature's id gives none, with no fall back to the caster's backpack.
    #[test]
    fn get_item_by_id_0x005d5870_feeds_the_item_an_ability_is_used_from() {
        let mut w = World::default();
        let caster = w.add(ObjectType::Creature, "caster", "caster", OBJECT_INVALID, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "other", "other", OBJECT_INVALID, Vec3::ZERO);
        let held_elsewhere = add_item(&mut w, "gen_im_potion", other);
        assert_eq!(
            crate::game::combat::ability::item_for_use(&w, caster, 1, "gen_im_potion", held_elsewhere),
            Some(held_elsewhere)
        );
        assert_eq!(
            crate::game::combat::ability::item_for_use(&w, caster, 1, "gen_im_potion", other),
            None
        );
    }
}
