//! Object creation, id rekeying, bulk world replacement, and raw despawning.

use super::{Kind, ObjectId, Objects};
use crate::game::abilities::held::Abilities;
use crate::game::cast::SubActionProgress;
use crate::game::commands::queue::Orders;
use crate::game::end_shared::LoadedShots;
use crate::game::items::list_item_location::Holdings;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::objects::trigger::TriggerOutline;
use crate::world::properties::set::CreatureProperties;
use crate::world::state::activity::Activity;
use crate::world::state::animation_scene::AnimationSceneParts;
use crate::world::state::effects_holder::Effects;
use crate::world::state::movement_controller::MovementParts;
use crate::world::state::object::kind_parts::KindParts;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::script_variables::ScriptState;
use crate::world::state::standing::Standing;
use bevy_ecs::entity::Entity;

optional_parts! {
    RuntimeParts {
        progress: SubActionProgress,
        pending_death: crate::world::state::death_effect::PendingDeath,
        last_move: crate::game::party::follow::LastMoveOrder,
        steering: crate::ai::drive::steering::PlayerSteering,
        portrait: crate::world::creature::portrait::PortraitSettings,
        minimized_headers: crate::world::creature::minimized_headers::MinimizedHeaders,
        module_history: crate::world::creature::module_history::ModuleHistory,
    }
}

type RequiredParts = (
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
    (Abilities, CreatureProperties, LoadedShots),
);

impl World {
    /// Adds an object and returns its id. Ids start at 2: the compiler's `OBJECT_SELF` and
    /// `OBJECT_INVALID` constants are 0 and 1 (NWN's).
    pub fn add(&mut self, kind: ObjectType, tag: &str, resref: &str, area: u32, position: Vec3) -> u32 {
        self.add_as(None, kind, tag, resref, area, position)
    }

    /// Adds an object under the id a save kept for it (issue #20), else the next free one (`WorldDatabase::AddObject`
    /// 0x004D6760, `AddObjectWithId` 0x004D6610:
    /// [`area_index::WorldIds::take`](crate::world::area_index::WorldIds::take)): the pool's cursor moves up to a saved
    /// id, so what is made later never takes it.
    pub fn add_as(
        &mut self,
        wanted: Option<u32>,
        kind: ObjectType,
        tag: &str,
        resref: &str,
        area: u32,
        position: Vec3,
    ) -> u32 {
        let Objects { by_id, ids, .. } = self.0.resource_mut::<Objects>().into_inner();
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
        let properties = CreatureProperties::new(self.property_definitions().definitions.clone());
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
            Orders::default(),
            ScriptState::default(),
            ModelState::default(),
            Holdings::made(kind),
            Standing::default(),
            (Abilities::default(), properties, LoadedShots::default()),
        ));
        self.make_kind_part(id, kind);
        if kind.is_object() {
            self.visible_objects_mut().0.push(id);
        }
        // Registered under its tag as it is made (`CGameObjectArray::AddObject`), and in the lists of the area it is
        // made in.
        self.register(id);
        self.join_lists(id, area);
        // `AIMaster::SetAILevel(this, 0)` as each is made (`CCPlaceable::InitFields` at 0x0074EF7A,
        // `CCTrigger::CCTrigger` at 0x0079B20B, `CCAreaOfEffectObject::CCAreaOfEffectObject` at 0x007E6085): on list 0
        // from now, behind those listed before it (`LevelList::AddUnique` 0x0064B2B0).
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
        // A creature entering an area is placed (SetLocation 0x00696F90 runs UpdateAILevel), and is in its area's scene
        // at once (a controller made with it joins the scene's list then, not at the next frame's rebuild).
        if kind == ObjectType::Creature {
            self.scene_creatures_mut().join(area, id);
            crate::ai::ai_level::update_ai_level(self, id);
        }
        id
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
        self.tag_index_mut().rekey(old, new);
        self.rekey_in_area(old, new);
        // Keep `ClientAIMaster`'s visible list in sync in place: the object retains its scene's listed byte, so left
        // under the old id it would never be re-added and `hand_out_clip_events` would drop all its animation events
        // (including melee `AttackImpact`) after a load whose fresh id differs from the save's (#595).
        self.visible_objects_mut().rekey(old, new);
        self.scene_creatures_mut().rekey(old, new);
        if self.module_lists().stage_area == Some(old) {
            self.module_lists_mut().stage_area = Some(new);
        }
        if self.hero() == old {
            self.0.resource_mut::<crate::world::ActiveHero>().0 = new;
        }
        if self.module() == old {
            self.0.resource_mut::<crate::world::ActiveModule>().0 = new;
        }
        if self.party() == old {
            self.0.resource_mut::<crate::world::ActiveParty>().0 = new;
        }
        self.party_state_mut().rekey(old, new);
    }

    /// The objects of `made` moved into this world under their ids (each one's kind, object, effects, place, activity,
    /// orders, script state, model state, holdings, standing, abilities, properties, sub-action progress, loaded shots
    /// and kind part, and where it has them its movement records, portrait settings, minimized headers, module history
    /// and a trigger's walked outline), in place of this
    /// world's, which are despawned with their entities; `made`'s id pools with them. The Bevy world itself is kept: a
    /// host's own entities and resources stay, and what it kept on an old object's entity goes with that entity.
    pub(crate) fn replace_objects(&mut self, made: &mut Self) {
        let gone: Vec<Entity> = self.0.resource::<Objects>().ordered.values().copied().collect();
        for entity in gone {
            self.0.despawn(entity);
        }
        let incoming: Vec<_> = made.0.resource::<Objects>().iter().collect();
        for (id, entity) in incoming {
            let mut entity = made.0.entity_mut(entity);
            let parts = KindParts::take(&mut entity);
            let movement = MovementParts::take(&mut entity);
            let outline = entity.take::<TriggerOutline>();
            let animation_scene = AnimationSceneParts::take(&mut entity);
            let declared = entity.take::<crate::world::state::script_variables::DeclaredVars>();
            let combat_body = entity.take::<crate::game::combat::combat_state::PendingCombatBody>();
            let runtime = RuntimeParts::take(&mut entity);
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
            )) = entity.take::<RequiredParts>()
            {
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
                if let Some(combat_body) = combat_body {
                    spawned.insert(combat_body);
                }
                runtime.put(&mut spawned);
            }
        }
        self.0.resource_mut::<Objects>().ids = made.0.resource::<Objects>().ids;
    }

    /// The object of id `id` taken out of the table and its entity despawned, with none of a destruction's steps: what
    /// is made and never placed leaves no trace in indices, area lists, or visible order — only its spent id, which
    /// its pool's cursor keeps.
    pub(crate) fn despawn_object(&mut self, id: u32) -> Option<Object> {
        self.unregister(id);
        self.forget_in_area(id);
        self.visible_objects_mut().0.retain(|&v| v != id);
        let entity = self.entity_of(id)?;
        let o = self.0.entity_mut(entity).take::<Object>();
        // The despawn discards the id, whose hook takes the entity off `Objects`.
        self.0.despawn(entity);
        o
    }
}
