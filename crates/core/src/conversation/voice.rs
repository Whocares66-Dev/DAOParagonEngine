//! A line's voice: which sound event and which line name it is (`Conversation::BuildVoiceOverName` 0x007F2B70, which a
//! creature's sound set and a cut's speak-line action share).
//!
//! A line's voice is `<bank>/VO/<strref>` with a suffix: `_f` where the party's leader is a woman and the bank has that event,
//! else `_m`. The speaker's own gender is never read: a bark's voice follows the leader as a dialogue's does.

use crate::world::World;

/// Whether an object is a woman (gender 2), as the voice and the talk tables ask.
fn is_female(world: &World, id: u32) -> bool {
    world
        .get(id)
        .is_some_and(|o| crate::world::creature::appearance::gender(o) == VOICE_FEMALE_GENDER)
}

/// The gender `Conversation::BuildVoiceOverName` compares the party leader's with (`CMP ..., 2` at 0x007F2C2A): 2, a woman.
const VOICE_FEMALE_GENDER: i32 = 2;

/// Whether a line's voice is looked for as `_f` first: `BuildVoiceOverName` (0x007F2B70) takes the party leader (the party's
/// attribute +0x1E8, then `GetCreatureById`, whose null answer is `_m`, 0x007F2C1F) and asks for the female event when that
/// creature's gender is 2 (0x007F2C2A); the voice is the `_f` event where it exists (0x007F2C5E), else `_m`. The speaker's own
/// gender is never read, so a bark's voice follows the leader as a conversation's does.
pub fn voice_female(world: &World) -> bool {
    is_female(world, world.party_state.leader)
}

/// The suffix of a line's voice for a female party leader (the wide string at 0x00B2466C).
pub const VOICE_SUFFIX_FEMALE: &str = "_f";
/// The suffix of a line's voice otherwise (the wide string at 0x00B23654).
pub const VOICE_SUFFIX_MALE: &str = "_m";

/// What `BuildVoiceOverName` (0x007F2B70) writes: the voice's event path (`outEventPath`, 0x007F2CAA) and the line's name
/// (`outLineName`, 0x007F2CF2), the strref in decimal (`FromUnsignedLong` 0x004C2840) with the same suffix: the name of the
/// line's sample and of its face (`<line>.fxe`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceOverName {
    pub event: String,
    pub line: String,
}

/// `Conversation::BuildVoiceOverName` (0x007F2B70): the voice of a line of a bank, the event `<bank>/VO/<strref>` (the format at
/// 0x007F2BEF) and the line `<strref>`, each with `_f` where the party leader is a woman ([`voice_female`]) and the bank has
/// that event (`SoundManager::EventExists`, 0x007F2C5E), else with `_m`, which is not looked for.
///
/// The event's strref is written signed (`%ls/VO/%ld`, the wide string at 0x00B24674) and the line's unsigned
/// (`FromUnsignedLong`'s `%lu`, 0x007F2CCC): a line with no text, which `ShowLine` hands over unguarded (0x0068E89C), is
/// the event `<bank>/VO/-1_m` and the line `4294967295_m`.
///
/// Left: the client app not yet made (0x007F2BFF), which no caller in play meets; the null tests of the two outputs
/// (0x007F2C8E, 0x007F2CC3), which only skip a write the caller did not ask for, where both are returned here.
pub fn build_voice_over_name(
    bank: &str,
    strref: u32,
    leader_female: bool,
    event_exists: impl Fn(&str) -> bool,
) -> VoiceOverName {
    let base = format!("{bank}/VO/{}", strref.cast_signed());
    let suffix = if leader_female && event_exists(&format!("{base}{VOICE_SUFFIX_FEMALE}")) {
        VOICE_SUFFIX_FEMALE
    } else {
        VOICE_SUFFIX_MALE
    };
    VoiceOverName {
        event: format!("{base}{suffix}"),
        line: format!("{strref}{suffix}"),
    }
}

/// Whether the hero is female (gender 2), who hears a line's female voice where there is one.
pub fn hero_female(world: &World) -> bool {
    is_female(world, world.hero())
}
