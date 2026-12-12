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

#[test]
fn sun_shafts_shader_validates_for_single_and_msaa_depth() {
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

    let shafts = Shader::from_wesl(
        include_str!("shaders/dao_sun_shafts.wesl"),
        "embedded://paragon_engine/render/shaders/dao_sun_shafts.wesl",
    );
    let shafts_id = shaders.add(shafts.clone()).id();
    cache.set_shader(shafts_id, shafts);

    for msaa in [false, true] {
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
fn light_halos_shader_validates_for_single_and_msaa_depth() {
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

    let halos = Shader::from_wesl(
        include_str!("shaders/dao_light_halos.wesl"),
        "embedded://paragon_engine/render/shaders/dao_light_halos.wesl",
    );
    let halos_id = shaders.add(halos.clone()).id();
    cache.set_shader(halos_id, halos);

    for msaa in [false, true] {
        let wgsl = cache
            .get(0, halos_id, &[ShaderDefVal::Bool("HALOS_MSAA".into(), msaa)])
            .unwrap();
        validate_and_lower(&format!("dao_light_halos.wesl (msaa={msaa})"), &wgsl);
        let module = naga::front::wgsl::parse_str(&wgsl).unwrap();
        let entries: Vec<_> = module.entry_points.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(entries, vec!["light_halos", "light_halos_upsample"]);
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
            r#"fn sun_shadow_taps(p: vec3<f32>, fast: bool) -> f32 { return 1.0; }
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
fn vfx_universal_soft_particles_validates_enabled_and_disabled() {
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
        let wgsl = cache.get(0, vfx_id, &defs).unwrap();
        validate_and_lower_with_msl(
            &format!("dao_vfx.wesl (prepass={depth_prepass}, msaa={multisampled}, disabled={disabled})"),
            &wgsl,
            msl::Options {
                lang_version: (2, 1),
                ..Default::default()
            },
        );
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
        r#"import paragon_engine::render::shaders::dao_shadow::{sun_shadow, sun_shadow_taps, sun_shadow_to_light, point_light_shadow};
@fragment
fn fragment(@location(0) p: vec3<f32>) -> @location(0) vec4<f32> {
    let to_light = sun_shadow_to_light();
    let pt = point_light_shadow(p, vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 2.0, 3.0));
    return vec4<f32>(sun_shadow(p), sun_shadow_taps(p, true), to_light.x, pt);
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
            "dao_tree_foliage_a2c",
            dao_tree,
            vec![
                ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                ShaderDefVal::Bool("FOLIAGE_A2C".into(), true),
            ],
        ),
        (
            "dao_tree_foliage_a2c_prepass",
            dao_tree,
            vec![
                ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                ShaderDefVal::Bool("PREPASS_PIPELINE".into(), true),
                ShaderDefVal::Bool("FOLIAGE_A2C_PREPASS".into(), true),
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
