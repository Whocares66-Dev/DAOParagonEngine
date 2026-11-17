//! `CCCreature`'s sound set: `ForScript_SetSoundSet`, the message, the rebuild.

use crate::world::state::object::ObjectType;

/// A creature's sound set (creature +0x96C, a name such as `ss_pc_mhuman_wise`): the one its barks play from
/// (PlaySoundSet's lines are `sst_<set>`'s and `sse_<set>`'s), kept in its `strings` under this key. None or empty: no
/// set.
pub const SOUND_SET: &str = "sound_set";
/// A creature's default sound set (+0x988, saved as SavegameDefaultSoundSet 16952): its template's, or the last
/// SetSoundSet's. A model build of a changed appearance at the creature's own one goes back to it ([`rebuild_sound_set`]).
pub const DEFAULT_SOUND_SET: &str = "default_sound_set";

/// `CCCreature::ForScript_SetSoundSet` (0x006BD0E0, GOG; DAOLib dev/AUDIO.md "0x006BD0E0 in full", DAOLib 806d525):
/// nothing when the name is the creature's set already (0x004C0DE0 at 0x006BD12D, exact and case-sensitive); else
/// the name stored as given (+0x96C, 0x006BD155) and, with `default`, as the default too (+0x988, 0x006BD16B). Both
/// stores come before the project load (0x005BA220 at 0x006BD182), so a failed load leaves them; the load is handed to the
/// host's audio (`World::sound_set_loads`), which raises `Disable2DAProbabilities` (0x006BD1EB) then, not at a bark. The set
/// replaced is unloaded before it (0x005B8630 at 0x006BD14D, `World::sound_set_unloads`). Its callers: SetSoundSet
/// (182, `ScriptCommand::SETSOUNDSET` 0x00664350) with `default`; the template load (`load_sound_set`); the save load
/// (0x006BE980: SavegameDefaultSoundSet 16952 into +0x988, then SavegamePlayerSoundSet 16951 through this call without
/// `default`); the GUI's SetSoundSetMessage (0x0060B9C0, directly) without it; the creature's message handler
/// (0x006BE480) without it, assigning +0x988 too. Not a creature: nothing.
pub fn set_sound_set(world: &mut crate::world::World, creature: u32, name: &str, default: bool) {
    let Some(x) = world.object_mut(creature).filter(|x| x.kind == ObjectType::Creature) else {
        return;
    };
    // An equal name skips the default's store too (that store is inside the branch).
    if x.strings.get(SOUND_SET).map_or("", String::as_str) == name {
        return;
    }
    let replaced = x.strings.insert(SOUND_SET, name.to_owned());
    if default {
        x.strings.insert(DEFAULT_SOUND_SET, name.to_owned());
    }
    // The set it had (+0x980 not 0, 0x006BD13C) lets its project go first (`SoundManager::UnloadProject` 0x005B8630, CALL
    // 0x006BD14D, before the stores): the host's audio, ahead of the load below.
    if let Some(old) = replaced.filter(|old| !old.is_empty()) {
        world.sound_set_unloads.push((world.sound_set_loads.len(), old));
    }
    // An empty name loads nothing (0x006BD173); else the project's load and its `Disable2DAProbabilities` test, the host's
    // audio, at the assignment.
    if !name.is_empty() {
        world.sound_set_loads.push((creature, name.to_owned())); // CALL 0x006BD182
    }
}

