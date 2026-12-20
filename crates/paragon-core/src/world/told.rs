//! What the rules tell the host (#532, plan-boundary step B4): each record is a Bevy message of core's own type,
//! written by the rule at the point it decides it ([`World::tell`]) and read by the host's `MessageReader` where it
//! carries it out. A message keeps the order of its writes, one type per record, so a reader that reads several reads
//! them in its own order, as it read their lists.
//!
//! The types are registered with the Bevy world as the rules' world is installed ([`register`]), so that a world with
//! no host (a test's, the campaign's made beside the app's) keeps what its rules told; a rules' world moved into the
//! place of another carries its untaken messages there, in place of the other's ([`replace`]), as it carried its lists.
//!
//! A message is kept until Bevy updates the buffers, which, with the time plugin, waits for a fixed step; while the
//! game is paused no fixed step runs and every message told in the pause stays readable to its end. So each type has
//! one reader in the host that runs every frame, with no run condition: a reader skipped for a while, or one added
//! later, would read the pause's backlog again; and a reader that does not run for two updates loses what it missed.
//!
//! A record that is a call on one object (B5: a creature located, a death's hook, its physics let go)
//! is an entity event told on the object's entity ([`World::tell_on`]): its observers run inside the
//! rule's call. The host's observers mark what they draw for the system that carries the record out at its point of the
//! frame, so the record is carried out where its list was taken.

use crate::world::World;
use bevy_ecs::message::{Message, MessageRegistry, Messages};

/// Something done to each type of message the rules write, one call a type ([`each_told`]).
trait EachTold {
    fn each<M: Message>(&mut self);
}

/// Every type of message the rules write for the host, each once.
fn each_told(v: &mut impl EachTold) {
    // The sound: the projects' loads and unloads in the order called, and the sound functions' requests.
    v.each::<crate::gui::sound::SoundRequest>();
    // A creature's movement sounds of its turn: the vegetation's rustles and its emitters' reverb presets asked.
    v.each::<crate::audio::movement_sound_state::VegetationSound>();
    v.each::<crate::audio::movement_sound_state::EmitterReverb>();
    // The camera's shakes and the projectiles stuck in a creature whose appearance changed.
    v.each::<crate::game::effects::CameraShakeApplied>();
    v.each::<crate::game::combat::projectile_manager::StuckRemoval>();
    v.each::<crate::game::combat::projectile_manager::ProjectilesCleared>();
    // The effects' pictures: the effects' visuals, the objects' activity, the objects destroyed and the engine's own
    // placements, one stream in the order told.
    v.each::<crate::game::effects::visuals::VisualOrder>();
    // The interface: a party made anew, the runs of the dialogue's ShowResponses, the notices and alerts, the portraits to render again and the scripts' calls
    // into movies.
    v.each::<crate::gui::PartyMade>();
    v.each::<crate::gui::ResponsesShown>();
    v.each::<crate::gui::PopAllFullScreens>();
    v.each::<crate::gui::ApprovalNotice>();
    v.each::<crate::gui::ItemsReceived>();
    v.each::<crate::gui::LevelUpNotice>();
    v.each::<crate::gui::AlertRequest>();
    v.each::<crate::gui::QuestNotice>();
    v.each::<crate::gui::QuestBanner>();
    v.each::<crate::world::codex::CodexUpdate>();
    v.each::<crate::gui::PortraitRender>();
    v.each::<crate::gui::PortraitRelease>();
    v.each::<crate::gui::views::Invoke>();
    // The rows played at once on a creature's body, tree-change host side effects, and what a sync effect's removal left its animation to do.
    v.each::<crate::animation::play::Played>();
    v.each::<crate::animation::body_trees::BodyTreeEvent>();
    v.each::<crate::game::effects::sync_pair::Released>();
    // What the rules ask of a creature's walker: its path cleared, its controller stopped hard, its path set up.
    v.each::<crate::world::state::movement_controller::PathCleared>();
    v.each::<crate::world::state::movement_controller::HardStopped>();
    v.each::<crate::world::state::movement_controller::MovementPathSetUp>();
    // The objects placed by a teleport (a script's place), whose drawings are put there with their emitters' motion
    // reset.
    v.each::<crate::world::state::movement_controller::Placed>();
    // What a creature's statue byte, a script's additive animation and a release from a scene ask its body to play;
    // the weapon trails a script switches.
    v.each::<crate::world::creature::setters::StatueChange>();
    v.each::<crate::rendering::weapon_trail::TrailsEnabled>();
    v.each::<crate::animation::play::AdditivePlay>();
    v.each::<crate::conversation::scene_objects::ReleasePlay>();
    v.each::<crate::conversation::participants::BoundForScene>();
    v.each::<crate::animation::play::StopVoice>();
    v.each::<crate::game_modes::game_mode_controller::CutsceneMarkedFinished>();
    // The band pass asked to run at the LodManager's next update.
    v.each::<crate::game::performing::BandPassAsked>();
    // The selection set anew, whose old and new first creature's music regions are left and entered.
    v.each::<crate::game::party::selection::SelectionSet>();
    // Each change of the selection whose observer ended by setting the screens' creature to the controlled one.
    v.each::<crate::game::party::selection::SelectionChanged>();
    // The roofs shown for a scene and given back, as the scene modes call the controller's fade.
    v.each::<crate::game_modes::roof_fade::ShowRoofsForScene>();
    // Each CTlkTable::SetGender call from ForScript_SetPartyLeader or leader CCCreature::SetGender.
    v.each::<crate::game::party::TalkGender>();
}

