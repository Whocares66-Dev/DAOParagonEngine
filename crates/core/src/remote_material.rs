//! An object's remote material's fields as its model's clips address them (`GraphicsStructures::RemoteMaterial`): the
//! field a channel names (`RemoteMaterial::GetChannelField` 0x00542630) and the object's field for a channel
//! (`Object::GetRemoteMaterialField` 0x00542A50), the fields `ObjectBlueprint::BuildExportValues` 0x005665B0 binds.

/// The channel of the remote material's tint, RemoteMaterialTintColor (the 0x21 at 0x00542636).
pub const REMOTE_TINT_CHANNEL: u32 = 0x21;
/// What each later test takes from the channel left by the one before it (the `SUB EDX, 0x1` at 0x0054263B and at
/// 0x00542640).
pub const NEXT_CHANNEL_STEP: u32 = 0x1;
/// The channel of the remote material's fresnel falloff, RemoteMaterialFresnelFalloff: one step past the tint's
/// (0x00542636 then 0x0054263B).
pub const REMOTE_FALLOFF_CHANNEL: u32 = REMOTE_TINT_CHANNEL + NEXT_CHANNEL_STEP;
/// The channel of the remote material's alpha, RemoteMaterialAlpha: one step past the falloff's (0x00542640).
pub const REMOTE_ALPHA_CHANNEL: u32 = REMOTE_FALLOFF_CHANNEL + NEXT_CHANNEL_STEP;

/// A field of a remote material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteMaterialField {
    /// The tint, at the material's +0 (0x00542651).
    Tint,
    /// The fresnel falloff, at +0x2C (0x0054264B).
    FresnelFalloff,
    /// The alpha, at +0x34 (0x00542645).
    Alpha,
}

/// `GraphicsStructures::RemoteMaterial::GetChannelField` (0x00542630): the field channel `channel` names, none for a
/// channel other than the three (0x00542653).
pub fn get_channel_field(channel: u32) -> Option<RemoteMaterialField> {
    match channel {
        REMOTE_TINT_CHANNEL => Some(RemoteMaterialField::Tint),
        REMOTE_FALLOFF_CHANNEL => Some(RemoteMaterialField::FresnelFalloff),
        REMOTE_ALPHA_CHANNEL => Some(RemoteMaterialField::Alpha),
        _ => None,
    }
}

/// `GraphicsStructures::Object::GetRemoteMaterialField` (0x00542A50): an object's remote material (its +0x2F4) with the
/// field `channel` names in it; none when it has no remote material (0x00542A5A) or the channel names no field.
///
/// Left: the third argument (a `bool*`) is never read or written (0x00542A5C reads only the channel).
pub fn get_remote_material_field<M>(remote: Option<&mut M>, channel: u32) -> Option<(&mut M, RemoteMaterialField)> {
    let remote = remote?;
    get_channel_field(channel).map(|field| (remote, field))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_remote_material_gives_no_field_for_any_channel() {
        for channel in [REMOTE_TINT_CHANNEL, REMOTE_FALLOFF_CHANNEL, REMOTE_ALPHA_CHANNEL, 0, 36] {
            assert!(get_remote_material_field::<u8>(None, channel).is_none());
        }
    }

    #[test]
    fn the_tint_channel_gives_the_tint() {
        let mut m = 7u8;
        let (r, field) = get_remote_material_field(Some(&mut m), REMOTE_TINT_CHANNEL).unwrap();
        assert_eq!((*r, field), (7, RemoteMaterialField::Tint));
        assert_eq!(get_channel_field(33), Some(RemoteMaterialField::Tint));
    }

    #[test]
    fn the_falloff_channel_gives_the_fresnel_falloff() {
        let mut m = 7u8;
        let (_, field) = get_remote_material_field(Some(&mut m), REMOTE_FALLOFF_CHANNEL).unwrap();
        assert_eq!(field, RemoteMaterialField::FresnelFalloff);
        assert_eq!(get_channel_field(34), Some(RemoteMaterialField::FresnelFalloff));
    }

    #[test]
    fn the_alpha_channel_gives_the_alpha() {
        let mut m = 7u8;
        let (_, field) = get_remote_material_field(Some(&mut m), REMOTE_ALPHA_CHANNEL).unwrap();
        assert_eq!(field, RemoteMaterialField::Alpha);
        assert_eq!(get_channel_field(35), Some(RemoteMaterialField::Alpha));
    }

    #[test]
    fn another_channel_gives_no_field_even_with_a_remote_material() {
        let mut m = 7u8;
        for channel in [0, 1, 24, 32, 36, 37, u32::MAX] {
            assert!(get_remote_material_field(Some(&mut m), channel).is_none());
            assert_eq!(get_channel_field(channel), None);
        }
    }

    /// The field handed back is the object's own material: a write through it is the object's.
    #[test]
    fn the_field_is_the_objects_own_material() {
        let mut m = 1u8;
        if let Some((r, _)) = get_remote_material_field(Some(&mut m), REMOTE_ALPHA_CHANNEL) {
            *r = 9;
        }
        assert_eq!(m, 9);
    }
}
