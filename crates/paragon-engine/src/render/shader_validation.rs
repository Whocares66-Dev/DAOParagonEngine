//! GPU-free syntax, registration and Vulkan/Metal translation checks for the shader inventory.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use bevy::shader::ShaderDefVal;
use naga::back::{msl, spv};
use naga::valid::{Capabilities, ValidationFlags, Validator};

const FORWARD_IO: &str = r#"struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(4) tangent: vec4<f32>,
};
fn decompress_vertex(v: Vertex, _instance: u32) -> Vertex { return v; }
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv_b: vec2<f32>,
    @location(4) world_tangent: vec4<f32>,
    @location(5) color: vec4<f32>,
    @location(6) @interpolate(flat) instance_index: u32,
};"#;

/// The fields Paragon's shaders read of Bevy's `mesh_view_types.wesl` (the types of `mesh_view_bindings`' `lights`
/// and `clustered_lights`), under Bevy's own names.
const MESH_VIEW_TYPES: &str = r#"struct DirectionalCascade {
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
};"#;
const MESH_VIEW_TYPES_PATH: &str = "embedded://bevy_pbr/render/mesh_view_types.wesl";

const FULLSCREEN_POSTPROCESS_SHADERS: &[(&str, &str)] = &[
    ("dao_bink.wesl", include_str!("shaders/dao_bink.wesl")),
    ("dao_display_gamma.wesl", include_str!("shaders/dao_display_gamma.wesl")),
    ("dao_distance_blur.wesl", include_str!("shaders/dao_distance_blur.wesl")),
    ("dao_distortion.wesl", include_str!("shaders/dao_distortion.wesl")),
    (
        "dao_distortion_composite.wesl",
        include_str!("shaders/dao_distortion_composite.wesl"),
    ),
    ("dao_dof.wesl", include_str!("shaders/dao_dof.wesl")),
    ("dao_frame.wesl", include_str!("shaders/dao_frame.wesl")),
    ("dao_gtao.wesl", include_str!("shaders/dao_gtao.wesl")),
    ("dao_sun_glare.wesl", include_str!("shaders/dao_sun_glare.wesl")),
    ("dao_sun_shafts.wesl", include_str!("shaders/dao_sun_shafts.wesl")),
    ("dao_vfx_composite.wesl", include_str!("shaders/dao_vfx_composite.wesl")),
    ("dao_wearer_number.wesl", include_str!("shaders/dao_wearer_number.wesl")),
    (
        "dao_volumetric_fog.wesl",
        include_str!("shaders/dao_volumetric_fog.wesl"),
    ),
];

const ENVIRONMENT_SHADERS: &[(&str, &str)] = &[
    ("dao_clouds.wesl", include_str!("shaders/dao_clouds.wesl")),
    ("dao_flowing_water.wesl", include_str!("shaders/dao_flowing_water.wesl")),
    ("dao_lava.wesl", include_str!("shaders/dao_lava.wesl")),
    ("dao_sky.wesl", include_str!("shaders/dao_sky.wesl")),
    ("dao_vista.wesl", include_str!("shaders/dao_vista.wesl")),
    ("dao_water.wesl", include_str!("shaders/dao_water.wesl")),
];

const VFX_SHADERS: &[(&str, &str)] = &[
    ("dao_vfx.wesl", include_str!("shaders/dao_vfx.wesl")),
    ("dao_vfx_mesh.wesl", include_str!("shaders/dao_vfx_mesh.wesl")),
];

const WORLD_AND_CHARACTER_SHADERS: &[(&str, &str)] = &[
    ("dao_character.wesl", include_str!("shaders/dao_character.wesl")),
    (
        "dao_character_prepass.wesl",
        include_str!("shaders/dao_character_prepass.wesl"),
    ),
    ("dao_static.wesl", include_str!("shaders/dao_static.wesl")),
    (
        "dao_static_prepass.wesl",
        include_str!("shaders/dao_static_prepass.wesl"),
    ),
    ("dao_terrain.wesl", include_str!("shaders/dao_terrain.wesl")),
    ("dao_tree.wesl", include_str!("shaders/dao_tree.wesl")),
];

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

fn wgsl_compute_shaders() -> Vec<PathBuf> {
    shaders()
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "wgsl"))
        .collect()
}

fn standalone_wesl_shaders() -> Vec<PathBuf> {
    shaders()
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "wesl"))
        .filter(|path| {
            let source = read(path);
            let tokens = source_tokens(&source);
            !tokens.contains(&"import") && !tokens.windows(2).any(|pair| pair == ["@", "if"])
        })
        .collect()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub(super) fn bindless_caps() -> Capabilities {
    Capabilities::TEXTURE_AND_SAMPLER_BINDING_ARRAY
        | Capabilities::TEXTURE_AND_SAMPLER_BINDING_ARRAY_NON_UNIFORM_INDEXING
        | Capabilities::STORAGE_BUFFER_BINDING_ARRAY
        | Capabilities::STORAGE_BUFFER_BINDING_ARRAY_NON_UNIFORM_INDEXING
}

fn caps_for_defs(defs: &[ShaderDefVal]) -> Capabilities {
    let mut caps = Capabilities::empty();
    for def in defs {
        match def {
            ShaderDefVal::Bool(name, true) if name == "BINDLESS" => caps |= bindless_caps(),
            ShaderDefVal::Bool(name, true) if name == "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3" => {
                caps |= Capabilities::CUBE_ARRAY_TEXTURES;
            }
            _ => {}
        }
    }
    caps
}

pub(super) fn msl_2_1_options() -> msl::Options {
    msl::Options {
        lang_version: (2, 1),
        ..msl::Options::default()
    }
}

fn block_may_exit(block: &naga::Block) -> bool {
    block.iter().any(|stmt| match stmt {
        naga::Statement::Return { .. } | naga::Statement::Kill => true,
        naga::Statement::Block(b) => block_may_exit(b),
        naga::Statement::If { accept, reject, .. } => block_may_exit(accept) || block_may_exit(reject),
        naga::Statement::Switch { cases, .. } => cases.iter().any(|c| block_may_exit(&c.body)),
        naga::Statement::Loop { body, continuing, .. } => block_may_exit(body) || block_may_exit(continuing),
        _ => false,
    })
}

fn visit_stmts(block: &naga::Block, mut in_branch: bool, f: &mut impl FnMut(&naga::Statement, bool)) {
    for stmt in block {
        f(stmt, in_branch);
        match stmt {
            naga::Statement::Block(inner) => visit_stmts(inner, in_branch, f),
            naga::Statement::If { accept, reject, .. } => {
                visit_stmts(accept, true, f);
                visit_stmts(reject, true, f);
                if block_may_exit(accept) || block_may_exit(reject) {
                    in_branch = true;
                }
            }
            naga::Statement::Switch { cases, .. } => {
                for case in cases {
                    visit_stmts(&case.body, true, f);
                    if block_may_exit(&case.body) {
                        in_branch = true;
                    }
                }
            }
            naga::Statement::Loop { body, continuing, .. } => {
                visit_stmts(body, in_branch, f);
                visit_stmts(continuing, in_branch, f);
            }
            _ => {}
        }
    }
}

fn check_no_binding_array_call_args(name: &str, module: &naga::Module, func_name: &str, func: &naga::Function) {
    visit_stmts(&func.body, false, &mut |stmt, _| {
        if let naga::Statement::Call { arguments, .. } = stmt {
            for &arg in arguments {
                if let naga::Expression::Access { base, .. } | naga::Expression::AccessIndex { base, .. } =
                    func.expressions[arg]
                    && let naga::Expression::GlobalVariable(global) = func.expressions[base]
                    && matches!(
                        module.types[module.global_variables[global].ty].inner,
                        naga::TypeInner::BindingArray { .. }
                    )
                {
                    panic!(
                        "{name}: function {func_name:?} passes a binding_array element into a helper call; \
                         sample bindless textures/samplers directly to avoid Naga SPIR-V OpFunctionCall mismatch"
                    );
                }
            }
        }
    });
}

fn validate_and_lower(name: &str, source: &str) -> LinkedModule {
    validate_and_lower_with_caps(name, source, Capabilities::empty(), msl::Options::default())
}

fn validate_and_lower_with_msl(name: &str, source: &str, msl_options: msl::Options) -> LinkedModule {
    validate_and_lower_with_caps(name, source, Capabilities::empty(), msl_options)
}

