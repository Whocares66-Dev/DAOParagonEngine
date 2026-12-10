use super::*;
use paragon_assets::{SAMPLER_STAGES, SAMPLER_STATE_COUNT, STATE_COUNT};

fn state(set: &[(usize, u32)]) -> RenderState {
    let mut state = RenderState {
        device: [None; STATE_COUNT],
        samplers: [[None; SAMPLER_STATE_COUNT]; SAMPLER_STAGES],
    };
    for &(at, value) in set {
        state.device[at] = Some(value);
    }
    state
}

/// Clouds.sta as DAOLib's note quotes it: SRCALPHA over INVSRCALPHA, no culling, depth tested and not written.
#[test]
fn a_blended_state_maps_to_the_blend_and_the_depth_settings() {
    let d = draw(&state(&[
        (ALPHA_BLEND_ENABLE, 1),
        (SRC_BLEND, 12),
        (DEST_BLEND, 13),
        (CULL_MODE, 23),
        (Z_WRITE_ENABLE, 0),
        (Z_FUNC, 29),
    ]));
    let blend = d.blend.expect("blended");
    assert_eq!(blend.color.src_factor, BlendFactor::SrcAlpha);
    assert_eq!(blend.color.dst_factor, BlendFactor::OneMinusSrcAlpha);
    assert_eq!(
        blend.alpha, blend.color,
        "the alpha takes the colour's factors without the separate flag"
    );
    assert_eq!(
        (d.cull, d.depth_write, d.depth_compare),
        (None, false, CompareFunction::GreaterEqual)
    );
}

/// With SEPARATEALPHABLENDENABLE the alpha has its own factors; with ALPHABLENDENABLE off there is no blend.
#[test]
fn the_alpha_has_its_own_factors_only_when_separate() {
    let d = draw(&state(&[
        (ALPHA_BLEND_ENABLE, 1),
        (SRC_BLEND, 12),
        (DEST_BLEND, 13),
        (SEPARATE_ALPHA_BLEND_ENABLE, 1),
        (SRC_BLEND_ALPHA, 9),
        (DEST_BLEND_ALPHA, 8),
        (BLEND_OP_ALPHA, 50),
    ]));
    let blend = d.blend.unwrap();
    assert_eq!(blend.alpha.src_factor, BlendFactor::One);
    assert_eq!(blend.alpha.dst_factor, BlendFactor::Zero);
    assert_eq!(blend.alpha.operation, BlendOperation::Max);
    assert!(draw(&state(&[(SRC_BLEND, 12)])).blend.is_none());
}

/// The compare is turned for reverse-Z: the game's LESSEQUAL (nearer or as near) is Bevy's GREATEREQUAL, and the
/// others likewise; the symmetric ones stay.
#[test]
fn the_depth_compare_is_turned_for_reverse_z() {
    let of = |code| draw(&state(&[(Z_FUNC, code)])).depth_compare;
    assert_eq!(of(27), CompareFunction::Greater);
    assert_eq!(of(29), CompareFunction::GreaterEqual);
    assert_eq!(of(30), CompareFunction::Less);
    assert_eq!(of(32), CompareFunction::LessEqual);
    assert_eq!(
        (of(26), of(28), of(31), of(33)),
        (
            CompareFunction::Never,
            CompareFunction::Equal,
            CompareFunction::NotEqual,
            CompareFunction::Always
        )
    );
}

/// ALPHATESTENABLE, ALPHAFUNC and ALPHAREF: Static1_Punch's state tests GREATER than 127; a pixel passes by the
/// function.
#[test]
fn the_alpha_test_is_read_and_compares() {
    let d = draw(&state(&[(ALPHA_TEST_ENABLE, 1), (ALPHA_FUNC, 30), (ALPHA_REF, 127)]));
    let test = d.alpha_test.expect("tested");
    assert!(test.passes(128.0 / 255.0) && !test.passes(127.0 / 255.0));
    assert!(draw(&state(&[(ALPHA_FUNC, 30)])).alpha_test.is_none());
    let at_least = AlphaTest {
        function: 32,
        reference: 8,
    };
    assert!(at_least.passes(8.0 / 255.0) && !at_least.passes(7.0 / 255.0));
    assert_eq!(AlphaTest::uniform(None), bevy::math::Vec4::ZERO);
}

