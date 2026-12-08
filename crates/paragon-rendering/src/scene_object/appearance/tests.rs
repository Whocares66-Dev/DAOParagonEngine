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

/// `ApplyTintColor` (0x005452C0): the four floats each mesh node is handed through slot +0x24 (0x0054530A) are
/// the ones the object keeps (+0x2C4, 0x0054531A). Every node gets the one value returned.
/// With no mesh node to hand it to (0x005452E1 jumps straight to 0x00545313), the object still keeps the tint.
#[test]
fn apply_tint_color_0x005452c0_every_node_is_handed_the_tint_held() {
    let mut t = tint([0.1, 0.2, 0.3], 0.5);
    let handed = t.set_tint_color([0.6, 0.7, 0.8]);
    assert_eq!(handed, [t.rgb[0], t.rgb[1], t.rgb[2], t.alpha]);
    let handed = t.set_tint_alpha(0.25);
    assert_eq!(handed, [t.rgb[0], t.rgb[1], t.rgb[2], t.alpha]);
    assert_eq!(handed, [0.6, 0.7, 0.8, 0.25]);
    assert_eq!(t, tint([0.6, 0.7, 0.8], 0.25));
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

/// `AnimBase::SetTintColor` (0x00A5D730): the colour held again is not handed on (the `JZ` at 0x00A5D74E to the
/// return); nothing of the tint changes.
#[test]
fn anim_base_set_tint_color_0x00a5d730_an_unchanged_colour_is_not_handed_on() {
    let mut t = tint([0.2, 0.3, 0.4], 0.5);
    assert_eq!(t.anim_base_set_tint_color([0.2, 0.3, 0.4]), None);
    assert_eq!(t, tint([0.2, 0.3, 0.4], 0.5));
}

/// A colour differing in any one channel is kept (0x00A5D750-0x00A5D75E) and handed on through slot 0x10c.
#[test]
fn anim_base_set_tint_color_0x00a5d730_a_new_colour_is_kept_and_handed_on() {
    for rgb in [[0.9, 0.3, 0.4], [0.2, 0.9, 0.4], [0.2, 0.3, 0.9]] {
        let mut t = tint([0.2, 0.3, 0.4], 0.5);
        assert_eq!(t.anim_base_set_tint_color(rgb), Some([rgb[0], rgb[1], rgb[2], 0.5]));
        assert_eq!(t.rgb, rgb);
    }
}

/// The colour handed on replaces only the rgb: `Object::SetTintColor` (0x00546920) keeps the object's own alpha.
#[test]
fn anim_base_set_tint_color_0x00a5d730_keeps_the_objects_alpha() {
    let mut t = tint([0.0; 3], 0.75);
    assert_eq!(t.anim_base_set_tint_color([0.5, 0.5, 0.5]), Some([0.5, 0.5, 0.5, 0.75]));
    assert_eq!(t.alpha, 0.75);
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

/// A wielding model as Paragon's glow draws it: the body and its two weapon slots (+0x230, +0x234), each mesh
/// given the colour through `anim_base_set_tint_color`. Returns what each was handed.
fn wield_set_tint_color(
    body: &mut ObjectTint,
    weapons: &mut [Option<ObjectTint>; 2],
    rgb: [f32; 3],
) -> (Option<[f32; 4]>, [Option<[f32; 4]>; 2]) {
    let handed = [0, 1].map(|i| weapons[i].as_mut().and_then(|w| w.anim_base_set_tint_color(rgb)));
    (body.anim_base_set_tint_color(rgb), handed)
}

/// `AnimBaseWield::SetTintColor` (0x00A67010): the colour held again (`NotEquals` 0x004D4EF0, `JZ` at 0x00A6702E)
/// goes to neither weapon, and the body (0x00A5D730) skips it too.
#[test]
fn anim_base_wield_set_tint_color_0x00a67010_an_unchanged_colour_reaches_nothing() {
    let held = [0.2, 0.3, 0.4];
    let mut body = tint(held, 0.5);
    let mut weapons = [Some(tint(held, 0.25)), Some(tint(held, 0.75))];
    assert_eq!(
        wield_set_tint_color(&mut body, &mut weapons, held),
        (None, [None, None])
    );
    assert_eq!(body, tint(held, 0.5));
    assert_eq!(weapons, [Some(tint(held, 0.25)), Some(tint(held, 0.75))]);
}

/// 0x00A67056: a new colour goes to each weapon's `Object::SetTintColor` (0x00546920), each keeping its own alpha.
#[test]
fn anim_base_wield_set_tint_color_0x00a67010_a_new_colour_reaches_each_weapon_with_its_alpha() {
    let mut body = tint([0.0; 3], 0.5);
    let mut weapons = [Some(tint([0.0; 3], 0.25)), Some(tint([0.0; 3], 0.75))];
    let rgb = [0.5, 0.25, 0.125];
    let (_, handed) = wield_set_tint_color(&mut body, &mut weapons, rgb);
    assert_eq!(handed, [Some([0.5, 0.25, 0.125, 0.25]), Some([0.5, 0.25, 0.125, 0.75])]);
    assert_eq!(weapons, [Some(tint(rgb, 0.25)), Some(tint(rgb, 0.75))]);
}

/// 0x00A67062-0x00A67067: the body is given the same colour after, kept with its own alpha; body and weapons end
/// with one rgb.
#[test]
fn anim_base_wield_set_tint_color_0x00a67010_the_body_takes_the_same_colour() {
    let mut body = tint([0.0; 3], 0.5);
    let mut weapons = [Some(tint([0.0; 3], 1.0)), Some(tint([0.0; 3], 1.0))];
    let rgb = paragon_types::PLACEABLE_GLOW_LIT;
    let (b, _) = wield_set_tint_color(&mut body, &mut weapons, rgb);
    assert_eq!(b, Some([rgb[0], rgb[1], rgb[2], 0.5]));
    assert_eq!(body.rgb, rgb);
    assert!(weapons.iter().all(|w| w.is_some_and(|w| w.rgb == rgb)));
}

/// 0x00A67044, 0x00A6704B: an empty slot is passed over; the other weapon and the body are still tinted.
#[test]
fn anim_base_wield_set_tint_color_0x00a67010_an_empty_slot_is_skipped() {
    let mut body = tint([0.0; 3], 1.0);
    let mut weapons = [None, Some(tint([0.0; 3], 1.0))];
    let grey = Some([0.5, 0.5, 0.5, 1.0]);
    assert_eq!(
        wield_set_tint_color(&mut body, &mut weapons, [0.5; 3]),
        (grey, [None, grey])
    );
    assert_eq!(weapons[0], None);
}

/// Black after a glow puts it out on the body and both weapons once; black again reaches nothing.
#[test]
fn anim_base_wield_set_tint_color_0x00a67010_black_puts_the_glow_out_once() {
    let lit = paragon_types::PLACEABLE_GLOW_LIT;
    let mut body = tint([0.0; 3], 1.0);
    let mut weapons = [Some(tint([0.0; 3], 1.0)), Some(tint([0.0; 3], 1.0))];
    wield_set_tint_color(&mut body, &mut weapons, lit);
    let black = Some([0.0, 0.0, 0.0, 1.0]);
    assert_eq!(
        wield_set_tint_color(&mut body, &mut weapons, [0.0; 3]),
        (black, [black, black])
    );
    assert_eq!(
        wield_set_tint_color(&mut body, &mut weapons, [0.0; 3]),
        (None, [None, None])
    );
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
