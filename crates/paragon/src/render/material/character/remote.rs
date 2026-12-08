//! Uniform values supplied by effects that lay a remote material on the character.

use super::{REMOTE_INVERTED, REMOTE_NO_ALPHA, REMOTE_NO_COLOUR, REMOTE_NO_FALLOFF, REMOTE_SECOND_W};
use bevy::prelude::Vec4;

/// `Graphics::ProvideRemoteMaterialParams` 0x004F8F50: mml_vRMPSettings for the drawn figure's remote material (the
/// drawn node's +0x154, +0x2F8). The first vector is the material's tint times its owner's colour (the owner's +0x2D4;
/// white without an owner, 0x004F9030), but its w is the owner colour's w, not the tint's (0x004F914D). The second is
/// (alpha +0x34, fresnel falloff +0x2C, inverted fresnel +0x30 as 1 or 0, 1). With no remote material it is
/// (1, 1, 1, 1), (0, 1, 0, 1): the owner is reached only through the remote material's +0x38, behind the null test at
/// 0x004F9029, so an owner colour given with no remote material is ignored.
pub fn provide_remote_material_params(
    remote: Option<&paragon_assets::RemoteMaterial>,
    owner_colour: Option<Vec4>,
) -> [Vec4; 2] {
    let (tint, owner, alpha, falloff, inverted) = match remote {
        Some(r) => (
            Vec4::from_array(r.tint),
            owner_colour.unwrap_or(REMOTE_NO_COLOUR),
            r.alpha,
            r.falloff,
            if r.invert { REMOTE_INVERTED } else { 0.0 },
        ),
        None => (
            REMOTE_NO_COLOUR,
            REMOTE_NO_COLOUR,
            REMOTE_NO_ALPHA,
            REMOTE_NO_FALLOFF,
            0.0,
        ),
    };
    [
        (tint.truncate() * owner.truncate()).extend(owner.w),
        Vec4::new(alpha, falloff, inverted, REMOTE_SECOND_W),
    ]
}
#[cfg(test)]
mod remote_material_tests {
    use super::*;
    use crate::render::material::character::DaoCharacterParams;
    use bevy::prelude::Vec3;
    use paragon_assets::RemoteMaterial;

    fn remote(tint: [f32; 4], falloff: f32, invert: bool, alpha: f32) -> RemoteMaterial {
        RemoteMaterial {
            tint,
            falloff,
            invert,
            alpha,
        }
    }

    /// No remote material: (1, 1, 1, 1), then (0, 1, 0, 1).
    #[test]
    fn no_remote_material_gives_white_and_no_alpha() {
        let [first, second] = provide_remote_material_params(None, None);
        assert_eq!(first, REMOTE_NO_COLOUR);
        assert_eq!(
            second,
            Vec4::new(REMOTE_NO_ALPHA, REMOTE_NO_FALLOFF, 0.0, REMOTE_SECOND_W)
        );
        assert_eq!(second, Vec4::new(0.0, 1.0, 0.0, 1.0));
    }

    /// The owner's colour is read only through the remote material: with none, a colour given is ignored.
    #[test]
    fn no_remote_material_ignores_an_owner_colour() {
        assert_eq!(
            provide_remote_material_params(None, Some(Vec4::new(0.5, 0.25, 2.0, 0.1))),
            provide_remote_material_params(None, None)
        );
    }

    /// The tint's x, y and z, each times the owner colour's.
    #[test]
    fn the_tint_is_multiplied_by_the_owner_colour() {
        let r = remote([0.5, 2.0, 0.25, 0.75], 3.0, false, 0.5);
        let [first, _] = provide_remote_material_params(Some(&r), Some(Vec4::new(2.0, 0.5, 4.0, 0.3)));
        assert_eq!(first.truncate(), Vec3::new(1.0, 1.0, 1.0));
    }

    /// The first vector's w is the owner colour's; the tint's own w is never used.
    #[test]
    fn the_first_w_is_the_owner_colours_not_the_tints() {
        let r = remote([0.5, 0.5, 0.5, 0.75], 3.0, false, 0.5);
        let [first, _] = provide_remote_material_params(Some(&r), Some(Vec4::new(1.0, 1.0, 1.0, 0.3)));
        assert_eq!(first.w, 0.3);
    }

    /// No owner: its colour is white, so the tint's x, y and z with w 1, whatever the tint's w.
    #[test]
    fn no_owner_is_white() {
        let r = remote([0.2, 0.4, 0.6, 0.0], 3.0, false, 0.5);
        let [first, _] = provide_remote_material_params(Some(&r), None);
        assert_eq!(first, Vec4::new(0.2, 0.4, 0.6, 1.0));
    }

    /// The second vector: alpha, falloff, the inverted fresnel as 1 or 0, then 1.
    #[test]
    fn the_second_is_alpha_falloff_inverted_and_one() {
        let [_, plain] = provide_remote_material_params(Some(&remote([1.0; 4], 3.0, false, 0.5)), None);
        assert_eq!(plain, Vec4::new(0.5, 3.0, 0.0, REMOTE_SECOND_W));
        let [_, inverted] = provide_remote_material_params(Some(&remote([1.0; 4], 2.5, true, 0.25)), None);
        assert_eq!(inverted, Vec4::new(0.25, 2.5, REMOTE_INVERTED, REMOTE_SECOND_W));
    }

    /// A character material starts with the pair the provider uploads with no remote material.
    #[test]
    fn a_character_material_starts_with_no_remote_material() {
        assert_eq!(
            DaoCharacterParams::default().rmp,
            provide_remote_material_params(None, None)
        );
    }

    /// `Graphics::ProvideBufferParameter` 0x004F8A10, usage 0x15: boolean 4, the shaders' switch for the remote
    /// material block, is the drawn object's byte +0x2FC (0x004F8C3E), clear until a remote material is laid
    /// (0x0054645C). Here the switch is the alpha in the second vector's x, which `dao_character.wesl`'s `remote` takes
    /// as off at 0 or less: a material that never had a remote material, and one whose remote material is taken off,
    /// have it off.
    #[test]
    fn the_remote_block_is_off_with_no_remote_material() {
        assert!(DaoCharacterParams::default().rmp[1].x <= 0.0);
        assert!(provide_remote_material_params(None, Some(Vec4::new(0.5, 0.25, 2.0, 0.75)))[1].x <= 0.0);
    }

    /// `Graphics::ProvideBufferParameter` 0x004F8A10, usage 0x15: with a remote material laid the object's +0x2FC is 1
    /// (0x0054645C) and boolean 4 carries it (0x004F8C4B), so the block runs. Here the laid material's alpha reaches
    /// the switch as it is, with or without an owner colour, whatever the tint, falloff and inversion.
    #[test]
    fn the_remote_block_is_on_with_a_remote_material_laid() {
        let r = remote([0.0, 0.0, 0.0, 0.0], 0.0, false, 0.5);
        assert!(provide_remote_material_params(Some(&r), None)[1].x > 0.0);
        assert!(provide_remote_material_params(Some(&r), Some(Vec4::ZERO))[1].x > 0.0);
        let faint = remote([1.0; 4], 3.0, true, 0.01);
        assert_eq!(provide_remote_material_params(Some(&faint), None)[1].x, 0.01);
    }
}