/// `CCCreature::HandleMessage_SetSoundSetMessage` (0x006BE480): the message's string (+4) given through `ForScript_SetSoundSet`
/// without `default` (CALL 0x006BE48E, [`set_sound_set`]), then stored as the default (+0x988, 0x006BE49A) whatever that call
/// did, so a name equal to the set, which the call leaves alone, still becomes the default. Handled (`MOV AL, 1`, 0x006BE4A0).
/// The handler is the creature's (filed for `CCCreature` by 0x006BFC00): for a receiver of another class the registry finds
/// none and the message is not handled (`MessageRegistry::Dispatch` 0x004D8330, `XOR AL, AL` at 0x004D8375), nothing stored.
///
/// Left: the app's GUI dispatch has no arm calling this. The message is made only by the movies' text route
/// (`SetSoundSetMessage::Create` 0x00607D30 from `GuiExternal::BuildSendMessage` 0x00524E30), which sends it to the object
/// the movie's path names; the voice page names the GUI system, whose own handler (0x0060B9C0,
/// `chargen::handle_message_set_sound_set`) is the one Paragon runs. The exe's code names no movie that sends it to a
/// creature's path, so none is routed here.
pub fn handle_message_set_sound_set_message(world: &mut crate::world::World, creature: u32, name: &str) -> bool {
    if !world.get(creature).is_some_and(|x| x.kind == ObjectType::Creature) {
        return false;
    }
    set_sound_set(world, creature, name, false);
    if let Some(x) = world.object_mut(creature) {
        x.strings.insert(DEFAULT_SOUND_SET, name.to_owned());
    }
    true
}

/// apr_base's `Default_Sound_Set` (0x1F6B90F1), the sound set a creature takes with an appearance that is not its own
/// (`CCCreature::BuildModel` 0x006BDC70 at 0x006BE063: `CRules::GetString(2, row, 0x1F6B90F1)`).
const DEFAULT_SOUND_SET_COLUMN: &str = "Default_Sound_Set";

/// The sound set `CCCreature::BuildModel` (0x006BDC70) leaves on a creature whose appearance it has rebuilt after a change (its
/// `SetAppearance` 0x006C1400 passes the change in `BuildModel`'s third argument): the appearance copy's own row (+0x58) is the
/// one it was made with (+0x5A, `original`): the creature's default sound set (+0x988) again (0x006BE021 to 0x006BE02C, `SetSoundSet`
/// without `default`); another row: its apr_base `Default_Sound_Set`, where the table has one (0x006BE063 to 0x006BE08A).
pub fn rebuild_sound_set(
    world: &mut crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    creature: u32,
    original: i32,
) {
    let Some(x) = world.get(creature).filter(|x| x.kind == ObjectType::Creature) else {
        return;
    };
    let row = x.appearance;
    let set = if row == original {
        Some(x.strings.get(DEFAULT_SOUND_SET).cloned().unwrap_or_default())
    } else {
        data.and_then(|d| d.m2da_string(crate::TABLE_APPEARANCE, DEFAULT_SOUND_SET_COLUMN, row, ""))
    };
    if let Some(set) = set {
        set_sound_set(world, creature, &set, false);
    }
}

/// The template load's part (0x006C06F0): the template's SoundSet resource name cut at its first '.' (0x006C0972 to
/// 0x006C099A) stored as the default (+0x988, 0x006C09C7) whatever the set is, then given through `set_sound_set`
/// without `default` (0x006C09DE). Not a creature: nothing.
pub fn load_sound_set(world: &mut crate::world::World, creature: u32, template_set: &str) {
    let Some(x) = world.object_mut(creature).filter(|x| x.kind == ObjectType::Creature) else {
        return;
    };
    let template_set = template_set.split('.').next().unwrap_or_default();
    x.strings.insert(DEFAULT_SOUND_SET, template_set.to_owned());
    set_sound_set(world, creature, template_set, false);
}

/// A creature's sound set (`SOUND_SET`, +0x96C): empty for none, or for no creature.
pub fn sound_set(world: &crate::world::World, creature: u32) -> &str {
    world
        .get(creature)
        .and_then(|x| x.strings.get(SOUND_SET))
        .map_or("", String::as_str)
}

/// A creature's Disable2DAProbabilities flag (+0x969, a byte): the set's project says so (its group `VO`'s property of that
/// name is 1) when `SetSoundSet` 0x006BD0E0 loads it (0x006BD1EB tests it, 0x006BD1ED: `mov [ebx+0x969], 1`), and nothing clears it, not even a
/// set that is changed. While it stands, every bark of the creature plays (`EntryTables::ignores_probabilities`). It is
/// kept in the creature's `state`, set by the host's audio, which is the one that reads the project.
pub const IGNORES_2DA_PROBABILITIES: &str = "ignores_2da_probabilities";

