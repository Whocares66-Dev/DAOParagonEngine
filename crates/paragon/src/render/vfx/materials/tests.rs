use super::*;
use crate::render::vfx::asset::EffectLibrary;
use crate::world::level::pictures::decode_color_as_srgb;

/// Fixture: a tint an object is given.
const TINT: Vec4 = Vec4::new(0.25, 0.5, 0.75, 0.5);
/// Fixture: a material's own mml_vUserColorMultiplier.
const OWN: Vec4 = Vec4::new(2.0, 3.0, 4.0, 1.0);

#[test]
fn material_colour_uses_frame_space_and_preserves_alpha() {
    use crate::render::frame_space::{srgb_to_linear_rgb, vanilla_gamma_enabled};

    let authored = Vec4::new(-0.25, 0.5, 2.0, -0.0);
    let expected = if vanilla_gamma_enabled() {
        authored
    } else {
        srgb_to_linear_rgb(authored.truncate()).extend(authored.w)
    };
    assert_eq!(
        rgba_in_frame_space(authored).to_array().map(f32::to_bits),
        expected.to_array().map(f32::to_bits)
    );
}

#[test]
fn fog_updates_only_dirty_materials_when_the_uniform_changes() {
    use crate::render::render_path::{AreaLook, FogOverride};
    use crate::render::state::Draw;
    use bevy::asset::{AssetEvent, AssetPlugin};
    use bevy::ecs::message::Messages;

    type Events = Messages<AssetEvent<DaoVfx>>;
    let mut app = App::new();
    app.add_plugins(AssetPlugin::default())
        .init_asset::<DaoVfx>()
        .init_resource::<AreaLook>()
        .init_resource::<FogOverride>()
        .init_resource::<EffectLibrary>()
        .add_systems(Update, fog_to_materials);
    let handle = app.world_mut().resource_mut::<Assets<DaoVfx>>().add(DaoVfx {
        params: default(),
        decal: default(),
        volume: default(),
        state: Draw::opaque(),
    });
    let id = handle.id();
    app.world_mut()
        .resource_mut::<EffectLibrary>()
        .materials
        .insert("fog".into(), Some(VfxMaterial::Sprite(handle)));
    app.update();

    let mut events = app.world().resource::<Events>().get_cursor_current();
    app.world_mut().resource_mut::<AreaLook>().fog = Some((Vec3::ONE, 0.5, 0.25));
    app.update();
    assert_eq!(
        events
            .read(app.world().resource::<Events>())
            .copied()
            .collect::<Vec<_>>(),
        [AssetEvent::Modified { id }]
    );
    let material = app.world().resource::<Assets<DaoVfx>>().get(id).unwrap();
    assert_eq!(material.params.fog_colour, Vec3::ONE.extend(0.25));
    assert_eq!(material.params.misc.x, 0.75);

    app.world_mut().resource_mut::<AreaLook>().sun = Some((Vec3::Y, Vec3::ONE));
    app.update();
    assert_eq!(events.read(app.world().resource::<Events>()).count(), 0);
}

#[test]
fn decal_and_distortion_can_sample_the_same_texture_in_different_spaces() {
    use bevy::render::render_resource::TextureFormat;

    let game = std::env::temp_dir().join(format!("paragon-vfx-texture-{}", std::process::id()));
    let folder = game.join("packages/core/override");
    std::fs::create_dir_all(&folder).unwrap();
    // A single BGR texel in a 24-bit DDS.
    let mut dds = [0u8; 131];
    dds[..4].copy_from_slice(b"DDS ");
    for (offset, value) in [(4, 124u32), (12, 1), (16, 1), (76, 32), (80, 64), (88, 24)] {
        dds[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    dds[128..].copy_from_slice(&[64, 96, 128]);
    std::fs::write(folder.join("vfx_test.dds"), dds).unwrap();
    let install = paragon_assets::Index::build(&game, None, None).unwrap();
    let mut library = EffectLibrary::default();
    let mut images = Assets::default();
    let linear = library.image(&install, &mut images, "vfx_test", false);
    let srgb = library.image(&install, &mut images, "vfx_test", true);
    assert_eq!(
        library
            .image(&install, &mut images, "vfx_test", decode_color_as_srgb())
            .as_ref(),
        if decode_color_as_srgb() {
            srgb.as_ref()
        } else {
            linear.as_ref()
        }
    );
    std::fs::remove_dir_all(&game).unwrap();
    let linear = images.get(&linear.expect("linear texture")).unwrap();
    let srgb = images.get(&srgb.expect("sRGB texture")).unwrap();
    assert_eq!(linear.texture_descriptor.format, TextureFormat::Rgba8Unorm);
    assert_eq!(srgb.texture_descriptor.format, TextureFormat::Rgba8UnormSrgb);
    assert_eq!(linear.data, srgb.data);
    assert_eq!(srgb.data.as_deref(), Some([128, 96, 64, 255].as_slice()));
}

/// SetVariationTint 0x00546700: a node whose blueprint answers UseVariationTint (0x005467CC) has the parameter set
/// to the tint, all four components (CALL 0x005467EA), in place of its material's own value.
#[test]
fn set_variation_tint_0x00546700_a_flagged_node_takes_the_tint_in_place_of_its_own() {
    assert_eq!(set_variation_tint(Some(TINT), true, Some(OWN)), Some(TINT));
}

/// SetVariationTint 0x00546700: a node whose blueprint does not answer UseVariationTint (JZ 0x005467D0) is not
/// written, so it keeps its material's own value.
#[test]
fn set_variation_tint_0x00546700_an_unflagged_node_keeps_its_own() {
    assert_eq!(set_variation_tint(Some(TINT), false, Some(OWN)), Some(OWN));
}

/// SetVariationTint 0x00546700 is called only with a tint (0x007EAA69, 0x007EAA7F): on an object given none, no
/// node is written, flagged or not.
#[test]
fn set_variation_tint_0x00546700_no_tint_writes_no_node() {
    assert_eq!(set_variation_tint(None, true, Some(OWN)), Some(OWN));
    assert_eq!(set_variation_tint(None, false, Some(OWN)), Some(OWN));
}

/// SetVariationTint 0x00546700: SetParameter adds the parameter where the material has none (0x004F3FAF), so a
/// flagged node with no value of its own still takes the tint; with nothing written there is no value.
#[test]
fn set_variation_tint_0x00546700_a_material_with_no_multiplier_of_its_own() {
    assert_eq!(set_variation_tint(Some(TINT), true, None), Some(TINT));
    assert_eq!(set_variation_tint(Some(TINT), false, None), None);
    assert_eq!(set_variation_tint(None, true, None), None);
}

/// SetVariationTint 0x00546700 writes the tint itself, not a product with the material's value: a tint of zero
/// leaves zero, and the material's value is no factor of it.
#[test]
fn set_variation_tint_0x00546700_the_tint_replaces_and_does_not_multiply() {
    assert_eq!(set_variation_tint(Some(Vec4::ZERO), true, Some(OWN)), Some(Vec4::ZERO));
    assert_ne!(set_variation_tint(Some(TINT), true, Some(OWN)), Some(TINT * OWN));
}
