use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

use paragon_formats::material_definition::{self as mat, Definition, Kind, Technique};
use paragon_formats::material_state as sta;
use paragon_formats::submission_program as sub;
use paragon_formats::{ctab, erf};

use super::float_text::{g9, joined};
use crate::install::{read_erf_directory_from_file, read_exact_at};
use crate::{Error, Result, profile};

const RESOURCE_NAME_CAPACITY: usize = 32;
const DEFAULT_STATE_NAME: &str = "DefaultState.sta";
const DEFAULT_STATE_FILE: &str = "defaultstate.sta.xml";

/// The render states in the engine's order (core's `sta::DeviceState`).
pub const STATE_COUNT: usize = 51;
/// A stage's sampler states (core's `sta::SamplerType`).
pub const SAMPLER_STATE_COUNT: usize = 12;
/// The sampler stages.
pub const SAMPLER_STAGES: usize = 16;

const _: () = assert!(STATE_COUNT == sta::DEVICE_STATES);
const _: () = assert!(SAMPLER_STATE_COUNT == sta::SAMPLER_TYPES);
const _: () = assert!(SAMPLER_STAGES == sta::SAMPLER_STAGES);

/// A pass's effective render state (DAOLib #295, `sta::Effective`): the defaults' values with the pass's named ones
/// over them, each in the engine's own code (`sta::DeviceValue`, `sta::SamplerValue`), `None` where nothing sets it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderState {
    /// By `sta::DeviceState`: 0 ZEnable, 3 ZWriteEnable, 5 SrcBlend, 6 DestBlend, 7 CullMode, 8 ZFunc, 11
    /// AlphaBlendEnable, 32 ColorWriteMask, 33 BlendOp, 47 SeparateAlphaBlendEnable, 48 SrcBlendAlpha, 49
    /// DestBlendAlpha, 50 BlendOpAlpha.
    pub device: [Option<u32>; STATE_COUNT],
    /// By stage, then `sta::SamplerType`: 0 AddressU, 1 AddressV, 2 AddressW, 3 MagFilter, 4 MinFilter, 5 MipFilter.
    pub samplers: [[Option<u32>; SAMPLER_STATE_COUNT]; SAMPLER_STAGES],
}

/// A parameter of a pass, with the definition's default.
#[derive(Clone, Debug)]
pub struct PassParameter {
    pub name: String,
    pub kind: String,
    /// As written ("0 0 1.5 1.5", "Default_Missing"); empty where the definition gives none.
    pub default: String,
    /// What the parameter holds where the material object gives none (ApplyParamDefaults, 0x005028C0): the numbers
    /// separated by spaces, a texture's default name; empty for an internal parameter.
    pub unset: String,
    /// Filled by the engine (a matrix, a shadow map), not by the material.
    pub internal: bool,
    /// For a texture its pass's pixel shader samples, its sampler there; `None` for any other parameter.
    pub sampler: Option<TextureSampler>,
}

/// A texture's sampler in a pass: the unit its pixel shader binds it to (its Stage, else the register its SamplerName
/// has in the shader: `MaterialPass::ResolveParameters` 0x00505150) and that unit's sampler states as the pass's state
/// sets them (core's `sta::Effective`, the state's entries by sampler name placed at the shader's units).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureSampler {
    pub unit: u8,
    /// By `sta::SamplerType` (0 AddressU, 1 AddressV, 2 AddressW, 3 MagFilter, 4 MinFilter, 5 MipFilter, 11
    /// BorderColor), each in the engine's code (`sta::SamplerValue`); `None` where nothing sets it.
    pub states: [Option<u32>; SAMPLER_STATE_COUNT],
}

/// The pass a material object draws with: its shaders, render state and parameters.
#[derive(Clone, Debug)]
pub struct Pass {
    pub vertex_shader: String,
    pub pixel_shader: String,
    pub state: String,
    pub render_class: String,
    pub parameters: Vec<PassParameter>,
}

