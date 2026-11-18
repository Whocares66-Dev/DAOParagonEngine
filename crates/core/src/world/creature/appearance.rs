//! `CAppearance::SetGender`.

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
