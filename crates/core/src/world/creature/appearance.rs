//! The creature's gender, its appearance's byte (`CAppearance` +0x50): as it is made, read and set.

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