/// A semantic of a material definition as the engine builds it (core's `mat::SemanticState`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticState {
    pub name: String,
    /// The technique it draws with; empty where it draws nothing.
    pub technique: String,
    /// It has a name, a tree that is valid and a technique (`MaterialSemantic::Validate` 0x004F6CD0).
    pub valid: bool,
}

/// An archive opened from the install (core's `erf::Archive`): its directory read whole, an entry's bytes read from
/// the file when asked for.
struct Archive {
    directory: erf::Directory,
    file: File,
}

impl Archive {
    /// The archive at a path; none where it cannot be opened, its directory does not read, or its entries are
    /// enciphered or compressed (core's `Archive::Open` and `Readable`).
    fn open(path: &Path) -> Option<Self> {
        let file = File::open(path).ok()?;
        let directory = read_erf_directory_from_file(&file).ok()?;
        directory.readable().then_some(Self { directory, file })
    }

    /// An entry's bytes by its name, in any case; none where there is no such entry or its bytes do not read.
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        let entry = self.directory.find(name)?;
        let mut bytes = vec![0u8; usize::try_from(entry.size).ok()?];
        read_exact_at(&self.file, u64::from(entry.offset), &mut bytes).ok()?;
        Some(bytes)
    }
}

/// What has been read of an archive by lower-case name (none for a name that was not there or did not parse), kept
/// so an object's pass, group and state share one read.
type Cache<T> = Mutex<HashMap<String, Option<Arc<T>>>>;

/// The cached value of `key`, made by `make` at its first asking.
fn cached<T>(cache: &Cache<T>, key: &str, make: impl FnOnce() -> Option<T>) -> Option<Arc<T>> {
    let mut inline = [0; RESOURCE_NAME_CAPACITY];
    let lower;
    let key = if !key.bytes().any(|byte| byte.is_ascii_uppercase()) {
        key
    } else if let Some(bytes) = inline.get_mut(..key.len()) {
        bytes.copy_from_slice(key.as_bytes());
        bytes.make_ascii_lowercase();
        std::str::from_utf8(bytes).expect("ASCII case folding preserves UTF-8")
    } else {
        lower = key.to_ascii_lowercase();
        &lower
    };
    let mut cache = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(found) = cache.get(key) {
        return found.clone();
    }
    let value = make().map(Arc::new);
    cache.insert(key.to_owned(), value.clone());
    value
}

/// An install's material definitions (`packages/core/data/materials.erf`), with the render states (`states.erf`), the
/// compiled shaders' constant tables (`shaders.erf`) and the renderer's draw-order program (dadefaultsub in
/// `subqueuefiles.erf`) their passes need.
pub struct Materials {
    archive: Archive,
    /// VideoOptions.GraphicsDetailLevel, 0 to 3: the level SelectTechnique takes its blocks by.
    detail: AtomicI32,
    /// The draw-order program the camera draws through, the fallback where the file is missing or bad.
    program: sub::Program,
    states: Option<Archive>,
    shaders: Option<Archive>,
    definitions: Cache<Definition>,
    state_files: Cache<sta::State>,
    shader_tables: Cache<ctab::Table>,
}

/// The lower-case archive resource name after the engine's length and character checks.
fn resource_name<'a>(name: &str, suffix: &str, output: &'a mut [u8; RESOURCE_NAME_CAPACITY]) -> Option<&'a str> {
    let bytes = output.get_mut(..name.len() + suffix.len())?;
    if !sta::valid_resource_name(name) {
        return None;
    }
    let (stem, ending) = bytes.split_at_mut(name.len());
    stem.copy_from_slice(name.as_bytes());
    stem.make_ascii_lowercase();
    ending.copy_from_slice(suffix.as_bytes());
    std::str::from_utf8(bytes).ok()
}

fn shader_file_name<'a>(shader: &str, output: &'a mut [u8; RESOURCE_NAME_CAPACITY]) -> Option<&'a str> {
    if shader.is_empty() {
        return None;
    }
    resource_name(shader, ".fxo", output)
}