/// Each type registered with `ecs`'s message registry where it has no buffer yet (an app's `add_message` may have made
/// it), so that its buffers are updated with the app's own, once a frame.
pub(crate) fn register(ecs: &mut bevy_ecs::world::World) {
    struct Register<'a>(&'a mut bevy_ecs::world::World);
    impl EachTold for Register<'_> {
        fn each<M: Message>(&mut self) {
            if !self.0.contains_resource::<Messages<M>>() {
                MessageRegistry::register_message::<M>(self.0);
            }
        }
    }
    each_told(&mut Register(ecs));
    #[cfg(test)]
    {
        hear::<crate::world::creature::selection_ring::Located>(ecs);
        hear::<crate::game::effects::death::DeathNotice>(ecs);
        hear::<crate::game::effects::death::PhysicsReleased>(ecs);
        hear_despawns(ecs);
    }
}

/// An observer of the despawn of each object's entity in `ecs` that records the object's id ([`World::despawned`]),
/// once: an object destroyed is told to the host by its entity's despawn alone.
#[cfg(test)]
fn hear_despawns(ecs: &mut bevy_ecs::world::World) {
    use crate::world::state::object_table::ObjectId;
    use bevy_ecs::lifecycle::Despawn;
    use bevy_ecs::observer::On;
    use bevy_ecs::system::{Query, ResMut};
    if ecs.contains_resource::<Heard<Despawn<ObjectId>>>() {
        return;
    }
    ecs.insert_resource(Heard::<Despawn<ObjectId>>(Vec::new(), std::marker::PhantomData));
    ecs.add_observer(
        |despawn: On<Despawn<ObjectId>>, ids: Query<&ObjectId>, mut heard: ResMut<Heard<Despawn<ObjectId>>>| {
            if let Ok(id) = ids.get(despawn.entity) {
                heard.0.push(id.0);
            }
        },
    );
}

/// The objects an entity event of type `E` was told on, by id, in order: what a test's world heard
/// ([`World::told_on`]).
#[cfg(test)]
#[derive(bevy_ecs::resource::Resource)]
struct Heard<E>(Vec<u32>, std::marker::PhantomData<E>);

/// An observer of `E` in `ecs` that records each object it is told on ([`Heard`]), once.
#[cfg(test)]
fn hear<E: bevy_ecs::event::EntityEvent>(ecs: &mut bevy_ecs::world::World) {
    use bevy_ecs::observer::On;
    use bevy_ecs::system::{Query, ResMut};
    if ecs.contains_resource::<Heard<E>>() {
        return;
    }
    ecs.insert_resource(Heard::<E>(Vec::new(), std::marker::PhantomData));
    ecs.add_observer(
        |told: On<E>, ids: Query<&crate::world::state::object_table::ObjectId>, mut heard: ResMut<Heard<E>>| {
            if let Ok(id) = ids.get(told.event_target()) {
                heard.0.push(id.0);
            }
        },
    );
}

/// `to`'s untaken messages of every type let go, and `from`'s put in their place in their order (`from`'s emptied): a
/// rules' world moved into the place of another ([`World::move_into`], [`World::unload_module`]) tells the host what it
/// told, and nothing the world it replaces told, as its lists replaced the other's. Both have the types [`register`]ed.
pub(crate) fn replace(to: &mut bevy_ecs::world::World, from: &mut bevy_ecs::world::World) {
    struct Replace<'a> {
        to: &'a mut bevy_ecs::world::World,
        from: &'a mut bevy_ecs::world::World,
    }
    impl EachTold for Replace<'_> {
        fn each<M: Message>(&mut self) {
            let carried: Vec<M> = self.from.resource_mut::<Messages<M>>().drain().collect();
            let mut kept = self.to.resource_mut::<Messages<M>>();
            kept.clear();
            kept.write_batch(carried);
        }
    }
    each_told(&mut Replace { to, from });
}

