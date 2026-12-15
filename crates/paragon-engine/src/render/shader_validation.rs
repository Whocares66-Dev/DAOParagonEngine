//! GPU-free syntax, registration and Vulkan/Metal translation checks for the shader inventory.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use naga::back::{msl, spv};
use naga::valid::{Capabilities, ValidationFlags, Validator};

fn files_with_extensions(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.expect("read directory entry").path();
        if path.is_dir() {
            files.extend(files_with_extensions(&path, extensions));
        } else if path
            .extension()
            .is_some_and(|ext| extensions.iter().any(|wanted| ext == *wanted))
        {
            files.push(path);
        }
    }
    files.sort();
    files
}

fn shaders() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/render/shaders");
    let files = files_with_extensions(&dir, &["wesl", "wgsl"]);
    assert!(!files.is_empty(), "no shaders found in {}", dir.display());
    files
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn validate_and_lower(name: &str, source: &str) {
    validate_and_lower_with_msl(name, source, msl::Options::default());
}

fn validate_and_lower_with_msl(name: &str, source: &str, msl_options: msl::Options) {
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|e| panic!("{name}: WGSL parsing failed:\n{}", e.emit_to_string(source)));
    let info = Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: Naga validation failed:\n{}", e.emit_to_string(source)));

    for entry in &module.entry_points {
        if entry.stage == naga::ShaderStage::Compute {
            assert!(
                entry.workgroup_size_overrides.is_none(),
                "{name}: {} has override-dependent workgroup dimensions; portability cannot be checked",
                entry.name
            );
            let dimensions = entry.workgroup_size;
            assert!(
                dimensions.iter().all(|&dimension| (1..=256).contains(&dimension))
                    && dimensions
                        .iter()
                        .map(|&dimension| u64::from(dimension))
                        .product::<u64>()
                        <= 256,
                "{name}: {} has non-portable workgroup dimensions {dimensions:?}",
                entry.name
            );
        }
    }

    let words = spv::write_vec(&module, &info, &spv::Options::default(), None)
        .unwrap_or_else(|e| panic!("{name}: Vulkan SPIR-V lowering failed: {e}"));
    assert_eq!(words.first(), Some(&0x0723_0203), "{name}: missing SPIR-V magic word");

    let (metal, translation) = msl::write_string(&module, &info, &msl_options, &msl::PipelineOptions::default())
        .unwrap_or_else(|e| panic!("{name}: Metal MSL lowering failed: {e}"));
    assert!(!metal.trim().is_empty(), "{name}: empty Metal MSL output");
    assert_eq!(
        translation.entry_point_names.len(),
        module.entry_points.len(),
        "{name}: missing MSL entry points"
    );
    for (entry, translated) in module.entry_points.iter().zip(translation.entry_point_names) {
        let translated =
            translated.unwrap_or_else(|e| panic!("{name}: Metal MSL entry point {} failed: {e:?}", entry.name));
        assert!(
            !translated.is_empty(),
            "{name}: empty MSL entry point name for {}",
            entry.name
        );
    }
}

#[test]
fn all_wgsl_compute_shaders_validate_and_lower_to_vulkan_spv_and_metal_msl() {
    for path in shaders()
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "wgsl"))
    {
        validate_and_lower(&path.display().to_string(), &read(&path));
    }
}

#[test]
fn minimal_compute_shader_validates_for_vulkan_and_metal() {
    validate_and_lower(
        "inline compute self-test",
        "@compute @workgroup_size(8, 8, 1) fn main() {}",
    );
}

#[test]
fn all_wesl_and_wgsl_files_parse_with_wgsl_parse() {
    for path in shaders() {
        wgsl_parse::parse_str(&read(&path))
            .unwrap_or_else(|e| panic!("{}: WESL/WGSL parsing failed: {e}", path.display()));
    }
}

#[test]
fn standalone_wesl_shaders_without_imports_validate_for_vulkan_and_metal() {
    for path in shaders()
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "wesl"))
    {
        let source = read(&path);
        let tokens = source_tokens(&source);
        if !tokens.contains(&"import") && !tokens.windows(2).any(|pair| pair == ["@", "if"]) {
            validate_and_lower(&path.display().to_string(), &source);
        }
    }
}