pub(super) fn validate_and_lower_with_caps(
    name: &str,
    source: &str,
    caps: Capabilities,
    msl_options: msl::Options,
) -> LinkedModule {
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|e| panic!("{name}: WGSL parsing failed:\n{}", e.emit_to_string(source)));
    let info = Validator::new(ValidationFlags::all(), caps)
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

    // Reject Naga's SPIR-V `OpFunctionCall` bug where passing a runtime-indexed `binding_array`
    // handle into a user-defined function emits mismatched parameter types
    // (`VUID-VkShaderModuleCreateInfo-pCode-08737`).
    for (_, func) in module.functions.iter() {
        check_no_binding_array_call_args(name, &module, func.name.as_deref().unwrap_or("<anon>"), func);
    }
    for entry in &module.entry_points {
        check_no_binding_array_call_args(name, &module, &entry.name, &entry.function);
    }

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
    LinkedModule { module, info }
}

/// Strip `wesl::EscapeMangler`'s module-path prefix to recover the original WGSL item name.
fn unmangle_wesl_item(name: &str) -> &str {
    const PREFIXES: &[&str] = &[
        "_1paragon_engine_",
        "_1bevy_pbr_",
        "_1bevy_render_",
        "_2bevy_core_pipeline_",
        "package_",
    ];
    if !PREFIXES.iter().any(|p| name.starts_with(p)) {
        return name;
    }
    let bytes = name.as_bytes();
    let mut i = 0;
    let mut last = name;
    while i < bytes.len() {
        let mut underscores = 0usize;
        if bytes[i] == b'_' {
            i += 1;
            let digits_start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                underscores = underscores * 10 + usize::from(bytes[i] - b'0');
                i += 1;
            }
            if i == digits_start {
                return name;
            }
        }
        let comp_start = i;
        while i < bytes.len() {
            if bytes[i] == b'_' {
                if underscores == 0 {
                    break;
                }
                underscores -= 1;
            }
            i += 1;
        }
        last = &name[comp_start..i];
        if i < bytes.len() && bytes[i] == b'_' {
            i += 1;
        }
    }
    last
}

/// Validated Naga IR module + type info with compact structural & call-graph queries.
pub(super) struct LinkedModule {
    pub(super) module: naga::Module,
    pub(super) info: naga::valid::ModuleInfo,
}

impl LinkedModule {
    pub(super) fn from_wgsl(name: &str, source: &str, caps: Capabilities) -> Self {
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("{name}: WGSL parse failed:\n{}", e.emit_to_string(source)));
        let info = Validator::new(ValidationFlags::all(), caps)
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name}: Naga validation failed:\n{}", e.emit_to_string(source)));
        Self { module, info }
    }

    pub(super) fn func(&self, name: &str) -> (&naga::Function, &naga::valid::FunctionInfo) {
        if let Some((idx, entry)) = self
            .module
            .entry_points
            .iter()
            .enumerate()
            .find(|(_, ep)| unmangle_wesl_item(&ep.name) == name)
        {
            return (&entry.function, self.info.get_entry_point(idx));
        }
        if let Some((handle, func)) = self
            .module
            .functions
            .iter()
            .find(|(_, f)| f.name.as_deref().map(unmangle_wesl_item) == Some(name))
        {
            return (func, &self.info[handle]);
        }
        panic!("function {name:?} not found in linked Naga module");
    }

    pub(super) fn call_list(&self, caller: &str) -> Vec<&str> {
        let (func, _) = self.func(caller);
        let mut out = Vec::new();
        visit_stmts(&func.body, false, &mut |stmt, _| {
            if let naga::Statement::Call { function, .. } = stmt
                && let Some(name) = self.module.functions[*function].name.as_deref()
            {
                out.push(unmangle_wesl_item(name));
            }
        });
        out
    }

    pub(super) fn calls(&self, caller: &str, callee: &str) -> bool {
        self.call_list(caller).contains(&callee)
    }

    pub(super) fn call_count(&self, caller: &str, callee: &str) -> usize {
        self.call_list(caller).into_iter().filter(|&c| c == callee).count()
    }

    pub(super) fn calls_conditionally(&self, caller: &str, callee: &str) -> bool {
        let (func, _) = self.func(caller);
        let mut found = false;
        visit_stmts(&func.body, false, &mut |stmt, in_branch| {
            if in_branch
                && let naga::Statement::Call { function, .. } = stmt
                && self.module.functions[*function].name.as_deref().map(unmangle_wesl_item) == Some(callee)
            {
                found = true;
            }
        });
        found
    }

    pub(super) fn calls_anywhere(&self, target: &str) -> bool {
        let mut found = false;
        for func in self
            .module
            .entry_points
            .iter()
            .map(|ep| &ep.function)
            .chain(self.module.functions.iter().map(|(_, f)| f))
        {
            visit_stmts(&func.body, false, &mut |stmt, _| {
                if let naga::Statement::Call { function, .. } = stmt
                    && self.module.functions[*function].name.as_deref().map(unmangle_wesl_item) == Some(target)
                {
                    found = true;
                }
            });
        }
        found
    }

    pub(super) fn has_kill(&self) -> bool {
        let mut found = false;
        for func in self
            .module
            .entry_points
            .iter()
            .map(|ep| &ep.function)
            .chain(self.module.functions.iter().map(|(_, f)| f))
        {
            visit_stmts(&func.body, false, &mut |stmt, _| {
                if matches!(stmt, naga::Statement::Kill) {
                    found = true;
                }
            });
        }
        found
    }

    fn expr_has_pow(func: &naga::Function) -> bool {
        func.expressions.iter().any(|(_, e)| {
            matches!(
                e,
                naga::Expression::Math {
                    fun: naga::MathFunction::Pow,
                    ..
                }
            )
        })
    }

    pub(super) fn has_pow(&self, name: &str) -> bool {
        Self::expr_has_pow(self.func(name).0)
    }

    pub(super) fn reachable_has_pow(&self, name: &str) -> bool {
        let mut visited = BTreeSet::new();
        let mut stack = vec![self.func(name).0];
        while let Some(func) = stack.pop() {
            if Self::expr_has_pow(func) {
                return true;
            }
            visit_stmts(&func.body, false, &mut |stmt, _| {
                if let naga::Statement::Call { function, .. } = stmt
                    && visited.insert(function.index())
                {
                    stack.push(&self.module.functions[*function]);
                }
            });
        }
        false
    }

    fn global_name(
        &self,
        exprs: &naga::Arena<naga::Expression>,
        mut h: naga::Handle<naga::Expression>,
    ) -> Option<&str> {
        loop {
            match exprs[h] {
                naga::Expression::GlobalVariable(gv) => {
                    return self.module.global_variables[gv].name.as_deref().map(unmangle_wesl_item);
                }
                naga::Expression::Load { pointer } => h = pointer,
                naga::Expression::Access { base, .. } | naga::Expression::AccessIndex { base, .. } => h = base,
                _ => return None,
            }
        }
    }

    pub(super) fn sample_count(
        &self,
        func_name: &str,
        global: Option<&str>,
        pred: impl Fn(&naga::SampleLevel, bool) -> bool,
    ) -> usize {
        let (func, _) = self.func(func_name);
        func.expressions
            .iter()
            .filter(|(_, expr)| {
                matches!(
                    expr,
                    naga::Expression::ImageSample { image, level, depth_ref, .. }
                        if global.is_none_or(|g| self.global_name(&func.expressions, *image) == Some(g))
                            && pred(level, depth_ref.is_some())
                )
            })
            .count()
    }

    /// Whether every texture sample in `func_name` adds the view's `mip_bias`.
    pub(super) fn samples_at_view_mip(&self, func_name: &str) -> bool {
        use naga::Expression as E;
        let exprs = &self.func(func_name).0.expressions;
        let is_view_mip = |h: naga::Handle<E>| {
            let E::Load { pointer } = exprs[h] else { return false };
            let E::AccessIndex { base, index } = exprs[pointer] else {
                return false;
            };
            let E::GlobalVariable(gv) = exprs[base] else {
                return false;
            };
            let naga::TypeInner::Struct { members, .. } = &self.module.types[self.module.global_variables[gv].ty].inner
            else {
                return false;
            };
            self.global_name(exprs, base) == Some("view") && members[index as usize].name.as_deref() == Some("mip_bias")
        };
        exprs.iter().all(|(_, e)| match e {
            E::ImageSample {
                level: naga::SampleLevel::Bias(bias),
                ..
            } => match exprs[*bias] {
                E::Binary { left, right, .. } => is_view_mip(left) || is_view_mip(right),
                _ => is_view_mip(*bias),
            },
            E::ImageSample { .. } => false,
            _ => true,
        })
    }

    pub(super) fn has_num_samples(&self, func_name: &str, global: &str) -> bool {
        let (func, _) = self.func(func_name);
        func.expressions.iter().any(|(_, expr)| {
            matches!(
                expr,
                naga::Expression::ImageQuery { image, query: naga::ImageQuery::NumSamples }
                    if self.global_name(&func.expressions, *image) == Some(global)
            )
        })
    }

    pub(super) fn uses_global(&self, func_name: &str, global: &str) -> bool {
        let (func, _) = self.func(func_name);
        func.expressions.iter().any(|(_, expr)| {
            matches!(
                expr,
                naga::Expression::GlobalVariable(gv)
                    if self.module.global_variables[*gv].name.as_deref().map(unmangle_wesl_item) == Some(global)
            )
        })
    }

    pub(super) fn reads_field(&self, func_name: &str, struct_name: &str, field: &str, comp: Option<u32>) -> bool {
        let (func, info) = self.func(func_name);
        let exprs = &func.expressions;
        let unwrap_load = |mut h: naga::Handle<naga::Expression>| {
            while let naga::Expression::Load { pointer } = exprs[h] {
                h = pointer;
            }
            h
        };
        for (fh, expr) in exprs.iter() {
            let naga::Expression::AccessIndex { base, index } = *expr else {
                continue;
            };
            let ty_handle = match info[base].ty.inner_with(&self.module.types) {
                naga::TypeInner::Pointer { base, .. } => *base,
                _ => match info[base].ty.handle() {
                    Some(h) => h,
                    None => continue,
                },
            };
            let ty = &self.module.types[ty_handle];
            if ty.name.as_deref().map(unmangle_wesl_item) != Some(struct_name) {
                continue;
            }
            let naga::TypeInner::Struct { members, .. } = &ty.inner else {
                continue;
            };
            if members.get(index as usize).and_then(|m| m.name.as_deref()) != Some(field) {
                continue;
            }
            let Some(c) = comp else {
                return true;
            };
            if exprs.iter().any(|(_, outer)| match *outer {
                naga::Expression::AccessIndex { base: b, index: idx } => idx == c && unwrap_load(b) == fh,
                naga::Expression::Swizzle {
                    size,
                    vector: b,
                    pattern,
                } => unwrap_load(b) == fh && pattern[..size as usize].iter().any(|p| *p as u32 == c),
                _ => false,
            }) {
                return true;
            }
        }
        false
    }

    pub(super) fn has_ro_storage(&self, group: u32, binding: u32) -> bool {
        self.module.global_variables.iter().any(|(_, var)| {
            var.binding == Some(naga::ResourceBinding { group, binding })
                && var.space
                    == naga::AddressSpace::Storage {
                        access: naga::StorageAccess::LOAD,
                    }
        })
    }

    pub(super) fn has_binding(&self, group: u32, binding: u32) -> bool {
        self.module
            .global_variables
            .iter()
            .any(|(_, var)| var.binding == Some(naga::ResourceBinding { group, binding }))
    }
}

