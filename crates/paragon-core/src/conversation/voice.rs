//! A line's voice: which sound event and which line name it is (`Conversation::BuildVoiceOverName` 0x007F2B70, which a
//! creature's sound set and a cut's speak-line action share).
//!
//! A line's voice is `<bank>/VO/<strref>` with a suffix: `_f` where the party's leader is a woman and the bank has that
//! event, else `_m`. The speaker's own gender is never read: a bark's voice follows the leader as a dialogue's does.

use crate::world::World;

/// The gender `Conversation::BuildVoiceOverName` compares the party leader's with (`CMP ..., 2` at 0x007F2C2A): 2, a
/// woman.
const VOICE_FEMALE_GENDER: i32 = 2;

/// Whether a line's voice is looked for as `_f` first: `BuildVoiceOverName` (0x007F2B70) takes the party leader (the
/// party's attribute +0x1E8, then `GetCreatureById`, whose null answer is `_m`, 0x007F2C1F) and asks for the female
/// event when that creature's gender is 2 (0x007F2C2A); the voice is the `_f` event where it exists (0x007F2C5E), else
/// `_m`. The speaker's own gender is never read, so a bark's voice follows the leader as a conversation's does.
pub fn voice_female(world: &World) -> bool {
    voice_female_of(world.creature(world.party_state().leader))
}

/// Part of `BuildVoiceOverName` (0x007F2B70): the leader's creature, none for no creature, asked whether it is a woman
/// (gender 2, 0x007F2C2A), for a host that holds the creature rather than the world.
pub fn voice_female_of(leader: Option<&crate::game::combat::CreatureData>) -> bool {
    crate::world::creature::appearance::gender(leader) == VOICE_FEMALE_GENDER
}

pub use paragon_audio::voice_play::{VOICE_SUFFIX_FEMALE, VOICE_SUFFIX_MALE, VoiceOverName, build_voice_over_name};