/// Just the lexical tokens needed to find macro calls/directives. Skip nested comments and keep
/// quoted strings (including Rust raw strings) whole so examples in comments or strings cannot
/// masquerade as registrations. Both Rust and WESL use these comment forms.
fn source_tokens(source: &str) -> Vec<&str> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
        } else if bytes[i..].starts_with(b"//") {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if bytes[i..].starts_with(b"/*") {
            i += 2;
            let mut depth = 1;
            while i < bytes.len() && depth > 0 {
                if bytes[i..].starts_with(b"/*") {
                    depth += 1;
                    i += 2;
                } else if bytes[i..].starts_with(b"*/") {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
        } else {
            let start = i;
            // A Rust character literal can contain a quote or slash; lifetimes have no closing
            // apostrophe here and should instead remain ordinary tokens.
            if bytes[i] == b'\'' {
                let mut end = i + 1;
                if bytes.get(end) == Some(&b'\\') {
                    end += 1;
                }
                if let Some(character) = source[end..].chars().next() {
                    end += character.len_utf8();
                    if bytes.get(end) == Some(&b'\'') {
                        i = end + 1;
                        tokens.push(&source[start..i]);
                        continue;
                    }
                }
            }
            let mut quote = i;
            if bytes[i] == b'r' {
                quote += 1;
                while quote < bytes.len() && bytes[quote] == b'#' {
                    quote += 1;
                }
            }
            if quote < bytes.len() && bytes[quote] == b'"' {
                let raw = quote != start;
                let hashes = if raw { quote - start - 1 } else { 0 };
                i = quote + 1;
                while i < bytes.len() {
                    if !raw && bytes[i] == b'\\' {
                        i = (i + 2).min(bytes.len());
                    } else if bytes[i] == b'"'
                        && bytes
                            .get(i + 1..i + 1 + hashes)
                            .is_some_and(|end| end.iter().all(|&b| b == b'#'))
                    {
                        i += 1 + hashes;
                        break;
                    } else {
                        i += 1;
                    }
                }
            } else if bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' {
                i += 1;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
            } else {
                i += source[i..].chars().next().expect("character").len_utf8();
            }
            tokens.push(&source[start..i]);
        }
    }
    tokens
}

#[test]
fn all_shader_files_are_embedded_in_paragon() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut embedded = BTreeSet::new();
    for path in files_with_extensions(&src, &["rs"]) {
        let dir = path.parent().expect("source parent directory");
        let source = read(&path);
        let tokens = source_tokens(&source);
        for (i, window) in tokens.windows(3).enumerate() {
            if window == ["embedded_asset", "!", "("] {
                // embedded_asset!(app, "relative/path.wgsl"), resolved relative to the calling source file.
                if let Some(&literal) = tokens.get(i + 5)
                    && tokens.get(i + 4) == Some(&",")
                    && let Some(asset) = literal.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
                    && let Ok(resolved) = dir.join(asset).canonicalize()
                {
                    embedded.insert(resolved);
                }
            }
        }
    }
    let missing: Vec<_> = shaders()
        .into_iter()
        .filter(|path| !path.canonicalize().is_ok_and(|resolved| embedded.contains(&resolved)))
        .collect();
    assert!(
        missing.is_empty(),
        "shader files without an embedded_asset! registration: {missing:#?}"
    );
}

#[cfg(feature = "gui")]
#[test]
fn scaleform_transfers_validate_for_vulkan_and_metal() {
    // The blit vertex entry uses instance_index, unavailable in Naga's default MSL 1.0.
    validate_and_lower_with_msl(
        "Scaleform sRGB blits",
        crate::ui::gui::frame::SRGB_BLIT_SHADER,
        msl::Options {
            lang_version: (2, 1),
            ..msl::Options::default()
        },
    );
}

