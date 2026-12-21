//! `SEffectsHolder`: the effects an object holds, the [`Effects`] component of its entity, found by the holder's id
//! ([`World::effects`], [`World::effects_mut`]). To go to `game/effects/`.

use crate::game::effects::EffectList;
use crate::world::World;
use bevy_ecs::reflect::ReflectComponent;

/// The effects an object holds: the exe's `EffectList` its `SEffectsHolder` keeps (an object's at +0x158, an area's
/// behind its holder at +0xCC), a component of the object's entity beside its
/// [`Object`](crate::world::state::object::Object) (#532, the objects' plan, step B4). Every object is made with an
/// empty one ([`World::add_as`]), as every object held its list while the list was a field of `Object`.
///
/// The rules reach it by the holder's id ([`World::effects`], [`World::effects_mut`]); a host through `Query<&Effects>`
/// on the object's entity, which a drawing's `Draws` names. A write marks this component changed, not the object.
#[derive(Clone, Debug, Default, PartialEq, bevy_ecs::component::Component, bevy_reflect::Reflect)]
#[reflect(Component)]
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
        self.part::<Effects>(id).map(|e| &e.0)
    }

    /// [`World::effects`], to change them.
    pub fn effects_mut(&mut self, id: u32) -> Option<&mut EffectList> {
        self.part_mut::<Effects>(id).map(|e| &mut e.0)
    }
}
