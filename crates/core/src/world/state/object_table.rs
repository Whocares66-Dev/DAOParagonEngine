//! `WorldDatabase` with its `IdPool`s and `CGameObjectArray`: an object made, found by its id, given another id,
//! destroyed.
//!
//! Each object is an entity of the Bevy world under [`World`]: its [`ObjectId`], its [`Kind`], its [`Object`], and the
//! groups that have left `Object` as components of their own: the [`Effects`] it holds, where it is ([`Place`]), its
//! [`Activity`], its commands ([`Orders`]), its script state ([`ScriptState`]), its model's ([`ModelState`]), what it
//! holds and wears ([`Holdings`]), its [`Standing`], and what the exe keeps on several of its classes: its
//! [`Abilities`], its properties ([`CreatureProperties`]), its sub-action progress ([`SubActionProgress`]) and its
//! loaded shots ([`LoadedShots`]); and its kind's own part where its kind has one
//! ([`kind_parts`](crate::world::state::object::kind_parts)). The id is the exe's (the pools of
//! [`WorldIds`](crate::world::area_index::WorldIds)), the one a script, a save or a test sees; the entity is never seen
//! outside. [`Objects`] finds an entity by its id, kept by the id's own hooks, in ascending id order, the order every
//! pass over the objects takes.

use crate::game::abilities::held::Abilities;
use crate::game::cast::SubActionProgress;
use crate::game::commands::queue::Orders;
use crate::game::effects::visuals::VisualOrder;
use crate::game::end_shared::LoadedShots;
use crate::game::items::list_item_location::Holdings;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::objects::trigger::TriggerOutline;
use crate::world::properties::set::CreatureProperties;
use crate::world::state::activity::Activity;
use crate::world::state::animation_scene::AnimationSceneParts;
use crate::world::state::effect_pictures::VfxRemoval;
use crate::world::state::effects_holder::Effects;
use crate::world::state::movement_controller::MovementParts;
use crate::world::state::object::Object;
use crate::world::state::object::ObjectType;
use crate::world::state::object::kind_parts::KindParts;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::place::Place;
use crate::world::state::script_variables::ScriptState;
use crate::world::state::standing::Standing;
use bevy_ecs::change_detection::Mut;
use bevy_ecs::entity::Entity;
use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::world::DeferredWorld;
use std::collections::BTreeMap;

/// An object's id (`CGameObject`'s id, what `CGameObjectArray` finds it by): the component that makes an entity one of
/// the world's objects. Immutable, so its hooks see every change: an insert lists the entity under the id in [`Objects`],
/// a discard (a re-insert under another id, a despawn) takes it off.
#[derive(bevy_ecs::component::Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[component(immutable)]
#[component(on_insert = ObjectId::listed, on_discard = ObjectId::unlisted)]
pub struct ObjectId(pub u32);

impl ObjectId {
    fn listed(mut world: DeferredWorld, context: HookContext) {
        let Some(&ObjectId(id)) = world.get::<ObjectId>(context.entity) else {
            return;
        };
        let replaced = world.resource_mut::<Objects>().by_id.insert(id, context.entity);
        debug_assert!(
            replaced.is_none_or(|e| e == context.entity),
            "object {id} listed for two entities"
        );
    }

    fn unlisted(mut world: DeferredWorld, context: HookContext) {
        let Some(&ObjectId(id)) = world.get::<ObjectId>(context.entity) else {
            return;
        };
        let mut objects = world.resource_mut::<Objects>();
        if objects.by_id.get(&id) == Some(&context.entity) {
            objects.by_id.remove(&id);
        }
    }
}

/// An object's type as it was made (`CGameObject`'s type byte, what `GetObjectType` answers), beside its [`ObjectId`]: what
/// a query over one kind of object filters by. The rules read [`Object::kind`], which a test may change on an object made;
/// this is the kind the object was made as.
#[derive(bevy_ecs::component::Component, Clone, Copy, Debug, PartialEq, Eq)]
#[component(immutable)]
pub struct Kind(pub ObjectType);

/// The world database (`WorldDatabase`, DAOLib dev/SAVES.md): every object's entity by its id, in ascending id order, kept
/// by [`ObjectId`]'s hooks, and the id pools every object's id comes from.
#[derive(bevy_ecs::resource::Resource, Debug, Default)]
pub struct Objects {
    by_id: BTreeMap<u32, Entity>,
    /// The first pool begins at 1 (`WorldDatabase::CreateIdPools` 0x004D59A0). The compiler's constants 0 and 1 are the
    /// bytecode's alone: the VM's CONST of an object translates them (`RunScriptChunk` 0x00A301B0, case 4), so no id is
    /// kept back for them; OBJECT_INVALID is -1, in no pool.
    ids: crate::world::area_index::WorldIds,
}