impl World {
    /// A call on the object `object` told to the host: the event `event` makes for the object's entity, triggered
    /// there, its observers run at once. An id with no object tells nothing.
    pub fn tell_on<'a, E: bevy_ecs::event::Event<Trigger<'a>: Default>>(
        &mut self,
        object: u32,
        event: impl FnOnce(bevy_ecs::entity::Entity) -> E,
    ) {
        if let Some(entity) = self.entity_of(object) {
            self.0.trigger(event(entity));
        }
    }

    /// A record told to the host: written to its type's message buffer, which the type's reader takes in write order.
    pub fn tell<M: Message>(&mut self, message: M) {
        let written = self.0.write_message(message);
        debug_assert!(
            written.is_some(),
            "a message type the rules' world registers (world/told.rs)"
        );
    }

    /// The records of type `M` told and kept, oldest first, read in place without taking them: in a world no host
    /// updates (a test's) every one told; in the app's, those Bevy has not yet let go, read or not.
    pub fn told_iter<M: Message>(&self) -> impl Iterator<Item = &M> {
        let messages = self.0.resource::<Messages<M>>();
        (messages.oldest_message_count()..).map_while(move |id| messages.get_message(id).map(|(message, _)| message))
    }

    /// [`World::told_iter`], copied out.
    pub fn told<M: Message + Clone>(&self) -> Vec<M> {
        self.told_iter().cloned().collect()
    }

    /// The records of type `M` told and kept, oldest first, taken: none is told again.
    pub fn take_told<M: Message>(&mut self) -> Vec<M> {
        self.0.resource_mut::<Messages<M>>().drain().collect()
    }

    /// The records of type `M` told and not yet taken let go: a reader that has yet to see them never will.
    pub fn forget_told<M: Message>(&mut self) {
        self.0.resource_mut::<Messages<M>>().clear();
    }

    /// The objects the entity event `E` was told on in this test's world since its making or the last
    /// [`World::forget_told_on`], by id, in order.
    #[cfg(test)]
    pub(crate) fn told_on<E: Send + Sync + 'static>(&self) -> Vec<u32> {
        self.0.resource::<Heard<E>>().0.clone()
    }

    /// What [`World::told_on`] answers for `E` emptied.
    #[cfg(test)]
    pub(crate) fn forget_told_on<E: Send + Sync + 'static>(&mut self) {
        self.0.resource_mut::<Heard<E>>().0.clear();
    }

    /// The objects whose entities were despawned in this test's world since its making or the last
    /// [`World::forget_despawned`], by id, in order: the objects destroyed, as the host learns of them.
    #[cfg(test)]
    pub(crate) fn despawned(&self) -> Vec<u32> {
        self.told_on::<bevy_ecs::lifecycle::Despawn<crate::world::state::object_table::ObjectId>>()
    }

    /// What [`World::despawned`] answers emptied.
    #[cfg(test)]
    pub(crate) fn forget_despawned(&mut self) {
        self.forget_told_on::<bevy_ecs::lifecycle::Despawn<crate::world::state::object_table::ObjectId>>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::projectile_manager::StuckRemoval;

    /// A rules' world moved into the place of another shall tell the host what it told, in its order, and nothing the
    /// world it replaces had told and the host had not taken, as the lists it carried replaced the other's.
    #[test]
    fn a_world_moved_into_anothers_place_tells_what_it_told_and_not_the_others() {
        let mut made = World::default();
        made.tell(StuckRemoval { target: 3 });
        made.tell(StuckRemoval { target: 4 });
        let mut ecs = bevy_ecs::world::World::new();
        let old = World::install(&mut ecs);
        old.tell(StuckRemoval { target: 9 });
        let world = made.move_into(&mut ecs);
        assert_eq!(
            world.told::<StuckRemoval>(),
            [StuckRemoval { target: 3 }, StuckRemoval { target: 4 }]
        );
    }

    /// The records told are read in the order told, as often as asked, until they are taken; once taken, none is left.
    #[test]
    fn the_records_told_are_kept_in_order_until_taken() {
        let mut w = World::default();
        w.tell(StuckRemoval { target: 2 });
        w.tell(StuckRemoval { target: 1 });
        let told = [StuckRemoval { target: 2 }, StuckRemoval { target: 1 }];
        assert_eq!(w.told::<StuckRemoval>(), told);
        assert_eq!(w.take_told::<StuckRemoval>(), told);
        assert!(w.told::<StuckRemoval>().is_empty());
        w.tell(StuckRemoval { target: 5 });
        w.forget_told::<StuckRemoval>();
        assert!(w.take_told::<StuckRemoval>().is_empty());
    }
}