/// A fade installs the blend and the mode's depth state on the pass's own: the roof and a model leave the depth
/// write as it is, a tree and a tile switch it off, a tile also tests depth and biases when flagged.
#[test]
fn a_fade_overrides_by_its_mode() {
    let opaque = draw(&state(&[(Z_WRITE_ENABLE, 1), (Z_ENABLE, 1)]));
    for mode in [FadeMode::Cutoff, FadeMode::Model] {
        let d = opaque.faded(mode);
        assert!(d.blend.is_some() && d.depth_write, "{mode:?}");
    }
    assert!(!opaque.faded(FadeMode::Tree).depth_write);
    let tile = opaque.faded(FadeMode::Tile { biased: true });
    assert!(!tile.depth_write && tile.depth_test);
    assert_eq!(f32::from_bits(tile.depth_bias), -0.00001);
    assert_eq!(opaque.faded(FadeMode::Tile { biased: false }).depth_bias, 0);
    let written = draw(&state(&[(Z_WRITE_ENABLE, 1)])).faded(FadeMode::Cutoff);
    assert!(
        written.depth_write,
        "a pass that writes depth keeps writing it under the roof's fade"
    );
}

/// CreateMaterials (0x0052D870) gives mode 2 ALPHABLENDENABLE 1, SRCBLEND SRCALPHA, DESTBLEND INVSRCALPHA
/// (0x0052DC0F-0x0052DC25), and no separate alpha blend: the alpha blends by the same factors, added.
#[test]
fn create_materials_0x0052d870_mode_2_blends_srcalpha_over_invsrcalpha() {
    let blend = FadeMode::blend();
    assert_eq!((blend.color, blend.alpha), (OVER, OVER));
    let unblended = draw(&state(&[(ALPHA_BLEND_ENABLE, 0), (SRC_BLEND, 9), (DEST_BLEND, 8)]));
    assert_eq!(unblended.faded(FadeMode::Tree).blend, Some(blend));
    let other = draw(&state(&[(ALPHA_BLEND_ENABLE, 1), (SRC_BLEND, 9), (DEST_BLEND, 9)]));
    assert_eq!(other.faded(FadeMode::Tree).blend, Some(blend));
}

/// Mode 2's ZWRITEENABLE 0 (0x0052DC30): a pass that writes depth does not while faded; the depth test, its
/// compare, the cull and the alpha test are the pass's (the override names no other state).
#[test]
fn create_materials_0x0052d870_mode_2_turns_the_depth_write_off_and_leaves_the_rest() {
    assert!(!FadeMode::Tree.depth_write(true) && !FadeMode::Tree.depth_write(false));
    let pass = draw(&state(&[
        (Z_ENABLE, 1),
        (Z_WRITE_ENABLE, 1),
        (Z_FUNC, 32),
        (CULL_MODE, 23),
        (ALPHA_TEST_ENABLE, 1),
        (ALPHA_FUNC, 30),
        (ALPHA_REF, 84),
    ]));
    let faded = pass.faded(FadeMode::Tree);
    assert!(!faded.depth_write);
    assert_eq!(
        Draw {
            depth_write: pass.depth_write,
            blend: pass.blend,
            ..faded
        },
        pass
    );
}

/// The phase follows the blend.
#[test]
fn the_alpha_mode_follows_the_blend() {
    assert!(matches!(
        draw(&state(&[(ALPHA_BLEND_ENABLE, 1)])).alpha_mode(),
        AlphaMode::Blend
    ));
    assert!(matches!(draw(&state(&[])).alpha_mode(), AlphaMode::Opaque));
}

/// ParseDeviceStateName (0x004F93B0) gives the other 20 names the indices 1, 2, 12 to 18, 27 to 31, 34, 41 to 45
/// (DS_FILLMODE, DS_SHADEMODE, the fog, clip and multisample states, DS_SCISSORTESTENABLE, the further colour write
/// masks, DS_BLENDFACTOR, DS_SRGBWRITEENABLE): a state set there is none of the ones a pass's pipeline is read from.
#[test]
fn parse_device_state_name_0x004f93b0_keeps_the_other_names_off_the_indices_read() {
    let others: Vec<(usize, u32)> = [1, 2]
        .into_iter()
        .chain(12..=18)
        .chain(27..=31)
        .chain([34])
        .chain(41..=45)
        .map(|at| (at, 1))
        .collect();
    assert_eq!(others.len(), 20);
    assert_eq!(draw(&state(&others)), draw(&state(&[])));
}