impl Objects {
    /// The entity of the object of id `id`.
    pub fn entity(&self, id: u32) -> Option<Entity> {
        self.by_id.get(&id).copied()
    }

    /// Every object's id and entity, in ascending id order: what a pass that keeps the world's order walks a query by
    /// (`Query::iter_many`), never the query's own order.
    pub fn iter(&self) -> impl Iterator<Item = (u32, Entity)> + '_ {
        self.by_id.iter().map(|(&id, &entity)| (id, entity))
    }
}

/// The object of id `id` in `ecs`, where the rules' world is installed.
fn object_in(ecs: &bevy_ecs::world::World, id: u32) -> Option<&Object> {
    let entity = ecs.resource::<Objects>().entity(id)?;
    ecs.get::<Object>(entity)
}

impl World {
    /// Adds an object and returns its id. Ids start at 2: the compiler's `OBJECT_SELF` and
    /// `OBJECT_INVALID` constants are 0 and 1 (NWN's).
    pub fn add(&mut self, kind: ObjectType, tag: &str, resref: &str, area: u32, position: Vec3) -> u32 {
        self.add_as(None, kind, tag, resref, area, position)
    }

    /// Adds an object under the id a save kept for it (issue #20), else the next free one (`WorldDatabase::AddObject` 0x004D6760,
    /// `AddObjectWithId` 0x004D6610: [`area_index::WorldIds::take`](crate::world::area_index::WorldIds::take)): the pool's cursor moves up to a saved id, so what is made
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
        let Objects { by_id, ids } = self.0.resource_mut::<Objects>().into_inner();
        let Some(id) = ids.take(wanted, |i| by_id.contains_key(&i)) else {
            return OBJECT_INVALID;
        };
        let list = if kind == ObjectType::Area {
            self.list_named(resref)
                .or_else(|| self.list_named(tag))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let properties = CreatureProperties::new(self.property_definitions.clone());
        // Made as `CGameObjectArray::AddObject` lists it: an entity under its id, found by it from now on.
        self.0.spawn((
            ObjectId(id),
            Kind(kind),
            Object {
                id,
                kind,
                tag: tag.to_owned(),
                resref: resref.to_owned(),
                list,
                name: Default::default(),
                dialog: Default::default(),
            },
            Effects::default(),
            Place::new(area, position),
            Activity::default(),
            crate::game::commands::queue::Orders::default(),
            ScriptState::default(),
            ModelState::default(),
            Holdings::made(kind),
            Standing::default(),
            (
                Abilities::default(),
                properties,
                SubActionProgress::default(),
                LoadedShots::default(),
            ),
        ));
        self.make_kind_part(id, kind);
        if kind.is_object() {
            self.visible_order.push(id);
        }
        // Registered under its tag as it is made (`CGameObjectArray::AddObject`), and in the lists of the area it is made in.
        self.register(id);
        self.join_lists(id, area);
        // `AIMaster::SetAILevel(this, 0)` as each is made (`CCPlaceable::InitFields` at 0x0074EF7A, `CCTrigger::CCTrigger` at
        // 0x0079B20B, `CCAreaOfEffectObject::CCAreaOfEffectObject` at 0x007E6085): on list 0 from now, behind those listed
        // before it (`LevelList::AddUnique` 0x0064B2B0).
        if matches!(
            kind,
            ObjectType::Placeable | ObjectType::Trigger | ObjectType::AreaOfEffect
        ) {
            self.slice_mut()
                .move_level(id, -1, crate::world::objects::placeables::INITIAL_AI_LEVEL);
            if let Some(o) = self.activity_mut(id) {
                o.ai_level.level = crate::world::objects::placeables::INITIAL_AI_LEVEL;
            }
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

    /// A creature's own fields as `CClientExoApp::GetCreatureById` (0x005D58C0) finds them: none alike for an id naming no
    /// object (`CGameObjectArray::GetGameObject` failing) and for an object that is not a creature (its type byte, +0x14,
    /// not 6). The one lookup a rule that reads a creature's fields by id makes; the answer it gives for none is its own.
    pub fn creature(&self, id: u32) -> Option<&crate::game::combat::CreatureData> {
        self.part(id)
    }

    /// [`World::creature`], to change it.
    pub fn creature_mut(&mut self, id: u32) -> Option<&mut crate::game::combat::CreatureData> {
        self.part_mut(id)
    }

    /// The facing a script asked of a creature's movement controller and its controller has not been handed yet
    /// ([`crate::game::combat::CreatureData::facing_asked`]).
    pub fn facing_asked(&self, id: u32) -> Option<crate::math::Vec3> {
        self.creature(id).and_then(|c| c.facing_asked)
    }

    /// [`Self::facing_asked`] taken for the creature's controller (the host's walker, at its update's head): the ask is
    /// made of the controller once.
    pub fn take_facing_asked(&mut self, id: u32) -> Option<crate::math::Vec3> {
        self.creature_mut(id).and_then(|c| c.facing_asked.take())
    }

    /// An object given another id, as a load puts the hero and the party under the ids the save
    /// kept; the world's references to it follow. Meant for a world just made, before anything
    /// holds its old id.
    pub fn rekey(&mut self, old: u32, new: u32) {
        if old == new || new <= 1 || self.entity_of(new).is_some() {
            return;
        }
        let Some(entity) = self.entity_of(old) else {
            return;
        };
        if let Some(o) = self.0.get_mut::<Object>(entity) {
            o.into_inner().id = new;
        }
        // The id's hooks take the entity off its old id and list it under the new one.
        self.0.entity_mut(entity).insert(ObjectId(new));
        self.0.resource_mut::<Objects>().ids.reserve(new);
        self.slice_mut().rekey(old, new);
        self.tag_index.rekey(old, new);
        self.rekey_in_area(old, new);
        let state = &mut **self;
        for slot in [&mut state.hero, &mut state.module, &mut state.party] {
            if *slot == old {
                *slot = new;
            }
        }
        let p = self.party_state_mut();
        p.membership.rekey(old, new);
        p.selection.rekey(old, new);
        if p.leader == old {
            p.leader = new;
        }
    }

    /// Puts the first id pool's cursor to the save's, where the game numbered its last object (`IdPool::Load` 0x004D5CD0).
    pub fn number_from(&mut self, id: u32) {
        self.0.resource_mut::<Objects>().ids.load(0, id.saturating_sub(1));
    }

    /// The id pools' cursors as a save writes them (`WorldDatabase::WriteToSave` 0x004D5AD0), pools 0 to 2.
    pub fn id_cursors(&self) -> [u32; 3] {
        self.0.resource::<Objects>().ids.cursors()
    }

    /// The save's id pool list (`WorldDatabase::WriteToSave` 0x004D5AD0): three entries, each a pool's number and its
    /// cursor, in the exe's order: pool 1, pool 0, pool 2.
    pub fn world_database_write_to_save(&self) -> [(u32, u32); 3] {
        self.0.resource::<Objects>().ids.write_to_save()
    }

    /// A save's id pool put back (`WorldDatabase::ReadFromSave` 0x004D5D00).
    pub fn load_id_pool(&mut self, pool: u32, cursor: u32) {
        self.0.resource_mut::<Objects>().ids.load(pool, cursor);
    }

    /// Every object's id, in ascending order: [`Objects`] keeps them ordered, so every pass over them takes the same order
    /// each run, whatever order their entities were made in.
    pub fn ids(&self) -> Vec<u32> {
        self.0.resource::<Objects>().by_id.keys().copied().collect()
    }

    /// Every object, in ascending id order (as [`World::ids`]).
    pub fn objects(&self) -> impl Iterator<Item = &Object> + '_ {
        let ecs = &self.0;
        ecs.resource::<Objects>()
            .by_id
            .values()
            .filter_map(move |&e| ecs.get::<Object>(e))
    }

    /// The entity of the object of id `id`: what a host that keeps its own components on an object's entity reaches it by.
    pub fn entity_of(&self, id: u32) -> Option<Entity> {
        self.0.resource::<Objects>().entity(id)
    }

    pub fn get(&self, id: u32) -> Option<&Object> {
        object_in(&self.0, id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Object> {
        let entity = self.entity_of(id)?;
        self.0.get_mut::<Object>(entity).map(Mut::into_inner)
    }

    /// The objects of `made` moved into this world under their ids (each one's kind, object, effects, place, activity,
    /// orders, script state, model state, holdings, standing, abilities, properties, sub-action progress, loaded shots
    /// and kind part, and where it has them its movement records and a trigger's walked outline), in place of this
    /// world's, which are despawned with their entities; `made`'s id pools with them. The Bevy world itself is kept: a
    /// host's own entities and resources stay, and what it kept on an old object's entity goes with that entity.
    pub(crate) fn replace_objects(&mut self, made: &mut World) {
        let gone: Vec<Entity> = self.0.resource::<Objects>().by_id.values().copied().collect();
        for entity in gone {
            self.0.despawn(entity);
        }
        for id in made.ids() {
            let Some(entity) = made.entity_of(id) else {
                continue;
            };
            let parts = KindParts::take(&mut made.0.entity_mut(entity));
            let movement = MovementParts::take(&mut made.0.entity_mut(entity));
            let outline = made.0.entity_mut(entity).take::<TriggerOutline>();
            let animation_scene = AnimationSceneParts::take(&mut made.0.entity_mut(entity));
            let declared = made
                .0
                .entity_mut(entity)
                .take::<crate::world::state::script_variables::DeclaredVars>();
            if let Some((
                kind,
                object,
                effects,
                place,
                activity,
                orders,
                script_state,
                model_state,
                holdings,
                standing,
                held,
            )) = made.0.entity_mut(entity).take::<(
                Kind,
                Object,
                Effects,
                Place,
                Activity,
                Orders,
                ScriptState,
                ModelState,
                Holdings,
                Standing,
                (Abilities, CreatureProperties, SubActionProgress, LoadedShots),
            )>() {
                let mut spawned = self.0.spawn((
                    ObjectId(id),
                    kind,
                    object,
                    effects,
                    place,
                    activity,
                    orders,
                    script_state,
                    model_state,
                    holdings,
                    standing,
                    held,
                ));
                parts.put(&mut spawned);
                movement.put(&mut spawned);
                if let Some(outline) = outline {
                    spawned.insert(outline);
                }
                animation_scene.put(&mut spawned);
                if let Some(declared) = declared {
                    spawned.insert(declared);
                }
            }
        }
        self.0.resource_mut::<Objects>().ids = made.0.resource::<Objects>().ids;
    }

    /// The object of id `id` taken out of the table and its entity despawned, with none of a destruction's steps: what is
    /// made and never placed leaves no trace but its spent id, which its pool's cursor keeps.
    pub(crate) fn despawn_object(&mut self, id: u32) -> Option<Object> {
        let entity = self.entity_of(id)?;
        let o = self.0.entity_mut(entity).take::<Object>();
        // The despawn discards the id, whose hook takes the entity off `Objects`.
        self.0.despawn(entity);
        o
    }

    /// An area's objects let go (the party left it; the host wrote them to the save tree first): destroyed with what they
    /// hold. The queue is left alone, as the engine's is (lib-agent-2): AIMaster's one global queue (app+0x1AC) is
    /// neither purged nor saved by an area swap (0x00683C80 writes no events); an event is delivered by target id,
    /// and ProcessEvent (0x0064A8C0) frees it silently when no object answers (0x0064A9B5, `dispatch`). So one not
    /// yet due reaches the object rebuilt under the same id, and one that falls due while the object is absent is
    /// dropped. A creator is never resolved, only passed through. The perception lists keep the dead ids until the
    /// perceiver's next update drops them by lookup (perception.rs). What the host keeps by object id (the
    /// not-yet-delivered CREATURE_SPAWN_DEAD, path blockers, the walkers' motion) is dropped here; what the rules told the
    /// host for an object's body (its additive animations, its release's play) finds no drawing of the object once its
    /// entity is gone. And the melee rings: released as the attacker's command ends (0x006A3610, 0x007CC060). A destroyed creature's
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
        self.forget_path_blockers(&gone);
        self.party_state_mut().motion.retain(|o, _| !gone.contains(o));
        self.party_state_mut().membership.forget_unloaded(&gone);
    }

    /// Removes an object: its entity is despawned, which is how the host learns of it (the despawn of its
    /// [`ObjectId`]). An item leaves whoever holds it (items.rs); the items an object holds go with it.
    pub fn destroy(&mut self, id: u32) -> Option<Object> {
        // A creature destroyed in an area is taken out of it first (`~CCCreature` 0x006BAFE0 calls `RemoveFromArea` 0x006B6E60 where
        // `CCObject::GetArea` 0x00695CD0 finds one): its regions left with EXIT to each (0x006AE100 with an empty
        // set, aoe.rs), its areas of effect removed from the area, its commands cleared.
        let creature = self.get(id).is_some_and(|o| o.kind == ObjectType::Creature);
        // Before that it leaves the party (`CCParty::Remove` and `RemoveFromPartyPool` forced, 0x006BB120 and 0x006BB131).
        if creature {
            crate::game::party::membership::remove_destroyed(self, id);
        }
        let in_area = creature
            && self
                .place(id)
                .is_some_and(|o| self.get(o.area).is_some_and(|a| a.kind == ObjectType::Area));
        if in_area {
            self.with_installed_tables(|f| crate::game::commands::script_commands::remove_from_area(&mut f.game, id)); // CALL 0x006BB143
        }
        if creature {
            // Off the corpses waiting to decay (`VectorRemoveValue` on 0x00C3552C, 0x006BB15D), the list's only remover
            // besides the decay's own end.
            self.deaths_mut().decay.forget(id);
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
        if self.get(id).is_some_and(|o| {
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
        let areas: Vec<u32> = self.effects(id).map_or_else(Vec::new, |o| {
            o.valid()
                .filter(|e| e.kind == crate::game::effects::TYPE_AOE)
                .filter_map(|e| e.script.objects().first().copied())
                .collect()
        });
        for aoe in areas {
            crate::game::combat::aoe::area_of_effect_effect_ended(self, aoe);
        }
        // A placeable's destructor takes it out of its area first (`~CCPlaceable` 0x00751160 -> `CCPlaceable::RemoveFromArea`
        // 0x00750A60): its patch lifted from the grid.
        if self.get(id).is_some_and(|o| o.kind == ObjectType::Placeable) {
            self.apply_current_walk_patch(id, crate::world::objects::walk_patch::PatchWrite::Lift);
        }
        // Out of the module's tag index and its area's lists (`~CCObject` 0x0069A140: 0x00600270, `RemoveFromArea`).
        self.unregister(id);
        self.forget_in_area(id);
        // What it holds, taken before its entity goes, for its items to go with it below, and the parts of its kind the
        // steps below read: an item's values, a creature's own fields.
        let holdings = self.holdings_mut(id).map(std::mem::take).unwrap_or_default();
        let item = self.remove_part::<crate::game::items::ItemData>(id);
        let creature = self.remove_part::<crate::game::combat::CreatureData>(id);
        let o = self.despawn_object(id)?;
        // ~CCObject (0x0069A140) ends every bark the object owns or takes part in, its voice's fade cut (`Clear(id, 0, 1)`).
        let clear = crate::conversation::ambient::BarkClear::of(id, true);
        if !self.bark_clears.contains(&clear) {
            self.bark_clears.push(clear);
        }
        // Its floaties go with it (`RemoveFloatiesOfOwner` 0x0063DD70, the floaty layer's `markers` for an object gone), and its
        // visual effects are stopped gracefully (`RemoveEffectsOfObject(id, true)` 0x0079EC20, ~CCObject's at 0x0069A440). A
        // creature's are destroyed at once before that (`~CCCreature` passes false, `PUSH EBX` at 0x006BB373, CALL 0x006BB37C).
        self.tell(VisualOrder::Removal(VfxRemoval {
            object: id,
            gracefully: o.kind != ObjectType::Creature,
        }));
        // A creature that has a sound set (+0x980, its name's length, tested at 0x006BB3CD) lets its project go
        // (`SoundManager::UnloadProject` 0x005B8630, CALL 0x006BB3E4).
        if let Some(set) = creature.as_ref().map(|c| &c.voice.sound_set)
            && !set.is_empty()
        {
            self.tell(crate::audio::sound_set::ProjectStep::Unload(set.clone()));
        }
        self.visible_order.retain(|&v| v != id);
        // ~CCObject (0x0069A140): each object attached to it (the +0x108 list, an area of effect an effect of another made)
        // has its link to its owner (+0x118) set to -1; it is taken off its own owner's list, which is derived from the
        // links here (`carry_attached`) and so needs no step.
        // Each object is changed alone, so the pass takes the entities in any order; one is marked changed only where it is.
        let mut attached = self.0.query::<&mut crate::game::combat::aoe::AoeData>();
        for mut a in attached.iter_mut(&mut self.0) {
            if a.owner == id {
                a.owner = OBJECT_INVALID;
            }
        }
        // An area of effect gone leaves no creature listed in it (the engine's creature drops the id at its next
        // crossing, GetObjectById answering none).
        if o.kind == ObjectType::AreaOfEffect {
            let mut creatures = self.0.query::<&mut crate::game::combat::CreatureData>();
            for mut c in creatures.iter_mut(&mut self.0) {
                if c.regions.contains(&id) {
                    c.regions.retain(|&a| a != id);
                }
            }
        }
        if let Some(item) = &item {
            crate::game::items::release(self, id, &o.tag, item);
        }
        // An item's destructor (CCItem 0x00755F60) deletes each rune in its slots (+0x4BC) with it.
        let runes = item
            .iter()
            .flat_map(|i| i.runes.iter().copied())
            .filter(|&r| r != crate::scripting::value::OBJECT_INVALID);
        let held: Vec<u32> = holdings
            .equipped
            .values()
            .chain(holdings.weapon_sets.values())
            .chain(&holdings.inventory)
            .copied()
            .chain(runes)
            .collect();
        for item in held {
            self.destroy(item);
        }
        // A creature's destructor (0x006BAFE0) destroys its body bag (+0x790) with it only while the bag is still a body bag
        // (+0x600 != 0, 0x006BB17F; JZ 0x006BB185 skips it): the decay's `InitBodyBagFromCreature` (0x007526F0) clears that
        // flag, so a decayed corpse's bag stays, its link (+0x664) left as it was.
        let bag = creature
            .as_ref()
            .map_or(OBJECT_INVALID, crate::game::combat::body_bag::recorded_body_bag);
        if o.kind == ObjectType::Creature
            && self.get(bag).is_some_and(|b| b.kind == ObjectType::Placeable)
            && self.placeable(bag).is_some_and(|h| h.container.is_body_bag != 0)
        {
            self.destroy(bag);
        }
        Some(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An item object with its item data, held by `owner` (OBJECT_INVALID for none).
    fn cc_item(w: &mut World, tag: &str, owner: u32) -> u32 {
        let id = w.add(ObjectType::Item, tag, "", OBJECT_INVALID, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate::default());
        data.owner = owner;
        w.insert_part(id, data);
        id
    }

    fn set_runes(w: &mut World, item: u32, runes: Vec<u32>) {
        w.item_mut(item).unwrap().runes = runes;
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
        assert_eq!(w.slice().list(2), ids.as_slice(), "fixture: listed");
        w.destroy(ids[1]);
        assert_eq!(w.slice().list(2), &[ids[0], ids[2]]);
    }

    /// `~CCItem` 0x00755F60: an item holding no level (-1) changes no list (`ClearAILevel` 0x0064B240 does nothing for a
    /// level outside 0 to 4, 0x0064B24D).
    #[test]
    fn cc_item_destructor_0x00755f60_an_unlevelled_item_changes_no_list() {
        let mut w = World::default();
        let listed = cc_item(&mut w, "listed", OBJECT_INVALID);
        crate::ai::ai_level::set_ai_level(&mut w, listed, 0);
        let lists: Vec<Vec<u32>> = (0..5).map(|l| w.slice().list(l).to_vec()).collect();
        let plain = cc_item(&mut w, "plain", OBJECT_INVALID);
        w.destroy(plain);
        let after: Vec<Vec<u32>> = (0..5).map(|l| w.slice().list(l).to_vec()).collect();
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
        w.forget_despawned();
        w.destroy(sword);
        assert!(w.get(a).is_none() && w.get(b).is_none());
        let despawned = w.despawned();
        let at = |id: u32| despawned.iter().position(|&d| d == id).unwrap();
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
        w.forget_despawned();
        w.destroy(sword);
        assert!(w.get(rune).is_none());
        assert!(w.get(other).is_some());
        let mut gone = w.despawned();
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
        w.forget_despawned();
        assert!(w.destroy(sword).is_some());
        assert!(w.get(rune).is_none());
        assert!(!w.despawned().contains(&gone));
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
        w.forget_despawned();
        assert!(w.destroy(item).is_some());
        assert!(w.get(item).is_none());
        assert_eq!(w.despawned(), [item]);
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
        let o = w.holdings_mut(c).unwrap();
        o.inventory = vec![packed, kept];
        o.equipped.insert(crate::game::items::SLOT_MAIN, worn);
        w.destroy(packed);
        w.destroy(worn);
        let o = w.holdings(c).unwrap();
        assert_eq!(o.inventory, [kept]);
        assert!(!o.equipped.values().any(|&i| i == worn));
    }

    /// An item as the template path makes it (`CreateFromTemplate`, items/inventory.rs): of type item, with its values.
    fn add_item(w: &mut World, tag: &str, owner: u32) -> u32 {
        let id = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate::default());
        data.owner = owner;
        w.insert_part(id, data);
        id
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
