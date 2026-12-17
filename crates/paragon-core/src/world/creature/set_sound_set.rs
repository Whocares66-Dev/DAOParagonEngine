//! `CCCreature`'s sound set: `ForScript_SetSoundSet`, the message, the rebuild.

use crate::audio::sound_set::ProjectStep;
use crate::world::World;
use crate::world::creature::records::Voice;
use crate::world::game::Data;

// A creature's sound set (+0x96C, a name such as `ss_pc_mhuman_wise`) is the one its barks play from (PlaySoundSet's
// lines are `sst_<set>`'s and `sse_<set>`'s), empty for none; its default sound set (+0x988, saved as
// SavegameDefaultSoundSet
// 16952) is its template's or the last SetSoundSet's, which a model build of a changed appearance at the creature's own
// one goes back to ([`rebuild_sound_set`]): `Voice::sound_set` and `Voice::default_sound_set`.

/// `CCCreature::ForScript_SetSoundSet` (0x006BD0E0, GOG; DAOLib dev/AUDIO.md "0x006BD0E0 in full", DAOLib 806d525):
/// nothing when the name is the creature's set already (0x004C0DE0 at 0x006BD12D, exact and case-sensitive); else the
/// name stored as given (+0x96C, 0x006BD155) and, with `default`, as the default too (+0x988, 0x006BD16B). Both stores
/// come before the project load (0x005BA220 at 0x006BD182), so a failed load leaves them; the load is told to the
/// host's audio (a [`ProjectStep`](crate::audio::sound_set::ProjectStep)), which raises `Disable2DAProbabilities`
/// (0x006BD1EB) then, not at a bark. The set replaced is unloaded before it (0x005B8630 at 0x006BD14D, the step before
/// the load). Its callers: SetSoundSet (182, `ScriptCommand::SETSOUNDSET` 0x00664350) with `default`; the template load
/// (`load_sound_set`); the save load (0x006BE980: SavegameDefaultSoundSet 16952 into +0x988, then
/// SavegamePlayerSoundSet 16951 through this call without `default`); the GUI's SetSoundSetMessage (0x0060B9C0,
/// directly) without it; the creature's message handler (0x006BE480) without it, assigning +0x988 too. Not a creature:
/// nothing.
pub fn set_sound_set(world: &mut World, creature: u32, name: &str, default: bool) {
    let Some(x) = world.creature_mut(creature) else {
        return;
    };
    let steps = assign(creature, &mut x.voice, name, default);
    tell_project_steps(world, steps);
}

/// The same assignment for the creation screen's paper creature (0x007BC110). Its project has no world
/// object to flag on load. In particular, auditioning a project must not set the hero's probability flag.
pub(crate) fn set_paper_sound_set(world: &mut World, voice: &mut Voice, name: &str) {
    let steps = assign(crate::scripting::value::OBJECT_INVALID, voice, name, false);
    tell_project_steps(world, steps);
}

fn assign(creature: u32, voice: &mut Voice, name: &str, default: bool) -> [Option<ProjectStep>; 2] {
    // An equal name skips the default's store too (that store is inside the branch).
    if voice.sound_set == name {
        return [None, None];
    }
    if default {
        name.clone_into(&mut voice.default_sound_set);
    }
    replace_project(creature, &mut voice.sound_set, name.to_owned())
}

fn replace_project(creature: u32, current: &mut String, name: String) -> [Option<ProjectStep>; 2] {
    let replaced = std::mem::replace(current, name.clone());
    // The set it had (+0x980 not 0, 0x006BD13C) lets its project go first (`SoundManager::UnloadProject` 0x005B8630,
    // CALL 0x006BD14D, before the stores): the host's audio, ahead of the load below.
    let unload = (!replaced.is_empty()).then_some(ProjectStep::Unload(replaced));
    // An empty name loads nothing (0x006BD173); else the project's load and its `Disable2DAProbabilities` test, the
    // host's audio, at the assignment.
    let load = (!name.is_empty()).then_some(ProjectStep::Load(creature, name)); // CALL 0x006BD182
    [unload, load]
}

fn tell_project_steps(world: &mut World, steps: [Option<ProjectStep>; 2]) {
    for step in steps.into_iter().flatten() {
        world.tell(crate::gui::sound::SoundRequest::Project(step));
    }
}