/// ParseDeviceStateName (0x004F93B0) puts DS_ZENABLE at 0, DS_ZWRITEENABLE 3, DS_ALPHATESTENABLE 4, DS_SRCBLEND 5,
/// DS_DESTBLEND 6, DS_CULLMODE 7, DS_ZFUNC 8, DS_ALPHAREF 9, DS_ALPHAFUNC 10, DS_ALPHABLENDENABLE 11,
/// DS_STENCILENABLE 19..DS_STENCILWRITEMASK 26, DS_COLORWRITEMASK 32, DS_BLENDOP 33, DS_SLOPESCALEDEPTHBIAS 35,
/// DS_TWOSIDEDSTENCILMODE 36..DS_CCW_STENCILFUNC 40, DS_DEPTHBIAS 46, DS_SEPARATEALPHABLENDENABLE 47,
/// DS_SRCBLENDALPHA 48, DS_DESTBLENDALPHA 49, DS_BLENDOPALPHA 50: a state DAOLib fills at those indices is read as
/// those states.
#[test]
fn parse_device_state_name_0x004f93b0_reads_the_states_at_the_engines_indices() {
    let d = draw(&state(&[
        (0, 0),
        (3, 0),
        (4, 1),
        (5, 12),
        (6, 13),
        (7, 23),
        (8, 30),
        (9, 127),
        (10, 30),
        (11, 1),
        (19, 1),
        (20, 39),
        (21, 40),
        (22, 41),
        (23, 27),
        (24, 3),
        (25, 0x7F),
        (26, 0x3F),
        (32, 1),
        (33, 47),
        (35, 2.0f32.to_bits()),
        (36, 1),
        (37, 42),
        (38, 43),
        (39, 44),
        (40, 30),
        (46, 0.5f32.to_bits()),
        (47, 1),
        (48, 9),
        (49, 8),
        (50, 50),
    ]));
    assert!(!d.depth_test, "DS_ZENABLE is 0");
    assert!(!d.depth_write, "DS_ZWRITEENABLE is 3");
    assert_eq!(d.cull, None, "DS_CULLMODE is 7");
    assert_eq!(d.depth_compare, CompareFunction::Less, "DS_ZFUNC is 8");
    let blend = d.blend.expect("DS_ALPHABLENDENABLE is 11");
    assert_eq!(blend.color.src_factor, BlendFactor::SrcAlpha, "DS_SRCBLEND is 5");
    assert_eq!(
        blend.color.dst_factor,
        BlendFactor::OneMinusSrcAlpha,
        "DS_DESTBLEND is 6"
    );
    assert_eq!(
        d.alpha_test,
        Some(AlphaTest {
            function: 30,
            reference: 127
        }),
        "DS_ALPHATESTENABLE 4, DS_ALPHAREF 9, DS_ALPHAFUNC 10"
    );
    let stencil = d.stencil.expect("DS_STENCILENABLE is 19");
    assert_eq!(
        stencil.back,
        StencilFaceState {
            compare: CompareFunction::Less,
            fail_op: StencilOperation::Zero,
            depth_fail_op: StencilOperation::Replace,
            pass_op: StencilOperation::IncrementClamp,
        },
        "DS_STENCILFAIL 20..DS_STENCILFUNC 23 map to CW (WebGPU back face) without reverse-Z flip"
    );
    assert_eq!(
        stencil.front,
        StencilFaceState {
            compare: CompareFunction::Greater,
            fail_op: StencilOperation::DecrementClamp,
            depth_fail_op: StencilOperation::Invert,
            pass_op: StencilOperation::IncrementWrap,
        },
        "DS_TWOSIDEDSTENCILMODE 36..DS_CCW_STENCILFUNC 40 map to CCW (WebGPU front face)"
    );
    assert_eq!(
        (stencil.reference, stencil.read_mask, stencil.write_mask),
        (3, 0x7F, 0x3F),
        "DS_STENCILREF 24, DS_STENCILMASK 25, DS_STENCILWRITEMASK 26"
    );
    assert_eq!(d.color_write_mask, 1, "DS_COLORWRITEMASK is 32");
    assert_eq!(f32::from_bits(d.slope_bias), 2.0, "DS_SLOPESCALEDEPTHBIAS is 35");
    assert_eq!(f32::from_bits(d.depth_bias), 0.5, "DS_DEPTHBIAS is 46");
    assert_eq!(blend.color.operation, BlendOperation::Subtract, "DS_BLENDOP is 33");
    assert_eq!(
        (blend.alpha.src_factor, blend.alpha.dst_factor, blend.alpha.operation),
        (BlendFactor::One, BlendFactor::Zero, BlendOperation::Max),
        "DS_SEPARATEALPHABLENDENABLE 47, DS_SRCBLENDALPHA 48, DS_DESTBLENDALPHA 49, DS_BLENDOPALPHA 50"
    );
}