/// Shared Bevy/WESL shader linking harness registering all Bevy stub modules and Paragon's
/// library shaders (`dao_common.wesl`, `dao_shadow.wesl`, `dao_ssr.wesl`, `dao_wearers.wesl`) once.
pub(super) struct LinkedShaderCache {
    cache: bevy::shader::ShaderCache<String, ()>,
    shaders: bevy::asset::Assets<bevy::shader::Shader>,
}

impl LinkedShaderCache {
    const LIBRARIES: &[(&str, &str)] = &[
        ("dao_common.wesl", include_str!("shaders/dao_common.wesl")),
        ("dao_shadow.wesl", include_str!("shaders/dao_shadow.wesl")),
        ("dao_ssr.wesl", include_str!("shaders/dao_ssr.wesl")),
        ("dao_wearers.wesl", include_str!("shaders/dao_wearers.wesl")),
    ];

    pub(super) fn new() -> Self {
        use bevy::asset::Assets;
        use bevy::shader::{Shader, ShaderCache, ShaderCacheSource};

        let cache = ShaderCache::new((), |_, source, _| match source {
            ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
            _ => panic!("expected WGSL"),
        });
        let mut this = Self {
            cache,
            shaders: Assets::<Shader>::default(),
        };
        for (path, source) in [
            (
                "embedded://bevy_core_pipeline/fullscreen_vertex_shader.wesl",
                r#"struct FullscreenVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};"#,
            ),
            (
                "embedded://bevy_render/view.wesl",
                r#"struct View {
    clip_from_world: mat4x4<f32>,
    unjittered_clip_from_world: mat4x4<f32>,
    clip_from_view: mat4x4<f32>,
    view_from_clip: mat4x4<f32>,
    world_from_view: mat4x4<f32>,
    view_from_world: mat4x4<f32>,
    world_position: vec3<f32>,
    viewport: vec4<f32>,
    main_pass_viewport: vec4<f32>,
    mip_bias: f32,
};"#,
            ),
            (
                "embedded://bevy_render/globals.wesl",
                "struct Globals { time: f32, delta_time: f32, frame_count: u32 };",
            ),
            (
                "embedded://bevy_ui_render/ui_vertex_output.wesl",
                r#"struct UiVertexOutput {
    @location(0) uv: vec2<f32>,
    @location(1) border_widths: vec4<f32>,
    @location(2) border_radius_x: vec4<f32>,
    @location(3) border_radius_y: vec4<f32>,
    @location(4) @interpolate(flat) size: vec2<f32>,
    @builtin(position) position: vec4<f32>,
};"#,
            ),
            (
                "embedded://bevy_render/bindless.wesl",
                r#"enable wgpu_binding_array;
@group(3) @binding(1) var bindless_samplers_filtering: binding_array<sampler>;
@group(3) @binding(2) var bindless_textures_2d: binding_array<texture_2d<f32>>;
@group(3) @binding(3) var bindless_textures_3d: binding_array<texture_3d<f32>>;
@group(3) @binding(4) var bindless_textures_cube: binding_array<texture_cube<f32>>;"#,
            ),
            (
                "embedded://bevy_pbr/render/mesh_bindings.wesl",
                r#"struct Mesh {
    material_and_lightmap_bind_group_slot: u32,
};
@group(2) @binding(0) var<storage> mesh: array<Mesh>;"#,
            ),
            (MESH_VIEW_TYPES_PATH, MESH_VIEW_TYPES),
            (
                "embedded://bevy_pbr/render/mesh_view_bindings.wesl",
                r#"import bevy_render::{view::View, globals::Globals};
import bevy_pbr::render::mesh_view_types::{ClusteredLights, Lights};
@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> lights: Lights;
@group(0) @binding(2) var point_shadow_textures: texture_depth_cube_array;
@group(0) @binding(3) var point_shadow_textures_comparison_sampler: sampler_comparison;
@group(0) @binding(5) var directional_shadow_textures: texture_depth_2d_array;
@group(0) @binding(6) var directional_shadow_textures_comparison_sampler: sampler_comparison;
@group(0) @binding(8) var<storage> clustered_lights: ClusteredLights;
@group(0) @binding(11) var<uniform> globals: Globals;
@if(MULTISAMPLED && DEPTH_PREPASS)
@group(0) @binding(18) var depth_prepass_texture: texture_depth_multisampled_2d;
@if(!MULTISAMPLED && DEPTH_PREPASS)
@group(0) @binding(18) var depth_prepass_texture: texture_depth_2d;"#,
            ),
            ("embedded://bevy_pbr/render/forward_io.wesl", FORWARD_IO),
            (
                "embedded://bevy_pbr/prepass/bindings.wesl",
                r#"struct PreviousViewUniforms {
    view_from_world: mat4x4<f32>,
    clip_from_world: mat4x4<f32>,
    unjittered_clip_from_world: mat4x4<f32>,
    clip_from_view: mat4x4<f32>,
    world_from_clip: mat4x4<f32>,
    view_from_clip: mat4x4<f32>,
};
@group(0) @binding(2) var<uniform> previous_view_uniforms: PreviousViewUniforms;"#,
            ),
            (
                "embedded://bevy_pbr/prepass/io.wesl",
                r#"struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @if(VERTEX_UVS_A)
    @location(2) uv: vec2<f32>,
    @location(3) unclipped_depth: f32,
    @if(MOTION_VECTOR_PREPASS)
    @location(4) previous_world_position: vec4<f32>,
    @if(BINDLESS)
    @location(6) @interpolate(flat) instance_index: u32,
};
struct FragmentOutput {
    @location(0) normal: vec4<f32>,
    @if(MOTION_VECTOR_PREPASS)
    @location(1) motion_vector: vec2<f32>,
    @builtin(frag_depth) frag_depth: f32,
};"#,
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
fn perspective_camera_near() -> f32 {
    return view_bindings::view.clip_from_view[3][2];
}
fn depth_ndc_to_view_z(ndc_depth: f32) -> f32 {
@if(VIEW_PROJECTION_PERSPECTIVE)
    return -perspective_camera_near() / ndc_depth;
@elif(VIEW_PROJECTION_ORTHOGRAPHIC)
    return -(view_bindings::view.clip_from_view[3][2] - ndc_depth) / view_bindings::view.clip_from_view[2][2];
@else {
    let view_pos = view_bindings::view.view_from_clip * vec4(0.0, 0.0, ndc_depth, 1.0);
    return view_pos.z / view_pos.w;
}
}"#,
            ),
            (
                "embedded://bevy_pbr/render/mesh_functions.wesl",
                r#"fn get_tag(instance: u32) -> u32 { return instance; }
fn get_world_from_local(_instance: u32) -> mat4x4<f32> { return mat4x4<f32>(); }
fn get_previous_world_from_local(_instance: u32) -> mat4x4<f32> { return mat4x4<f32>(); }
fn mesh_position_local_to_clip(world_from_local: mat4x4<f32>, vertex_position: vec4<f32>) -> vec4<f32> {
    return world_from_local * vertex_position;
}
fn mesh_normal_local_to_world(n: vec3<f32>, _instance: u32) -> vec3<f32> { return n; }
fn mesh_tangent_local_to_world(_m: mat4x4<f32>, t: vec4<f32>, _instance: u32) -> vec4<f32> { return t; }"#,
            ),
        ] {
            this.register(source, path);
        }
        for &(name, source) in Self::LIBRARIES {
            this.register_shader(name, source);
        }
        this
    }

    pub(super) fn register(
        &mut self,
        source: &'static str,
        path: impl Into<String>,
    ) -> bevy::asset::AssetId<bevy::shader::Shader> {
        let shader = bevy::shader::Shader::from_wesl(source, path);
        let id = self.shaders.add(shader.clone()).id();
        self.cache.set_shader(id, shader);
        id
    }

    pub(super) fn register_shader(
        &mut self,
        file: &str,
        source: &'static str,
    ) -> bevy::asset::AssetId<bevy::shader::Shader> {
        self.register(source, format!("embedded://paragon_engine/render/shaders/{file}"))
    }

    pub(super) fn link(
        &mut self,
        id: bevy::asset::AssetId<bevy::shader::Shader>,
        defs: &[ShaderDefVal],
        label: &str,
    ) -> std::sync::Arc<String> {
        self.cache
            .get(0, id, defs)
            .unwrap_or_else(|e| panic!("{label}: WESL linking failed: {e:?}"))
    }

    pub(super) fn link_module(&mut self, file: &str, source: &'static str, defs: &[ShaderDefVal]) -> LinkedModule {
        let id = self.register_shader(file, source);
        let wgsl = self.link(id, defs, file);
        LinkedModule::from_wgsl(file, &wgsl, caps_for_defs(defs))
    }
}

