use super::ClipRequest;

/// The share of a deathblow's cast the attacker's slide takes: the float at 0x00ADEEA8 (0.15), which `DeathblowStart`
/// stores at the request's +0x38 (0x0074639D) where the blow has no large creature's spot.
pub const DEATHBLOW_SLIDE_SHARE: f32 = 0.15;
/// The distance past both personal spaces a deathblow's attacker stands from its target: the double at 0x00AFEBC0
/// (1.2), which `DeathblowStart` adds to `PersonalSpaces` and negates into the request's float 2
/// (0x0074638F-0x00746398).
pub const DEATHBLOW_STAND_OFF: f32 = 1.2;
/// The first of the large creatures' sync tables (118 to 122, "Sync Large Creatures 1 to 5"): `DeathblowStart` makes a
/// placement `p` the table `p + 0x75` (0x00746375).
pub const TABLE_LARGE_CREATURES_BASE: i32 = TABLE_DEATHBLOW_DEFAULT - 1;
/// The table `DeathblowStart` reads the dwarf offset from when the request names none (0x007463AB).
pub use crate::tables::synclargecreatures1::ID as TABLE_DEATHBLOW_DEFAULT;

/// `DeathblowParams` as `Commands::DeathblowStart` (0x00745E10) fills them (0x00746325-0x0074639D): the target as the
/// partner, the attacker byte (+4) set; with a placement above 0 and a target that has an appearance, the table
/// `placement + 0x75` and the target's apr_base id as its row (`appearance`, the creature's `+0x7B0` row id, +0x58);
/// with none, the float 2 the negated sum of the two personal spaces (`PersonalSpaces` 0x00695320, `spaces`) and
/// [`DEATHBLOW_STAND_OFF`], and the share
/// [`DEATHBLOW_SLIDE_SHARE`].
pub fn deathblow_request(target: u32, placement: i32, appearance: Option<i32>, spaces: f32) -> ClipRequest {
    let mut request = ClipRequest::new(target, true, 0, 0);
    if placement > 0 {
        if let Some(row) = appearance {
            request.table = placement + TABLE_LARGE_CREATURES_BASE;
            request.row = row;
        }
    } else {
        request.float2 = -(spaces + DEATHBLOW_STAND_OFF);
        request.percentage = DEATHBLOW_SLIDE_SHARE;
    }
    request
}
