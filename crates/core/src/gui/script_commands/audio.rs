use crate::scripting::machine::Machine;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The objects of a kind and a tag in the controlled creature's area, as the exe walks that area's object list for
/// ActivateSoundByTag and SetMusicVolumeStateByTag (sounds.md); the tag compared as the engine compares one:
/// ordinal and case-sensitive over the whole string (`0x004C0DE0` over std::wstring::compare 0x00414170, whose loop
/// 0x00413800 folds nothing; sounds.md). None with no controlled creature.
pub(crate) fn in_players_area(world: &World, kind: ObjectType, tag: &str) -> Vec<u32> {
    let Some(area) = world
        .place(crate::game::party::selection::controlled(world.party_state()))
        .map(|place| place.area)
    else {
        return Vec::new();
    };
    world
        .objects()
        .filter(|object| {
            object.kind == kind && object.tag == tag && world.place(object.id).is_some_and(|place| place.area == area)
        })
        .map(|object| object.id)
        .collect()
}

/// `ScriptCommand::PlayOrStopMusic` (0x0065CFD0), PlayMusic's and StopMusic's one handler: the name popped as a string
/// (StackPopString, CALL 0x00A2F4C0 at 0x0065D01A), a cell that is no string (a resource's included) or an empty stack
/// failing the command with -639 (0x0065D034). Then only `SoundManager::Get` (0x005B9020), its answer unused, and 0: no
/// music is played or stopped (DAOLib sounds.md); music is the area's and its music-volume triggers'.
pub(crate) fn play_or_stop_music(m: &mut Machine) -> Result<(), String> {
    m.pop_string()?; // StackPopString, CALL 0x00A2F4C0 at 0x0065D01A
    Ok(())
}

#[cfg(test)]
mod tests;