pub(super) fn link_shader(file: &str, source: &'static str, defs: &[ShaderDefVal]) -> LinkedModule {
    LinkedShaderCache::new().link_module(file, source, defs)
}

pub(super) fn link_material_shader(file: &str, source: &'static str) -> LinkedModule {
    link_shader(file, source, &[ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3)])
}

#[test]
fn all_wgsl_compute_shaders_validate_and_lower_to_vulkan_spv_and_metal_msl() {
    for path in wgsl_compute_shaders() {
        validate_and_lower(&path.display().to_string(), &read(&path));
    }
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
    for path in standalone_wesl_shaders() {
        validate_and_lower(&path.display().to_string(), &read(&path));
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
            if window == ["embedded_asset", "!", "("]
                && let Some(&literal) = tokens.get(i + 5)
                && tokens.get(i + 4) == Some(&",")
                && let Some(asset) = literal.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
                && let Ok(resolved) = dir.join(asset).canonicalize()
            {
                embedded.insert(resolved);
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
    validate_and_lower_with_msl(
        "Scaleform sRGB blits",
        crate::ui::gui::frame::SRGB_BLIT_SHADER,
        msl_2_1_options(),
    );
    validate_and_lower_with_msl(
        "Save picture thumbnail downsample",
        crate::ui::picture::THUMBNAIL_BLIT_SHADER,
        msl_2_1_options(),
    );
}

#[test]
fn fullscreen_and_postprocess_shaders_validate_for_vulkan_and_metal() {
    let mut harness = LinkedShaderCache::new();
    for &(name, source) in FULLSCREEN_POSTPROCESS_SHADERS {
        let id = harness.register_shader(name, source);
        match name {
            "dao_bink.wesl" | "dao_display_gamma.wesl" | "dao_distortion_composite.wesl" => {
                validate_and_lower(name, &harness.link(id, &[], name));
            }
            "dao_frame.wesl" => {
                let m = validate_and_lower(name, &harness.link(id, &[], name));
                let shoulder = m
                    .module
                    .entry_points
                    .iter()
                    .position(|entry| entry.name == "highlight_shoulder")
                    .expect("highlight_shoulder entry point");
                for (handle, global) in m.module.global_variables.iter() {
                    assert_eq!(
                        !m.info.get_entry_point(shoulder)[handle].is_empty(),
                        matches!(
                            global.binding,
                            Some(naga::ResourceBinding {
                                group: 0,
                                binding: 0 | 4
                            })
                        )
                    );
                }
            }
            "dao_vfx_composite.wesl"
            | "dao_sun_shafts.wesl"
            | "dao_sun_glare.wesl"
            | "dao_distance_blur.wesl"
            | "dao_volumetric_fog.wesl"
            | "dao_dof.wesl"
            | "dao_gtao.wesl"
            | "dao_wearer_number.wesl" => {
                let flag = match name {
                    "dao_wearer_number.wesl" => "MULTISAMPLED",
                    "dao_vfx_composite.wesl" => "VFX_MSAA",
                    "dao_sun_shafts.wesl" => "SUN_SHAFTS_MSAA",
                    "dao_sun_glare.wesl" => "SUN_GLARE_MSAA",
                    "dao_distance_blur.wesl" => "DISTANCE_BLUR_MSAA",
                    "dao_volumetric_fog.wesl" => "VOLUMETRIC_FOG_MSAA",
                    "dao_dof.wesl" => "DAO_DOF_MSAA",
                    _ => "GTAO_MSAA",
                };
                let caps = if name == "dao_vfx_composite.wesl" {
                    Capabilities::MULTISAMPLED_SHADING
                } else {
                    Capabilities::empty()
                };
                for msaa in [false, true] {
                    let wgsl = harness.link(id, &[ShaderDefVal::Bool(flag.into(), msaa)], name);
                    let m = validate_and_lower_with_caps(
                        &format!("{name} ({flag}={msaa})"),
                        &wgsl,
                        caps,
                        msl::Options::default(),
                    );
                    if name == "dao_sun_shafts.wesl" {
                        let entries: Vec<_> = m.module.entry_points.iter().map(|e| e.name.as_str()).collect();
                        assert_eq!(entries, vec!["sun_shafts_march", "sun_shafts_composite"]);
                    } else if name == "dao_sun_glare.wesl" {
                        let entries: Vec<_> = m.module.entry_points.iter().map(|e| e.name.as_str()).collect();
                        assert_eq!(entries, vec!["sun_glare_visibility", "sun_glare_composite"]);
                    } else if name == "dao_gtao.wesl" {
                        assert_eq!(m.module.entry_points.len(), 6);
                    }
                }
            }
            "dao_distortion.wesl" => {
                for (label, defs) in [
                    ("dao_distortion.wesl (particle)", vec![]),
                    (
                        "dao_distortion.wesl (DISTORTION_GEOM)",
                        vec![ShaderDefVal::Bool("DISTORTION_GEOM".into(), true)],
                    ),
                    (
                        "dao_distortion.wesl (DISTORTION_VOLUME)",
                        vec![ShaderDefVal::Bool("DISTORTION_VOLUME".into(), true)],
                    ),
                ] {
                    validate_and_lower(label, &harness.link(id, &defs, label));
                }
            }
            other => panic!("unhandled shader in FULLSCREEN_POSTPROCESS_SHADERS: {other}"),
        }
    }
}

#[test]
fn environment_sky_and_water_shaders_link_and_validate() {
    let mut harness = LinkedShaderCache::new();
    let mat_group = ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3);

    for &(name, source) in ENVIRONMENT_SHADERS {
        let id = harness.register_shader(name, source);
        match name {
            "dao_sky.wesl" | "dao_clouds.wesl" | "dao_vista.wesl" | "dao_lava.wesl" => {
                let variants: &[&[ShaderDefVal]] = if name == "dao_lava.wesl" {
                    &[&[], &[ShaderDefVal::Bool("VERTEX_COLORS".into(), true)]]
                } else {
                    &[&[]]
                };
                for extra in variants {
                    let mut defs = vec![mat_group.clone()];
                    defs.extend(extra.iter().cloned());
                    let m = validate_and_lower_with_msl(name, &harness.link(id, &defs, name), msl_2_1_options());
                    assert!(!m.calls_anywhere("iec_linear_to_srgb"), "{name}");
                    assert_eq!(
                        m.module.entry_points.len(),
                        if name == "dao_clouds.wesl" { 2 } else { 1 }
                    );
                    if name == "dao_vista.wesl" {
                        assert!(m.has_ro_storage(3, 40));
                    }
                }
            }
            "dao_water.wesl" | "dao_flowing_water.wesl" => {
                for (depth_prepass, multisampled, vc) in
                    [(false, false, false), (true, false, false), (true, true, true)]
                {
                    let mut defs = vec![
                        mat_group.clone(),
                        ShaderDefVal::Bool("DEPTH_PREPASS".into(), depth_prepass),
                        ShaderDefVal::Bool("MULTISAMPLED".into(), multisampled),
                    ];
                    if vc {
                        defs.push(ShaderDefVal::Bool("VERTEX_COLORS".into(), true));
                    }
                    let label = format!("{name} (prepass={depth_prepass}, msaa={multisampled}, vc={vc})");
                    let m = validate_and_lower(&label, &harness.link(id, &defs, &label));
                    assert_eq!(m.has_binding(0, 18), depth_prepass, "{label}");
                    assert!(m.has_ro_storage(3, 40), "{label}");
                    assert_eq!(m.module.entry_points.len(), 1, "{label}");
                    assert!(!m.calls_anywhere("iec_linear_to_srgb"), "{label}");
                }
            }
            other => panic!("unhandled shader in ENVIRONMENT_SHADERS: {other}"),
        }
    }
}

#[test]
fn vfx_meshes_and_soft_particles_validate_in_both_colour_spaces() {
    use crate::render::material::effects::{VFX_AUTHORED, VFX_CHUNKY_DD};

    let mut harness = LinkedShaderCache::new();
    let mat_group = ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3);
    let check_vfx = |label: &str, m: &LinkedModule, authored: bool, allow_pow: bool| {
        assert_eq!(m.module.entry_points.len(), 2, "{label}");
        assert!(m.has_ro_storage(3, 40), "{label}");
        assert!(!m.calls_anywhere("iec_linear_to_srgb"), "{label}");
        assert!(m.calls("fragment", "fog_authored"), "{label}");
        if authored {
            assert!(!m.calls_anywhere("linear_to_srgb_extended"), "{label}");
            assert!(!m.calls_anywhere("srgb_to_linear_extended"), "{label}");
            if !allow_pow {
                assert!(!m.reachable_has_pow("fragment"), "{label}");
            }
        }
    };

    for &(name, source) in VFX_SHADERS {
        let id = harness.register_shader(name, source);
        match name {
            "dao_vfx_mesh.wesl" => {
                for ((authored, prepass, msaa, disabled, chunky_dd), worn) in [
                    (false, false, false, false, false),
                    (true, false, false, false, false),
                    (true, true, false, false, false),
                    (true, true, true, false, false),
                    (true, true, false, true, false),
                    (false, false, false, true, true),
                    (true, true, false, true, true),
                ]
                .into_iter()
                .flat_map(|case| [(case, false), (case, true)])
                {
                    let mut defs = vec![
                        mat_group.clone(),
                        ShaderDefVal::Bool(VFX_AUTHORED.into(), authored),
                        ShaderDefVal::Bool("DEPTH_PREPASS".into(), prepass),
                        ShaderDefVal::Bool("MULTISAMPLED".into(), msaa),
                        ShaderDefVal::Bool("WEARERS".into(), worn),
                    ];
                    if disabled {
                        defs.push(ShaderDefVal::Bool("DISABLE_UNIVERSAL_SOFT_PARTICLES".into(), true));
                    }
                    if chunky_dd {
                        defs.push(ShaderDefVal::Bool(VFX_CHUNKY_DD.into(), true));
                    }
                    let label = format!(
                        "{name} (auth={authored}, pre={prepass}, msaa={msaa}, dis={disabled}, dd={chunky_dd}, \
                         worn={worn})"
                    );
                    let m = validate_and_lower_with_msl(&label, &harness.link(id, &defs, &label), msl_2_1_options());
                    if chunky_dd {
                        assert!(m.has_ro_storage(3, 41), "{label}");
                    }
                    check_vfx(&label, &m, authored, chunky_dd);
                }
            }
            "dao_vfx.wesl" => {
                for ((prepass, msaa, disabled, persp, ortho), worn) in [
                    (false, false, false, true, false),
                    (true, false, false, true, false),
                    (true, true, false, true, false),
                    (true, false, false, false, true),
                    (true, false, true, false, false),
                    (true, true, true, false, false),
                ]
                .into_iter()
                .flat_map(|case| [(case, false), (case, true)])
                {
                    let mut defs = vec![
                        mat_group.clone(),
                        ShaderDefVal::Bool("DEPTH_PREPASS".into(), prepass),
                        ShaderDefVal::Bool("MULTISAMPLED".into(), msaa),
                        ShaderDefVal::Bool("WEARERS".into(), worn),
                    ];
                    if disabled {
                        defs.push(ShaderDefVal::Bool("DISABLE_UNIVERSAL_SOFT_PARTICLES".into(), true));
                    }
                    if persp {
                        defs.push(ShaderDefVal::Bool("VIEW_PROJECTION_PERSPECTIVE".into(), true));
                    }
                    if ortho {
                        defs.push(ShaderDefVal::Bool("VIEW_PROJECTION_ORTHOGRAPHIC".into(), true));
                    }
                    for authored in [false, true] {
                        defs.push(ShaderDefVal::Bool(VFX_AUTHORED.into(), authored));
                        let label = format!(
                            "{name} (pre={prepass}, msaa={msaa}, dis={disabled}, p={persp}, o={ortho}, \
                             auth={authored}, worn={worn})"
                        );
                        let m =
                            validate_and_lower_with_msl(&label, &harness.link(id, &defs, &label), msl_2_1_options());
                        assert_eq!(m.has_binding(0, 18), prepass, "{label}");
                        assert_eq!(m.has_binding(4, 1), worn && prepass, "{label}");
                        check_vfx(&label, &m, authored, false);
                        defs.pop();
                    }
                }
            }
            other => panic!("unhandled shader in VFX_SHADERS: {other}"),
        }
    }
}

