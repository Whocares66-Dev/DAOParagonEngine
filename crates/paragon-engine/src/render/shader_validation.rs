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

    let (metal, translation) = msl::write_string(
        &module,
        &info,
        &msl::Options::default(),
        &msl::PipelineOptions::default(),
    )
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