#[test]
fn fullscreen_transfers_validate_for_single_and_msaa_samples() {
    use bevy::asset::Assets;
    use bevy::shader::{Shader, ShaderCache, ShaderCacheSource, ShaderDefVal};

    let mut cache = ShaderCache::new((), |_, source, _| match source {
        ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
        _ => panic!("expected WGSL"),
    });
    let mut shaders = Assets::<Shader>::default();
    let fullscreen = Shader::from_wesl(
        r#"struct FullscreenVertexOutput {
            @builtin(position) position: vec4<f32>,
            @location(0) uv: vec2<f32>,
        };"#,
        "embedded://bevy_core_pipeline/fullscreen_vertex_shader.wesl",
    );
    cache.set_shader(shaders.add(fullscreen.clone()).id(), fullscreen);

    let library = Shader::from_wesl(
        include_str!("shaders/dao_common.wesl"),
        "embedded://paragon_engine/render/shaders/dao_common.wesl",
    );
    cache.set_shader(shaders.add(library.clone()).id(), library);
    let gamma = Shader::from_wesl(
        include_str!("shaders/dao_display_gamma.wesl"),
        "embedded://paragon_engine/render/shaders/dao_display_gamma.wesl",
    );
    let gamma_id = shaders.add(gamma.clone()).id();
    cache.set_shader(gamma_id, gamma);
    validate_and_lower("dao_display_gamma.wesl", &cache.get(0, gamma_id, &[]).unwrap());

    let transfer = Shader::from_wesl(
        include_str!("shaders/dao_vfx_composite.wesl"),
        "embedded://paragon_engine/render/shaders/dao_vfx_composite.wesl",
    );
    let transfer_id = shaders.add(transfer.clone()).id();
    cache.set_shader(transfer_id, transfer);

    let shafts = Shader::from_wesl(
        include_str!("shaders/dao_sun_shafts.wesl"),
        "embedded://paragon_engine/render/shaders/dao_sun_shafts.wesl",
    );
    let shafts_id = shaders.add(shafts.clone()).id();
    cache.set_shader(shafts_id, shafts);

    for msaa in [false, true] {
        let transfer = cache
            .get(0, transfer_id, &[ShaderDefVal::Bool("VFX_MSAA".into(), msaa)])
            .unwrap();
        validate_and_lower("dao_vfx_composite.wesl", &transfer);
        let wgsl = cache
            .get(0, shafts_id, &[ShaderDefVal::Bool("SUN_SHAFTS_MSAA".into(), msaa)])
            .unwrap();
        validate_and_lower(&format!("dao_sun_shafts.wesl (SUN_SHAFTS_MSAA={msaa})"), &wgsl);
        let module = naga::front::wgsl::parse_str(&wgsl).unwrap();
        let entries: Vec<_> = module.entry_points.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(entries, vec!["sun_shafts_march", "sun_shafts_composite"]);
    }
}

#[test]
fn water_and_flowing_water_ssr_shaders_link_and_validate() {
    use bevy::asset::Assets;
    use bevy::shader::{Shader, ShaderCache, ShaderCacheSource, ShaderDefVal};

    let mut cache = ShaderCache::new((), |_, source, _| match source {
        ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
        _ => panic!("expected WGSL"),
    });
    let mut shaders = Assets::<Shader>::default();
    for (path, source) in [
        (
            "embedded://bevy_pbr/render/forward_io.wesl",
            r#"struct VertexOutput {
                @builtin(position) position: vec4<f32>,
                @location(0) world_position: vec4<f32>,
                @location(1) world_normal: vec3<f32>,
                @location(2) uv: vec2<f32>,
                @location(4) world_tangent: vec4<f32>,
                @location(5) color: vec4<f32>,
            };"#,
        ),
        (
            "embedded://bevy_pbr/render/mesh_view_bindings.wesl",
            r#"struct View {
                clip_from_view: mat4x4<f32>,
                view_from_clip: mat4x4<f32>,
                view_from_world: mat4x4<f32>,
                world_position: vec3<f32>,
                viewport: vec4<f32>,
            };
            struct Globals { time: f32, delta_time: f32, frame_count: u32 };
            @group(0) @binding(0) var<uniform> view: View;
            @group(0) @binding(11) var<uniform> globals: Globals;
            @if(MULTISAMPLED && DEPTH_PREPASS)
            @group(0) @binding(18) var depth_prepass_texture: texture_depth_multisampled_2d;
            @if(!MULTISAMPLED && DEPTH_PREPASS)
            @group(0) @binding(18) var depth_prepass_texture: texture_depth_2d;"#,
        ),
        (
            "embedded://bevy_pbr/prepass/utils.wesl",
            r#"import bevy_pbr::render::mesh_view_bindings as view_bindings;
            @if(DEPTH_PREPASS)
            fn prepass_depth(frag_coord: vec4<f32>, sample_index: u32) -> f32 {
                @if(MULTISAMPLED)
                return textureLoad(view_bindings::depth_prepass_texture, vec2<i32>(frag_coord.xy), i32(sample_index));
                @else
                return textureLoad(view_bindings::depth_prepass_texture, vec2<i32>(frag_coord.xy), 0);
            }"#,
        ),
        (
            "embedded://bevy_pbr/render/view_transformations.wesl",
            r#"import bevy_pbr::render::mesh_view_bindings as view_bindings;
            fn depth_ndc_to_view_z(ndc_depth: f32) -> f32 {
                return -view_bindings::view.clip_from_view[3][2] / ndc_depth;
            }"#,
        ),
        (
            "embedded://paragon_engine/render/shaders/dao_common.wesl",
            include_str!("shaders/dao_common.wesl"),
        ),
        (
            "embedded://paragon_engine/render/shaders/dao_shadow.wesl",
            r#"fn sun_shadow_biased_fallback(p: vec3<f32>, g: vec3<f32>, l: vec3<f32>, f: f32) -> f32 { return f; }
               fn sun_shadow_biased(p: vec3<f32>, g: vec3<f32>, l: vec3<f32>) -> f32 { return 1.0; }
               fn sun_shadow_taps(p: vec3<f32>, fast: bool) -> f32 { return 1.0; }
               fn sun_shadow_foliage(p: vec3<f32>) -> f32 { return 1.0; }
               fn sun_shadow_to_light() -> vec3<f32> { return vec3<f32>(0.0, 1.0, 0.0); }
               fn point_light_shadow(p: vec3<f32>, g: vec3<f32>, lp: vec3<f32>) -> f32 { return 1.0; }"#,
        ),
        (
            "embedded://paragon_engine/render/shaders/dao_ssr.wesl",
            include_str!("shaders/dao_ssr.wesl"),
        ),
    ] {
        let shader = Shader::from_wesl(source, path);
        cache.set_shader(shaders.add(shader.clone()).id(), shader);
    }

    for (name, path, source) in [
        (
            "dao_water.wesl",
            "embedded://paragon_engine/render/shaders/dao_water.wesl",
            include_str!("shaders/dao_water.wesl"),
        ),
        (
            "dao_flowing_water.wesl",
            "embedded://paragon_engine/render/shaders/dao_flowing_water.wesl",
            include_str!("shaders/dao_flowing_water.wesl"),
        ),
    ] {
        let shader = Shader::from_wesl(source, path);
        let id = shaders.add(shader.clone()).id();
        cache.set_shader(id, shader);
        for (depth_prepass, multisampled, vertex_colors) in
            [(false, false, false), (true, false, false), (true, true, true)]
        {
            let mut defs = vec![
                ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                ShaderDefVal::Bool("DEPTH_PREPASS".into(), depth_prepass),
                ShaderDefVal::Bool("MULTISAMPLED".into(), multisampled),
            ];
            if vertex_colors {
                defs.push(ShaderDefVal::Bool("VERTEX_COLORS".into(), true));
            }
            let wgsl = cache.get(0, id, &defs).unwrap();
            assert_eq!(wgsl.contains("depth_prepass_texture"), depth_prepass);
            validate_and_lower(
                &format!("{name} (prepass={depth_prepass}, msaa={multisampled}, vc={vertex_colors})"),
                &wgsl,
            );
        }
    }
}

