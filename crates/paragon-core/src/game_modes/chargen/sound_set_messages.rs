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

/// `GUI::DragonAgeGUISystem::HandleMessage_TestSoundSetMessage` (0x0060BA20): the voice page's audition. Unhandled
/// (false, 0x0060BA72) where the scene is not the creation screen (the `GUICharGen` cast at 0x0060BA38) or its
/// paperdoll has no creature (+0x110's +0x5C attribute, 0x0060BA54). Else the message's entry (+4, 0x0060BA62) is
/// played on the paper creature (`ECX` at 0x0060BA66) by `ForScript_PlaySoundSet` (0x006B5740) at
/// [`TEST_SOUND_SET_PROBABILITY`], forced (the 1 at 0x0060BA58), and the message is handled (0x0060BA6D).
pub fn handle_message_test_sound_set(
    world: &mut crate::world::World,
    chargen_screen: bool,
    paper_creature: Option<u32>,
    entry: i32,
) -> bool {
    let Some(creature) = paper_creature.filter(|_| chargen_screen) else {
        return false;
    };
    let set = world
        .creature(creature)
        .map_or_else(String::new, |c| c.voice.sound_set.clone());
    world.tell(crate::gui::sound::SoundRequest::SoundSet {
        creature,
        set,
        entry,
        probability: TEST_SOUND_SET_PROBABILITY,
        force: true,
    });
    true
}