/// Whether a technique's passes load, as MaterialTechnique::ValidatePasses (0x00506E40) asks: each pass's shaders are
/// found as resources by their name and ".fxo" in lower case (a name over 0x20 characters or not a valid resource
/// name finds nothing). A pass with an Effect runs its effect's stages and has no shader. With no `exists`, every
/// technique loads.
fn loads_of<'a>(exists: Option<&'a dyn Fn(&str) -> bool>) -> impl Fn(&Technique) -> bool + 'a {
    move |technique: &Technique| {
        let Some(exists) = exists else { return true };
        let found = |shader: &str| {
            let mut name = [0; RESOURCE_NAME_CAPACITY];
            shader_file_name(shader, &mut name).is_some_and(exists)
        };
        technique
            .passes
            .iter()
            .all(|pass| !pass.effect.is_empty() || (found(&pass.vertex_shader) && found(&pass.pixel_shader)))
    }
}

/// What a parameter a material object leaves out holds (ApplyParamDefaults 0x005028C0, dev/MATERIALS.md "What an
/// unset parameter holds"): a Float its Default, else 0; a Vector4f its Default's group when it has one, else zeros; a
/// Vector4fArray the Default's groups cut to the Size, else zeros; a Matrix4x4f its Default, else the identity; a
/// texture its Default's name, else nothing. Empty for an internal parameter, which the engine fills.
fn unset_value(p: &mat::Parameter) -> String {
    if p.internal {
        return String::new();
    }
    match p.kind_of() {
        Kind::Texture => p.default_value.clone().unwrap_or_default(),
        Kind::Float => g9(p.float_value()),
        Kind::Vector4 => joined(p.vector4_value()),
        Kind::Vector4Array => joined(p.vector4_array_value().into_iter().flatten()),
        Kind::Matrix => joined(p.matrix_value()),
        Kind::Unknown => String::new(),
    }
}

/// A parameter's type as the pass reports it: a Vector4f with a Size over 1 is an array to the engine (GetType 3,
/// 0x0050F0B0).
fn type_of(p: &mat::Parameter) -> String {
    if !p.internal && p.kind_of() == Kind::Vector4Array {
        "Vector4fArray".to_owned()
    } else {
        p.param_type.clone()
    }
}

fn nul_free(name: &str) -> Result<()> {
    if name.contains('\0') {
        Err(Error("a name with a NUL".into()))
    } else {
        Ok(())
    }
}

impl Materials {
    /// Opens an install's material definitions (packages/core/data/materials.erf).
    pub fn open(game: &Path) -> Result<Self> {
        let _phase = profile::phase("core Materials::open");
        let data: PathBuf = game.join("packages").join("core").join("data");
        let path = data.join("materials.erf");
        let archive =
            Archive::open(&path).ok_or_else(|| Error(format!("no readable materials.erf at {}", path.display())))?;
        // The renderer's program: dadefaultsub, in subqueuefiles.erf (DAOLib dev/EFFECTS.md, "The draw order").
        let program_text =
            Archive::open(&data.join("subqueuefiles.erf")).and_then(|queues| queues.read("dadefaultsub.sub.xml"));
        Ok(Self {
            archive,
            detail: AtomicI32::new(3),
            program: sub::read_or_fallback(program_text.as_deref()).program,
            states: Archive::open(&data.join("states.erf")),
            shaders: Archive::open(&data.join("shaders.erf")),
            definitions: Mutex::default(),
            state_files: Mutex::default(),
            shader_tables: Mutex::default(),
        })
    }

    /// Sets the graphics detail level, 0 to 3 (VideoOptions.GraphicsDetailLevel), the technique of a semantic is
    /// chosen by (3 until set). Shader model 3 is the device's.
    ///
    /// Takes `&self`: the level is held in an atomic, and the technique is chosen at each `pass` (the engine chooses
    /// again when the option changes, `SetGraphicsDetailLevel` 0x00458EB0 -> `MaterialManager::RebindMaterials`
    /// 0x004F7BF0).
    pub fn set_detail(&self, detail: i32) {
        self.detail.store(detail.clamp(0, 3), Ordering::Relaxed);
    }

    /// The level the techniques are chosen by now.
    pub fn detail(&self) -> i32 {
        self.detail.load(Ordering::Relaxed)
    }

