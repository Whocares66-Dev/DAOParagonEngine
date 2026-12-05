//! `SEffectsHolder`: the effects an object holds, the [`Effects`] component of its entity, found by the holder's id
//! ([`World::effects`], [`World::effects_mut`]); and what is asked of them as a whole ([`HolderEffects`]). To go to
//! `game/effects/`.

use crate::game::effects::EffectList;
use crate::world::World;

/// The effects an object holds: the exe's `EffectList` its `SEffectsHolder` keeps (an object's at +0x158, an area's
/// behind its holder at +0xCC), a component of the object's entity beside its
/// [`Object`](crate::world::state::object::Object) (#532, the objects' plan, step B4). Every object is made with an
/// empty one ([`World::add_as`]), as every object held its list while the list was a field of `Object`.
///
/// The rules reach it by the holder's id ([`World::effects`], [`World::effects_mut`]); a host through `Query<&Effects>`
/// on the object's entity, which a drawing's `Draws` names. A write marks this component changed, not the object.
#[derive(Clone, Debug, Default, PartialEq, bevy_ecs::component::Component)]
pub struct Effects(pub EffectList);

impl std::ops::Deref for Effects {
    type Target = EffectList;

    fn deref(&self) -> &EffectList {
        &self.0
    }
}

impl std::ops::DerefMut for Effects {
    fn deref_mut(&mut self) -> &mut EffectList {
        &mut self.0
    }
}

impl World {
    /// The effects of the object of id `id`, whatever its kind; none for an id naming no object.
    pub fn effects(&self, id: u32) -> Option<&EffectList> {
        let entity = self.entity_of(id)?;
        self.0.get::<Effects>(entity).map(|e| &e.0)
    }

    /// [`World::effects`], to change them.
    pub fn effects_mut(&mut self, id: u32) -> Option<&mut EffectList> {
        let entity = self.entity_of(id)?;
        self.0.get_mut::<Effects>(entity).map(|e| &mut e.into_inner().0)
    }
}

/// What the exe asks of a holder's effects as a whole ([`crate::world::WorldState::effects_requests`](crate::world::WorldState::effects_requests)): `SEffectsHolder::ApplyAllEffects` (0x007A17D0,
/// holder slot 0x14, the events off), `SEffectsHolder::RemoveAllEffects` (0x007A1710, slot 0x18, the effects kept) or
/// `CCObject::ResumeEffects` (0x006978F0), the apply and what follows it, or `EffectsHolder::RemoveSyncEffects` (0x007A0DC0,
/// `CCObject::SetActive` 0x00698CD0's deactivation, CALL at 0x00698E3A, from a caller without the effects' tables).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HolderEffects {
    Apply,
    Remove,
    Resume,
    RemoveSync,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::effects::EffectData;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::state::object::ObjectType;

    /// Fixture: the id of the effect listed.
    const LISTED: i32 = 7;

    /// An item made, holding one effect of id [`LISTED`].
    fn holding(w: &mut World) -> u32 {
        let item = w.add(ObjectType::Item, "i", "", OBJECT_INVALID, Vec3::ZERO);
        let listed = EffectData {
            id: LISTED,
            ..Default::default()
        };
        w.effects_mut(item).unwrap().with_invalid_mut().push(listed);
        item
    }

    /// The ids of the effects the object of id `id` lists, none for an id naming no object.
    fn ids(w: &World, id: u32) -> Option<Vec<i32>> {
        w.effects(id)
            .map(|listed| listed.with_invalid().iter().map(|e| e.id).collect())
    }

    /// When an object is made it shall hold no effect; an effect listed on it shall be found by the object's id, on the
    /// object's own entity; once the object is destroyed its id shall find no effects.
    #[test]
    fn an_objects_effects_are_found_by_its_id_until_it_is_gone() {
        let mut w = World::default();
        let made = w.add(ObjectType::Item, "made", "", OBJECT_INVALID, Vec3::ZERO);
        assert_eq!(ids(&w, made), Some(vec![]), "made with none");
        let item = holding(&mut w);
        assert_eq!(ids(&w, item), Some(vec![LISTED]));
        let entity = w.entity_of(item).unwrap();
        assert_eq!(
            w.ecs().get::<Effects>(entity).map(|e| e.with_invalid().len()),
            Some(1),
            "on its entity"
        );
        w.destroy(item);
        assert_eq!(ids(&w, item), None, "gone with the object");
    }

    /// When a world made beside is moved into a Bevy world (a host's start, a test's), each object shall bring the
    /// effects it holds.
    #[test]
    fn a_world_moved_in_brings_each_objects_effects() {
        let mut made = World::default();
        let item = holding(&mut made);
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(ids(world, item), Some(vec![LISTED]));
    }
}
