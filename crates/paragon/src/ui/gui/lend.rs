//! The rules' world and the screens' state lent to the movies' calls while the movies run.

use crate::ui::gui::chargen_messages::CharGenState;

/// What a movie's call may reach while the movies run. The engine's `SendMessage` is `Messages::Send`, synchronous, inside the
/// ActionScript call (`GuiExternal::SendMessage` 0x0051C83B → 0x004D20C0; DAOLib dev/GUI.md), and the movies are written for it:
/// they send, and read back on the next line. `drive` lends the script world and what the handlers write to its hooks for the
/// time it steps the movies ([`Lending`]); a hook then answers a message at once ([`dispatch`]), and queues it for `actions`
/// only where nothing is lent or the message needs the Bevy side.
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

/// The parts lent for as long as it lives, and put back when it goes.
pub(super) struct Lending<'a> {
    lend: &'a Lend,
    world: &'a mut paragon_core::world::World,
    cache: &'a mut crate::scripting::ScriptCache,
    job: &'a mut crate::ui::saves::SaveJob,
    chargen: &'a mut CharGenState,
}

impl<'a> Lending<'a> {
    pub(super) fn new(
        lend: &'a Lend,
        world: &'a mut paragon_core::world::World,
        cache: &'a mut crate::scripting::ScriptCache,
        job: &'a mut crate::ui::saves::SaveJob,
        chargen: &'a mut CharGenState,
    ) -> Self {
        *lend.0.borrow_mut() = Some(Lent {
            world: std::mem::take(world),
            cache: std::mem::take(cache),
            job: std::mem::take(job),
            chargen: std::mem::take(chargen),
        });
        Self {
            lend,
            world,
            cache,
            job,
            chargen,
        }
    }
}

impl Drop for Lending<'_> {
    fn drop(&mut self) {
        if let Some(lent) = self.lend.0.borrow_mut().take() {
            *self.world = lent.world;
            *self.cache = lent.cache;
            *self.job = lent.job;
            *self.chargen = lent.chargen;
        }
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn the_lend_gives_the_world_while_it_lasts_and_takes_it_back() {
        let lend = Lend::default();
        let mut world = paragon_core::world::World::default();
        let mut cache = crate::scripting::ScriptCache::default();
        let mut job = crate::ui::saves::SaveJob::default();
        let mut chargen = CharGenState::default();
        let hero = world.hero();
        // Nothing lent: a hook queues the message for the frame.
        assert!(lend.with(|_| ()).is_none());
        {
            let _lending = Lending::new(&lend, &mut world, &mut cache, &mut job, &mut chargen);
            assert_eq!(lend.with(|l| l.world.hero()), Some(hero));
            // A handler is not in a handler: the lend in use is none.
            assert_eq!(lend.with(|_| lend.with(|_| ()).is_none()), Some(true));
        }
        assert!(lend.with(|_| ()).is_none());
        assert_eq!(world.hero(), hero);
    }
}
