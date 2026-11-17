//! An object's remote material's fields as its model's clips address them (`GraphicsStructures::RemoteMaterial`): the
//! field a channel names (`RemoteMaterial::GetChannelField` 0x00542630) and the object's field for a channel
//! (`Object::GetRemoteMaterialField` 0x00542A50), the fields `ObjectBlueprint::BuildExportValues` 0x005665B0 binds; and
//! how a crust-bound visual effect's remote material is laid on its owner's model and taken off it: the owner told of
//! the effect attached (`ObjectAttachDependency::OnAttached` 0x00568C90, `Object::OnObjectAttached` 0x00549970), the
//! lay (`ApplyRemoteMaterial` 0x00546350) and the removal (`RemoveRemoteMaterial` 0x00546490). The effects area's top
//! effect chooses which is laid (`EffectsManager::SelectTopEffectVisual` 0x0079F7A0).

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

/// `GraphicsStructures::Object::RemoveRemoteMaterial` (0x00546490): an effect takes its remote material off the object,
/// if it is the one laid. `laid` is the object's remote material (+0x2F0 from the `this` the function is given, with
/// its "one is laid" byte at +0x2F4; `ApplyRemoteMaterial` 0x00546350 sets both), `effects` the remote material of the
/// effect given (its +0x2F4 once the pointer is moved back 8), None for no effect (null, 0x005464C1, or null once
/// moved, 0x005464CC). Nothing happens with no effect, with nothing laid (0x005464DA) or when the one laid is not the
/// effect's (0x005464E6). Else the object's slot and byte are cleared (0x005465C4, 0x005465CE) and true is returned:
/// every material of the object that has the `mml_tRMPDecal` texture parameter is to lose it (the loop at 0x0054650F:
/// `HasTextureParameter` 0x004FF330, `RemoveTextureParameter` 0x004F4CC0).
///
/// Left to the vector's accessor: its out-of-range default (0x00546529), which a loop up to the vector's own size
/// (0x005464F9) never takes.
pub fn remove_remote_material<M: PartialEq>(laid: &mut Option<M>, effects: Option<&M>) -> bool {
    let Some(effects) = effects else {
        return false;
    };
    if laid.as_ref() != Some(effects) {
        return false;
    }
    *laid = None;
    true
}

/// `GraphicsStructures::Object::ApplyRemoteMaterial` (0x00546350): the object lays `remote` on itself. Each mesh node's
/// material (slot +0x18) that has the `mml_tRMPDecal` texture parameter (`HasTextureParameter` 0x004FF330) is given the
/// remote material's decal (`SetTextureParameter` 0x004F5CE0, its +0x10); `takes_decal` says whether any of the object's
/// materials has it. When one does, the object holds `remote` as the one laid (+0x2F8, its byte +0x2FC set, 0x0054645C),
/// over whatever was laid, and true is returned. With no remote material (null, 0x0054637F; `TakeOverFrom` 0x0054E725
/// hands on the other object's slot, which may be empty) or no material taking the decal, nothing changes.
///
/// Left: the slot and byte are written once, not once per material taking the decal (0x0054645C in the loop writes the
/// same pointer each time); the vector accessor's out-of-range default (0x005463C2), which a loop up to the vector's
/// own size (0x0054646C) never takes; and the decal itself on each material (0x00546446), which the renderer sets
/// from the effect laid.
pub fn apply_remote_material<M>(laid: &mut Option<M>, remote: Option<M>, takes_decal: bool) -> bool {
    match remote {
        Some(remote) if takes_decal => {
            *laid = Some(remote);
            true
        }
        _ => false,
    }
}

/// One dependency on an object's list of those bound to it (the vector at +0x25C from the `this`
/// `Object::OnObjectAttached` 0x00549970 is given), as that function reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dependent<O> {
    /// Its virtual at +0x18 answers 1 (0x005499C9): an `ObjectAttachDependency` (vftable 0x00AF8354) does; a
    /// `NodeAttachDependency` (0x00AF837C) and the base `Dependency` (0x00AF832C) answer 0.
    pub object_attach: bool,
    /// The object it attaches (+0x2C, 0x005499CF).
    pub child: O,
}

