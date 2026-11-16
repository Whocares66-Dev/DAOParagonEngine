//! A creature's gore as its shaders read it: the threshold the model is given and the depths the body and face families
//! sample the gore map at, packed into the mesh's tag. The app's creature/gore.rs keeps the meshes and their tags.

/// The most gore the body families' shaders read (`min r0.x, c29.x, 0.3`).
pub const BODY_CAP: f32 = 0.3;

/// The most the face shaders read (`min r0.w, c49.x, 0.2`).
pub const FACE_CAP: f32 = 0.2;

/// The creature's gore as the model's threshold gets it: `ForScript_GetCreatureGoreLevel`, 0.0 with the `ShowGore` option off.
pub fn threshold(show_gore: bool, gore: f32) -> f32 {
    if show_gore { gore } else { 0.0 }
}

/// The third coordinate the body families (Ch1, Ch2, Cloth, Weapon) read the map at: 0 where there is no gore (the shader then
/// leaves the colour as it is), else `1/3 + 2/3 w` for `w = clamp(min(threshold, 0.3), 0, 1)` (`lrp r0.x, 0.3333, 1, w`, `min 1`).
pub fn body_depth(threshold: f32) -> f32 {
    let w = threshold.min(BODY_CAP).clamp(0.0, 1.0);
    if w > 0.0 {
        (1.0 / 3.0 * (1.0 - w) + w).min(1.0)
    } else {
        0.0
    }
}

/// The face families' (Face0, Face2): `g = clamp(min(threshold, 0.2), 0, 1)`, 0 for none.
pub fn face_depth(threshold: f32) -> f32 {
    threshold.min(FACE_CAP).clamp(0.0, 1.0)
}

pub fn unorm16(x: f32) -> u32 {
    (x.clamp(0.0, 1.0) * 65535.0).round() as u32
}

/// The two depths of a threshold, in a mesh's tag: the body's in the low 16 bits and the face's in the high, as 16-bit unorms
/// (WGSL's `unpack2x16unorm`). 0 is no gore at all.
pub fn tag(threshold: f32) -> u32 {
    // A tag where the body's depth is a number but the face's rounds to 0 (a threshold under 1/131070) is the body's alone: the
    // shader tests each for 0 on its own.
    unorm16(body_depth(threshold)) | (unorm16(face_depth(threshold)) << 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unpack(tag: u32) -> (f32, f32) {
        ((tag & 0xffff) as f32 / 65535.0, (tag >> 16) as f32 / 65535.0)
    }

    #[test]
    fn gore_zero_draws_no_gore_at_all() {
        // The shaders' `cmp -w` leaves the colour as it is at w = 0: a zero tag is that.
        assert_eq!(tag(0.0), 0);
        assert_eq!(tag(-1.0), 0);
        assert_eq!(body_depth(0.0), 0.0);
        assert_eq!(face_depth(0.0), 0.0);
    }

    #[test]
    fn the_show_gore_option_off_takes_the_level_to_zero() {
        // ForScript_GetCreatureGoreLevel: 0.0 whatever the appearance holds.
        assert_eq!(threshold(false, 0.9), 0.0);
        assert_eq!(tag(threshold(false, 0.9)), 0);
        assert_eq!(threshold(true, 0.9), 0.9);
        assert_ne!(tag(threshold(true, 0.9)), 0);
    }

    /// 0x00748520 with ShowGore on (the byte's JNZ at 0x00748539): the appearance's float as stored (FLD at 0x0074853F), no clamp.
    #[test]
    fn for_script_get_creature_gore_level_0x00748520_answers_the_stored_gore_with_the_option_on() {
        assert_eq!(threshold(true, 0.75), 0.75);
        assert_eq!(threshold(true, 0.0), 0.0);
        assert_eq!(threshold(true, 1.5), 1.5);
        assert_eq!(threshold(true, -0.25), -0.25);
    }

    /// 0x00748520 with ShowGore off: 0.0 (FLDZ at 0x0074853B) whatever the appearance holds.
    #[test]
    fn for_script_get_creature_gore_level_0x00748520_answers_zero_with_the_option_off() {
        assert_eq!(threshold(false, 0.75), 0.0);
        assert_eq!(threshold(false, 1.0), 0.0);
        assert_eq!(threshold(false, -0.25), 0.0);
        assert_eq!(threshold(false, 0.0), 0.0);
    }

    #[test]
    fn the_body_reads_the_map_from_a_third_up_and_stops_at_a_threshold_of_a_third_of_ten() {
        // lrp(1/3, 1, w) = 1/3 + 2/3 w; the threshold is capped at 0.3 (so the depth at most 0.5333).
        assert!((body_depth(0.15) - (1.0 / 3.0 + 2.0 / 3.0 * 0.15)).abs() < 1e-6);
        assert_eq!(body_depth(0.3), body_depth(1.0));
        assert!((body_depth(1.0) - 0.53333).abs() < 1e-4);
    }

    #[test]
    fn the_face_reads_the_map_at_its_level_up_to_a_fifth() {
        assert_eq!(face_depth(0.1), 0.1);
        assert_eq!(face_depth(0.7), 0.2);
    }

    /// 0x006B1BC0 sets `mml_fGoreThreshold` to the level as given (SetFloatParameter at 0x006B1C8D, no clamp): a level past 1
    /// or below 0 reaches the model as it is, and only the shaders cap it.
    #[test]
    fn set_model_gore_threshold_0x006b1bc0_hands_the_level_on_unclamped() {
        assert_eq!(threshold(true, 2.0), 2.0);
        assert_eq!(threshold(true, -0.5), -0.5);
        assert_eq!(tag(threshold(true, -0.5)), 0);
    }

    /// 0x006B1BC0's unclamped level draws as the shaders' caps once past them: the body's 0.3, the face's 0.2.
    #[test]
    fn set_model_gore_threshold_0x006b1bc0_a_level_past_the_caps_draws_as_the_caps() {
        assert_eq!(body_depth(1.0), body_depth(BODY_CAP));
        assert_eq!(face_depth(1.0), FACE_CAP);
        assert_eq!(tag(1.0), tag(BODY_CAP.max(FACE_CAP)));
        assert_eq!(tag(5.0), tag(1.0));
    }

    #[test]
    fn the_tag_holds_both_depths() {
        let (body, face) = unpack(tag(0.1));
        assert!((body - body_depth(0.1)).abs() < 1e-4);
        assert!((face - 0.1).abs() < 1e-4);
    }
}