#[test]
fn world_character_and_prepass_shaders_link_and_lower_to_vulkan_and_metal() {
    let mut harness = LinkedShaderCache::new();
    let shadow_caller = harness.register(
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

    let mat_group = ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3);
    let point_defs = [
        mat_group.clone(),
        ShaderDefVal::Bool("AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3".into(), true),
    ];
    validate_and_lower_with_caps(
        "dao_shadow_caller",
        &harness.link(shadow_caller, &point_defs, "dao_shadow_caller"),
        Capabilities::CUBE_ARRAY_TEXTURES,
        msl_2_1_options(),
    );

    for &(name, source) in WORLD_AND_CHARACTER_SHADERS {
        let id = harness.register_shader(name, source);
        match name {
            "dao_static.wesl" | "dao_character.wesl" => {
                let storage: &[u32] = if name == "dao_static.wesl" {
                    &[15, 16, 17, 18, 19]
                } else {
                    &[31, 32, 33]
                };
                for relief in [false, true] {
                    let defs = [
                        mat_group.clone(),
                        ShaderDefVal::Bool("ENHANCED_RELIEF".into(), relief),
                        ShaderDefVal::Bool("ALPHA_TO_COVERAGE".into(), relief),
                    ];
                    let label = format!("{name} (relief={relief})");
                    let m = validate_and_lower_with_msl(&label, &harness.link(id, &defs, &label), msl_2_1_options());
                    assert_eq!(m.module.entry_points.len(), 1, "{label}");
                    assert!(!m.calls_anywhere("iec_linear_to_srgb"), "{label}");
                    for &b in storage {
                        assert!(m.has_ro_storage(3, b), "{label}: missing ro storage (3, {b})");
                    }
                    let bdefs = [
                        mat_group.clone(),
                        ShaderDefVal::Bool("BINDLESS".into(), true),
                        ShaderDefVal::Bool("ENHANCED_RELIEF".into(), relief),
                        ShaderDefVal::Bool("ALPHA_TO_COVERAGE".into(), relief),
                        ShaderDefVal::Bool("VERTEX_UVS_A".into(), true),
                    ];
                    let blabel = format!("{name} (bindless, relief={relief})");
                    let bm = validate_and_lower_with_caps(
                        &blabel,
                        &harness.link(id, &bdefs, &blabel),
                        bindless_caps(),
                        msl_2_1_options(),
                    );
                    assert_eq!(bm.module.entry_points.len(), 1, "{blabel}");
                }
                for (pbr, height) in if name == "dao_static.wesl" {
                    vec![(false, false), (true, false), (false, true), (true, true)]
                } else {
                    vec![(false, false), (true, false)]
                } {
                    let mut pdefs = vec![mat_group.clone()];
                    if pbr {
                        pdefs.push(ShaderDefVal::Bool(crate::render::material::DAO_PBR.into(), true));
                    }
                    if height {
                        pdefs.push(ShaderDefVal::Bool(crate::render::material::DAO_HEIGHT.into(), true));
                    }
                    let plabel = format!("{name} (pbr={pbr}, height={height})");
                    let pm =
                        validate_and_lower_with_msl(&plabel, &harness.link(id, &pdefs, &plabel), msl_2_1_options());
                    assert_eq!(pm.module.entry_points.len(), 1, "{plabel}");
                    if !pbr {
                        assert!(!pm.calls_anywhere("pbr_specular"), "{plabel}");
                        assert!(!pm.calls_anywhere("metallic_roughness"), "{plabel}");
                    }
                    if name == "dao_static.wesl" && !height {
                        assert!(!pm.calls_anywhere("relief_frame"), "{plabel}");
                        assert!(!pm.calls_anywhere("height_walk"), "{plabel}");
                    }
                    pdefs.push(ShaderDefVal::Bool("BINDLESS".into(), true));
                    pdefs.push(ShaderDefVal::Bool("VERTEX_UVS_A".into(), true));
                    let pblabel = format!("{name} (bindless, pbr={pbr}, height={height})");
                    let pbm = validate_and_lower_with_caps(
                        &pblabel,
                        &harness.link(id, &pdefs, &pblabel),
                        bindless_caps(),
                        msl_2_1_options(),
                    );
                    assert_eq!(pbm.module.entry_points.len(), 1, "{pblabel}");
                }
                validate_and_lower_with_caps(
                    &format!("{name} (point_shadows)"),
                    &harness.link(id, &point_defs, name),
                    Capabilities::CUBE_ARRAY_TEXTURES,
                    msl_2_1_options(),
                );
                {
                    use crate::render::material::effects::VFX_AUTHORED;
                    for bindless in [false, true] {
                        let mut adefs = vec![mat_group.clone(), ShaderDefVal::Bool(VFX_AUTHORED.into(), true)];
                        if bindless {
                            adefs.push(ShaderDefVal::Bool("BINDLESS".into(), true));
                            adefs.push(ShaderDefVal::Bool("VERTEX_UVS_A".into(), true));
                        }
                        let alabel = format!("{name} (authored, bindless={bindless})");
                        let caps = if bindless {
                            bindless_caps()
                        } else {
                            Capabilities::empty()
                        };
                        let am = validate_and_lower_with_caps(
                            &alabel,
                            &harness.link(id, &adefs, &alabel),
                            caps,
                            msl_2_1_options(),
                        );
                        assert_eq!(am.module.entry_points.len(), 1, "{alabel}");
                    }
                }
                let nd = validate_and_lower_with_msl(
                    &format!("{name} (NO_DISCARD)"),
                    &harness.link(
                        id,
                        &[mat_group.clone(), ShaderDefVal::Bool("NO_DISCARD".into(), true)],
                        name,
                    ),
                    msl_2_1_options(),
                );
                assert!(!nd.has_kill(), "{name} (NO_DISCARD) must not emit discard");
            }
            "dao_static_prepass.wesl" | "dao_character_prepass.wesl" => {
                for bindless in [false, true] {
                    let caps = if bindless {
                        bindless_caps()
                    } else {
                        Capabilities::empty()
                    };
                    for a2c in [false, true] {
                        for uv in [false, true] {
                            for output in [false, true] {
                                let defs = [
                                    mat_group.clone(),
                                    ShaderDefVal::Bool("BINDLESS".into(), bindless),
                                    ShaderDefVal::Bool("A2C_PREPASS_CORE".into(), a2c),
                                    ShaderDefVal::Bool("VERTEX_UVS_A".into(), uv),
                                    ShaderDefVal::Bool("PREPASS_FRAGMENT".into(), output),
                                    ShaderDefVal::Bool("NORMAL_PREPASS".into(), output),
                                    ShaderDefVal::Bool("UNCLIPPED_DEPTH_ORTHO_EMULATION".into(), output),
                                ];
                                let label = format!("{name} (b={bindless}, a2c={a2c}, uv={uv}, out={output})");
                                let m = validate_and_lower_with_caps(
                                    &label,
                                    &harness.link(id, &defs, &label),
                                    caps,
                                    msl_2_1_options(),
                                );
                                assert_eq!(m.module.entry_points.len(), 1, "{label}");
                                assert_eq!(m.module.entry_points[0].function.result.is_some(), output, "{label}");
                                // The main pass reads the cutout at the view's mip bias (upscaling's). A prepass at
                                // another mip writes depth where the main pass draws nothing (#651).
                                let discard = name.trim_start_matches("dao_").replace(".wesl", "_discard");
                                assert!(
                                    m.samples_at_view_mip(&discard),
                                    "{label}: a sample ignores view.mip_bias"
                                );
                            }
                        }
                    }
                }
            }
            "dao_terrain.wesl" => {
                for relief in [false, true] {
                    let defs = [mat_group.clone(), ShaderDefVal::Bool("ENHANCED_RELIEF".into(), relief)];
                    let label = format!("{name} (relief={relief})");
                    let m = validate_and_lower_with_msl(&label, &harness.link(id, &defs, &label), msl_2_1_options());
                    assert_eq!(m.module.entry_points.len(), 2, "{label}");
                    assert!(!m.calls_anywhere("iec_linear_to_srgb"), "{label}");
                    for b in [16, 17, 40] {
                        assert!(m.has_ro_storage(3, b), "{label}: missing ro storage (3, {b})");
                    }
                }
                for (pbr, height) in [(false, false), (true, false), (false, true), (true, true)] {
                    let mut pdefs = vec![mat_group.clone()];
                    if pbr {
                        pdefs.push(ShaderDefVal::Bool(crate::render::material::DAO_PBR.into(), true));
                    }
                    if height {
                        pdefs.push(ShaderDefVal::Bool(crate::render::material::DAO_HEIGHT.into(), true));
                    }
                    let plabel = format!("{name} (pbr={pbr}, height={height})");
                    let pm =
                        validate_and_lower_with_msl(&plabel, &harness.link(id, &pdefs, &plabel), msl_2_1_options());
                    assert_eq!(pm.module.entry_points.len(), 2, "{plabel}");
                    if !pbr {
                        assert!(!pm.calls_anywhere("pbr_specular"), "{plabel}");
                        assert!(!pm.calls_anywhere("metallic_roughness"), "{plabel}");
                    }
                    if !height {
                        assert!(!pm.calls_anywhere("ground_walk"), "{plabel}");
                        assert!(!pm.calls_anywhere("ground_shadow"), "{plabel}");
                    }
                }
                validate_and_lower_with_caps(
                    "dao_terrain (point_shadows)",
                    &harness.link(id, &point_defs, name),
                    Capabilities::CUBE_ARRAY_TEXTURES,
                    msl_2_1_options(),
                );
            }
            "dao_tree.wesl" => {
                for (prepass, frag, leaf, relief, prepass_at) in [
                    (false, false, false, false, false),
                    (false, false, true, true, false),
                    (false, false, false, false, true),
                    (true, false, false, false, false),
                    (true, false, true, false, false),
                    (true, true, false, false, false),
                    (true, true, true, false, false),
                ] {
                    let mut defs = vec![mat_group.clone()];
                    if prepass {
                        defs.push(ShaderDefVal::Bool("PREPASS_PIPELINE".into(), true));
                    }
                    if frag {
                        defs.push(ShaderDefVal::Bool("PREPASS_FRAGMENT".into(), true));
                        defs.push(ShaderDefVal::Bool("NORMAL_PREPASS".into(), true));
                        defs.push(ShaderDefVal::Bool("MOTION_VECTOR_PREPASS".into(), true));
                        defs.push(ShaderDefVal::Bool("UNCLIPPED_DEPTH_ORTHO_EMULATION".into(), true));
                    }
                    if leaf {
                        defs.push(ShaderDefVal::Bool("LEAF_MESH".into(), true));
                    }
                    if relief {
                        defs.push(ShaderDefVal::Bool("ENHANCED_RELIEF".into(), true));
                        defs.push(ShaderDefVal::Bool("ALPHA_TO_COVERAGE".into(), true));
                    }
                    if prepass_at {
                        defs.push(ShaderDefVal::Bool("PREPASS_ALPHA_TESTED".into(), true));
                    }
                    let label =
                        format!("{name} (pre={prepass}, frag={frag}, leaf={leaf}, rel={relief}, pat={prepass_at})");
                    let m = validate_and_lower_with_msl(&label, &harness.link(id, &defs, &label), msl_2_1_options());
                    assert_eq!(m.module.entry_points.len(), 2, "{label}");
                    if prepass {
                        assert!(!m.has_binding(0, 11) && m.has_binding(0, 1), "{label}: prepass Globals");
                    } else {
                        assert!(m.has_ro_storage(3, 40), "{label}");
                        assert!(!m.calls_anywhere("iec_linear_to_srgb"), "{label}");
                    }
                    if prepass_at {
                        assert!(!m.has_kill(), "{label} must not emit discard");
                    }
                }
                validate_and_lower_with_caps(
                    "dao_tree (point_shadows)",
                    &harness.link(id, &point_defs, name),
                    Capabilities::CUBE_ARRAY_TEXTURES,
                    msl_2_1_options(),
                );
            }
            other => panic!("unhandled shader in WORLD_AND_CHARACTER_SHADERS: {other}"),
        }
    }
}