/// `GraphicsStructures::ObjectAttachDependency::OnAttached` (0x00568C90): a dependency just made tells its parent of
/// the child attached to it. `parent` is the dependency's object bound to (+0x4), `child` the one it attaches (+0x2C).
/// With both (neither null: 0x00568C95, 0x00568C9C) it answers the parent to tell and the child to tell it of, the
/// call of the parent's slot +0x13C at 0x00568CAD, which for an `Object` is [`on_object_attached`] (0x00549970); with
/// either missing nobody is told.
///
/// Left to Rust's values: the `LEA ECX, [EDX + 0x8]` (0x00568C9E) and `ADD EAX, 0x8` (0x00568CA3), which move both
/// pointers to the objects' second base for the call (0x00549970 moves the child back, 0x00549983), and the vtable
/// dispatch itself (0x00568CA7).
pub fn on_attached<P, O>(parent: Option<P>, child: Option<O>) -> Option<(P, O)> {
    let parent = parent?;
    let child = child?;
    Some((parent, child))
}

/// `GraphicsStructures::Object::OnObjectAttached` (0x00549970): an object is told that `child` was attached to it
/// (`ObjectAttachDependency::OnAttached` 0x00568C90, for a dependency `Object::AttachToObjectNode` 0x0054D860 has just
/// made), and answers the remote material it is to lay on itself, the one `ApplyRemoteMaterial` 0x00546350 is called
/// with at 0x005499ED; None where that call is not made. `remote` is the child's own remote material (its +0x2F4 once
/// the pointer is moved back 8), `dependents` the object's dependents.
///
/// Nothing is laid with no child (null, 0x00549980, or null once moved, 0x00549988), with a child that has no remote
/// material (0x00549996), or when no dependent is an object attach (0x005499CB) whose child is this one (0x005499D2).
/// There is no Priority test: the material is laid over whatever is laid.
///
/// Left to Rust's slice: `Core::GetVectorRange` 0x005D2480 (0x005499AA), which only gives the vector's two ends. The
/// exe's scan goes on past a match (0x005499D9) with nothing but the flag in BL to show for it, so `any` answers the
/// same. The `ADD ECX, -0x8` at 0x005499EA moves `this` between the object's bases for the call.
pub fn on_object_attached<O: PartialEq, M>(
    child: Option<&O>,
    remote: Option<M>,
    dependents: &[Dependent<O>],
) -> Option<M> {
    let child = child?;
    let remote = remote?;
    dependents
        .iter()
        .any(|d| d.object_attach && d.child == *child)
        .then_some(remote)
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

    /// 0x005464C1, 0x005464CC: no effect given, nothing is removed and the material laid stays.
    #[test]
    fn remove_remote_material_without_an_effect_does_nothing() {
        let mut laid = Some(7);
        assert!(!remove_remote_material(&mut laid, None));
        assert_eq!(laid, Some(7));
    }

    /// 0x005464DA: nothing laid on the object, nothing is removed whatever the effect.
    #[test]
    fn remove_remote_material_with_nothing_laid_does_nothing() {
        let mut laid: Option<i32> = None;
        assert!(!remove_remote_material(&mut laid, Some(&7)));
        assert_eq!(laid, None);
    }

    /// 0x005464E6: the material laid is another effect's, it stays.
    #[test]
    fn remove_remote_material_of_another_effect_keeps_the_one_laid() {
        let mut laid = Some(7);
        assert!(!remove_remote_material(&mut laid, Some(&8)));
        assert_eq!(laid, Some(7));
    }

    /// 0x005465C4, 0x005465CE: the material laid is the effect's, the object's slot is cleared; the same effect asking
    /// again finds nothing laid.
    #[test]
    fn remove_remote_material_of_the_effect_laid_clears_the_slot() {
        let mut laid = Some(7);
        remove_remote_material(&mut laid, Some(&7));
        assert_eq!(laid, None);
        assert!(!remove_remote_material(&mut laid, Some(&7)));
        assert_eq!(laid, None);
    }

    /// The loop at 0x0054650F: the materials lose their decal only when the material laid is the effect's.
    #[test]
    fn remove_remote_material_takes_the_decal_off_only_for_the_effect_laid() {
        assert!(remove_remote_material(&mut Some(7), Some(&7)));
        assert!(!remove_remote_material(&mut Some(7), Some(&8)));
        assert!(!remove_remote_material(&mut None, Some(&7)));
        assert!(!remove_remote_material(&mut Some(7), None));
    }

    /// With `ApplyRemoteMaterial` (0x00546350), which lays over what is there: an earlier effect whose material was
    /// replaced takes nothing off when it goes, and the later one's stays until that one goes.
    #[test]
    fn remove_remote_material_by_a_replaced_effect_leaves_the_later_one() {
        let mut laid = Some(1);
        assert!(apply_remote_material(&mut laid, Some(2), true));
        assert!(!remove_remote_material(&mut laid, Some(&1)));
        assert_eq!(laid, Some(2));
        assert!(remove_remote_material(&mut laid, Some(&2)));
        assert_eq!(laid, None);
    }

    /// 0x0054637F: with no remote material nothing is laid, and the one laid stays.
    #[test]
    fn apply_remote_material_0x00546350_without_a_material_changes_nothing() {
        let mut laid = Some(1);
        assert!(!apply_remote_material(&mut laid, None, true));
        assert_eq!(laid, Some(1));
        let mut none: Option<u32> = None;
        assert!(!apply_remote_material(&mut none, None, true));
        assert_eq!(none, None);
    }

    /// 0x005463D4, 0x0054641F: no material of the object has `mml_tRMPDecal`, so the slot is not written; what was laid
    /// stays, and an empty slot stays empty.
    #[test]
    fn apply_remote_material_0x00546350_with_no_material_taking_the_decal_lays_nothing() {
        let mut laid = Some(1);
        assert!(!apply_remote_material(&mut laid, Some(2), false));
        assert_eq!(laid, Some(1));
        let mut none = None;
        assert!(!apply_remote_material(&mut none, Some(2), false));
        assert_eq!(none, None);
    }

    /// 0x0054645C: a material taking the decal has the object hold the remote material as the one laid.
    #[test]
    fn apply_remote_material_0x00546350_a_material_taking_the_decal_lays_it() {
        let mut laid = None;
        assert!(apply_remote_material(&mut laid, Some(7), true));
        assert_eq!(laid, Some(7));
    }

    /// No priority or sameness test: the new material replaces the one laid, and laying the same one again keeps it.
    #[test]
    fn apply_remote_material_0x00546350_lays_over_the_one_laid() {
        let mut laid = Some(1);
        assert!(apply_remote_material(&mut laid, Some(2), true));
        assert_eq!(laid, Some(2));
        assert!(apply_remote_material(&mut laid, Some(2), true));
        assert_eq!(laid, Some(2));
        assert!(!remove_remote_material(&mut laid, Some(&1)));
        assert!(remove_remote_material(&mut laid, Some(&2)));
        assert_eq!(laid, None);
    }

    /// A dependent of an owner: an object attach or not, of `child`.
    fn dependent(object_attach: bool, child: u32) -> Dependent<u32> {
        Dependent { object_attach, child }
    }

    /// 0x00549980, 0x00549988: with no child nothing is laid, whatever the dependents and the material given.
    #[test]
    fn on_object_attached_without_a_child_lays_nothing() {
        assert_eq!(
            on_object_attached::<u32, &str>(None, Some("rim"), &[dependent(true, 5)]),
            None
        );
        assert_eq!(on_object_attached::<u32, &str>(None, Some("rim"), &[]), None);
        assert_eq!(on_object_attached::<u32, &str>(None, None, &[dependent(true, 5)]), None);
    }

    /// 0x00549996: a child with no remote material lays nothing, though the owner's object attach holds it.
    #[test]
    fn on_object_attached_of_a_child_without_a_remote_material_lays_nothing() {
        assert_eq!(
            on_object_attached::<u32, &str>(Some(&5), None, &[dependent(true, 5)]),
            None
        );
    }

    /// 0x005499B9, 0x005499D2: no dependents, or none whose child is this one, lays nothing.
    #[test]
    fn on_object_attached_with_no_dependent_of_the_child_lays_nothing() {
        assert_eq!(on_object_attached(Some(&5), Some("rim"), &[]), None);
        assert_eq!(
            on_object_attached(Some(&5), Some("rim"), &[dependent(true, 4), dependent(true, 6)]),
            None
        );
    }

    /// 0x005499CB: a dependent that is not an object attach (a node attach, the base kind) does not count, though it
    /// holds the child.
    #[test]
    fn on_object_attached_by_a_dependent_that_is_no_object_attach_lays_nothing() {
        assert_eq!(on_object_attached(Some(&5), Some("rim"), &[dependent(false, 5)]), None);
        assert_eq!(
            on_object_attached(Some(&5), Some("rim"), &[dependent(false, 5), dependent(false, 5)]),
            None
        );
    }

    /// 0x005499ED: the child's own remote material is the one laid, wherever its object attach is on the list.
    #[test]
    fn on_object_attached_lays_the_childs_remote_material() {
        assert_eq!(
            on_object_attached(Some(&5), Some("rim"), &[dependent(true, 5)]),
            Some("rim")
        );
        let first = [dependent(true, 5), dependent(false, 5), dependent(true, 6)];
        assert_eq!(on_object_attached(Some(&5), Some("rim"), &first), Some("rim"));
        let last = [dependent(true, 6), dependent(false, 5), dependent(true, 5)];
        assert_eq!(on_object_attached(Some(&5), Some("glow"), &last), Some("glow"));
        // Two object attaches of the child lay it all the same: the scan runs to the list's end (0x005499D9).
        let twice = [dependent(true, 5), dependent(true, 5)];
        assert_eq!(on_object_attached(Some(&5), Some("rim"), &twice), Some("rim"));
    }

    /// 0x005499CB and 0x005499D2 test one record: an object attach of another child and a dependent of this child
    /// that is no object attach do not add up.
    #[test]
    fn on_object_attached_needs_both_on_one_dependent() {
        assert_eq!(
            on_object_attached(Some(&5), Some("rim"), &[dependent(true, 6), dependent(false, 5)]),
            None
        );
        assert_eq!(
            on_object_attached(Some(&5), Some("rim"), &[dependent(false, 5), dependent(true, 6)]),
            None
        );
    }

    /// 0x00568CAD: with a parent and a child, the parent is told of that child, each the dependency's own.
    #[test]
    fn on_attached_tells_the_parent_of_the_child() {
        assert_eq!(on_attached(Some("owner"), Some(5)), Some(("owner", 5)));
        assert_eq!(on_attached(Some(3), Some(9)), Some((3, 9)));
        assert_eq!(on_attached(Some(9), Some(3)), Some((9, 3)));
    }

    /// 0x00568C95: with no parent nobody is told, whatever the child.
    #[test]
    fn on_attached_without_a_parent_tells_nobody() {
        assert_eq!(on_attached::<&str, u32>(None, Some(5)), None);
        assert_eq!(on_attached::<&str, u32>(None, None), None);
    }

    /// 0x00568C9C: with a parent and no child nobody is told.
    #[test]
    fn on_attached_without_a_child_tells_nobody() {
        assert_eq!(on_attached::<&str, u32>(Some("owner"), None), None);
    }

    /// The function tests nothing but the two pointers: the parent is told of a child with no remote material or one
    /// no object attach of its list holds, and it is `OnObjectAttached` (0x00549970), told, that lays or does not.
    #[test]
    fn on_attached_leaves_the_laying_to_on_object_attached() {
        let told = |remote: Option<&'static str>, dependents: &[Dependent<u32>]| {
            let (parent, child) = on_attached(Some("owner"), Some(5)).expect("both are there");
            assert_eq!(parent, "owner");
            on_object_attached(Some(&child), remote, dependents)
        };
        assert_eq!(told(Some("rim"), &[dependent(true, 5)]), Some("rim"));
        assert_eq!(told(None, &[dependent(true, 5)]), None);
        assert_eq!(told(Some("rim"), &[dependent(false, 5)]), None);
        assert_eq!(told(Some("rim"), &[dependent(true, 6)]), None);
        assert_eq!(told(Some("rim"), &[]), None);
    }

    /// With `ApplyRemoteMaterial` (0x00546350) and `RemoveRemoteMaterial` (0x00546490): there is no Priority test, so
    /// an attach lays over the material laid; the effect replaced then takes nothing off, and the one attached does.
    #[test]
    fn on_object_attached_lays_over_the_material_laid() {
        let mut laid = Some(1);
        let remote = on_object_attached(Some(&5), Some(2), &[dependent(true, 5)]);
        assert!(apply_remote_material(&mut laid, remote, true));
        assert_eq!(laid, Some(2));
        assert!(!remove_remote_material(&mut laid, Some(&1)));
        assert!(remove_remote_material(&mut laid, Some(&2)));
        assert_eq!(laid, None);
        // An attach that lays nothing leaves the one laid.
        let mut kept = Some(1);
        let remote = on_object_attached(Some(&5), Some(2), &[dependent(false, 5)]);
        assert!(!apply_remote_material(&mut kept, remote, true));
        assert_eq!(kept, Some(1));
    }
}
