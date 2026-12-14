//! GPU-free reference for the two DAO blend equations and portrait MAX alpha.
//! Round every attachment write, including both copies of the encoded scene.
use super::AUTHORED_FORMAT;
use crate::render::enhancements::BloomMode;
use crate::render::frame_space::{WORKING_GAMMA, srgb_to_linear_rgb};
use bevy::math::{Vec3, Vec4};
use bevy::render::render_resource::BlendFactor::{self, One, OneMinusSrcAlpha};
use half::f16;

#[test]
fn authored_format_supports_blending_and_msaa_without_optional_features() {
    use bevy::render::render_resource::{
        TextureFormat, TextureFormatFeatureFlags as Flags, TextureUsages, WgpuFeatures,
    };

    assert_eq!(AUTHORED_FORMAT, TextureFormat::Rgba16Float);
    let features = AUTHORED_FORMAT.guaranteed_format_features(WgpuFeatures::empty());
    assert!(
        features
            .allowed_usages
            .contains(TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING)
    );
    assert!(
        features
            .flags
            .contains(Flags::BLENDABLE | Flags::FILTERABLE | Flags::MULTISAMPLE_X4 | Flags::MULTISAMPLE_RESOLVE)
    );
}

fn fp16(x: f32) -> f32 {
    f16::from_f32(x).to_f32()
}

fn authored(linear: Vec3) -> Vec3 {
    linear.max(Vec3::ZERO).powf(WORKING_GAMMA.recip())
}

fn shoulder(colour: Vec3, reference: Vec3) -> Vec3 {
    let knee = reference.max(Vec3::ONE);
    let room = (Vec3::splat(2.) - knee).max(Vec3::splat(1. / 4096.));
    let excess = (colour - knee).max(Vec3::ZERO);
    colour.min(knee) + room * excess / (room * room + excess * excess).sqrt()
}

fn composite(scene: Vec4, layers: &[(Vec3, f32, BlendFactor)]) -> Vec4 {
    let scene = scene.map(fp16);
    let reference = authored(scene.truncate()).extend(scene.w.clamp(0., 1.)).map(fp16);
    let mut dst = reference;
    for &(src, alpha, factor) in layers {
        let finite = src.extend(alpha).map(|v| if v.is_finite() { v } else { 0. });
        let rgb = finite.truncate().clamp(Vec3::ZERO, Vec3::splat(128.));
        let a = finite.w.clamp(0., 1.);
        let keep = match factor {
            One => 1.,
            OneMinusSrcAlpha => 1. - a,
            _ => panic!("unexpected DAO blend"),
        };
        dst = (rgb * a + dst.truncate() * keep).extend(a.max(dst.w)).map(fp16);
    }
    if dst == reference {
        return scene;
    }
    let max = Vec3::splat(f16::MAX.to_f32());
    let rgb = shoulder(dst.truncate().clamp(Vec3::ZERO, max), reference.truncate());
    srgb_to_linear_rgb(rgb).min(max).extend(dst.w.clamp(0., 1.)).map(fp16)
}

#[test]
fn cleansing_aura_shield_and_smoke_match_dx9_in_authored_space() {
    let ground = |v| srgb_to_linear_rgb(Vec3::splat(v / 255.)).extend(1.);
    let show = |rgba: Vec4| authored(rgba.truncate()) * 255.;
    let tint = Vec3::new(76., 127., 255.) / 255.;
    for (background, mask, expected) in [
        (10., 118., [27., 40., 73.]),
        (180., 118., [153., 166., 199.]),
        (10., 22., [13., 16., 23.]),
        (180., 22., [175., 177., 184.]),
    ] {
        let plane = (tint, mask / 255. * 0.3, OneMinusSrcAlpha);
        let actual = show(composite(ground(background), &[plane; 2]));
        assert_eq!(actual.round(), Vec3::from_array(expected));
    }
    let shield = (Vec3::splat(74. / 255.), 0.13, One);
    for background in [0., 10., 180.] {
        let actual = show(composite(ground(background), &[shield]));
        assert!(actual.abs_diff_eq(Vec3::splat(background + 9.62), 0.1), "{actual}");
    }
    let smoke = (Vec3::ZERO, 0.5, OneMinusSrcAlpha);
    for (layers, expected) in [
        (&[smoke][..], 127.5),
        (&[smoke, shield], 127.5 + 9.62),
        // The bright intermediate now retains the shield's contribution through smoke.
        (&[shield, smoke], (255. + 9.62) * 0.5),
    ] {
        let actual = show(composite(Vec4::ONE, layers));
        assert!(actual.abs_diff_eq(Vec3::splat(expected), 0.15), "{actual}");
    }
    for i in 0..=255 {
        let c = Vec3::splat(i as f32 / 255.);
        assert_eq!(shoulder(c, Vec3::ZERO), c);
    }
}