#[test]
fn vfx_meshes_and_soft_particles_validate_in_both_colour_spaces() {
    use crate::render::material::effects::VFX_AUTHORED;
    use bevy::asset::Assets;
    use bevy::shader::{Shader, ShaderCache, ShaderCacheSource, ShaderDefVal};

    let mut cache = ShaderCache::new((), |_, source, _| match source {
        ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
        _ => panic!("expected WGSL"),
    });
    let mut shaders = Assets::<Shader>::default();
    for (path, source) in [
        (
            "embedded://bevy_pbr/render/mesh_view_bindings.wesl",
            r#"struct View {
                clip_from_view: mat4x4<f32>,
                view_from_clip: mat4x4<f32>,
                world_position: vec3<f32>,
            };
            @group(0) @binding(0) var<uniform> view: View;
            @if(MULTISAMPLED && DEPTH_PREPASS)
            @group(0) @binding(18) var depth_prepass_texture: texture_depth_multisampled_2d;
            @if(!MULTISAMPLED && DEPTH_PREPASS)
            @group(0) @binding(18) var depth_prepass_texture: texture_depth_2d;"#,
        ),
        (
            "embedded://bevy_pbr/render/mesh_functions.wesl",
            r#"fn get_world_from_local(instance_index: u32) -> mat4x4<f32> {
                return mat4x4<f32>();
            }
            fn mesh_position_local_to_clip(world_from_local: mat4x4<f32>, vertex_position: vec4<f32>) -> vec4<f32> {
                return world_from_local * vertex_position;
            }
            fn mesh_normal_local_to_world(normal: vec3<f32>, instance_index: u32) -> vec3<f32> {
                return normal;
            }"#,
        ),
        (
            "embedded://bevy_pbr/prepass/utils.wesl",
            r#"import bevy_pbr::render::mesh_view_bindings as view_bindings;
            @if(DEPTH_PREPASS)
            fn prepass_depth(frag_coord: vec4<f32>, sample_index: u32) -> f32 {
                @if(MULTISAMPLED)
                return textureLoad(view_bindings::depth_prepass_texture, vec2<i32>(frag_coord.xy), i32(sample_index));
                @else
                return textureLoad(view_bindings::depth_prepass_texture, vec2<i32>(frag_coord.xy), 0);
            }"#,
        ),
        (
            "embedded://bevy_pbr/render/view_transformations.wesl",
            r#"import bevy_pbr::render::mesh_view_bindings as view_bindings;
            fn depth_ndc_to_view_z(ndc_depth: f32) -> f32 {
                return -view_bindings::view.clip_from_view[3][2] / ndc_depth;
            }"#,
        ),
        (
            "embedded://paragon_engine/render/shaders/dao_common.wesl",
            include_str!("shaders/dao_common.wesl"),
        ),
    ] {
        let shader = Shader::from_wesl(source, path);
        cache.set_shader(shaders.add(shader.clone()).id(), shader);
    }

    let vfx = Shader::from_wesl(
        include_str!("shaders/dao_vfx.wesl"),
        "embedded://paragon_engine/render/shaders/dao_vfx.wesl",
    );
    let vfx_id = shaders.add(vfx.clone()).id();
    cache.set_shader(vfx_id, vfx);

    let mesh = Shader::from_wesl(
        include_str!("shaders/dao_vfx_mesh.wesl"),
        "embedded://paragon_engine/render/shaders/dao_vfx_mesh.wesl",
    );
    let mesh_id = shaders.add(mesh.clone()).id();
    cache.set_shader(mesh_id, mesh);
    let msl_options = || msl::Options {
        lang_version: (2, 1),
        ..Default::default()
    };
    for (authored, depth_prepass, multisampled, disabled) in [
        (false, false, false, false),
        (true, false, false, false),
        (true, true, false, false),
        (true, true, true, false),
        (true, true, false, true),
    ] {
        let mut defs = vec![
            ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
            ShaderDefVal::Bool(VFX_AUTHORED.into(), authored),
            ShaderDefVal::Bool("DEPTH_PREPASS".into(), depth_prepass),
            ShaderDefVal::Bool("MULTISAMPLED".into(), multisampled),
        ];
        if disabled {
            defs.push(ShaderDefVal::Bool("DISABLE_UNIVERSAL_SOFT_PARTICLES".into(), true));
        }
        let wgsl = cache.get(0, mesh_id, &defs).unwrap();
        validate_and_lower_with_msl(
            &format!(
                "dao_vfx_mesh.wesl (authored={authored}, depth_prepass={depth_prepass}, msaa={multisampled}, disabled={disabled})"
            ),
            &wgsl,
            msl_options(),
        );
    }

    for (depth_prepass, multisampled, disabled) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (true, false, true),
        (true, true, true),
    ] {
        let mut defs = vec![
            ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
            ShaderDefVal::Bool("DEPTH_PREPASS".into(), depth_prepass),
            ShaderDefVal::Bool("MULTISAMPLED".into(), multisampled),
        ];
        if disabled {
            defs.push(ShaderDefVal::Bool("DISABLE_UNIVERSAL_SOFT_PARTICLES".into(), true));
        }
        for authored in [false, true] {
            defs.push(ShaderDefVal::Bool(VFX_AUTHORED.into(), authored));
            let wgsl = cache.get(0, vfx_id, &defs).unwrap();
            validate_and_lower_with_msl(
                &format!(
                    "dao_vfx.wesl (prepass={depth_prepass}, msaa={multisampled}, disabled={disabled}, authored={authored})"
                ),
                &wgsl,
                msl_options(),
            );
            defs.pop();
        }
    }
}

