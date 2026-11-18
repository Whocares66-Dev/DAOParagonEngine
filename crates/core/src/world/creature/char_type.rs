//! A creature's CharType (`CCCreature` +0x7D4) and `IsHero`.
//!
//! The CharType is the creature's [`Profile::char_type`](crate::world::creature::records::Profile::char_type) (DAOLib
//! dev/script_commands/players.md, IsHero, read 2026-10-29 by lib-agent-2): 1 for a hero, which IsHero answers TRUE for and
//! a destroy event spares; [`NO_CHAR_TYPE`] as made. Set from a template's `CharType` (0x006C0A41; of the shipped `.utc`
//! only aluviandarkstar's has one, 1), and to 1 on the hero `0x0069D910` builds from default_player (0x0069DA05), which
//! the world's own hero stands for. A save does not keep it (the creature writer 0x006B2470 has no CharType), so a loaded
//! hero has it from that make: `CCPlayer::CreateHero` 0x0069D910 calls `SetIsPlayerCharacter(true)` (0x0069E480, `mov
//! [ecx+0x7D4], al`, the call at 0x0069DA05) before it loads the template or the save's record, on both routes, the game
//! load (`LoadFromSavegame`, 0x0069DD16) and the party from chargen (`CreateHeroFromChargen`, 0x0069DFB8); the template's
//! own CharType is read with the current value as its default, so it keeps 1. The other party members keep the
//! constructor's [`NO_CHAR_TYPE`] unless their template has the field.

use crate::world::World;
use crate::world::state::object::ObjectType;

/// A creature's CharType, in its `state` (the byte +0x7D4; DAOLib dev/script_commands/players.md, IsHero, read
/// 2026-10-29 by lib-agent-2): 1 for a hero, which IsHero answers TRUE for and a destroy event spares. Its absence is
/// [`NO_CHAR_TYPE`]. Set from a template's `CharType` (0x006C0A41; of the shipped `.utc` only
/// aluviandarkstar's has one, 1), and to 1 on the hero `0x0069D910` builds from default_player (0x0069DA05), which the
/// world's own hero stands for. A save does not keep it (the creature writer 0x006B2470 has no CharType), so a loaded
/// hero has it from that make: `CCPlayer::CreateHero` 0x0069D910 calls `SetIsPlayerCharacter(true)` (0x0069E480, `mov
/// [ecx+0x7D4], al`, the call at 0x0069DA05) before it loads the template or the save's record, on both routes, the game
/// load (`LoadFromSavegame`, 0x0069DD16) and the party from chargen (`CreateHeroFromChargen`, 0x0069DFB8); the template's own
/// CharType is read with the current value as its default, so it keeps 1. The other party members keep the constructor's
/// [`NO_CHAR_TYPE`] unless their template has the field.
pub const CHAR_TYPE: &str = "char_type";

/// The CharType of a creature whose template has none: the constructor's. `CCCreature::InitMembers` (0x006B4070) first
/// writes 0xFF to the byte +0x7D4 (0x006B419A) and later 0 over it (0x006B453E), so a creature is made with 0, which its
/// template's read keeps as the default.
pub const NO_CHAR_TYPE: i32 = 0;

impl World {
    /// Whether an object is a creature whose CharType is exactly 1 (`IsHero`, 0x00660A20: the byte +0x7D4 == 1; any
    /// other value, an object not a creature or none, false). The stored flag, not the controlled creature nor the
    /// party leader.
    pub fn is_hero(&self, o: u32) -> bool {
        self.get(o)
            .is_some_and(|o| o.kind == ObjectType::Creature && o.state.get(CHAR_TYPE) == Some(&1))
    }
}
