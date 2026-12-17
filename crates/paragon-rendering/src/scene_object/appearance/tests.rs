use super::*;

fn tint(rgb: [f32; 3], alpha: f32) -> ObjectTint {
    ObjectTint { rgb, alpha }
}

/// The two tint setters each keep the object's other half (0x00546920, 0x00546970).
/// `SetTintColor` (0x00546920): the caller's x, y, z (`CopyXYZ` 0x004D4580) with the held alpha as w (0x00546939),
/// which the object then keeps; its alpha is unchanged.
/// `SetTintAlpha` (0x00546970): the held rgb (+0x2BC..+0x2C4 of the interface) with the caller's alpha as w, which
/// the object then keeps; its colour is unchanged.
#[test]
fn tint_color_and_alpha_are_set_apart() {
    let mut t = tint([0.1, 0.2, 0.3], 0.4);
    assert_eq!(t.set_tint_color([0.5, 0.6, 0.7]), [0.5, 0.6, 0.7, 0.4]);
    assert_eq!(t, tint([0.5, 0.6, 0.7], 0.4));
    assert_eq!(t.set_tint_alpha(0.9), [0.5, 0.6, 0.7, 0.9]);
    assert_eq!(t, tint([0.5, 0.6, 0.7], 0.9));
}

/// `SetTintColor` (0x00546920) has no sameness test (that is 0x00A5D730's): the colour held is applied again.
/// `SetTintAlpha` (0x00546970) has no sameness test: the alpha held is applied again.
#[test]
fn the_tint_setters_apply_an_unchanged_half_too() {
    let mut t = tint([0.5, 0.6, 0.7], 0.4);
    assert_eq!(t.set_tint_color([0.5, 0.6, 0.7]), [0.5, 0.6, 0.7, 0.4]);
    assert_eq!(t.set_tint_alpha(0.4), [0.5, 0.6, 0.7, 0.4]);
    assert_eq!(t, tint([0.5, 0.6, 0.7], 0.4));
    assert_eq!(t.anim_base_set_tint_color([0.5, 0.6, 0.7]), None);
}

/// `Object::SetTintColor` 0x00546920 and `SetTintAlpha` 0x00546970 build the four floats as given, with no clamp of
/// their own: a channel of 1 or more reaches `ApplyTintColor` (0x005452C0) unchanged. The 0.98 clamp is done after
/// that, by each mesh node in the buffer it is handed (`ObjectNodeMesh::SetTintColor` 0x0055A970, core's
/// `object_node::set_tint_color`), before the object copies the buffer (0x0054531A).
#[test]
fn apply_tint_color_0x005452c0_is_handed_the_tint_unclamped() {
    let mut t = tint([0.0; 3], 1.0);
    assert_eq!(t.set_tint_color([1.0, 1.5, 0.0]), [1.0, 1.5, 0.0, 1.0]);
    assert_eq!(t.set_tint_alpha(2.0), [1.0, 1.5, 0.0, 2.0]);
    assert_eq!(t, tint([1.0, 1.5, 0.0], 2.0));
}

/// AnimBase::SetTintColor (0x00A5D730) compares all three channels and keeps the object's alpha.
#[test]
fn anim_base_hands_on_only_changed_colours() {
    let held = [0.2, 0.3, 0.4];
    for (initial, rgb, alpha, expected) in [
        (held, held, 0.5, None),
        (held, [0.9, 0.3, 0.4], 0.5, Some([0.9, 0.3, 0.4, 0.5])),
        (held, [0.2, 0.9, 0.4], 0.5, Some([0.2, 0.9, 0.4, 0.5])),
        (held, [0.2, 0.3, 0.9], 0.5, Some([0.2, 0.3, 0.9, 0.5])),
        ([0.0; 3], [0.5; 3], 0.75, Some([0.5, 0.5, 0.5, 0.75])),
    ] {
        let mut t = tint(initial, alpha);
        assert_eq!(t.anim_base_set_tint_color(rgb), expected, "{rgb:?}");
        assert_eq!(t, tint(rgb, alpha));
    }
}

/// Black (`Vector3::Zero`, level 0's colour) given to a lit model is a change, so the glow goes out; given again it
/// is not handed on.
#[test]
fn anim_base_set_tint_color_0x00a5d730_black_puts_a_glow_out_once() {
    let mut t = tint([0.0; 3], 1.0);
    let lit = paragon_types::PLACEABLE_GLOW_LIT;
    assert_eq!(t.anim_base_set_tint_color(lit), Some([lit[0], lit[1], lit[2], 1.0]));
    assert_eq!(t.anim_base_set_tint_color([0.0; 3]), Some([0.0, 0.0, 0.0, 1.0]));
    assert_eq!(t.anim_base_set_tint_color([0.0; 3]), None);
}

#[test]
fn set_texture_variant_0x005459e0() {
    // 0x005459F9: a name equal to the one held leaves it as it was and tells no node, mesh or not.
    let mut variant = "Inst_0".to_owned();
    assert!(set_texture_variant(&mut variant, "Inst_0", &[true, false, true]).is_empty());
    assert_eq!(variant, "Inst_0");
    // FUN_004c0e50 at 0x005459F2 compares exactly: a name of another case is a change.
    assert_eq!(set_texture_variant(&mut variant, "inst_0", &[true]), [0]);
    assert_eq!(variant, "inst_0");

    // 0x0054FB9B: a new object's variant is empty, so an empty name tells no node and any other is a change.
    let mut variant = String::new();
    assert!(set_texture_variant(&mut variant, "", &[true, true]).is_empty());
    assert_eq!(variant, "");
    assert_eq!(set_texture_variant(&mut variant, "Inst_0", &[true, true]), [0, 1]);
    assert_eq!(variant, "Inst_0");

    // 0x00545A02: a changed name is held, so the same name again is no change; an empty name after one is a change.
    let mut variant = String::new();
    let steps: &[(&str, &[usize])] = &[("a", &[0]), ("a", &[]), ("b", &[0]), ("", &[0])];
    for &(name, told) in steps {
        assert_eq!(set_texture_variant(&mut variant, name, &[true]), told, "{name:?}");
        assert_eq!(variant, name);
    }

    // 0x00545A4B: only mesh nodes are told; the name is held even with no mesh node (or no node, 0x00545A1E).
    // 0x00545A20 to 0x00545A84: the mesh nodes are told first to last, each once.
    let rows: &[(&[bool], &[usize])] = &[
        (&[false, true, false, true], &[1, 3]),
        (&[false, false], &[]),
        (&[], &[]),
        (&[true; 4], &[0, 1, 2, 3]),
    ];
    for &(meshes, told) in rows {
        let mut variant = String::new();
        assert_eq!(set_texture_variant(&mut variant, "a", meshes), told, "{meshes:?}");
        assert_eq!(variant, "a");
    }
}
