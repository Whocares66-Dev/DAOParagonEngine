//! A sprite emitter's update (`ObjectNodeEmitterSprite<SpriteParticle>::Update` 0x00552CF0, which the linked emitter
//! inherits): whether it runs at all, and how its births are shared over the physics shapes it is bound to; and the
//! target node its blueprint gives it (`ObjectNodeEmitterBlueprint::ResolveTargetNode` 0x00560370), and the contact sheet
//! its node's material is made with (`CreateStandardEmitter` 0x005609E0), and its splat's (`CreatePhysicsEmitter`
//! 0x00560E10).

/// The kind (slot 0x34) of a node an emitter may take as its target, an `ObjectNodeEmitterTarget` ("emtg"): the only kind
/// kept (`CMP EAX, 0x12` at 0x00560399).
pub const EMITTER_TARGET_KIND: u32 = 0x12;

/// `ObjectNodeEmitterBlueprint::ResolveTargetNode` (0x00560370): the node an emitter takes as its target (+0x418). Only a
/// blueprint with a target name has the flag (+0x131 bit 0x40, set by `ReadEmitterBlueprint` 0x00593A9B-0x00593AA9 when the
/// name at +0x288 is not empty; 0x00560370). The name is looked for in the emitter's model from its root down, depth first
/// (a node, then each child's subtree in turn) and without case (`FindRootNodeByName` 0x005426E0, `ObjectNode::
/// FindNodeByName` 0x0055E280's `EqualsNoCase`); the first so named is the target only if it is an emitter target
/// ([`EMITTER_TARGET_KIND`], 0x00560399): another node of the name first leaves the emitter with none, though a target of
/// that name comes later. `names` and `parents` (a node's parent's index) describe the model's nodes, a node's children met
/// in index order and each node with no parent a root, in index order; `is_target` tells a node of the target kind.
pub fn resolve_target_node<S: AsRef<str>>(
    names: &[S],
    parents: &[Option<usize>],
    is_target: impl Fn(usize) -> bool,
    target_name: &str,
) -> Option<usize> {
    // An empty name has no flag (0x00560377), and FindNodeByName finds nothing by it (0x0055E285).
    if target_name.is_empty() {
        return None;
    }
    let mut children = vec![Vec::new(); names.len()];
    for (node, parent) in parents.iter().enumerate().take(names.len()) {
        if let Some(p) = *parent
            && p < names.len()
        {
            children[p].push(node);
        }
    }
    let mut stack: Vec<usize> = (0..names.len())
        .filter(|&n| parents.get(n).copied().flatten().is_none_or(|p| p >= names.len()))
        .rev()
        .collect();
    let found = loop {
        let node = stack.pop()?;
        if names[node].as_ref().eq_ignore_ascii_case(target_name) {
            break node;
        }
        stack.extend(children[node].iter().rev());
    };
    is_target(found).then_some(found)
}

/// Whether a sprite emitter's update runs this frame (0x00552D00-0x00552D57). An emitter updated only when seen (blueprint
/// +0x131 bit 2) whose object was not seen runs nothing (0x00552D44), and neither does one whose opacity (+0x4E0) is 0 or
/// less, or a NaN (`FCOM` with 0, `TEST AH, 0x5; JP` at 0x00552D57: skipped where 0 is not below it): no motion frames, no
/// ageing, no births. The exe then writes 0 to the float at +0x398 (`FSTP float ptr [ESI + 0x398]`, 0x0055349C), which
/// this function never reads back; Paragon keeps no such float.
pub fn update_runs(update_only_when_visible: bool, seen: bool, opacity: f32) -> bool {
    (seen || !update_only_when_visible) && opacity > 0.0
}

/// The double a presimulation's time is divided by for its steps (0x00AF8A40: `FDIV` at 0x00584008 in the mesh emitter's
/// update, at 0x00552DC2 in the sprite's). The step itself is the float at 0x00AF8A3C.
pub const PRESIMULATE_DIVISOR: f64 = 0.0666;