/// `CCCreature::HandleMessage_SetSoundSetMessage` (0x006BE480): the message's string (+4) given through
/// `ForScript_SetSoundSet` without `default` (CALL 0x006BE48E, [`set_sound_set`]), then stored as the default (+0x988,
/// 0x006BE49A) whatever that call did, so a name equal to the set, which the call leaves alone, still becomes the
/// default. Handled (`MOV AL, 1`, 0x006BE4A0). The handler is the creature's (filed for `CCCreature` by 0x006BFC00):
/// for a receiver of another class the registry finds none and the message is not handled (`MessageRegistry::Dispatch`
/// 0x004D8330, `XOR AL, AL` at 0x004D8375), nothing stored.
///
/// Left: the app's GUI dispatch has no arm calling this. The message is made only by the movies' text route
/// (`SetSoundSetMessage::Create` 0x00607D30 from `GuiExternal::BuildSendMessage` 0x00524E30), which sends it to the
/// object the movie's path names; the voice page names the GUI system, whose own handler (0x0060B9C0,
/// `chargen::handle_message_set_sound_set`) is the one Paragon runs. The exe's code names no movie that sends it to a
/// creature's path, so none is routed here.
pub fn handle_message_set_sound_set_message(world: &mut World, creature: u32, name: &str) -> bool {
    if world.creature(creature).is_none() {
        return false;
    }
    set_sound_set(world, creature, name, false);
    if let Some(x) = world.creature_mut(creature) {
        name.clone_into(&mut x.voice.default_sound_set);
    }
    true
}

/// The sound set `CCCreature::BuildModel` (0x006BDC70) leaves on a creature whose appearance it has rebuilt after a
/// change (its `SetAppearance` 0x006C1400 passes the change in `BuildModel`'s third argument): the appearance copy's
/// own row (+0x58) is the one it was made with (+0x5A, `original`): the creature's default sound set (+0x988) again
/// (0x006BE021 to 0x006BE02C, `SetSoundSet` without `default`); another row: its apr_base `Default_Sound_Set`, where
/// the table has one (0x006BE063 to 0x006BE08A).
pub fn rebuild_sound_set(world: &mut World, data: &dyn Data, creature: u32, original: i32) {
    let (Some(c), Some(model)) = (world.creature(creature), world.model_state(creature)) else {
        return;
    };
    let row = model.appearance;
    let set = if row == original {
        (c.voice.sound_set != c.voice.default_sound_set).then(|| c.voice.default_sound_set.clone())
    } else {
        crate::tables::apr_base::default_sound_set(data, row).filter(|set| set != &c.voice.sound_set)
    };
    if let Some(set) = set
        && let Some(c) = world.creature_mut(creature)
    {
        let steps = replace_project(creature, &mut c.voice.sound_set, set);
        tell_project_steps(world, steps);
    }
}

/// The template load's part (0x006C06F0): the template's SoundSet resource name cut at its first '.' (0x006C0972 to
/// 0x006C099A) stored as the default (+0x988, 0x006C09C7) whatever the set is, then given through `set_sound_set`
/// without `default` (0x006C09DE). Not a creature: nothing.
pub fn load_sound_set(world: &mut World, creature: u32, template_set: &str) {
    let Some(x) = world.creature_mut(creature) else {
        return;
    };
    let template_set = template_set.split('.').next().unwrap_or_default();
    template_set.clone_into(&mut x.voice.default_sound_set);
    set_sound_set(world, creature, template_set, false);
}

/// A creature's sound set (+0x96C, `Voice::sound_set`): empty for none, or for no creature.
pub fn sound_set(world: &World, creature: u32) -> &str {
    world.creature(creature).map_or("", |x| x.voice.sound_set.as_str())
}

/// A creature's Disable2DAProbabilities flag (+0x969, a byte): the set's project says so (its group `VO`'s property of
/// that name is 1) when `SetSoundSet` 0x006BD0E0 loads it (0x006BD1EB tests it, 0x006BD1ED: `mov [ebx+0x969], 1`), and
/// nothing clears it, not even a set that is changed. While it stands, every bark of the creature plays
/// (`EntryTables::ignores_probabilities`). It is `Voice::ignores_probabilities`, set by the host's audio, which is the
/// one that reads the project.
///
/// The creature's Disable2DAProbabilities flag is raised (0x006BD1EB); nothing for a thing that is not a creature.
pub fn set_ignores_2da_probabilities(world: &mut World, creature: u32) {
    if let Some(x) = world.creature_mut(creature) {
        x.voice.ignores_probabilities = true;
    }
}

/// Whether the creature's Disable2DAProbabilities flag (+0x969) is raised.
pub fn ignores_2da_probabilities(world: &World, creature: u32) -> bool {
    world.creature(creature).is_some_and(|x| x.voice.ignores_probabilities)
}
