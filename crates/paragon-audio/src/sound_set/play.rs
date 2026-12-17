//! Line selection, probability gating, and voice-over resolution for creature sound sets.

use paragon_math::random::Randoms;

use super::SoundSetBags;

/// What the tables say of the entry being played, read by the host.
#[derive(Clone, Debug)]
pub struct EntryTables {
    /// `sst_<set>` `Count` of the entry.
    pub count: i32,
    /// `sse_<set>` `StrID` of rows entry * 100 + i for i in 0..count, `None` where a row has none.
    pub lines: Vec<Option<i32>>,
    /// The call's probability override (0: the tables').
    pub override_probability: f32,
    /// The creature's flag (+0x969): the set's project says to ignore the probabilities, so every line plays.
    pub ignores_probabilities: bool,
    /// `ss_types` `Probability` of the entry, if the table has it.
    pub type_probability: Option<f32>,
    /// `ss_types` `BUseProbablityModifier`: 1 where the table lacks it.
    pub use_modifier: i32,
    /// `ss_probabilitymodif` `ProbabilityModifier` at the row `count`, if the table has one.
    pub modifier: Option<f32>,
}

/// The line `ForScript_PlaySoundSet` plays (a string reference of `sse_<set>`), or none. An entry of one line plays
/// that line; of more, the shuffle bag gives it (a refill when it is empty and every line has a row). Then the
/// probability: the override where it isn't 0; else 1 when the creature ignores probabilities, else the entry's
/// `Probability` times the count's modifier where the entry uses it; nothing at 0 or below; and the line plays when
/// `(RandomBelow(100) + 1) / 100` is not above it.
pub fn choose_line(
    bags: &mut SoundSetBags,
    randoms: &mut Randoms,
    set: &str,
    entry: i32,
    tables: &EntryTables,
) -> Option<i32> {
    if tables.count <= 0 {
        return None;
    }
    let first = (*tables.lines.first()?)?;
    let mut line = first;
    if tables.count >= 2 {
        line = bags.pick_random_sound_set_entry(randoms, set, entry).unwrap_or(-1);
        if line < 1 {
            let count = tables.count as usize;
            if let Some(slice) = tables.lines.get(..count)
                && slice.iter().all(Option::is_some)
            {
                bags.add_sound_set_entries_iter(set, entry, slice.iter().flatten().copied(), count);
                line = bags.pick_random_sound_set_entry(randoms, set, entry).unwrap_or(-1);
            }
        }
    }
    if line < 1 {
        return None;
    }
    let mut p = tables.override_probability;
    // A probability of 0 and the creature's flag (+0x969, tested at 0x006B59B7) make it 1 and skip the test below; any
    // other probability, a NaN included (0x006B59A6 treats an unordered compare as nonzero), goes through the test at
    // 0x006B5A74 (`FCOMP` / `TEST AH,5` / `JP`), which returns for a value at or below 0, or a NaN, before the roll is
    // drawn.
    if p == 0.0 && tables.ignores_probabilities {
        p = 1.0;
    } else {
        if p == 0.0 {
            p = tables.type_probability.unwrap_or(0.0);
            if tables.use_modifier > 0 {
                p *= tables.modifier.unwrap_or(1.0);
            }
        }
        if p.is_nan() || p <= 0.0 {
            return None;
        }
    }
    let roll = (randoms.random_below(100) + 1) as f32 / 100.0;
    (roll <= p).then_some(line)
}

/// The sound-set entry `ForScript_PlaySoundSet` forces: COMBAT DEATH, 18 (`CMP dword ptr [ESP + 0x8c], 0x12` at
/// 0x006B5774, the force byte set at 0x006B578C).
pub const SOUND_SET_COMBAT_DEATH: i32 = 18;

/// `ScriptBackend::ForScript_PlaySoundSet` (0x006B5740) before its tables: entry [`SOUND_SET_COMBAT_DEATH`] is forced
/// whatever `force` says (0x006B578C); an unforced line returns while the creature's model plays a voice (0x006B57B6),
/// and any line where the creature's set (+0x96C) is empty (its length +0x980, 0x006B57BC), before any table is read or
/// any draw made. Answers the force the line goes on with ([`choose_line`], then `PlaySoundSetVoice`'s, 0x006B5AB3), or
/// `None` where it stops.
pub fn for_script_play_sound_set_gate(entry: i32, force: bool, voice_playing: bool, set: &str) -> Option<bool> {
    let forced = force || entry == SOUND_SET_COMBAT_DEATH;
    if (!forced && voice_playing) || set.is_empty() {
        return None;
    }
    Some(forced)
}

/// `SetSoundSet`'s test (0x006BD1EB) of what `LoadSoundSet` gave: the creature's flag (+0x969) is raised only for a
/// property found and equal to 1; none found (no project, no such group property: 0x005B80F3 not taken) or any other
/// value is not.
pub fn disables_2da_probabilities(property: Option<i32>) -> bool {
    property == Some(1)
}

/// What `CCCreature::PlaySoundSetVoice` (0x0069FE50) plays a sound-set line as: the creature's voice, its model's
/// `PlayVoice` (0x0069FF54) of the line's event, with no distance tested.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundSetVoice {
    /// The line's voice event, `BuildVoiceOverName`'s (CALL at 0x0069FED3).
    pub name: crate::voice_play::VoiceOverName,
    /// Whether the creature's voice is stopped, its face's fade cut, before the line plays (`StopVoice(false, true)` at
    /// 0x0069FF12): a forced line's (0x0069FEFA) where the model has a voice (`HasVoice`, 0x0069FF03: with none there
    /// is nothing to stop), whether or not the line's event then sounds. An unforced line's voice replaces the
    /// creature's only where it plays (`PlayVoice`'s keepPrevious, the 1 pushed at 0x0069FF40), and leaves the face's
    /// fade.
    pub stop_previous: bool,
    /// The reverb preset the voice's event is given (`PlayVoice`'s last argument, pushed at 0x0069FF3F): the name the
    /// creature's body emitter holds (+0x870, whose first member it is: `SoundEmitter::SetReverbPresetName` 0x005B76B0
    /// stores it at 0x005B7704), empty where the emitter was never given one.
    pub reverb: String,
}

/// `CCCreature::PlaySoundSetVoice` (0x0069FE50): line `strref` of the creature's sound set `set`, `force` the backend's
/// (entry 18's included), `emitter_reverb` the reverb preset name of the creature's body emitter (+0x870).
///
/// Left: the creature with no set (+0x980 tested at 0x0069FE82), which the only caller has already turned away
/// (`ForScript_PlaySoundSet` tests the same length at 0x006B57BC); the creature with no model (0x0069FEF8), which the
/// host skips before it asks; and the face not clocked by the voice (0x0069FF1C: `EclipseGame` +0x254, the frame rate
/// the `capturemovie` option alone sets, is 0 in play, so `PlayVoice`'s faceSync is always true).
pub fn play_sound_set_voice(
    set: &str,
    strref: u32,
    force: bool,
    leader_female: bool,
    event_exists: impl Fn(&str) -> bool,
    emitter_reverb: &str,
) -> SoundSetVoice {
    SoundSetVoice {
        name: crate::voice_play::build_voice_over_name(set, strref, leader_female, event_exists),
        stop_previous: force,
        reverb: emitter_reverb.to_owned(),
    }
}