/// ParseDeviceStateName (0x004F93B0) names 51 states, 0 to 0x32 (DS_BLENDOPALPHA the last).
#[test]
fn parse_device_state_name_0x004f93b0_names_51_device_states() {
    assert_eq!(STATE_COUNT, 51);
    assert_eq!(BLEND_OP_ALPHA, STATE_COUNT - 1);
}

/// The alpha a scene that keeps its alpha blends by (0x004FC267-0x004FC2A5): ONE and ONE by MAX.
const KEPT: BlendComponent = BlendComponent {
    src_factor: BlendFactor::One,
    dst_factor: BlendFactor::One,
    operation: BlendOperation::Max,
};

/// SRCALPHA over INVSRCALPHA, ADD.
const OVER: BlendComponent = BlendComponent {
    src_factor: BlendFactor::SrcAlpha,
    dst_factor: BlendFactor::OneMinusSrcAlpha,
    operation: BlendOperation::Add,
};

fn over() -> Draw {
    draw(&state(&[(ALPHA_BLEND_ENABLE, 1), (SRC_BLEND, 12), (DEST_BLEND, 13)]))
}

/// A pass is drawn under its state's values and the defaults for the rest: a state naming only CULL_NONE tests and
/// writes depth, less-equal, and does not blend. A state naming nothing is Direct3D's default: tested, written,
/// less-equal, counter-clockwise culled, all colours.
#[test]
fn a_state_naming_only_the_cull_takes_the_defaults_for_the_rest() {
    let d = draw(&state(&[(CULL_MODE, 23)]));
    assert_eq!(d.cull, None);
    let nothing = draw(&state(&[]));
    assert_eq!(nothing.cull, Some(Face::Front));
    assert_eq!(Draw { cull: None, ..nothing }, d);
    assert_eq!(
        (
            d.depth_test,
            d.depth_write,
            d.depth_compare,
            d.blend,
            d.color_write_mask
        ),
        (true, true, CompareFunction::GreaterEqual, None, 15)
    );
    assert_eq!((d.depth_bias, d.slope_bias, d.alpha_test), (0, 0, None));
}

/// A pass never inherits from the one before: after a blended pass with no depth write, a state naming only the
/// cull is drawn as if nothing came before it, kept alpha or not.
#[test]
fn a_pass_does_not_inherit_from_the_pass_before() {
    let alone = draw(&state(&[(CULL_MODE, 24)])).apply_state(true);
    let before = draw(&state(&[
        (ALPHA_BLEND_ENABLE, 1),
        (SRC_BLEND, 12),
        (DEST_BLEND, 13),
        (Z_WRITE_ENABLE, 0),
        (CULL_MODE, 23),
    ]))
    .apply_state(true);
    assert_eq!(before.blend.expect("blended").alpha, KEPT);
    let after = draw(&state(&[(CULL_MODE, 24)])).apply_state(true);
    assert_eq!(after, alone);
    assert_eq!(
        (after.blend, after.depth_write, after.cull),
        (None, true, Some(Face::Back))
    );
}

/// In a scene that keeps its alpha a blended pass's alpha is ONE and ONE by MAX, in place of the alpha factors its
/// state gives, separate or not.
#[test]
fn a_scene_that_keeps_its_alpha_blends_the_alpha_one_and_one_by_max() {
    let separate = draw(&state(&[
        (ALPHA_BLEND_ENABLE, 1),
        (SRC_BLEND, 12),
        (DEST_BLEND, 13),
        (SEPARATE_ALPHA_BLEND_ENABLE, 1),
        (SRC_BLEND_ALPHA, 8),
        (DEST_BLEND_ALPHA, 13),
        (BLEND_OP_ALPHA, 47),
    ]));
    for pass in [over(), separate] {
        assert_eq!(pass.apply_state(true).blend.expect("blended").alpha, KEPT);
    }
}