#[test]
fn every_shader_file_is_covered_by_naga_validation() {
    let mut covered: BTreeSet<String> = wgsl_compute_shaders()
        .into_iter()
        .chain(standalone_wesl_shaders())
        .map(|p| p.file_name().expect("shader filename").to_string_lossy().into_owned())
        .collect();
    let entry_tables = [
        FULLSCREEN_POSTPROCESS_SHADERS,
        ENVIRONMENT_SHADERS,
        VFX_SHADERS,
        WORLD_AND_CHARACTER_SHADERS,
    ];
    for &(name, _) in entry_tables.iter().flat_map(|t| t.iter()) {
        covered.insert(name.to_owned());
    }
    for &(lib_name, _) in LinkedShaderCache::LIBRARIES {
        let stem = lib_name.strip_suffix(".wesl").expect("library .wesl extension");
        let import_path = format!("paragon_engine::render::shaders::{stem}::");
        assert!(
            entry_tables
                .iter()
                .flat_map(|t| t.iter())
                .any(|(_, src)| src.contains(&import_path)),
            "shared shader library {lib_name} is not imported by any validated shader"
        );
        covered.insert(lib_name.to_owned());
    }
    let on_disk: BTreeSet<String> = shaders()
        .into_iter()
        .map(|p| p.file_name().expect("shader filename").to_string_lossy().into_owned())
        .collect();
    let missing: Vec<_> = on_disk.difference(&covered).collect();
    let stale: Vec<_> = covered.difference(&on_disk).collect();
    assert!(missing.is_empty(), "shader files missing Naga validation: {missing:#?}");
    assert!(stale.is_empty(), "stale shader table entries not on disk: {stale:#?}");
}

