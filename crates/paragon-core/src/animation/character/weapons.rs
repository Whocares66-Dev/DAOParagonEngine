/// The gender whose appearance's WeaponOffset is scaled (`CMP byte ptr [EBP + 0x14], 0x2` at 0x00A66CA0): female.
pub const WEAPON_OFFSET_SCALED_GENDER: i32 = 2;
/// What a female's appearance's WeaponOffset is multiplied by: the float at 0x00C1CF34 (`FLD` at 0x00A66CA6), 0.2 as
/// DAOLib read it (dev/CHARACTERS.md, "Where a weapon hangs"; `kFemaleOffset` in its Character.cpp).
pub const FEMALE_WEAPON_OFFSET: f32 = 0.2;
/// What the chest counts where its slot's base item has no WeaponOffset cell (nothing worn there): the float at
/// 0x00C1CF30 (`FLD` at 0x00A66CB7), 0.02 as DAOLib read it (dev/CHARACTERS.md; `kNoChestOffset`), clothing's own
/// value.
pub const NO_CHEST_WEAPON_OFFSET: f32 = 0.02;

/// Part of `AnimBaseWield::AttachWeaponToNode` (0x00A66B70) ([`attach_weapon_to_node`]): the distance it pushes a
/// weapon off the body (0x00A66C4D-0x00A66D06), each argument a `WeaponOffset` cell (column 0x15A045B8), none where the
/// row has no such cell. `node` is the boolean of the node's weaponparts row (table 0x5B, `CRules::GetBool` at
/// 0x00A66C6E): unset or missing, the push is 0 whatever the rest hold (`JZ 0x00a66d0a` at 0x00A66C78). Else it is the
/// sum of `appearance`, apr_base's at the appearance's row (0 without the cell; times [`FEMALE_WEAPON_OFFSET`] for
/// gender [`WEAPON_OFFSET_SCALED_GENDER`]), `chest`, bitm_base's at the chest slot's base item
/// ([`NO_CHEST_WEAPON_OFFSET`] without the cell), and `weapon`, bitm_base's at the weapon slot's base item (0 without
/// the cell), added in the exe's order (0x00A66CFA-0x00A66D02).
pub fn weapon_offset(
    node: Option<bool>,
    gender: i32,
    appearance: Option<f32>,
    chest: Option<f32>,
    weapon: Option<f32>,
) -> f32 {
    if node != Some(true) {
        return 0.0;
    }
    let mut appearance = appearance.unwrap_or(0.0);
    if gender == WEAPON_OFFSET_SCALED_GENDER {
        appearance *= FEMALE_WEAPON_OFFSET;
    }
    chest.unwrap_or(NO_CHEST_WEAPON_OFFSET) + appearance + weapon.unwrap_or(0.0)
}

/// The push under which a weapon sits on its node itself: the float 1e-6 at 0x00B59730, which
/// `AnimBaseWield::AttachWeaponToNode` hands `Math::IsWithinTolerance` (0x004EDDE0) at 0x00A66D21.
pub const WEAPON_PUSH_TOLERANCE: f32 = 1e-6;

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
    // Math::IsWithinTolerance(push, 0, tolerance): 0 <= push + tolerance and push - tolerance <= 0, wider than a float.
    let (p, t) = (f64::from(push), f64::from(WEAPON_PUSH_TOLERANCE));
    if 0.0 <= p + t && p - t <= 0.0 {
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
