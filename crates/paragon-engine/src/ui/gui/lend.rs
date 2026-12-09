//! The rules' world and the screens' state lent to the movies' calls while the movies run.

use crate::ui::gui::chargen_messages::CharGenState;

/// What a movie's call may reach while the movies run. The engine's `SendMessage` is `Messages::Send`, synchronous,
/// inside the ActionScript call (`GuiExternal::SendMessage` 0x0051C83B → 0x004D20C0; DAOLib dev/GUI.md), and the movies
/// are written for it: they send, and read back on the next line. `drive` lends the script world and what the handlers
/// write to its hooks for the time it steps the movies ([`Lending`]); a hook then answers a message at once
/// ([`dispatch`]), and queues it for `actions` only where nothing is lent or the message needs the Bevy side.
#[derive(Clone, Default)]
pub(super) struct Lend(std::rc::Rc<std::cell::RefCell<Option<Lent>>>);

/// The parts lent: the script world and its scripts, the save screens' job and character creation's state.
pub(super) struct Lent {
    pub(super) world: paragon_core::world::World,
    pub(super) cache: crate::scripting::ScriptCache,
    pub(super) job: crate::ui::saves::SaveJob,
    pub(super) chargen: CharGenState,
}

impl Lend {
    /// `call` over the lent parts, none where nothing is lent (or the lend is in use: a handler does not call a movie).
    pub(super) fn with<R>(&self, call: impl FnOnce(&mut Lent) -> R) -> Option<R> {
        self.0.try_borrow_mut().ok()?.as_mut().map(call)
    }
}

/// The parts lent for as long as it lives, and put back when it goes: the app's world whole (the rules' world is the
/// app's own), with the scripts read so far, the save screens' job and character creation's state taken out of it for
/// the hooks, an empty world in its place meanwhile.
pub(super) struct Lending<'a> {
    lend: &'a Lend,
    world: &'a mut bevy::prelude::World,
    /// The empty world, kept from one lend to the next so that none is made each frame.
    spare: &'a mut Option<paragon_core::world::World>,
}

impl<'a> Lending<'a> {
    /// Whether the app has what is lent: the rules' world, the scripts read so far, the save screens' job and
    /// creation's state.
    pub(super) fn can_lend(world: &bevy::prelude::World) -> bool {
        world.contains_resource::<paragon_core::world::ActiveModule>()
            && world.contains_resource::<crate::scripting::ScriptCache>()
            && world.contains_resource::<crate::ui::saves::SaveJob>()
            && world.contains_resource::<CharGenState>()
    }

    /// Lends the app's world so movie hooks can answer script calls synchronously.
    pub(super) fn new(
        lend: &'a Lend,
        world: &'a mut bevy::prelude::World,
        spare: &'a mut Option<paragon_core::world::World>,
    ) -> Self {
        let cache = std::mem::take(&mut *world.resource_mut::<crate::scripting::ScriptCache>());
        let job = std::mem::take(&mut *world.resource_mut::<crate::ui::saves::SaveJob>());
        let chargen = std::mem::take(&mut *world.resource_mut::<CharGenState>());
        let stand_in = spare.take().unwrap_or_default();
        let rules = std::mem::replace(paragon_core::world::World::from_ecs_mut(world), stand_in);
        *lend.0.borrow_mut() = Some(Lent {
            world: rules,
            cache,
            job,
            chargen,
        });
        Self { lend, world, spare }
    }
}

impl Drop for Lending<'_> {
    fn drop(&mut self) {
        if let Some(lent) = self.lend.0.borrow_mut().take() {
            let stand_in = std::mem::replace(paragon_core::world::World::from_ecs_mut(self.world), lent.world);
            *self.spare = Some(stand_in);
            *self.world.resource_mut::<crate::scripting::ScriptCache>() = lent.cache;
            *self.world.resource_mut::<crate::ui::saves::SaveJob>() = lent.job;
            *self.world.resource_mut::<CharGenState>() = lent.chargen;
        }
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    /// A resource of the app's own, beside the rules.
    #[derive(bevy::prelude::Resource)]
    struct AppOwn;

    /// While the movies step, a hook shall reach the app's world (its rules, its scripts read so far) through the lend,
    /// and a hook inside a hook none; when the lend ends, the app's world shall be back whole, its rules and its own
    /// resources.
    #[test]
    fn the_lend_gives_the_world_while_it_lasts_and_takes_it_back() {
        let lend = Lend::default();
        let mut world = bevy::prelude::World::new();
        crate::scripting::rules::rules_into(&mut world, paragon_core::world::World::default());
        world.init_resource::<crate::scripting::ScriptCache>();
        world.init_resource::<crate::ui::saves::SaveJob>();
        world.init_resource::<CharGenState>();
        world.insert_resource(AppOwn);
        assert!(Lending::can_lend(&world));
        let hero = world.resource::<paragon_core::world::ActiveHero>().0;
        // Nothing lent: a hook queues the message for the frame.
        assert!(lend.with(|_| ()).is_none());
        let mut spare = None;
        {
            let _lending = Lending::new(&lend, &mut world, &mut spare);
            assert_eq!(lend.with(|l| l.world.hero()), Some(hero));
            assert_eq!(lend.with(|l| l.world.ecs().contains_resource::<AppOwn>()), Some(true));
            // A handler is not in a handler: the lend in use is none.
            assert_eq!(lend.with(|_| lend.with(|_| ()).is_none()), Some(true));
        }
        assert!(lend.with(|_| ()).is_none());
        assert_eq!(world.resource::<paragon_core::world::ActiveHero>().0, hero);
        assert!(world.contains_resource::<AppOwn>(), "the app's own resources back");
        assert!(Lending::can_lend(&world), "the lent parts back");
    }
}