    /// A definition by the name an object gives ("Static.mat"; the archive keeps "static.mat.xml"), read once; none
    /// where the archive has none or the text has no Material.
    fn definition_of(&self, name: &str) -> Option<Arc<Definition>> {
        cached(&self.definitions, name, || {
            mat::read(&self.archive.read(&format!("{name}.xml"))?)
        })
    }

    /// The definition the engine draws a material name with (MaterialManager::GetMaterial 0x004F8370, LoadMaterial
    /// 0x004F8150): a name whose ".xml" file name is over 32 characters or has a character outside 0-9 a-z A-Z _ - ( )
    /// . is Default_Missing.mat, and so is one that does not load (0x004F845A), unless it is that already.
    fn definition_or_missing(&self, name: &str) -> Option<Arc<Definition>> {
        let valid = name.len() + ".xml".len() <= RESOURCE_NAME_CAPACITY && sta::valid_resource_name(name);
        if valid && let Some(found) = self.definition_of(name) {
            return Some(found);
        }
        self.definition_of("Default_Missing.mat")
    }

    /// A state file read by the name a pass gives ("Clouds.sta"), as the loader does (0x004FC720): `file_name_for`.
    fn read_state(&self, name: &str) -> Option<Arc<sta::State>> {
        let states = self.states.as_ref()?;
        let mut buffer = [0; RESOURCE_NAME_CAPACITY];
        let file = resource_name(name, ".xml", &mut buffer).unwrap_or(DEFAULT_STATE_FILE);
        cached(&self.state_files, file, || sta::read(&states.read(file)?))
    }

    /// The constant table of a shader a pass names ("Static1.psh"), read from its compiled file in shaders.erf by the
    /// name the loader gives it (the name and ".fxo"); none where there is none or it has no table.
    fn shader_table(&self, shader: &str) -> Option<Arc<ctab::Table>> {
        let shaders = self.shaders.as_ref()?;
        let mut buffer = [0; RESOURCE_NAME_CAPACITY];
        let file = shader_file_name(shader, &mut buffer)?;
        cached(&self.shader_tables, file, || ctab::read(&shaders.read(file)?))
    }

    /// The render state a pass draws under, given its state file's name ("Clouds.sta"): the defaults' values with the
    /// file's over them (core's `sta::Effective`). `None` where the file is not in states.erf.
    ///
    /// The file is found as `MaterialStateManager::Load` (0x004FC720) finds it (core's `sta::FileNameFor`): the name
    /// with ".xml" appended, or DefaultState.sta's file where that is over 0x20 characters or has a character outside
    /// 0-9 a-z A-Z _ - ( ) . (`IsValidResourceName` 0x004F7AA0). A file that is missing or does not parse gives `None`.
    pub fn state(&self, name: &str) -> Option<RenderState> {
        nul_free(name).ok()?;
        let defaults = self.read_state(DEFAULT_STATE_NAME)?;
        let pass = self.read_state(name)?;
        let values = sta::effective(&defaults, &pass, |_| None);
        Some(RenderState {
            device: values.device,
            samplers: values.sampler,
        })
    }

    /// Whether the install has the material definition ("Water.mat") and it parses; a pass that fails where this is
    /// true has no technique the engine draws.
    pub fn has_definition(&self, definition: &str) -> bool {
        nul_free(definition).is_ok() && self.definition_of(definition).is_some()
    }

    /// The renderer's draw-order program's groups (dadefaultsub), by id, in the order they are drawn.
    pub fn draw_groups(&self) -> Vec<String> {
        self.program.groups.iter().map(|g| g.id.clone()).collect()
    }

    /// The index in [`Self::draw_groups`] of the group the program draws a material object of this definition and
    /// semantic ("" for the definition's default) in, or `None` where no group takes it.
    pub fn draw_group(&self, definition: &str, semantic: &str) -> Option<usize> {
        self.draw_group_with_attributes(definition, semantic, 0)
    }

