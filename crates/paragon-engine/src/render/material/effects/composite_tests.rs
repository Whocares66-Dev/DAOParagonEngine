use super::AUTHORED_FORMAT;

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