#[test]
fn unified_shadow_shaders_link_and_lower_to_vulkan_and_metal() {
    use bevy::asset::Assets;
    use bevy::shader::{Shader, ShaderCache, ShaderCacheSource, ShaderDefVal};

    let mut cache = ShaderCache::new((), |_, source, _| match source {
        ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
        _ => panic!("expected WGSL"),
    });
    let mut shaders = Assets::<Shader>::default();
    let mut register = |source: &'static str, path: &'static str| {
        let shader = Shader::from_wesl(source, path);
        let id = shaders.add(shader.clone()).id();
        cache.set_shader(id, shader);
        id
    };

    register(
        r#"struct View {
    clip_from_world: mat4x4<f32>,
    world_from_view: mat4x4<f32>,
    view_from_world: mat4x4<f32>,
    world_position: vec3<f32>,
    viewport: vec4<f32>,
};"#,
        "embedded://bevy_render/view.wesl",
    );
    register(
        "struct Globals { time: f32, delta_time: f32, frame_count: u32 };",
        "embedded://bevy_render/globals.wesl",
    );
    register(
        r#"import bevy_render::{view::View, globals::Globals};
struct DirectionalCascade {
    clip_from_world: mat4x4<f32>,
    texel_size: f32,
    far_bound: f32,
};
struct DirectionalLight {
    cascades: array<DirectionalCascade, 4>,
    direction_to_light: vec3<f32>,
    flags: u32,
    num_cascades: u32,
    cascades_overlap_proportion: f32,
    depth_texture_base_index: u32,
};
struct ClusteredLight {
    light_custom_data: vec4<f32>,
    color_inverse_square_range: vec4<f32>,
    position_radius: vec4<f32>,
    flags: u32,
    shadow_depth_bias: f32,
    shadow_normal_bias: f32,
    spot_light_tan_angle: f32,
    soft_shadow_size: f32,
    shadow_map_near_z: f32,
    decal_index: u32,
    range: f32,
};
struct ClusteredLights {
    data: array<ClusteredLight>,
};
struct Lights {
    directional_lights: array<DirectionalLight, 1>,
    n_directional_lights: u32,
};
@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> lights: Lights;
@group(0) @binding(2) var point_shadow_textures: texture_depth_cube_array;
@group(0) @binding(3) var point_shadow_textures_comparison_sampler: sampler_comparison;
@group(0) @binding(5) var directional_shadow_textures: texture_depth_2d_array;
@group(0) @binding(6) var directional_shadow_textures_comparison_sampler: sampler_comparison;
@group(0) @binding(8) var<storage> clustered_lights: ClusteredLights;
@group(0) @binding(11) var<uniform> globals: Globals;"#,
        "embedded://bevy_pbr/render/mesh_view_bindings.wesl",
    );
    register(
        r#"struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv_b: vec2<f32>,
    @location(4) world_tangent: vec4<f32>,
    @location(6) @interpolate(flat) instance_index: u32,
};"#,
        "embedded://bevy_pbr/render/forward_io.wesl",
    );
    register(
        r#"struct FragmentOutput {
    @location(0) normal: vec4<f32>,
    @builtin(frag_depth) frag_depth: f32,
};"#,
        "embedded://bevy_pbr/prepass/io.wesl",
    );
    register(
        r#"fn get_tag(instance: u32) -> u32 { return instance; }
fn get_world_from_local(_instance: u32) -> mat4x4<f32> { return mat4x4<f32>(); }
fn mesh_normal_local_to_world(n: vec3<f32>, _instance: u32) -> vec3<f32> { return n; }
fn mesh_tangent_local_to_world(_m: mat4x4<f32>, t: vec4<f32>, _instance: u32) -> vec4<f32> { return t; }"#,
        "embedded://bevy_pbr/render/mesh_functions.wesl",
    );
    register(
        include_str!("shaders/dao_common.wesl"),
        "embedded://paragon_engine/render/shaders/dao_common.wesl",
    );
    register(
        include_str!("shaders/dao_shadow.wesl"),
        "embedded://paragon_engine/render/shaders/dao_shadow.wesl",
    );

    let shadow_caller = register(
        r#"import paragon_engine::render::shaders::dao_shadow::{sun_shadow, sun_shadow_biased, sun_shadow_biased_fallback, sun_shadow_taps, sun_shadow_to_light, point_light_shadow};
@fragment
fn fragment(@location(0) p: vec3<f32>) -> @location(0) vec4<f32> {
    let to_light = sun_shadow_to_light();
    let pt = point_light_shadow(p, vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 2.0, 3.0));
    let b = sun_shadow_biased(p, vec3<f32>(0.0, 1.0, 0.0), to_light) * sun_shadow_biased_fallback(p, vec3<f32>(0.0, 1.0, 0.0), to_light, 0.5);
    return vec4<f32>(sun_shadow(p) * b, sun_shadow_taps(p, true), to_light.x, pt);
}"#,
        "shaders/unified_shadow_caller.wesl",
    );
    let dao_static = register(
        include_str!("shaders/dao_static.wesl"),
        "embedded://paragon_engine/render/shaders/dao_static.wesl",
    );
    let dao_terrain = register(
        include_str!("shaders/dao_terrain.wesl"),
        "embedded://paragon_engine/render/shaders/dao_terrain.wesl",
    );
    let dao_tree = register(
        include_str!("shaders/dao_tree.wesl"),
        "embedded://paragon_engine/render/shaders/dao_tree.wesl",
    );
    let dao_character = register(
        include_str!("shaders/dao_character.wesl"),
        "embedded://paragon_engine/render/shaders/dao_character.wesl",
    );

    let base_defs = vec![
        ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
        ShaderDefVal::Bool("AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3".into(), true),
    ];
    for (name, id, defs) in [
        ("dao_shadow_caller", shadow_caller, base_defs.clone()),
        ("dao_static", dao_static, base_defs.clone()),
        (
            "dao_static_no_discard",
            dao_static,
            vec![
                ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                ShaderDefVal::Bool("NO_DISCARD".into(), true),
            ],
        ),
        ("dao_terrain", dao_terrain, base_defs.clone()),
        ("dao_character", dao_character, base_defs.clone()),
        (
            "dao_character_no_discard",
            dao_character,
            vec![
                ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                ShaderDefVal::Bool("NO_DISCARD".into(), true),
            ],
        ),
        ("dao_tree", dao_tree, base_defs),
        (
            "dao_tree_prepass_alpha_tested",
            dao_tree,
            vec![
                ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                ShaderDefVal::Bool("PREPASS_ALPHA_TESTED".into(), true),
            ],
        ),
        (
            "dao_tree_leaf_mesh",
            dao_tree,
            vec![
                ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                ShaderDefVal::Bool("LEAF_MESH".into(), true),
            ],
        ),
        (
            "dao_tree_shadow_prepass",
            dao_tree,
            vec![
                ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                ShaderDefVal::Bool("PREPASS_PIPELINE".into(), true),
            ],
        ),
        (
            "dao_tree_shadow_prepass_leaf_mesh",
            dao_tree,
            vec![
                ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                ShaderDefVal::Bool("PREPASS_PIPELINE".into(), true),
                ShaderDefVal::Bool("LEAF_MESH".into(), true),
            ],
        ),
    ] {
        let wgsl = cache.get(0, id, &defs).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        if name.ends_with("_no_discard") || name == "dao_tree_prepass_alpha_tested" {
            assert!(
                !wgsl.contains("discard;"),
                "{name} must not emit discard instructions so hardware Early-Z / TBDR HSR stays enabled"
            );
        }
        validate_and_lower_with_msl(
            name,
            &wgsl,
            msl::Options {
                lang_version: (2, 1),
                ..msl::Options::default()
            },
        );
    }
}

