//! What the rules tell the host (#532, plan-boundary step B4): each record is a Bevy message of core's own type, written by
//! the rule at the point it decides it ([`World::tell`]) and read by the host's `MessageReader` where it carries it out.
//! A message keeps the order of its writes, one type per record, so a reader that reads several reads them in its own
//! order, as it read their lists.
//!
//! The types are registered with the Bevy world as the rules' world is installed ([`register`]), so that a world with no
//! host (a test's, the campaign's made beside the app's) keeps what its rules told; a rules' world moved into the place of
//! another carries its untaken messages there, in place of the other's ([`replace`]), as it carried its lists.
//!
//! A message is kept until Bevy updates the buffers, which, with the time plugin, waits for a fixed step; while the game
//! is paused no fixed step runs and every message told in the pause stays readable to its end. So each type has one
//! reader in the host that runs every frame, with no run condition: a reader skipped for a while, or one added later,
//! would read the pause's backlog again; and a reader that does not run for two updates loses what it missed.

use crate::world::World;
use bevy_ecs::message::{Message, MessageRegistry, Messages};

/// Something done to each type of message the rules write, one call a type ([`each_told`]).
trait EachTold {
    fn each<M: Message>(&mut self);
}

/// Every type of message the rules write for the host, each once.
fn each_told(v: &mut impl EachTold) {
    // The sound: the projects' loads and unloads in the order called, and the sound functions' requests.
    v.each::<crate::audio::sound_set::ProjectStep>();
    v.each::<crate::gui::sound::SoundRequest>();
    // The camera's shakes and the projectiles stuck in a creature whose appearance changed.
    v.each::<crate::game::effects::CameraShakeApplied>();
    v.each::<crate::game::combat::projectile_manager::StuckRemoval>();
    // The interface: the notices and alerts, the portraits to render again and the scripts' calls into movies.
    v.each::<crate::gui::ApprovalNotice>();
    v.each::<crate::gui::ItemsReceived>();
    v.each::<crate::gui::LevelUpNotice>();
    v.each::<crate::gui::AlertRequest>();
    v.each::<crate::gui::QuestNotice>();
    v.each::<crate::gui::QuestBanner>();
    v.each::<crate::world::codex::CodexUpdate>();
    v.each::<crate::gui::PortraitRender>();
    v.each::<crate::gui::views::Invoke>();
    // The rows played at once on a creature's body, and what a sync effect's removal left its animation to do.
    v.each::<crate::animation::play::IdlePlay>();
    v.each::<crate::animation::play::PausePlay>();
    v.each::<crate::animation::play::AppearClip>();
    v.each::<crate::game::effects::suspend::EffectAnimationReplay>();
    v.each::<crate::animation::clip_events::ClipEventPlay>();
    v.each::<crate::game::effects::sync_pair::Released>();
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
}

/// `to`'s untaken messages of every type let go, and `from`'s put in their place in their order (`from`'s emptied): a rules'
/// world moved into the place of another ([`World::move_into`], [`World::unload_module`]) tells the host what it told,
/// and nothing the world it replaces told, as its lists replaced the other's. Both have the types [`register`]ed.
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
    /// A record told to the host: written to its type's message buffer, which the type's reader takes in write order.
    pub fn tell<M: Message>(&mut self, message: M) {
        let written = self.0.write_message(message);
        debug_assert!(written.is_some(), "a message type the rules' world registers (world/told.rs)");
    }

    /// The records of type `M` told and kept, oldest first, read in place without taking them: in a world no host updates
    /// (a test's) every one told; in the app's, those Bevy has not yet let go, read or not.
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

    /// The records of type `M` told and not yet taken let go: a reader that has not read them never will.
    pub fn forget_told<M: Message>(&mut self) {
        self.0.resource_mut::<Messages<M>>().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::projectile_manager::StuckRemoval;

    /// A rules' world moved into the place of another shall tell the host what it told, in its order, and nothing the world
    /// it replaces had told and the host had not taken, as the lists it carried replaced the other's.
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
