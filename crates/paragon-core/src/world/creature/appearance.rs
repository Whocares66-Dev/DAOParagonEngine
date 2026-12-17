//! The creature's gender, its appearance's byte (`CAppearance` +0x50): as it is made, read and set; and the height the
//! appearance keeps (+0x64), stored where it is sized.

/// The gender a creature's appearance is made with, before a template or a script gives one: `CAppearance::CAppearance`
/// (0x0074A440) stores the zero of EBX (`XOR EBX, EBX` at 0x0074A46B) at +0x50 (0x0074A497).
pub const GENDER_CONSTRUCTED: i32 = 0;

/// The creature's gender (`CAppearance` +0x50): what its template or `SetCreatureGender` stored, else the constructor's
/// [`GENDER_CONSTRUCTED`]. Every reader of the byte reads it here, of the creature's part (`World::creature`); an
/// object of another class has no appearance's byte and answers the constructor's.
pub fn gender(creature: Option<&crate::game::combat::CreatureData>) -> i32 {
    creature.map_or(GENDER_CONSTRUCTED, |c| c.identity.gender)
}

/// What `CAppearance::SetGender` takes off the gender byte before its range test (`SUB DL, 1`, 0x00747B56).
const GENDER_BASE: u8 = 1;
/// The highest the byte less [`GENDER_BASE`] may be for the gender to be kept (`CMP DL, 2; JA`, 0x00747B59).
const GENDER_SPAN: u8 = 2;
/// The gender any other byte becomes (`MOV byte ptr [ECX + 0x50], 1`, 0x00747B64).
const GENDER_DEFAULT: i32 = 1;

/// `CAppearance::SetGender` (0x00747B50): the byte kept where it is 1 to 3, else 1.
pub fn set_gender(gender: i32) -> i32 {
    let byte = gender as u8;
    if byte.wrapping_sub(GENDER_BASE) <= GENDER_SPAN {
        i32::from(byte)
    } else {
        GENDER_DEFAULT
    }
}

/// `CCCreature::ReadFields` (0x006C06F0): with its template's appearance read (`CAppearance::ReadFields`), the
/// creature's animation base is made for that row's model kind (`CreateAnimBase(appearance->GetModelKind(0))`,
/// 0x006C0738; the base [`crate::game::combat::CreatureData::first_appearance`] stands for). A save's creature is made
/// the same way before its record is laid over it (`CCCreature::Load` 0x006ABDC0: `LoadTemplate`, whose read is this,
/// then `LoadFromStruct`), so its base is its template's row's even where the saved row is another: a hero saved in a
/// Fade form keeps a humanoid's base, and the form's end (`SetAppearanceType(-1)`, `SETAPPEARANCETYPE` 0x00674C80's
/// kind test at 0x00674DF6) may give him his own row back. Each load makes a new base, so what an earlier one left is
/// replaced.
pub fn create_anim_base(world: &mut crate::world::World, creature: u32, template_row: i32) {
    if let Some(c) = world.creature_mut(creature) {
        c.first_appearance = Some(template_row);
    }
}

/// `CCCreature::ForScript_EnableWeaponTrail` (0x006A01B0): only a creature with an animation base
/// (virtual 0x60 at 0x006A01BC) stores the flag at +0xB6D. Its first appearance determines the base even
/// after a change of form. Every call tells the renderer, including a repeat after a weapon swap.
/// [`TrailsEnabled`](crate::rendering::weapon_trail::TrailsEnabled) delegates the object lookup to
/// `ask_trails` and both hand models' switches to `creatures_trails`.
pub(crate) fn enable_weapon_trail(
    world: &mut crate::world::World,
    data: &dyn crate::world::game::Data,
    creature: u32,
    on: bool,
) {
    let Some(appearance) = world.model_state(creature).map(|m| m.appearance) else {
        return;
    };
    let Some(body) = world.creature_mut(creature) else {
        return;
    };
    let first = body.first_appearance.unwrap_or(appearance);
    if data.model_takes_appearance(first, first).is_some() {
        body.weapon_trail = on;
        world.tell(crate::rendering::weapon_trail::TrailsEnabled { creature, on });
    }
}

/// Part of `CAppearance::SizeFromAprBase` (0x00748A40) ([`crate::world::area::size_from_apr_base`] stored on a
/// creature) for a creature: its appearance sized to its row (+0x58) as it now stands, the height stored from the
/// gender the appearance has at this call (`CMP byte [ECX+0x50], 2` at 0x00748A7C;
/// [`crate::world::area::apr_base_height`]). Called where the exe sizes: a template's read after its gender
/// (`ReadFromGff3` 0x00748AE0: `SetGender`, then this), a save's read before its gender (`LoadFromStruct` 0x0074A890:
/// this for the saved type at 0x0074A8F7, `SetGender` after, so the height is the gender's from before the load), and a
/// script's new appearance type (`SETAPPEARANCETYPE` 0x00674C80 sizes the copy at 0x00674D9F or 0x00674DA7, its gender
/// the creature's by `CopyFrom` at 0x00674D8B). Nothing for an object with no creature part.
pub fn size_from_apr_base(world: &mut crate::world::World, data: &dyn crate::world::game::Data, creature: u32) {
    let Some(row) = world.model_state(creature).map(|m| m.appearance) else {
        return;
    };
    let Some(c) = world.creature_mut(creature) else {
        return;
    };
    c.appearance_height = Some(crate::world::area::apr_base_height(data, row, c.identity.gender));
}

/// Component-ref form of [`height`].
pub fn creature_height(creature: Option<&crate::game::combat::CreatureData>) -> f32 {
    creature.and_then(|c| c.appearance_height).unwrap_or(0.0)
}

/// The creature's height as its appearance keeps it (+0x64, `CCCreature::GetHeight` 0x006A1A30 reads it at 0x006A1A6B):
/// what the last [`size_from_apr_base`] stored; 0 for a creature never sized, as `CAppearance::CAppearance` (0x0074A440)
/// makes it with the creature (`CCCreature::InitMembers` 0x006B4070).
pub fn height(world: &crate::world::World, creature: u32) -> f32 {
    creature_height(world.creature(creature))
}