    /// [`Self::draw_group`] for a renderable node carrying `attributes` (`paragon_formats::submission_program::attribute`,
    /// e.g. `FADEOUT_OBJECT` 0x10, `FADEOUT_PRE_EMITTER` 0x80000, `LOD_FADE` 0x20, `OCCLUDER` 0x1, `HIDDEN` 0x400).
    pub fn draw_group_with_attributes(&self, definition: &str, semantic: &str, attributes: u32) -> Option<usize> {
        nul_free(definition).ok()?;
        nul_free(semantic).ok()?;
        let def = self.definition_or_missing(definition)?;
        // The semantic the object is drawn with, as `pass_at` takes it.
        let chosen = (!semantic.is_empty())
            .then(|| def.semantic_named(semantic))
            .flatten()
            .or_else(|| def.default_semantic())?;
        // The node the program classifies: the semantic's RenderClass (a list of categories, split on commas and
        // spaces as ParseMaterialCategories does, 0x004F6B40), the node's render-modifier attributes, and the
        // material's and the semantic's names.
        let node = sub::Node {
            attributes,
            material: definition.to_owned(),
            semantic: chosen.name.clone(),
            semantics: def.semantics.iter().map(|s| s.name.clone()).collect(),
            categories: chosen
                .render_class
                .split([',', ' '])
                .filter(|token| !token.is_empty())
                .filter_map(sub::category_mask)
                .fold(0, |mask, category| mask | category),
            ..sub::Node::default()
        };
        self.program.classify(&node).last().map(|placed| placed.group)
    }

    /// The pass of a definition ("Static.mat") and semantic ("" for "Default") of the technique the engine draws.
    pub fn pass(&self, definition: &str, semantic: &str) -> Result<Pass> {
        self.pass_at(definition, semantic, 0)
    }

    /// The pass at `index` of the same technique, in the order the definition draws them (a distortion material's
    /// second is its distortion pass). Every technique is taken to load its shaders ([`Self::pass_loaded`]).
    pub fn pass_at(&self, definition: &str, semantic: &str, index: u32) -> Result<Pass> {
        self.pass_loaded(definition, semantic, index, None)
    }

