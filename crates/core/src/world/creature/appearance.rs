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

#[cfg(test)]
mod saved_tests {
    use super::*;

    /// `CAppearance::SetGender` (0x00747B50): 1, 2 and 3 are kept as given (`SUB DL, 1`, `CMP DL, 2` / `JA`, 0x00747B56 to
    /// 0x00747B5E).
    #[test]
    fn set_gender_0x00747b50_keeps_1_to_3() {
        assert_eq!([1, 2, 3].map(set_gender), [1, 2, 3]);
    }

    /// `CAppearance::SetGender` (0x00747B50): any other byte becomes 1 (0x00747B64). 0 wraps to 255 under the subtract and fails
    /// the range test, and so do 4 to 255.
    #[test]
    fn set_gender_0x00747b50_makes_any_other_byte_1() {
        assert_eq!([0, 4, 5, 128, 254, 255].map(set_gender), [1; 6]);
    }

    /// `CAppearance::SetGender` (0x00747B50) reads the argument's low byte alone (`MOV AL, byte ptr [ESP + 0x4]`, 0x00747B50).
    /// 0x102 is kept as 2, 0x104 becomes 1, and -1 (low byte 255) becomes 1.
    #[test]
    fn set_gender_0x00747b50_reads_the_low_byte_alone() {
        assert_eq!(set_gender(0x102), 2);
        assert_eq!(set_gender(0x301), 1);
        assert_eq!(set_gender(0x104), 1);
        assert_eq!(set_gender(-1), 1);
        assert_eq!(set_gender(-253), 3);
    }
}