#[test]
fn dao_terrain_samples_all_atlas_layers_with_explicit_gradients() {
    let vanilla = link_material_shader("dao_terrain.wesl", include_str!("shaders/dao_terrain.wesl"));
    for fn_name in ["layer_sample", "colour_sample", "terrain3", "fragment"] {
        for tex in ["palette_texture", "normal_texture"] {
            assert_eq!(
                vanilla.sample_count(fn_name, Some(tex), |lvl, _| matches!(lvl, naga::SampleLevel::Auto)),
                0,
                "dao_terrain (vanilla)::{fn_name} must sample {tex} with explicit gradients"
            );
        }
    }
    let vanilla_grad_samples = vanilla
        .func("layer_sample")
        .0
        .expressions
        .iter()
        .filter_map(|(_, e)| match e {
            naga::Expression::ImageSample {
                level: naga::SampleLevel::Gradient { x, y },
                ..
            } => {
                assert_ne!(x, y, "terrain atlas gradient must pass distinct (gx, gy)");
                Some(())
            }
            _ => None,
        })
        .count();
    assert_eq!(vanilla_grad_samples, 2);

    let m = link_shader(
        "dao_terrain.wesl",
        include_str!("shaders/dao_terrain.wesl"),
        &[
            ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
            ShaderDefVal::Bool(crate::render::material::DAO_PBR.into(), true),
            ShaderDefVal::Bool(crate::render::material::DAO_HEIGHT.into(), true),
        ],
    );
    for fn_name in ["layer_sample", "colour_sample", "layer_height", "terrain3", "fragment"] {
        for tex in ["palette_texture", "normal_texture", "orm_texture", "height_texture"] {
            assert_eq!(
                m.sample_count(fn_name, Some(tex), |lvl, _| matches!(lvl, naga::SampleLevel::Auto)),
                0,
                "dao_terrain::{fn_name} must sample {tex} with explicit gradients"
            );
        }
    }
    let grad_samples = m
        .func("layer_sample")
        .0
        .expressions
        .iter()
        .filter_map(|(_, e)| match e {
            naga::Expression::ImageSample {
                level: naga::SampleLevel::Gradient { x, y },
                ..
            } => {
                assert_ne!(x, y, "terrain atlas gradient must pass distinct (gx, gy)");
                Some(())
            }
            _ => None,
        })
        .count();
    assert_eq!(grad_samples, 3);
    // The walk reads the heights in a loop, where only a level worked out beforehand is allowed.
    assert_eq!(
        m.sample_count("layer_height", Some("height_texture"), |lvl, _| matches!(
            lvl,
            naga::SampleLevel::Exact(_)
        )),
        1
    );
}

// Let Naga evaluate the actual shader expressions with constant fixture inputs.
// This keeps the numerical regressions runnable on builders without a graphics adapter.
fn shader_section<'a>(shader: &'a str, start: &str, end: &str) -> &'a str {
    let from = shader.find(start).unwrap();
    shader[from..].split_once(end).unwrap().0
}

/// Expand WGSL `mix(a, b, t)` to `((a) * (1.0 - (t)) + (b) * (t))` because Naga 30's
/// constant-expression evaluator does not implement the `mix` builtin yet.
fn expand_const_mix(mut wgsl: String) -> String {
    loop {
        let bytes = wgsl.as_bytes();
        let Some(pos) = (0..bytes.len().saturating_sub(3)).find(|&i| {
            bytes[i..].starts_with(b"mix(")
                && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
        }) else {
            return wgsl;
        };
        let mut depth = 0usize;
        let mut commas = Vec::new();
        let mut end = None;
        for (j, &b) in bytes.iter().enumerate().skip(pos + 3) {
            match b {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(j);
                        break;
                    }
                }
                b',' if depth == 1 => commas.push(j),
                _ => {}
            }
        }
        let (Some(close), [c1, c2]) = (end, commas.as_slice()) else {
            return wgsl;
        };
        let a = &wgsl[pos + 4..*c1];
        let b = &wgsl[*c1 + 1..*c2];
        let t = &wgsl[*c2 + 1..close];
        let expanded = format!("(({a}) * (1.0 - ({t})) + ({b}) * ({t}))");
        wgsl.replace_range(pos..=close, &expanded);
    }
}

pub(super) fn check_constants(source: &str) {
    let wgsl = expand_const_mix(source.replace("let ", "const "));
    naga::front::wgsl::parse_str(&wgsl).unwrap_or_else(|e| panic!("{}", e.emit_to_string(&wgsl)));
}

/// Evaluate the shader's arithmetic with constant arguments instead of a second implementation.
#[test]
fn particle_depth_fade_reaches_full_alpha_at_the_bias() {
    let shader = include_str!("shaders/dao_common.wesl");
    let fade = super::shader_fn_body(shader, "universal_soft_particle_fade")
        .split_once('{')
        .unwrap()
        .1
        .replace("return ", "let result = ");
    for (delta, expected) in [
        (-0.1, 0.0),
        (0.0, 0.0),
        (0.0875, 0.15625),
        (0.175, 0.5),
        (0.35, 1.0),
        (1.4, 1.0),
    ] {
        check_constants(&format!(
            "const bias = 0.35f; const depth_delta = {delta:?}f;
            {fade}
            const_assert abs(result - {expected:?}) < 1e-6;"
        ));
    }
}