/// The creature's flag is raised (0x006BD1EB); nothing for a thing that is not a creature.
pub fn set_ignores_2da_probabilities(world: &mut crate::world::World, creature: u32) {
    if let Some(x) = world.object_mut(creature).filter(|x| x.kind == ObjectType::Creature) {
        x.state.insert(IGNORES_2DA_PROBABILITIES, 1);
    }
}

/// Whether the creature's Disable2DAProbabilities flag (+0x969) is raised.
pub fn ignores_2da_probabilities(world: &crate::world::World, creature: u32) -> bool {
    world
        .get(creature)
        .is_some_and(|x| x.state.get(IGNORES_2DA_PROBABILITIES).copied().unwrap_or(0) != 0)
}

#[cfg(test)]
mod tests {
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::names::SET_CREATURE_RACIAL_TYPE;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// `ForScript_SetSoundSet` (0x006BD0E0): every assignment of a new, non-empty set hands its project's load to the host
    /// (0x006BD182), each in turn, so a set given and replaced before any bark still has its `Disable2DAProbabilities` read
    /// (0x006BD1EB); the same name again (0x006BD12D) and an empty one (0x006BD173) load nothing.
    #[test]
    fn for_script_set_sound_set_loads_each_set_at_assignment() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_first", false);
        super::set_sound_set(&mut w, c, "ss_first", false);
        super::set_sound_set(&mut w, c, "ss_second", true);
        super::set_sound_set(&mut w, c, "", false);
        assert_eq!(
            std::mem::take(&mut w.sound_set_loads),
            [(c, "ss_first".to_owned()), (c, "ss_second".to_owned())]
        );
        assert_eq!(super::sound_set(&w, c), "");
    }

    /// `SoundManager::UnloadProject` 0x005B8630 as the creature calls it: `ForScript_SetSoundSet` unloads the set it
    /// replaces (0x006BD14D) before it loads the new one (0x006BD182), a creature with no set (+0x980 zero, 0x006BD13C)
    /// unloading nothing, and the same name again (0x006BD134) nothing; the destructor unloads the set the creature has
    /// (0x006BB3E4), none where it has none (0x006BB3CD).
    #[test]
    fn unload_project_0x005b8630_the_creature_unloads_the_set_it_leaves_before_the_next_load() {
        use crate::audio::sound_set::{ProjectStep, project_steps};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let bare = w.add(ObjectType::Creature, "bare", "bare", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_a", false);
        assert!(w.sound_set_unloads.is_empty(), "no set before: nothing to unload");
        super::set_sound_set(&mut w, c, "ss_a", true);
        assert!(w.sound_set_unloads.is_empty(), "the same name: nothing done");
        super::set_sound_set(&mut w, c, "ss_b", false);
        w.destroy(bare);
        w.destroy(c);
        let steps = project_steps(
            std::mem::take(&mut w.sound_set_loads),
            std::mem::take(&mut w.sound_set_unloads),
        );
        assert_eq!(
            steps,
            [
                ProjectStep::Load(c, "ss_a".to_owned()),
                ProjectStep::Unload("ss_a".to_owned()),
                ProjectStep::Load(c, "ss_b".to_owned()),
                ProjectStep::Unload("ss_b".to_owned()),
            ]
        );
    }

    /// 0x006BD14D with 0x006BD173: a set replaced by the empty name is unloaded and nothing is loaded; the creature then
    /// has no set, and its destruction unloads nothing more (0x006BB3CD).
    #[test]
    fn unload_project_0x005b8630_a_set_cleared_is_unloaded_once() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_a", false);
        super::set_sound_set(&mut w, c, "", false);
        w.destroy(c);
        assert_eq!(w.sound_set_loads, [(c, "ss_a".to_owned())]);
        assert_eq!(w.sound_set_unloads, [(1, "ss_a".to_owned())]);
    }

    /// A creature's default sound set (+0x988), `None` where nothing stored one.
    fn default_set(w: &World, c: u32) -> Option<&str> {
        w.get(c)
            .unwrap()
            .strings
            .get(super::DEFAULT_SOUND_SET)
            .map(String::as_str)
    }

    /// `ForScript_SetSoundSet` (0x006BD0E0): a name equal to the set (0x004C0DE0 at 0x006BD12D, exact) jumps to the end
    /// (0x006BD134): the default is not stored, even with `default`, and nothing is loaded. A name that differs in case only is
    /// another name.
    #[test]
    fn set_sound_set_with_the_set_it_has_changes_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_a", false);
        w.sound_set_loads.clear();
        super::set_sound_set(&mut w, c, "ss_a", true);
        assert_eq!(super::sound_set(&w, c), "ss_a");
        assert_eq!(default_set(&w, c), None, "the default store is inside the branch");
        assert!(w.sound_set_loads.is_empty());
        super::set_sound_set(&mut w, c, "SS_A", false);
        assert_eq!(super::sound_set(&w, c), "SS_A");
        assert_eq!(w.sound_set_loads, [(c, "SS_A".to_owned())]);
    }

    /// 0x006BD155: a new name is the set; without `default` (0x006BD15A) the default (+0x988) stays as it was.
    #[test]
    fn set_sound_set_without_default_leaves_the_default() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_own", true);
        super::set_sound_set(&mut w, c, "ss_other", false);
        assert_eq!(super::sound_set(&w, c), "ss_other");
        assert_eq!(default_set(&w, c), Some("ss_own"));
    }

    /// 0x006BD16B: with `default`, the new name is the default (+0x988) too.
    #[test]
    fn set_sound_set_with_default_stores_the_default_too() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_first", false);
        super::set_sound_set(&mut w, c, "ss_second", true);
        assert_eq!(super::sound_set(&w, c), "ss_second");
        assert_eq!(default_set(&w, c), Some("ss_second"));
    }

    /// 0x006BD173: an empty name that differs from the set is stored (and as the default with `default`) and loads nothing.
    #[test]
    fn set_sound_set_empty_is_stored_and_loads_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_a", true);
        w.sound_set_loads.clear();
        super::set_sound_set(&mut w, c, "", true);
        assert_eq!(super::sound_set(&w, c), "");
        assert_eq!(default_set(&w, c), Some(""));
        assert!(w.sound_set_loads.is_empty());
    }

    /// 0x006BD182: the project is loaded after both stores (0x006BD155, 0x006BD16B), so the set and default are in place when
    /// the load is asked, whatever it answers; each new set is loaded again, one replaced before any bark too.
    #[test]
    fn set_sound_set_loads_after_storing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_missing", true);
        assert_eq!(w.sound_set_loads, [(c, "ss_missing".to_owned())]);
        assert_eq!(
            super::sound_set(&w, c),
            "ss_missing",
            "stored though no project answers"
        );
        assert_eq!(default_set(&w, c), Some("ss_missing"));
        super::set_sound_set(&mut w, c, "ss_b", false);
        super::set_sound_set(&mut w, c, "ss_missing", false);
        assert_eq!(
            w.sound_set_loads,
            [
                (c, "ss_missing".to_owned()),
                (c, "ss_b".to_owned()),
                (c, "ss_missing".to_owned())
            ]
        );
    }

    /// 0x006BD1ED: the project's Disable2DAProbabilities at 1 raises the flag (+0x969); nothing in the function lowers it, so a
    /// later set, with `default` or without, or an empty one, leaves it raised.
    #[test]
    fn set_sound_set_never_lowers_the_disable_2da_probabilities_flag() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert!(!super::ignores_2da_probabilities(&w, c));
        super::set_sound_set(&mut w, c, "ss_a", false);
        super::set_ignores_2da_probabilities(&mut w, c);
        assert!(super::ignores_2da_probabilities(&w, c));
        super::set_sound_set(&mut w, c, "ss_b", false);
        super::set_sound_set(&mut w, c, "ss_c", true);
        super::set_sound_set(&mut w, c, "", false);
        assert!(super::ignores_2da_probabilities(&w, c));
    }

    /// `HandleMessage_SetSoundSetMessage` (0x006BE480): a new name is the set (ForScript_SetSoundSet, CALL 0x006BE48E) and the
    /// default (+0x988, 0x006BE49A).
    #[test]
    fn set_sound_set_message_sets_the_set_and_the_default() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_old", true);
        super::handle_message_set_sound_set_message(&mut w, c, "ss_new");
        assert_eq!(super::sound_set(&w, c), "ss_new");
        assert_eq!(default_set(&w, c), Some("ss_new"));
    }

    /// 0x006BE49A is unconditional: a name equal to the set, which ForScript_SetSoundSet leaves (0x006BD134) and does not load,
    /// still becomes the default.
    #[test]
    fn set_sound_set_message_with_the_set_it_has_still_stores_the_default() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_own", true);
        super::set_sound_set(&mut w, c, "ss_now", false);
        w.sound_set_loads.clear();
        super::handle_message_set_sound_set_message(&mut w, c, "ss_now");
        assert_eq!(super::sound_set(&w, c), "ss_now");
        assert_eq!(default_set(&w, c), Some("ss_now"));
        assert!(w.sound_set_loads.is_empty());
    }

    /// An empty name, the set being another, is the set and the default, and loads nothing (0x006BD173).
    #[test]
    fn set_sound_set_message_empty_is_stored_and_loads_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_a", true);
        w.sound_set_loads.clear();
        super::handle_message_set_sound_set_message(&mut w, c, "");
        assert_eq!(super::sound_set(&w, c), "");
        assert_eq!(default_set(&w, c), Some(""));
        assert!(w.sound_set_loads.is_empty());
    }

    /// A new non-empty name has its project loaded once, by ForScript_SetSoundSet (0x006BD182); the handler's own store
    /// loads nothing more.
    #[test]
    fn set_sound_set_message_loads_a_new_set_once() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::handle_message_set_sound_set_message(&mut w, c, "ss_a");
        assert_eq!(w.sound_set_loads, [(c, "ss_a".to_owned())]);
    }

    /// `MOV AL, 1` (0x006BE4A0): the creature handles the message whatever the name, new, equal or empty. Another object has
    /// no such handler: not handled, nothing stored.
    #[test]
    fn set_sound_set_message_is_handled_by_a_creature() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert!(super::handle_message_set_sound_set_message(&mut w, c, "ss_a"));
        assert!(super::handle_message_set_sound_set_message(&mut w, c, "ss_a"));
        assert!(super::handle_message_set_sound_set_message(&mut w, c, ""));
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        assert!(!super::handle_message_set_sound_set_message(&mut w, p, "ss_a"));
        assert!(!w.get(p).unwrap().strings.contains_key(super::DEFAULT_SOUND_SET));
        assert!(!w.get(p).unwrap().strings.contains_key(super::SOUND_SET));
        assert!(w.sound_set_loads.iter().all(|(who, _)| *who != p));
        assert!(!super::handle_message_set_sound_set_message(
            &mut w,
            crate::scripting::value::OBJECT_INVALID,
            "ss_a"
        ));
    }

    /// `Messages::Send` (0x004D20C0): a send to no receiver (`TEST EAX, EAX / JZ` at 0x004D20C4) answers false
    /// (`XOR AL, AL` at 0x004D20DB) and runs no handler: nothing is stored nor loaded.
    #[test]
    fn send_to_no_receiver_answers_false_and_runs_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let before = w.get(c).unwrap().strings.clone();
        assert!(!super::handle_message_set_sound_set_message(
            &mut w,
            crate::scripting::value::OBJECT_INVALID,
            "ss_a"
        ));
        assert!(w.sound_set_loads.is_empty());
        assert!(w.sound_set_unloads.is_empty());
        assert_eq!(w.get(c).unwrap().strings, before);
    }

    /// `Messages::Send` (0x004D20C0) runs the handler inside the call (`Dispatch` 0x004D8330, its slot +4 call at 0x004D836C):
    /// the sender reads the handler's work as soon as the send returns, and a second send sees the first's.
    #[test]
    fn send_runs_the_handler_before_it_returns() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::handle_message_set_sound_set_message(&mut w, c, "ss_a");
        assert_eq!(super::sound_set(&w, c), "ss_a");
        assert_eq!(default_set(&w, c), Some("ss_a"));
        super::handle_message_set_sound_set_message(&mut w, c, "ss_b");
        assert_eq!(super::sound_set(&w, c), "ss_b");
        assert_eq!(w.sound_set_unloads, [(1, "ss_a".to_owned())]);
    }

    /// `Messages::Send` answers the handler's answer (AL from `Dispatch`, returned at 0x004D20DA): true where the receiver's
    /// handler takes the message.
    #[test]
    fn send_answers_what_the_handler_answers() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert!(super::handle_message_set_sound_set_message(&mut w, c, "ss_a"));
    }

    /// A receiver whose class files no handler for the message (`Find` 0x004D82A0 null, `XOR AL, AL` at 0x004D8375): the
    /// send answers false and the receiver is left as it was, its sets set before kept.
    #[test]
    fn send_to_a_receiver_without_the_handler_changes_nothing() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        let before = w.get(p).unwrap().strings.clone();
        assert!(!super::handle_message_set_sound_set_message(&mut w, p, "ss_a"));
        assert_eq!(w.get(p).unwrap().strings, before);
        assert!(w.sound_set_loads.is_empty());
        assert!(w.sound_set_unloads.is_empty());
    }

    /// The function is `CCCreature`'s: for another object, or none, nothing is stored nor loaded.
    #[test]
    fn set_sound_set_on_no_creature_does_nothing() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, p, "ss_a", true);
        super::set_sound_set(&mut w, crate::scripting::value::OBJECT_INVALID, "ss_a", true);
        assert!(w.sound_set_loads.is_empty());
        assert_eq!(super::sound_set(&w, p), "");
        assert!(!w.get(p).unwrap().strings.contains_key(super::DEFAULT_SOUND_SET));
    }

    /// `BuildModel`'s sound set after a changed appearance (0x006BE021, 0x006BE063): the appearance back at its original row
    /// gives the default sound set again; another row takes apr_base's `Default_Sound_Set`, where the table has one.
    #[test]
    fn build_model_resets_the_sound_set_by_the_appearance() {
        struct Sets;
        const OTHER_ROW: i32 = 7;
        const ORIGINAL_ROW: i32 = 3;
        impl crate::world::game::Data for Sets {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
                (table == crate::TABLE_APPEARANCE && column == "Default_Sound_Set" && row == OTHER_ROW)
                    .then(|| "ss_other".to_owned())
            }
        }
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_own", true);
        super::set_sound_set(&mut w, c, "ss_scripted", false);
        w.get_mut(c).unwrap().appearance = OTHER_ROW;
        super::rebuild_sound_set(&mut w, Some(&Sets), c, ORIGINAL_ROW);
        assert_eq!(super::sound_set(&w, c), "ss_other");
        // A row the table has no set for leaves the set as it is.
        w.get_mut(c).unwrap().appearance = 9;
        super::rebuild_sound_set(&mut w, Some(&Sets), c, ORIGINAL_ROW);
        assert_eq!(super::sound_set(&w, c), "ss_other");
        w.get_mut(c).unwrap().appearance = ORIGINAL_ROW;
        super::rebuild_sound_set(&mut w, Some(&Sets), c, ORIGINAL_ROW);
        assert_eq!(super::sound_set(&w, c), "ss_own");
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600) hands `SetAppearance` the creature's own appearance (+0x7B0 at
    /// 0x0065A66F), whose row and gender are its own: an unchanged rebuild, so no stuck projectile is let go (0x006C15AA) and
    /// the scripted sound set stays. A new gender, by contrast, is a change and lets them go.
    #[test]
    fn setcreatureracialtype_0x0065a600_the_rebuild_is_unchanged() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_scripted", false);
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
        assert!(!w.unstuck.contains(&c));
        assert_eq!(super::sound_set(&w, c), "ss_scripted");
        call(
            &mut w,
            c,
            crate::scripting::commands::names::SET_CREATURE_GENDER,
            &[O(c), I(2)],
        );
        assert!(w.unstuck.contains(&c));
    }
}