#[test]
fn untouched_samples_skip_writeback_and_auras_attenuate_hdr_without_clipping() {
    let scene = Vec4::new(3., 16., 0.01234, 0.75);
    let tint = Vec3::new(0.3, 0.5, 1.);
    assert_eq!(composite(scene, &[]), scene.map(fp16));
    assert_eq!(composite(scene, &[(tint, 0., OneMinusSrcAlpha)]), scene.map(fp16));
    let actual = composite(scene, &[(tint, 0.1, OneMinusSrcAlpha)]);
    let expected = authored(scene.truncate()).lerp(tint, 0.1);
    assert!(authored(actual.truncate()).abs_diff_eq(expected, 0.003), "{actual}");
    assert!(actual.x > 1. && actual.y > 12.);
    assert_eq!(actual.w, scene.w);
}

#[test]
fn shoulder_joins_at_unit_slope_and_spell_cores_cross_highlights_threshold() {
    let threshold = BloomMode::Highlights.bevy_bloom().unwrap().prefilter.threshold;
    for knee in [1., 1.5] {
        let reference = Vec3::splat(knee);
        let step = 1. / 1024.;
        let slope = (shoulder(reference + step, reference) - reference) / step;
        assert!(slope.abs_diff_eq(Vec3::ONE, 0.001));
    }
    let scene = srgb_to_linear_rgb(Vec3::splat(0.8)).extend(1.);
    for (a, expected) in [(0.4, 1.48), (0.6, 2.), (0.8, 2.49)] {
        let core = composite(scene, &[(Vec3::ONE, a, One)]);
        assert!(core.x > threshold && (core.x - expected).abs() < 0.01, "{core}");
    }
}

#[test]
fn twenty_additive_layers_stay_bounded_even_across_separate_runs() {
    let layer = (Vec3::ONE, 0.4, One);
    let burst = composite(Vec4::ZERO, &[layer; 20]);
    assert!((burst.x - 4.54).abs() < 0.01, "{burst}");
    let mut split = Vec4::ZERO;
    for _ in 0..20 {
        split = composite(split, &[layer]);
    }
    assert!((4.5..4.6).contains(&split.x), "{split}");
    let sun = composite(Vec4::new(16., 3., 0., 0.), &[layer; 20]);
    assert!((sun.x - 16.).abs() < 0.03 && sun.y > 3. && sun.y < 4.6, "{sun}");
    assert_eq!(sun.z, burst.z);
}

#[test]
fn invalid_tints_and_opacity_cannot_invert_blends_or_overflow_portrait_alpha() {
    let scene = Vec4::splat(0.25);
    for factor in [One, OneMinusSrcAlpha] {
        for alpha in [-3., f32::NAN, f32::INFINITY] {
            assert_eq!(composite(scene, &[(Vec3::ONE, alpha, factor)]), scene);
        }
        let huge = composite(scene, &[(Vec3::splat(f32::MAX), 2., factor); 20]);
        assert!(huge.is_finite() && (4.5..4.6).contains(&huge.x));
        assert_eq!(huge.w, 1.);
    }
    let tint = Vec3::new(-2., f32::NAN, 1.5);
    let result = composite(scene, &[(tint, 3., OneMinusSrcAlpha)]);
    assert_eq!((result.x, result.y, result.w), (0., 0., 1.));
    assert!(result.z > 2.);
}
