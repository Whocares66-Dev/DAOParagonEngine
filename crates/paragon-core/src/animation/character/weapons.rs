pub use paragon_formats::character::{
    FEMALE_WEAPON_OFFSET, NO_CHEST_WEAPON_OFFSET, WEAPON_OFFSET_SCALED_GENDER, WEAPON_PUSH_TOLERANCE, weapon_offset,
};

/// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70), the place it attaches a weapon at: the translation in the node's
/// own frame, with no rotation added (the attach's last argument 0, 0x00A66DE6). `node` is the orientation of the
/// body's node the weaponparts row names (its vtable +0x14, 0x00A66D66), none where the body has no such node: nothing
/// is attached then, with no fallback (0x00A66C47). `creature` is the creature's orientation
/// (`AnimBase::GetOrientation` 0x00A5CD00) and `push` the distance off the body ([`weapon_offset`]). A push within
/// [`WEAPON_PUSH_TOLERANCE`] of zero, the ends included, leaves the weapon on the node (0x00A66D40); otherwise the
/// creature's +Y (`Quaternion::GetYAxis` 0x004CBD30) is turned by the node's conjugate (0x004CBCB0, 0x004CB6D0) and
/// scaled by the push (`Vector3::Scale3` 0x008D8B00).
pub fn attach_weapon_to_node(
    node: Option<crate::math::Quat>,
    creature: crate::math::Quat,
    push: f32,
) -> Option<crate::math::Vec3> {
    let node = node?;
    if push.abs() <= WEAPON_PUSH_TOLERANCE {
        return Some(crate::math::Vec3::ZERO);
    }
    Some(node.conjugate().rotate(creature.y_axis()) * push)
}

/// m2da_base's number of the heraldry table (pushed at 0x006A12E1 for `GdaStore::FindTable`).
pub const HERALDRY: i32 = 99;

/// `AnimBaseWield::ApplyHeraldry` (0x006A1290): the heraldry texture a loaded weapon's materials take as
/// `mml_tHeraldryMap`, `file` being the heraldry table's HeraldryFile cell (column hash 0x34312823, 0x006A12FF) for a
/// row. The row is the slot's heraldry byte, whatever it is (MOVZX at 0x006A12FA: no row is skipped, 0 among them);
/// none where the cell is empty, which `SetWeaponHeraldryMap` (0x00A675D0) leaves undone (its name's length tested at
/// 0x00A6760E), so the material keeps its own map. SetWeaponHeraldryMap's two other gates are not ported, for nothing
/// fails them: its slot test (0x00A675FE, the two hands' slots 3 and 4 alone) always passes, `EquipWeaponModel`
/// 0x006A6940's two callers each walking slots 3 and 4 and no other (0x006B1A10-0x006B1B86, 0x007E396C-0x007E399A), and
/// its weapon is there (0x00A67623), ApplyHeraldry being called only once the weapon's model is loaded, as here only a
/// found model has a part.
pub fn apply_heraldry(heraldry: u8, file: impl Fn(i32, i32) -> Option<String>) -> Option<String> {
    file(HERALDRY, i32::from(heraldry)).filter(|f| !f.is_empty())
}