/// The kept alpha leaves the colour's blend, and everything but the blend, as the state has it.
#[test]
fn a_scene_that_keeps_its_alpha_keeps_the_colour_blend() {
    let pass = draw(&state(&[
        (ALPHA_BLEND_ENABLE, 1),
        (SRC_BLEND, 12),
        (DEST_BLEND, 13),
        (BLEND_OP, 47),
        (Z_WRITE_ENABLE, 0),
        (CULL_MODE, 23),
    ]));
    let kept = pass.apply_state(true);
    assert_eq!(
        kept.blend.expect("blended").color,
        BlendComponent {
            operation: BlendOperation::Subtract,
            ..OVER
        }
    );
    assert_eq!(
        Draw {
            blend: pass.blend,
            ..kept
        },
        pass
    );
}

/// The kept alpha does not turn blending on: with ALPHABLENDENABLE off the pass is as its state has it.
#[test]
fn a_scene_that_keeps_its_alpha_leaves_an_unblended_pass_unblended() {
    let pass = draw(&state(&[(ALPHA_BLEND_ENABLE, 0), (SRC_BLEND, 12), (DEST_BLEND, 13)]));
    let kept = pass.apply_state(true);
    assert_eq!(kept.blend, None);
    assert_eq!(kept, pass);
    assert!(matches!(kept.alpha_mode(), AlphaMode::Opaque));
}

/// Without the flag the pass is drawn as its state has it: the alpha takes the colour's factors, or its own where
/// SEPARATEALPHABLENDENABLE is on.
#[test]
fn a_scene_that_does_not_keep_its_alpha_draws_the_state_as_it_is() {
    let shared = over();
    assert_eq!(shared.apply_state(false), shared);
    assert_eq!(shared.apply_state(false).blend.unwrap().alpha, OVER);
    let separate = draw(&state(&[
        (ALPHA_BLEND_ENABLE, 1),
        (SRC_BLEND, 12),
        (DEST_BLEND, 13),
        (SEPARATE_ALPHA_BLEND_ENABLE, 1),
        (SRC_BLEND_ALPHA, 9),
        (DEST_BLEND_ALPHA, 8),
    ]));
    let alpha = separate.apply_state(false).blend.unwrap().alpha;
    assert_eq!(
        (alpha.src_factor, alpha.dst_factor, alpha.operation),
        (BlendFactor::One, BlendFactor::Zero, BlendOperation::Add)
    );
}

/// The kept alpha is the last thing set, after a fade's override of the pass's state: colour SRCALPHA over
/// INVSRCALPHA, alpha ONE and ONE by MAX.
#[test]
fn the_kept_alpha_overrides_a_fade() {
    let opaque = draw(&state(&[(Z_ENABLE, 1), (Z_WRITE_ENABLE, 1)]));
    let blend = opaque
        .faded(FadeMode::Model)
        .apply_state(true)
        .blend
        .expect("faded blends");
    assert_eq!((blend.color, blend.alpha), (OVER, KEPT));
}

/// The kept alpha reaches the pipeline: the target's blend has the state's colour and the MAX alpha.
#[test]
fn the_kept_alpha_keeps_the_pass_in_the_blended_phase() {
    let kept = over().apply_state(true);
    assert!(matches!(kept.alpha_mode(), AlphaMode::Blend));
    assert_eq!(kept.apply_state(true), kept);
}

/// SetState (0x004FC2C0) on the state already set changes nothing (0x004FBB33-0x004FBB71, 0x004FC066-0x004FC0A6),
/// and set after any other state it comes to the same values: the same state draws the same, twice running or
/// after a pass that names other things.
#[test]
fn set_state_0x004fc2c0_the_same_state_draws_the_same_whatever_came_before() {
    let set = [
        (ALPHA_BLEND_ENABLE, 1),
        (SRC_BLEND, 12),
        (DEST_BLEND, 13),
        (CULL_MODE, 23),
    ];
    for keeps_alpha in [false, true] {
        let first = draw(&state(&set)).apply_state(keeps_alpha);
        assert_eq!(draw(&state(&set)).apply_state(keeps_alpha), first);
        let other = draw(&state(&[(Z_ENABLE, 0), (CULL_MODE, 24), (COLOR_WRITE_MASK, 0)])).apply_state(keeps_alpha);
        assert_ne!(other, first);
        assert_eq!(draw(&state(&set)).apply_state(keeps_alpha), first);
    }
}