#[test]
fn dao_terrain_samples_all_atlas_layers_with_explicit_gradients() {
    let source = include_str!("shaders/dao_terrain.wesl");
    assert!(
        !source.contains("textureSample(palette_texture"),
        "wrapped terrain palette atlas lookups must use textureSampleGrad to avoid fract() mip-seam grid lines"
    );
    assert!(
        !source.contains("textureSample(normal_texture"),
        "wrapped terrain normal atlas lookups must use textureSampleGrad to avoid fract() mip-seam grid lines"
    );
    assert!(
        !source.contains(", gx, gx)"),
        "terrain normal atlas gradient must pass (gx, gy), not (gx, gx)"
    );
}

// Let Naga evaluate the actual shader expressions with constant fixture inputs.
// This keeps the numerical regressions runnable on builders without a graphics adapter.
fn shader_section<'a>(shader: &'a str, start: &str, end: &str) -> &'a str {
    let from = shader.find(start).unwrap();
    shader[from..].split_once(end).unwrap().0
}

fn check_constants(source: &str) {
    let wgsl = source.replace("let ", "const ");
    naga::front::wgsl::parse_str(&wgsl).unwrap_or_else(|e| panic!("{}", e.emit_to_string(&wgsl)));
}

#[test]
fn vfx_shoulder_preserves_ldr_and_attenuated_highlights_and_bounds_stacks() {
    let shader = include_str!("shaders/dao_vfx_composite.wesl");
    let shoulder = shader_section(shader, "let knee =", "\n}").replace("return ", "let result = ");
    check_constants(&format!(
        "
        const reference = vec3f(0.1, 2.5, 0.0);
        const colour = vec3f(0.75, 2.125, 8.0);
        {shoulder}
        const_assert result.x == colour.x;
        const_assert result.y == colour.y;
        const_assert abs(result.z - 1.98995) < 0.00001;
        "
    ));
}