/// The steps a presimulation of `time` seconds runs (`ObjectNodeEmitterMesh<MeshParticle>::Update` 0x00583F80 with
/// presimulate set, 0x00584005-0x0058402C; the sprite's, 0x00552DBA-0x00552DF2): the float time over the double
/// [`PRESIMULATE_DIVISOR`], truncated (the control word's rounding bits set, 0x00584017) to a 64-bit integer (`FISTP
/// qword`, 0x00584024) whose low word is the count (0x00584028). A mesh emitter's has no minimum, so a time under one
/// step runs none; the sprite's is at least one (`CMP EAX, ECX; JA` at 0x00552DE6-0x00552DF2, `at_least_one`).
pub fn presimulate_steps(time: f32, at_least_one: bool) -> u32 {
    let whole = (f64::from(time) / PRESIMULATE_DIVISOR) as i64 as u32;
    if at_least_one { whole.max(1) } else { whole }
}

/// One bound record's share of a step's births (0x00553212-0x00553284): `count` (the spawn count, 0x0053EC80) times the
/// shape's volume over the volume of all the bound shapes (+0x4D4, summed by `BindToPhysicsShapes` 0x005420F0) is added to
/// the record's carry (+4), and only a carry above 1 (`FLD1; FCOMPP`, `TEST AH, 0x5; JP` at 0x00553253: exactly 1 waits)
/// gives births: its whole part (`CVTTSS2SI`, 0x00553260), taken from it. Gives the new carry and the births. With no
/// bound volume (`total` 0 or less, which the exe would divide by) the share is nothing. The sum is the x87's, in doubles,
/// stored as a float once (0x0055323F).
pub fn shape_share(carry: f32, count: u32, volume: f32, total: f32) -> (f32, u32) {
    let part = if total > 0.0 {
        f64::from(volume) / f64::from(total)
    } else {
        0.0
    };
    let carry = (f64::from(count) * part + f64::from(carry)) as f32;
    if carry > 1.0 {
        let whole = carry as u32;
        ((f64::from(carry) - f64::from(whole)) as f32, whole)
    } else {
        (carry, 0)
    }
}

/// `ObjectNodeEmitterBlueprint::CreateStandardEmitter` (0x005609E0), the part of it a rule decides: the
/// `mml_vContactSheetParams` its node's new material instance is given. Only an emitter whose flipbook has a type (the
/// blueprint's byte +0x200, `CMP byte ptr [ESI + 0x200], BL; JZ` at 0x00560C5F) has the parameter set (`SetParameter`
/// 0x004F3F40, CALL 0x00560CD9), to (columns, rows, rows times columns, 0): the bytes +0x202 and +0x201 as integers
/// (`FILD` at 0x00560CAA and 0x00560CA2) and their product (`FILD; FIMUL` at 0x00560C8E, stored as a float once). With
/// none the instance keeps its material's own value (None). Nothing else is made of the counts: a zero is written as it
/// is. The instance exists only where its material object does (`CreateInstance` 0x004F79E0; `JZ` at 0x00560C59); the
/// caller makes none otherwise.
///
/// The rest of the function is the host's: the node it builds (a mesh emitter where the blueprint has a mesh particle
/// model, +0x2C0, 0x00560A0E; else a linked one where +0x130 has bit 0x20, 0x00560A29; else a sprite one) is Paragon's
/// `is_ribbon` and its mesh particles, and the blueprint's numbers copied onto it are read from the blueprint itself.
pub fn create_standard_emitter(flipbook_type: u32, flipbook_rows: u32, flipbook_columns: u32) -> Option<[f32; 4]> {
    (flipbook_type != 0).then(|| {
        [
            flipbook_columns as f32,
            flipbook_rows as f32,
            (f64::from(flipbook_rows) * f64::from(flipbook_columns)) as f32,
            0.0,
        ]
    })
}