    /// [`Self::pass_at`] where a technique whose shaders `exists` does not find (each pass's two, by their resource's
    /// name in lower case, "static1.vsh.fxo") is passed over for the next block, as `ValidatePasses` 0x00506E40 does
    /// (core's `SelectTechnique` with its `TechniqueLoads`); the defaults are those of the techniques that load.
    pub fn pass_loaded(
        &self,
        definition: &str,
        semantic: &str,
        index: u32,
        exists: Option<&dyn Fn(&str) -> bool>,
    ) -> Result<Pass> {
        nul_free(definition)?;
        nul_free(semantic)?;
        let loads = loads_of(exists);
        let def = self
            .definition_or_missing(definition)
            .ok_or_else(|| Error(format!("no definition {definition}.xml")))?;
        // A .mao's DefaultSemantic is taken only where the material has a semantic of that name (FindSemantic,
        // 0x00503140: last to first, without case); otherwise, or where none is named, the material's own default
        // (the one named exactly "Default", else the first: AddSemantic 0x00503520). dev/MATERIALS.md, "Semantics".
        let named = (!semantic.is_empty()).then(|| def.semantic_named(semantic)).flatten();
        let wanted = if named.is_some() { semantic } else { "" };
        let chosen = named
            .or_else(|| def.default_semantic())
            .ok_or_else(|| Error(format!("no semantic in {definition}.xml")))?;
        let detail = self.detail();
        // The technique the engine draws (SelectTechnique, core #298): shader model 3, the graphics detail.
        let pass = mat::select_technique(&def, wanted, detail, true, &loads)
            .and_then(|technique| technique.passes.get(index as usize))
            .ok_or_else(|| {
                Error(format!(
                    "no technique with pass {index} in {definition}.xml {}",
                    chosen.name
                ))
            })?;
        // The internal parameters of the pass, which the engine fills.
        let mut parameters: Vec<PassParameter> = pass
            .parameters
            .iter()
            .filter(|p| p.internal)
            .map(|p| PassParameter {
                name: p.name.clone(),
                kind: type_of(p),
                default: p.default_value.clone().unwrap_or_default(),
                unset: String::new(),
                internal: true,
                sampler: None,
            })
            .collect();
        // What an object leaves out holds the first fill of ApplyMaterialDefaults (0x00502BB0): it walks every
        // semantic of the definition from the last, each one's chosen technique, each pass from the last, and
        // ApplyParamDefaults (0x005028C0) fills a name and kind once (core's Defaults).
        parameters.extend(
            mat::defaults(&def, detail, true, &loads)
                .into_iter()
                .map(|p| PassParameter {
                    name: p.name.clone(),
                    kind: type_of(p),
                    default: p.default_value.clone().unwrap_or_default(),
                    unset: unset_value(p),
                    internal: false,
                    sampler: None,
                }),
        );
        // Each texture's sampler. MaterialPass::ResolveParameters (0x00505150) binds a texture parameter of the pass to
        // a unit of its pixel shader: its Stage where one is written, else the register the shader gives its
        // SamplerName (0x005056A5), and drops it where the shader has none. The pass's state then sets that unit's
        // sampler: the defaults' stage entries with the pass's own over them, an entry naming a sampler placed at the
        // unit the shader gives the name (MaterialState::ApplyState 0x004FBFF0, 0x004FC113-0x004FC19C).
        let table = self.shader_table(&pass.pixel_shader);
        let units = |name: &str| -> Option<i32> {
            table.as_ref()?.constants.iter().find_map(|constant| {
                (constant.set == ctab::RegisterSet::Sampler && constant.name == name)
                    .then_some(i32::from(constant.index))
            })
        };
        let values = match (self.read_state(DEFAULT_STATE_NAME), self.read_state(&pass.state)) {
            (Some(defaults), Some(state)) => Some(sta::effective(&defaults, &state, units)),
            _ => None,
        };
        for param in &mut parameters {
            let Some(own) = Definition::parameter_in(pass, &param.name) else {
                continue;
            };
            if own.kind_of() != Kind::Texture {
                continue;
            }
            let Some(unit) = own.stage_number().or_else(|| units(&own.sampler)) else {
                continue;
            };
            let Ok(stage) = usize::try_from(unit) else { continue };
            if stage >= SAMPLER_STAGES {
                continue;
            }
            param.sampler = Some(TextureSampler {
                unit: stage as u8,
                states: values
                    .as_ref()
                    .map_or([None; SAMPLER_STATE_COUNT], |v| v.sampler[stage]),
            });
        }
        Ok(Pass {
            vertex_shader: pass.vertex_shader.clone(),
            pixel_shader: pass.pixel_shader.clone(),
            state: pass.state.clone(),
            render_class: chosen.render_class.clone(),
            parameters,
        })
    }

    /// Whether the engine takes a definition as valid (`Material::Validate` 0x00503240): it has a valid semantic. A
    /// material object of one that is not draws Default_Miss01.mao in its place (`SetMaterialObject` 0x004F49B0). A
    /// definition the install lacks is Default_Missing.mat's. `exists` as in [`Self::pass_loaded`].
    pub fn valid(&self, definition: &str, exists: Option<&dyn Fn(&str) -> bool>) -> bool {
        if nul_free(definition).is_err() {
            return false;
        }
        self.definition_or_missing(definition)
            .is_some_and(|def| mat::valid(&def, self.detail(), true, loads_of(exists)))
    }

    /// Every semantic of a definition in file order, as the engine built them (core's `mat::Semantics`).
    pub fn semantics(&self, definition: &str, exists: Option<&dyn Fn(&str) -> bool>) -> Result<Vec<SemanticState>> {
        nul_free(definition)?;
        let def = self
            .definition_or_missing(definition)
            .ok_or_else(|| Error(format!("no definition {definition}")))?;
        Ok(mat::semantics(&def, self.detail(), true, loads_of(exists))
            .into_iter()
            .map(|s| SemanticState {
                name: s.semantic.name.clone(),
                technique: s.technique.map_or_default(|t| t.name.clone()),
                valid: s.valid,
            })
            .collect())
    }
}
