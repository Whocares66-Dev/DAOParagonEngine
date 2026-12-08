//! A line's voice: which sound event and which line name it is (`Conversation::BuildVoiceOverName` 0x007F2B70, which a
//! creature's sound set and a cut's speak-line action share).
//!
//! A line's voice is `<bank>/VO/<strref>` with a suffix: `_f` where the party's leader is a woman and the bank has that
//! event, else `_m`. The speaker's own gender is never read: a bark's voice follows the leader as a dialogue's does.

use crate::world::World;

/// Whether an object is a woman (gender 2), as the voice and the talk tables ask.
fn is_female(world: &World, id: u32) -> bool {
    crate::world::creature::appearance::gender(world.creature(id)) == VOICE_FEMALE_GENDER
}

/// The gender `Conversation::BuildVoiceOverName` compares the party leader's with (`CMP ..., 2` at 0x007F2C2A): 2, a
/// woman.
const VOICE_FEMALE_GENDER: i32 = 2;

/// Whether a line's voice is looked for as `_f` first: `BuildVoiceOverName` (0x007F2B70) takes the party leader (the
/// party's attribute +0x1E8, then `GetCreatureById`, whose null answer is `_m`, 0x007F2C1F) and asks for the female
/// event when that creature's gender is 2 (0x007F2C2A); the voice is the `_f` event where it exists (0x007F2C5E), else
/// `_m`. The speaker's own gender is never read, so a bark's voice follows the leader as a conversation's does.
pub fn voice_female(world: &World) -> bool {
    is_female(world, world.party_state().leader)
}

pub use paragon_audio::voice_play::{VOICE_SUFFIX_FEMALE, VOICE_SUFFIX_MALE, VoiceOverName, build_voice_over_name};

/// Whether the hero is female (gender 2), who hears a line's female voice where there is one.
pub fn hero_female(world: &World) -> bool {
    is_female(world, world.hero())
}
