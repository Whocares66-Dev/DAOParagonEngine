//! The script functions of a creature in a fight, by their numbers in script.ldf.

/// How far `TriggerPerception` sees, on the ground (0x006A2BB0's double 60.0 at 0x00B03BF8; its doc comment: "the
/// visual radius (about 60m)").
pub(crate) const VISUAL_RADIUS: f32 = 60.0;

/// The first single type of GetAbilityList's case 1 to 3: talents (the loop's counter starts at 1, 0x0071D985).
pub(crate) const TALENTS: i32 = 1;
/// The last single type of GetAbilityList's case 1 to 3: skills (the loop ends at 3, `CMP EDI,3` at 0x0071D9A3).
pub(crate) const SKILLS: i32 = 3;

/// The hostile flag of GetCreaturesInMeleeRing that filters: exactly 1 (`0x0067143E CMP [ESP+0x20],1`).
pub(crate) const HOSTILE_ONLY_FLAG: i32 = 1;

/// The default float answer of the weapon getters' shared handler (0x0066A3B0): -0.1, the
/// constant at 0x00B0839C.
pub(crate) const WEAPON_DEFAULT: f32 = -0.1;