/// `ObjectNodeEmitterBlueprint::CreatePhysicsEmitter` (0x00560E10), the part of it a rule decides: the
/// `mml_vContactSheetParams` its splat's material instance is given. The node's own instance is given the standard
/// maker's ([`create_standard_emitter`]), from the same bytes +0x200 to +0x202 (0x00561066-0x005610E4). A splat is made
/// only for a splat width above 0 (`FLDZ; FCOMP float ptr [ESI + 0x210]; TEST AH, 0x5; JP` at 0x005610F9: a width of 0,
/// below or NaN makes none, `splat_width`); its `SplatObject` (0x00541BD0) is then given the parameter only where the
/// splat's flipbook has a type (+0x228, `CMP; JZ` at 0x0056115D), to (columns, rows, rows times columns, 0) from its bytes
/// +0x22A and +0x229 (0x00561171-0x005611AF, `SetParameter` 0x004F3F40 on the splat's instance, CALL 0x005611E4), written
/// as they are. None where there is no splat; Some(None) where the splat's instance keeps its material's own value.
pub fn create_physics_emitter(
    splat_width: f32,
    splat_flipbook_type: u32,
    splat_flipbook_rows: u32,
    splat_flipbook_columns: u32,
) -> Option<Option<[f32; 4]>> {
    (splat_width > 0.0)
        .then(|| create_standard_emitter(splat_flipbook_type, splat_flipbook_rows, splat_flipbook_columns))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CreateStandardEmitter 0x005609E0: the parameter is set only where the flipbook's type byte (+0x200) is not 0
    /// (`CMP byte ptr [ESI + 0x200], BL; JZ` at 0x00560C5F); a type of 0 leaves the material's own value, whatever the
    /// counts.
    #[test]
    fn create_standard_emitter_0x005609e0_no_flipbook_type_sets_no_contact_sheet() {
        assert_eq!(create_standard_emitter(0, 4, 2), None);
        assert_eq!(create_standard_emitter(0, 0, 0), None);
        assert!(create_standard_emitter(1, 4, 2).is_some());
        assert!(create_standard_emitter(3, 4, 2).is_some());
    }

    /// CreateStandardEmitter 0x005609E0: (columns, rows, rows times columns, 0). x is the byte +0x202 (FILD at
    /// 0x00560CAA, the first float pushed), y the byte +0x201 (0x00560CA2), z their product (0x00560C8E), w 0 (0x00560C72).
    #[test]
    fn create_standard_emitter_0x005609e0_the_sheet_is_columns_rows_frames_and_0() {
        // 3 rows of 5 columns.
        assert_eq!(create_standard_emitter(1, 3, 5), Some([5.0, 3.0, 15.0, 0.0]));
        // Swapped, the components swap: columns lead.
        assert_eq!(create_standard_emitter(1, 5, 3), Some([3.0, 5.0, 15.0, 0.0]));
        // The largest byte counts: 255 x 255 = 65025, exact.
        assert_eq!(create_standard_emitter(2, 255, 255), Some([255.0, 255.0, 65025.0, 0.0]));
    }

    /// CreateStandardEmitter 0x005609E0: the counts are written as they are (0x00560C6B-0x00560CAE have no minimum): a
    /// zero count gives 0 in its place and in the product, not 1.
    #[test]
    fn create_standard_emitter_0x005609e0_zero_counts_are_not_raised_to_1() {
        assert_eq!(create_standard_emitter(1, 0, 4), Some([4.0, 0.0, 0.0, 0.0]));
        assert_eq!(create_standard_emitter(1, 4, 0), Some([0.0, 4.0, 0.0, 0.0]));
        assert_eq!(create_standard_emitter(1, 0, 0), Some([0.0, 0.0, 0.0, 0.0]));
    }

    /// CreatePhysicsEmitter 0x00560E10: the node's own sheet is the standard maker's rule on the same bytes (+0x200 type,
    /// +0x201 rows, +0x202 columns; 0x00561066-0x005610E4): none with type 0, else (columns, rows, product, 0) unclamped.
    #[test]
    fn create_physics_emitter_0x00560e10_the_node_sheet_is_the_standard_rule() {
        assert_eq!(create_standard_emitter(0, 3, 5), None);
        assert_eq!(create_standard_emitter(1, 3, 5), Some([5.0, 3.0, 15.0, 0.0]));
        assert_eq!(create_standard_emitter(1, 0, 5), Some([5.0, 0.0, 0.0, 0.0]));
    }

    /// CreatePhysicsEmitter 0x00560E10: a splat is made only for a width above 0 (`FLDZ; FCOMP; TEST AH, 0x5; JP` at
    /// 0x005610F9): 0, a negative width and NaN make none, whatever its flipbook.
    #[test]
    fn create_physics_emitter_0x00560e10_no_splat_without_a_positive_width() {
        assert_eq!(create_physics_emitter(0.0, 1, 2, 2), None);
        assert_eq!(create_physics_emitter(-1.0, 1, 2, 2), None);
        assert_eq!(create_physics_emitter(f32::NAN, 1, 2, 2), None);
        assert!(create_physics_emitter(0.5, 1, 2, 2).is_some());
        assert!(create_physics_emitter(f32::INFINITY, 0, 2, 2).is_some());
    }

    /// CreatePhysicsEmitter 0x00560E10: a splat whose flipbook type (+0x228) is 0 is given no parameter (`JZ` at
    /// 0x0056116B) and keeps its material's own, not 1 by 1.
    #[test]
    fn create_physics_emitter_0x00560e10_a_splat_without_flipbook_type_keeps_its_own_sheet() {
        assert_eq!(create_physics_emitter(1.0, 0, 4, 2), Some(None));
        assert_eq!(create_physics_emitter(1.0, 0, 0, 0), Some(None));
    }

    /// CreatePhysicsEmitter 0x00560E10: the splat's sheet is (columns +0x22A, rows +0x229, rows times columns, 0)
    /// (0x00561171-0x005611E4), its counts not raised to 1.
    #[test]
    fn create_physics_emitter_0x00560e10_the_splat_sheet_is_columns_rows_frames_and_0() {
        assert_eq!(create_physics_emitter(1.0, 1, 3, 5), Some(Some([5.0, 3.0, 15.0, 0.0])));
        assert_eq!(create_physics_emitter(1.0, 2, 5, 3), Some(Some([3.0, 5.0, 15.0, 0.0])));
        assert_eq!(create_physics_emitter(1.0, 1, 0, 4), Some(Some([4.0, 0.0, 0.0, 0.0])));
        assert_eq!(create_physics_emitter(1.0, 1, 4, 0), Some(Some([0.0, 4.0, 0.0, 0.0])));
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584005-0x00584028: the time over the double 0.0666
    /// (0x00AF8A40), truncated, with no minimum: a time under one step runs none.
    #[test]
    fn object_node_emitter_mesh_update_0x00583f80_presimulates_the_whole_steps_of_its_time() {
        assert_eq!(presimulate_steps(0.01, false), 0);
        assert_eq!(presimulate_steps(0.0667, false), 1);
        // 0.2 / 0.0666 is 3.003, 0.13 / 0.0666 is 1.95: truncated, not rounded.
        assert_eq!(presimulate_steps(0.2, false), 3);
        assert_eq!(presimulate_steps(0.13, false), 1);
        assert_eq!(presimulate_steps(1.0, false), 15);
        assert_eq!(presimulate_steps(2.0, false), 30);
    }

    /// Update 0x00552CF0, 0x00552DE6-0x00552DF2 (`CMP EAX, ECX; JA`): the sprite's count is at least one, the mesh
    /// emitter's (0x00584028) is not.
    #[test]
    fn a_sprite_presimulation_runs_at_least_one_step() {
        assert_eq!(presimulate_steps(0.01, true), 1);
        assert_eq!(presimulate_steps(0.2, true), 3);
        assert_eq!(presimulate_steps(1.0, true), 15);
    }

    /// 0x00552D44-0x00552D46: limited to updates when seen and not seen, the update runs nothing.
    #[test]
    fn an_emitter_updated_only_when_seen_does_not_run_unseen() {
        assert!(!update_runs(true, false, 1.0));
        assert!(update_runs(true, true, 1.0));
    }

    /// 0x00552D4C-0x00552D57: an opacity of 0 or less, or a NaN, runs nothing, even when seen.
    #[test]
    fn an_emitter_with_no_opacity_does_not_run() {
        for opacity in [0.0, -0.5, f32::NAN] {
            assert!(!update_runs(false, true, opacity), "opacity {opacity}");
            assert!(!update_runs(true, true, opacity), "opacity {opacity}");
        }
        assert!(update_runs(false, true, 0.01));
    }

    /// 0x00552D40-0x00552D57: not limited to updates when seen, it runs whether or not it is seen.
    #[test]
    fn an_emitter_not_limited_to_being_seen_runs_unseen() {
        assert!(update_runs(false, false, 1.0));
    }

    /// 0x00553212-0x00553284: count x volume / total added to the carry; only above 1 its whole part is born.
    #[test]
    fn a_shapes_share_is_its_volume_over_the_total() {
        // 4 x 3 / 4 = 3 > 1: 3 born, nothing carried.
        assert_eq!(shape_share(0.0, 4, 3.0, 4.0), (0.0, 3));
        // 0.5 + 5 x 1 / 2 = 3.0: 3 born.
        assert_eq!(shape_share(0.5, 5, 1.0, 2.0), (0.0, 3));
        // 0.25 + 2 x 1 / 4 = 0.75: none, carried.
        assert_eq!(shape_share(0.25, 2, 1.0, 4.0), (0.75, 0));
        // 0.5 + 3 x 1 / 2 = 2.0 > 1: the whole part, 2, taken from it.
        assert_eq!(shape_share(0.5, 3, 1.0, 2.0), (0.0, 2));
        // 0.4 + 3 x 1 / 1 = 3.4: 3 born, about 0.4 kept.
        let (carry, born) = shape_share(0.4, 3, 1.0, 1.0);
        assert_eq!(born, 3);
        assert!((carry - 0.4).abs() < 1e-6);
    }

    // A model for the target tests: 0 root, 1 "a" under 0, 2 "Aim" under 1, 3 "aim" under 0. Depth first: 0, 1, 2, 3.
    const NAMES: [&str; 4] = ["root", "a", "Aim", "aim"];
    const PARENTS: [Option<usize>; 4] = [None, Some(0), Some(1), Some(0)];

    /// 0x00560377 (flag +0x131 bit 0x40, set only for a name, 0x00593A9B-0x00593AA9): no name, no target.
    #[test]
    fn a_blueprint_with_no_target_name_has_no_target() {
        assert_eq!(resolve_target_node(&["", "x"], &[None, Some(0)], |_| true, ""), None);
    }

    /// 0x0055E280's EqualsNoCase, 0x00560399-0x005603A2: a target node of the name, in any case, is the target.
    #[test]
    fn the_target_is_the_target_node_named_so_in_any_case() {
        let kinds = [0, 0, EMITTER_TARGET_KIND, 0];
        assert_eq!(
            resolve_target_node(&NAMES, &PARENTS, |i| kinds[i] == EMITTER_TARGET_KIND, "AIM"),
            Some(2)
        );
    }

    /// 0x005426E0, 0x0055E280: depth first from the root, the first of two targets of the name in a child's subtree.
    #[test]
    fn of_two_targets_the_first_depth_first_is_taken() {
        let kinds = [0, 0, EMITTER_TARGET_KIND, EMITTER_TARGET_KIND];
        assert_eq!(
            resolve_target_node(&NAMES, &PARENTS, |i| kinds[i] == EMITTER_TARGET_KIND, "aim"),
            Some(2)
        );
        // Tree order, not index order: 3 in the first child's subtree is met before the root's later child 2.
        let names = ["root", "a", "aim", "AIM"];
        let parents = [None, Some(0), Some(0), Some(1)];
        let kinds = [0, 0, EMITTER_TARGET_KIND, EMITTER_TARGET_KIND];
        assert_eq!(
            resolve_target_node(&names, &parents, |i| kinds[i] == EMITTER_TARGET_KIND, "aim"),
            Some(3)
        );
    }

    /// 0x0056039C: the first node of the name not a target leaves none, though a target of the name comes later.
    #[test]
    fn a_first_node_of_the_name_not_a_target_gives_none() {
        let kinds = [0, 0, 0, EMITTER_TARGET_KIND];
        assert_eq!(
            resolve_target_node(&NAMES, &PARENTS, |i| kinds[i] == EMITTER_TARGET_KIND, "aim"),
            None
        );
    }

    /// 0x0056038E: a name no node has gives no target.
    #[test]
    fn a_name_no_node_has_gives_no_target() {
        assert_eq!(resolve_target_node(&NAMES, &PARENTS, |_| true, "missing"), None);
        assert_eq!(resolve_target_node::<&str>(&[], &[], |_| true, "aim"), None);
    }

    /// 0x00553253 (`FLD1; FCOMPP`, `TEST AH, 0x5; JP`): a carry of exactly 1 is not above 1 and waits.
    #[test]
    fn a_carry_of_exactly_one_waits() {
        assert_eq!(shape_share(0.0, 4, 1.0, 4.0), (1.0, 0));
        assert_eq!(shape_share(1.0, 0, 1.0, 4.0), (1.0, 0));
        assert_eq!(shape_share(1.0, 4, 1.0, 4.0), (0.0, 2));
    }
}