fn pillarboxed_view() -> (
    bevy::render::render_resource::Extent3d,
    bevy::math::UVec4,
    bevy::math::Mat4,
) {
    use bevy::camera::CameraProjection;
    use bevy::prelude::*;
    let size = bevy::render::render_resource::Extent3d {
        width: 2560,
        height: 1080,
        ..default()
    };
    let viewport = UVec4::new(320, 0, 1920, 1080);
    let clip = PerspectiveProjection {
        fov: std::f32::consts::FRAC_PI_2,
        aspect_ratio: 16.0 / 9.0,
        ..default()
    }
    .get_clip_from_view();
    (size, viewport, clip)
}

fn wgsl_vec4(v: bevy::math::Vec4) -> String {
    format!("vec4f({:?}, {:?}, {:?}, {:?})", v.x, v.y, v.z, v.w)
}

#[test]
fn gtao_reconstructs_viewport_local_positions() {
    use super::gtao::{gtao_quality, gtao_uniform_with_lights};
    use bevy::prelude::*;
    let (size, viewport, clip) = pillarboxed_view();
    let u = gtao_uniform_with_lights(
        clip,
        Mat4::IDENTITY,
        None,
        &[],
        default(),
        gtao_quality(super::enhancements::AoMode::Medium).unwrap(),
        size,
        viewport,
    );
    let shader = include_str!("shaders/dao_gtao.wesl");
    let view_fn = shader_section(shader, "fn view_point_from_uv(", "\n}")
        .split_once("return ")
        .unwrap()
        .1
        .trim_end_matches(';');
    let reconstruct = shader_section(shader, "let target_uv = (vec2<f32>(clamped)", "\n}").replace(
        "return view_point_from_uv(uv, depth);",
        &format!("let point = {view_fn};"),
    );
    let contact = shader_section(shader, "let sample_uv =", "if (sample_uv");
    let lookup = shader_section(shader, "let target_uv = u.viewport.xy + sample_uv", "let mip_size")
        .replace("let target_uv =", "let scene_z =");
    check_constants(
        &format!(
            "
        const viewport = {};
        const lens_proj = {};
        const lens_x = lens_proj.x;
        const lens_y = lens_proj.y;
        const ao_size = vec2i(2560,1080);
        const clamped = vec2i(1760,540);
        const depth = 1.0f;
        {reconstruct}
        const_assert abs(point.x - (480.5 / 1920.0) * lens_x) < 0.00001;
        const sample_pos = vec3f(0.25 * lens_x, 0, 1);
        {contact}
        {lookup}
        const_assert abs(scene_z.x * 2560.0 - 1760.0) < 0.001;
    ",
            wgsl_vec4(u.viewport),
            wgsl_vec4(u.lens_proj)
        )
        .replace("u.", ""),
    );
}