/// Materials that reflect 2 percent or more straight on keep the plain Schlick edge to the last bit.
#[test]
fn only_reflectances_no_material_has_lose_their_bright_edge() {
    let shader = include_str!("shaders/dao_common.wesl");
    let grazing = shader_section(super::shader_fn_body(shader, "grazing_reflectance"), "return ", ";");
    let grazing = grazing.trim_start_matches("return ");
    let line = |function, start| {
        shader_section(super::shader_fn_body(shader, function), start, ";")
            .replace("grazing_reflectance(surface.f0)", &format!("({grazing})"))
            .replace("surface.f0", "f0")
    };
    let direct = line("pbr_specular", "let fresnel =");
    let room = line("pbr_indirect", "let specular =");
    for (f0, edge) in [
        ("0.04, 0.04, 0.04", 1.0),
        ("0.021, 0.021, 0.021", 1.0),
        ("0.95, 0.64, 0.54", 1.0),
        ("0.06, 0.01, 0.0", 1.0),
        ("0.01, 0.01, 0.01", 0.5),
        ("0.0, 0.0, 0.0", 0.0),
    ] {
        for vh in [0.0, 0.1, 0.5, 1.0] {
            check_constants(&format!(
                "const f0 = vec3f({f0}); const vh = {vh:?}f; const ab = vec2f(0.6, 0.3);
                const_assert abs({grazing} - {edge:?}) < 1e-5;
                {direct};
                {room};
                const plain = mix(f0, vec3f(1.0), pow(1.0 - vh, 5.0));
                const plain_room = clamp(f0 * ab.x + ab.y, vec3f(0.0), vec3f(1.0));
                const_assert {edge:?} < 1.0 || all(fresnel == plain);
                const_assert {edge:?} < 1.0 || all(specular == plain_room);
                const_assert all(fresnel <= plain) && all(specular <= plain_room);
                const_assert {edge:?} > 0.0 || all(max(fresnel, specular) == vec3f(0.0));"
            ));
        }
    }
}

#[test]
fn ssr_converts_game_axes_back_to_bevy() {
    let to_game = super::shader_fn_body(include_str!("shaders/dao_common.wesl"), "game_axes")
        .split_once("return ")
        .unwrap()
        .1;
    let to_bevy = super::shader_fn_body(include_str!("shaders/dao_common.wesl"), "bevy_axes")
        .split_once("return ")
        .unwrap()
        .1;
    for (bevy, game) in [
        ("1,0,0", "1,0,0"),
        ("0,1,0", "0,0,1"),
        ("0,0,1", "0,-1,0"),
        ("0.4,-0.7,0.58", "0.4,-0.58,-0.7"),
        ("-1.2,3.4,-5.6", "-1.2,5.6,3.4"),
    ] {
        check_constants(&format!(
            "const v = vec3f({bevy}); const g = vec3f({game});
            const mapped = {to_game}
            const restored = {to_bevy}
            const_assert all(mapped == g);
            const_assert all(restored == v);"
        ));
    }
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
fn sun_glare_projects_into_pillarboxed_viewport() {
    use super::sun_glare::sun_glare_uniform;
    use bevy::prelude::*;
    let (size, viewport, clip) = pillarboxed_view();
    let to_sun = Vec3::new(0.5 / clip.x_axis.x, 0.0, -1.0);
    let u = sun_glare_uniform(
        GlobalTransform::IDENTITY,
        clip,
        None,
        Some((crate::coords::to_game(-to_sun), Vec3::ONE)),
        true,
        size,
        viewport,
    )
    .unwrap();
    let shader = include_str!("shaders/dao_sun_glare.wesl");
    let composite = shader.split_once("fn sun_glare_composite").unwrap().1;
    let uv = shader_section(composite, "let uv =", "if (any(uv");
    let sun_uv = shader_section(composite, "let sun_uv =", "let sun_tint");
    let rel = shader_section(composite, "let rel =", "let dist");
    let inputs = format!(
        "
        const target_uv = vec2f(1760.0/2560.0,0.5);
        const viewport = {};
        const sun_screen = {};
    ",
        wgsl_vec4(u.viewport),
        wgsl_vec4(u.sun_screen)
    );
    check_constants(
        &format!("{inputs} {uv} {sun_uv} {rel} const_assert abs(rel.x) < 0.00001 && abs(rel.y) < 0.00001;")
            .replace("in.uv", "target_uv")
            .replace("u.", ""),
    );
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
            .replace("view.main_pass_viewport", "viewport"),
        );
    }
}

#[test]
fn vanilla_shader_parity_contracts_hold() {
    let mut harness = LinkedShaderCache::new();
    let mat_defs = [ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3)];

    let char_src = include_str!("shaders/dao_character.wesl");
    let ch = harness.link_module("dao_character.wesl", char_src, &mat_defs);
    assert!(ch.calls("character_sun_shadow", "sun_shadow_replaces_baked"));
    assert!(ch.calls_conditionally("character_sun_shadow", "sun_shadow_biased"));
    assert!(ch.calls_conditionally("fragment", "remote"));
    for (caller, callee) in [
        ("hair", "remote"),
        ("hair2", "remote"),
        ("eye", "remote"),
        ("eyelash", "remote_authored"),
        ("eyelash", "probe_ambient_authored"),
        ("eyelash", "srgb_to_linear_extended"),
    ] {
        assert!(ch.calls(caller, callee), "dao_character::{caller} -> {callee}");
    }
    assert!(!ch.calls("eyelash", "remote"));
    assert!(ch.reads_field("fragment", "SceneFog", "params", Some(2)));

    let skin_spec = char_src
        .lines()
        .find(|l| l.trim_start().starts_with("let skin_spec ="))
        .unwrap()
        .replace("mat_tint_mask()[9].rgb", "tint9")
        .replace("tint_sample.a", "tint_a");
    for (a, want) in [
        (0.0_f32, "vec3f(1.0)"),
        (0.5, "vec3f(0.6, 0.7, 0.8)"),
        (1.0, "vec3f(0.2, 0.4, 0.6)"),
    ] {
        check_constants(&format!(
            "const tint9 = vec3f(0.2, 0.4, 0.6); const tint_a = {a:?}f; {skin_spec}
             const_assert all(abs(skin_spec - {want}) < vec3f(1e-6));"
        ));
    }

    let static_src = include_str!("shaders/dao_static.wesl");
    let st = harness.link_module("dao_static.wesl", static_src, &mat_defs);
    assert!(st.calls("fragment", "sun_shadow_replaces_baked") && st.calls("fragment", "srgb_to_linear_extended"));
    assert!(
        st.calls_conditionally("fragment", "static_sun_shadow")
            && st.calls_conditionally("fragment", "prop_shadow_floor")
    );
    assert!(st.reads_field("fragment", "SceneFog", "params", Some(2)));

    let terrain_src = include_str!("shaders/dao_terrain.wesl");
    let tr = harness.link_module("dao_terrain.wesl", terrain_src, &mat_defs);
    for f in ["fragment", "terrain3"] {
        assert!(tr.calls(f, "sun_shadow_replaces_baked") && tr.reads_field(f, "SceneFog", "params", Some(2)));
    }
    for src in [static_src, terrain_src] {
        let darken = src
            .lines()
            .find(|l| l.trim_start().starts_with("let darken ="))
            .unwrap();
        for (sb, want) in [
            (-0.2_f32, 0.15_f32),
            (0.0, 0.15),
            (0.5, 0.325),
            (1.0, 0.50),
            (1.5, 0.50),
        ] {
            check_constants(&format!(
                "const split_blend = {sb:?}f; {darken} const_assert abs(darken - {want:?}) < 1e-6;"
            ));
        }
        assert!(src.contains("1.0 - REALTIME_LIGHTMAP_DARKEN * extra_darken"));
    }
    let vanilla_sun = terrain_src
        .lines()
        .find(|l| l.trim_start().starts_with("sun_diffuse_shadow = char_shadow"))
        .unwrap()
        .replace("sun_diffuse_shadow =", "let sun_diffuse_shadow =")
        .replace("lightmap_raw.a", "lm_a");
    check_constants(&format!(
        "const char_shadow = 0.5f; const lm_a = 0.5f; {vanilla_sun} const_assert abs(sun_diffuse_shadow - 0.125) < 1e-6;"
    ));

    for (file, src) in [
        ("dao_water.wesl", include_str!("shaders/dao_water.wesl")),
        ("dao_flowing_water.wesl", include_str!("shaders/dao_flowing_water.wesl")),
    ] {
        let w = harness.link_module(file, src, &mat_defs);
        assert!(
            w.calls("fragment", "sun_shadow_replaces_baked") && w.calls_conditionally("fragment", "sun_shadow_taps")
        );
        assert!(w.uses_global("fragment", "scene_fog"));
    }

    let sky = harness.link_module("dao_sky.wesl", include_str!("shaders/dao_sky.wesl"), &mat_defs);
    assert!(sky.reads_field("fragment", "DaoSky", "disc_toward", Some(3)));

    let clouds = harness.link_module("dao_clouds.wesl", include_str!("shaders/dao_clouds.wesl"), &mat_defs);
    assert!(
        clouds
            .module
            .entry_points
            .iter()
            .any(|ep| ep.name == "vertex" && ep.stage == naga::ShaderStage::Vertex)
    );
    for entry in ["vertex", "fragment"] {
        assert!(clouds.reads_field(entry, "DaoClouds", "opacity", Some(1)));
    }
}
