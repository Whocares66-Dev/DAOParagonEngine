//! `GUI::DragonAgeGUISystem`'s SetSoundSet and TestSoundSet messages.

/// `GUI::DragonAgeGUISystem::HandleMessage_SetSoundSetMessage` (0x0060B9C0): the voice page's pick. Unhandled (false,
/// 0x0060BA0C) where the scene is not the creation screen (the `GUICharGen` cast at 0x0060B9D8) or its paperdoll has no
/// creature (+0x110's +0x5C attribute, 0x0060B9F4). Else the paper creature is given the message's string (+4) whole,
/// an empty one too, through `ForScript_SetSoundSet(name, 0)` (0x006BD0E0 at 0x0060BA02), not as its default, and the
/// message is handled (0x0060BA07).
pub fn handle_message_set_sound_set(
    world: &mut crate::world::World,
    chargen_screen: bool,
    paper_creature: Option<u32>,
    name: &str,
) -> bool {
    let Some(creature) = paper_creature.filter(|_| chargen_screen) else {
        return false;
    };
    crate::world::creature::set_sound_set::set_sound_set(world, creature, name, false);
    true
}

/// The probability the voice page's audition plays its entry at: the `FLD1` at 0x0060BA56.
pub const TEST_SOUND_SET_PROBABILITY: f32 = 1.0;

/// `GUI::DragonAgeGUISystem::HandleMessage_TestSoundSetMessage` (0x0060BA20): the voice page's audition. Unhandled (false,
/// 0x0060BA72) where the scene is not the creation screen (the `GUICharGen` cast at 0x0060BA38) or its paperdoll has no
/// creature (+0x110's +0x5C attribute, 0x0060BA54). Else the message's entry (+4, 0x0060BA62) is played on the paper creature
/// (`ECX` at 0x0060BA66) by `ForScript_PlaySoundSet` (0x006B5740) at [`TEST_SOUND_SET_PROBABILITY`], forced (the 1 at
/// 0x0060BA58), and the message is handled (0x0060BA6D).
pub fn handle_message_test_sound_set(
    world: &mut crate::world::World,
    chargen_screen: bool,
    paper_creature: Option<u32>,
    entry: i32,
) -> bool {
    let Some(creature) = paper_creature.filter(|_| chargen_screen) else {
        return false;
    };
    world.interface.sounds.push(crate::gui::sound::SoundRequest::SoundSet {
        creature,
        entry,
        probability: TEST_SOUND_SET_PROBABILITY,
        force: true,
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_set(w: &crate::world::World, creature: u32) -> Option<String> {
        w.get(creature).and_then(|x| {
            x.strings
                .get(crate::world::creature::set_sound_set::DEFAULT_SOUND_SET)
                .cloned()
        })
    }

    /// Off the creation screen (the GUICharGen cast fails, 0x0060B9E2) the message is unhandled and no set changes.
    #[test]
    fn set_sound_set_off_the_creation_screen_is_unhandled() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        assert!(!handle_message_set_sound_set(&mut w, false, Some(hero), "voice"));
        assert_eq!(crate::world::creature::set_sound_set::sound_set(&w, hero), "");
        assert!(w.sound_set_loads.is_empty());
    }

    /// With no paper creature (0x0060B9F4) the message is unhandled.
    #[test]
    fn set_sound_set_with_no_paper_creature_is_unhandled() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        assert!(!handle_message_set_sound_set(&mut w, true, None, "voice"));
        assert_eq!(crate::world::creature::set_sound_set::sound_set(&w, hero), "");
        assert!(w.sound_set_loads.is_empty());
    }

    /// The paper creature gets the set, not as its default (`ForScript_SetSoundSet(name, 0)` at 0x0060BA02), and the
    /// set's project is loaded.
    #[test]
    fn set_sound_set_gives_the_paper_creature_the_set_not_as_default() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        crate::world::creature::set_sound_set::set_sound_set(&mut w, hero, "old", true);
        w.sound_set_loads.clear();
        assert!(handle_message_set_sound_set(&mut w, true, Some(hero), "voice"));
        assert_eq!(crate::world::creature::set_sound_set::sound_set(&w, hero), "voice");
        assert_eq!(default_set(&w, hero).as_deref(), Some("old"));
        assert_eq!(w.sound_set_loads, [(hero, "voice".to_owned())]);
    }

    /// The message's string goes through as given, an empty one too: it replaces the set, and loads nothing (0x006BD173).
    #[test]
    fn set_sound_set_passes_an_empty_name() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        crate::world::creature::set_sound_set::set_sound_set(&mut w, hero, "voice", false);
        w.sound_set_loads.clear();
        assert!(handle_message_set_sound_set(&mut w, true, Some(hero), ""));
        assert_eq!(crate::world::creature::set_sound_set::sound_set(&w, hero), "");
        assert!(w.sound_set_loads.is_empty());
    }

    /// The message is handled (0x0060BA07) even when the name is the creature's set already, which SetSoundSet skips.
    #[test]
    fn set_sound_set_of_the_same_set_is_still_handled() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        crate::world::creature::set_sound_set::set_sound_set(&mut w, hero, "voice", false);
        w.sound_set_loads.clear();
        assert!(handle_message_set_sound_set(&mut w, true, Some(hero), "voice"));
        assert_eq!(crate::world::creature::set_sound_set::sound_set(&w, hero), "voice");
        assert!(w.sound_set_loads.is_empty(), "an equal name loads nothing again");
    }

    /// The audition plays only on the creation screen's paper creature (0x0060BA38, 0x0060BA54): elsewhere, or with none,
    /// the message is unhandled and nothing plays.
    #[test]
    fn test_sound_set_0x0060ba20_needs_the_creation_screen_and_its_paper_creature() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        assert!(!handle_message_test_sound_set(&mut w, false, Some(hero), 3));
        assert!(!handle_message_test_sound_set(&mut w, true, None, 3));
        assert!(w.interface.sounds.is_empty());
    }

    /// The paper creature plays the message's entry at probability 1, forced (0x0060BA56, 0x0060BA58), and the message is
    /// handled.
    #[test]
    fn test_sound_set_0x0060ba20_plays_the_entry_on_the_paper_creature_forced() {
        let mut w = crate::world::World::default();
        let hero = w.hero();
        assert!(handle_message_test_sound_set(&mut w, true, Some(hero), 7));
        assert_eq!(
            w.interface.sounds,
            [crate::gui::sound::SoundRequest::SoundSet {
                creature: hero,
                entry: 7,
                probability: 1.0,
                force: true,
            }]
        );
    }
}