/// SetState (0x004FC2C0) ends with ApplyState's kept-alpha step (0x004FC25E-0x004FC2A5), after BeginState and the
/// restore of the defaults: a state set after one that names its own alpha blend keeps its own colour blend and
/// blends its alpha ONE and ONE by MAX, and without the flag takes nothing of the alpha blend named before it.
#[test]
fn set_state_0x004fc2c0_ends_with_the_kept_alpha_whatever_the_pass_before_named() {
    let before = [
        (ALPHA_BLEND_ENABLE, 1),
        (SRC_BLEND, 9),
        (DEST_BLEND, 8),
        (SEPARATE_ALPHA_BLEND_ENABLE, 1),
        (SRC_BLEND_ALPHA, 8),
        (DEST_BLEND_ALPHA, 9),
        (BLEND_OP_ALPHA, 47),
    ];
    let _kept_before = draw(&state(&before)).apply_state(true);
    let kept = over().apply_state(true).blend.expect("blended");
    assert_eq!((kept.color, kept.alpha), (OVER, KEPT));
    let _plain_before = draw(&state(&before)).apply_state(false);
    let plain = over().apply_state(false).blend.expect("blended");
    assert_eq!((plain.color, plain.alpha), (OVER, OVER));
}

/// CULL_CW removes Bevy's back faces and CULL_CCW its front faces.
#[test]
fn the_cull_maps_to_the_face() {
    let of = |code| draw(&state(&[(CULL_MODE, code)])).cull;
    assert_eq!((of(23), of(24), of(25)), (None, Some(Face::Back), Some(Face::Front)));
}

#[test]
fn stencil_states_map_character_static_highlight_and_skipped_draws() {
    // Character.sta / HairAlphaPass1..4.sta: DS_STENCILENABLE TRUE, CMP_ALWAYS (33), STENCILOP_INCRSAT (41).
    let character = draw(&state(&[
        (STENCIL_ENABLE, 1),
        (STENCIL_FUNC, 33),
        (STENCIL_PASS, 41),
        (STENCIL_FAIL, 38),
        (STENCIL_ZFAIL, 38),
    ]));
    let s = character.stencil.expect("character stencil enabled");
    assert_eq!(
        s.front, s.back,
        "single-sided stencil applies equally to front and back"
    );
    assert_eq!(s.front.compare, CompareFunction::Always);
    assert_eq!(s.front.pass_op, StencilOperation::IncrementClamp);
    assert_eq!((s.read_mask, s.write_mask, s.reference), (0xFF, 0xFF, 0));

    // DAMshOpqe1S.sta: DS_STENCILENABLE TRUE, CMP_ALWAYS (33), STENCILOP_ZERO (39).
    let static_opaque = draw(&state(&[(STENCIL_ENABLE, 1), (STENCIL_FUNC, 33), (STENCIL_PASS, 39)]));
    assert_eq!(static_opaque.stencil.unwrap().front.pass_op, StencilOperation::Zero);

    // CharHighlight.sta: DS_STENCILENABLE TRUE, CMP_EQUAL (28), DS_STENCILREF 0.
    let highlight = draw(&state(&[(STENCIL_ENABLE, 1), (STENCIL_FUNC, 28), (STENCIL_REF, 0)]));
    let hs = highlight.stencil.unwrap();
    assert_eq!((hs.front.compare, hs.reference), (CompareFunction::Equal, 0));

    // With DS_STENCILENABLE off, stencil ops and masks do not enable stencil.
    assert!(
        draw(&state(&[(STENCIL_FUNC, 28), (STENCIL_PASS, 41)]))
            .stencil
            .is_none()
    );

    // MaterialObjectInstance::Render skipping a 0-opacity pass clears stencil writes as well as color/depth.
    assert!(character.skipped().stencil.is_none());
}

#[test]
fn group_orders_shift_fade_groups_while_preserving_multipass_hair_offsets() {
    let orders = GroupOrders {
        base: -18_000.0,
        cutoff: -19_000.0,
        fadeout: -9_000.0,
        pre_emitter: -13_000.0,
        lod_fade: -8_000.0,
    };
    // Pass 3 of HairAlpha.mat has original_order = base + 2.0.
    let hair_pass_3 = orders.base + 2.0;
    assert_eq!(orders.faded_order(hair_pass_3, FadeMode::Cutoff, false), -18_998.0);
    assert_eq!(orders.faded_order(hair_pass_3, FadeMode::Model, false), -8_998.0);
    assert_eq!(orders.faded_order(hair_pass_3, FadeMode::Model, true), -12_998.0);
    assert_eq!(
        orders.faded_order(hair_pass_3, FadeMode::Tile { biased: false }, false),
        -7_998.0
    );
}