#[test]
fn sun_shafts_project_into_pillarboxed_viewport() {
    use super::sun_shafts::sun_shafts_uniform;
    use bevy::prelude::*;
    let (size, viewport, clip) = pillarboxed_view();
    let to_sun = Vec3::new(0.5 / clip.x_axis.x, 0.0, -1.0);
    let u = sun_shafts_uniform(
        GlobalTransform::IDENTITY,
        clip,
        None,
        Some((crate::coords::to_game(-to_sun), Vec3::ONE)),
        super::enhancements::SunShaftsMode::Subtle,
        size,
        viewport,
    )
    .unwrap();
    let shader = include_str!("shaders/dao_sun_shafts.wesl");
    let march = shader_section(shader, "let uv =", "let aspect");
    let delta = shader_section(shader, "let delta =", "let sun_dist");
    let composite = shader.split_once("fn sun_shafts_composite").unwrap().1;
    let uv = shader_section(composite, "let uv =", "let half_texel");
    let ray = shader_section(composite, "let view_dir =", "let cos_theta").replace("normalize(", "(");
    let inputs = format!(
        "
        const target_uv = vec2f(1760.0/2560.0,0.5);
        const viewport = {};
        const lens_proj = {};
        const sun_screen = {};
    ",
        wgsl_vec4(u.viewport),
        wgsl_vec4(u.lens_proj),
        wgsl_vec4(u.sun_screen)
    );
    for check in [
        format!("{march} {delta} const_assert abs(delta.x) < 0.00001;"),
        format!("{uv} {ray} const_assert abs(view_dir.x - {:?}) < 0.00001;", to_sun.x),
    ] {
        check_constants(
            &format!("{inputs} {check}")
                .replace("in.uv", "target_uv")
                .replace("u.", ""),
        );
    }
    assert!((u.sun_screen.z - 16.0 / 9.0).abs() < 1e-5);
}

#[test]
fn water_refraction_stays_inside_viewport() {
    let shader = include_str!("shaders/dao_ssr.wesl");
    // Cleared prepass depth leaves sample_uv at refr_uv, even for an outward ripple.
    let ripple = shader_section(shader, "let uv_offset = clamp(", "let refr_raw =");
    for (edge, direction) in [(320.5, -1.0), (2239.5, 1.0)] {
        check_constants(
            &format!(
                "
            const WATER_REFRACTION_MAX_UV = 0.018f;
            const viewport = vec4f(320, 0, 1920, 1080);
            const dims_f = vec2f(2560,1080);
            const frag_pos = vec4f({edge:?}, 540, 0, 1);
            const ripple_vs = vec2f({direction:?},0);
            const depth_scale = 1.0f;
            const dist_scale = 1.0f;
            {ripple}
            const_assert abs(refr_uv.x * dims_f.x - {edge:?}) < 0.001;
            const_assert abs(refr_px.x - {edge:?}) < 0.001;
        "
            )
            .replace("view.viewport", "viewport"),
        );
    }
}
