//! The game's visual effects (issue #28): an effect is a row of the visual effects table naming a
//! model whose nodes are its emitters, lights and crust hooks, and a tree whose clips are its
//! phases (core's effect reader, DAOLib #181, its `dev/EFFECTS.md`). Built to lib-agent-2's
//! reading of how the engine plays them, in that note's last section, read in the GOG exe; each
//! piece below names the part of the reading it follows.
//!
//! - **Which effects play**: the script world's visual effects (EFFECT_TYPE_VISUAL_EFFECT, kept
//!   on their holder while they last; an instant one handed over once), on the objects drawn. A
//!   creature's crust is creature_core's on spawn (apr_base's Crust_Effect), the Fade's wisps'
//!   3006 among them.
//! - **The phase machine** (`CCVisualEffect`): cast, impact, duration (looping), cessation, done,
//!   past any phase the tree lacks. A stop (the effect gone from its holder) leaves an impact-only
//!   tree to play out; any other fades its duration into its cessation, or ends at once where
//!   there is none; done, the effect is destroyed.
//! - **The clips** drive the nodes' transforms and the emitters' and lights' live values by their
//!   exports, keys found linearly at the time quantised to a 16-bit share of the clip's length,
//!   as the weighted mean of the clips playing, a channel no clip keys back at its rest;
//!   their events (id 16) arm the burst emitters they name.
//! - **Attachment**: a crust row's hooks ("crst") follow the owner's hooks of the same id
//!   (`NodeAttachDependency`); anything else hangs at the owner's root.
//! - **The emitters** spawn, move, age and draw their particles as `ObjectNodeEmitterSprite`
//!   does: in world space (the level's, Z up), each frame one step, a quad a particle, built on
//!   the CPU and drawn with VFX.mat's family (material.rs's [`DaoVfx`]).
//!
//! Not yet: the soft (_DBA depth) family. Ribbons, mesh particles, physics particles and their splats (the blood pools,
//! grease), the emitters' targets, the spawn volumes, the effects' lights, the presimulation and the distortion family
//! are in (below).

use crate::render::material::{
    ATTRIBUTE_VFX_FRAME, DaoDistortion, DaoDistortionParams, DaoVfx, DaoVfxMesh, DaoVfxMeshParams, DaoVfxParams,
    VfxBlend, VfxMeshState,
};
use crate::render::render_path::{AreaLook, PathCamera};
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::{Install, LevelRoot, MaterialDefinitions};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::math::Affine3A;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use daolib_sys::{Effect, EffectRow, Emitter};
use paragon_script::GameMode;
use std::sync::Arc;

pub struct VfxPlugin;

impl Plugin for VfxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EffectLibrary>()
            .init_resource::<Lcg>()
            .add_systems(
                Update,
                (
                    fog_to_materials,
                    start_effects,
                    selection_rings,
                    aim_ring.after(crate::input::aim::AimSystems),
                    land_projectiles,
                    advance_effects,
                    remote_materials,
                )
                    .chain(),
            )
            .add_systems(
                PostUpdate,
                (simulate_emitters, light_meshes, effect_sounds)
                    .after(TransformSystems::Propagate)
                    .after(crate::input::camera_fade::CameraFadeSystems),
            )
            .init_resource::<EffectSounds>()
            .init_resource::<QuadBudget>();
    }
}

/// A crust hook of a creature's model: its MMHNodeCrustHookID (crusts.gda's ids: 1 Default,
/// 2 Right Cast, 3 Left Cast, 4 Root, 5 Head ...), set where level.rs spawns the node.
#[derive(Component, Clone, Copy, Debug)]
pub struct CrustHook(pub u8);

/// A model part's physics file (`<model>.phy`), where level.rs spawns the part: what an effect's emitters with an
/// attachment ("emat") are born on is the shapes of the owner's parts (`bind_shapes`; lib-agent-2's emat notes,
/// 0x0054DD80). `scope` is the entity whose descendants are the part's nodes; `order` the part's place in the
/// merge (a later part's shapes replace an earlier part's under the same bone, 0x00571670); `item` a weapon or shield,
/// an object of its own, not in its wielder's list.
#[derive(Component, Clone, Debug)]
pub struct PhysicsPart {
    pub model: String,
    pub scope: Entity,
    pub order: u32,
    pub item: bool,
}

/// A shape an effect's emitters are born on: its node, its place in the node's frame and its numbers.
struct BoundShape {
    node: Entity,
    local: Affine3A,
    shape: daolib_sys::PhysicsShape,
}

/// A bound shape in the level's space this frame: what PhysX's world getters give the sampler.
#[derive(Clone, Copy, Debug)]
struct WorldShape {
    kind: daolib_sys::ShapeKind,
    /// A capsule's segment ends, a sphere's or box's centre in `a`.
    a: Vec3,
    b: Vec3,
    radius: f32,
    half: Vec3,
    volume: f32,
}

/// An effect's model played on an object by its name, not a row: a projectile's look (prj_base's
/// ModelName, the engine's projectile object with that model). Held while its object lasts: it
/// starts at its duration (the launch plays anim 501, 0x007E80E0), which loops, and it ends with
/// its object.
#[derive(Component, Clone, Debug)]
pub struct ModelEffect(pub String);

/// A model placed by a room (its `.rml`'s model list), any whose hierarchy has emitters, as the engine's loop has no
/// filter on the model's kind: the flames of a candle or a statue's bowl (`fxe_fire_cnd_p`, `fxe_fire_small_p`).
/// `scale` is the record's.
#[derive(Component, Clone, Debug)]
pub struct RoomEffect {
    pub model: String,
    pub scale: f32,
    /// The record's user params (EnvModelUserParamList): the emitters that name one take its value as their
    /// colour (lib-agent-2's flames note, 0x005413E0: mml_vUserColorMultiplier).
    pub params: Vec<(String, [f32; 4])>,
    /// Its EnvModelCutAwayOverride is 2: the slot 0x148 call (0x00546650) set its owner's Object flag bit 8 (+0x260),
    /// so the area's cutoff writes its emitters' opacity (+0x4E0; DAOLib dev/CAMERA.md, "Object flag 8").
    pub cut_away: bool,
}

/// A projectile arrived (scripting/abilities.rs), as `CProjectile`'s states 3 and 4 run it (0x007E6C60,
/// 0x007E6B40, 0x007E6CB0; lib-agent-2's reading): it stays where it stopped for prj_base's
/// ImpactTimeout, then plays its model's cessation, fading over the last 0.75 s with AlphaFade
/// (the cessation's length at least 0.75 s then), and is deleted, its particles with it.
#[derive(Component, Clone, Debug)]
pub struct Landed {
    pub timeout: f32,
    pub alpha_fade: bool,
    /// Seconds since it arrived, then since its removal began.
    pub t: f32,
    /// The removal's length once begun.
    pub ceasing: Option<f32>,
}

impl Landed {
    /// A projectile arrived as prj_base's row gives it: its ImpactTimeout and AlphaFade.
    pub fn of_row(install: &daolib_sys::Index, row: i32) -> Self {
        let cell = |column: &str| {
            install
                .worksheet_cell(PROJECTILES, row, column)
                .ok()
                .and_then(|c| c.number())
                .unwrap_or(0.0)
        };
        Self {
            timeout: cell("ImpactTimeout") as f32,
            alpha_fade: cell("AlphaFade") != 0.0,
            t: 0.0,
            ceasing: None,
        }
    }

    /// Its model's alpha while its removal fades it (state 4, 0x007E6CB0: the model's slot 0x20): as read, over the
    /// whole length, not the 0.75 s. None before the fade.
    pub fn alpha(&self) -> Option<f32> {
        let length = self.ceasing?;
        (self.alpha_fade && length - self.t <= ALPHA_FADE).then(|| (length - self.t.min(length)) / length.max(1e-6))
    }
}

/// m2da_base's Projectiles, prj_base.
const PROJECTILES: i32 = 1006;

/// The fade a projectile's removal ends with (AlphaFade's 0.75 s, 0x00B23A50).
const ALPHA_FADE: f32 = 0.75;

/// The phases in the machine's order, each with its animation's row in the animation tables
/// (the table at 0x00B23D94: vfxcast 500, vfximpact 502, vfxduration 501, vfxcessation 503).
const PHASES: [i32; 4] = [500, 502, 501, 503];
const IMPACT: usize = 1;
const DURATION: usize = 2;
const CESSATION: usize = 3;
const DONE: usize = 4;

/// The blend rate a phase's clip fades in at and the duration's fades out at (the float 3.0 at 0x00AE7130: 0x007E995C,
/// 0x007E99DF): a weight moves by it per second (0x00815130, 0x008151F0; so a whole fade is about a third of a second,
/// inferred from DAOLib ANIMATION.md's rate-to-time reading).
const BLEND_RATE: f32 = 3.0;

/// The longest step the engine takes (0x008107F0: min(now - last, 0.1 s)).
const MOST_STEP: f32 = 0.1;

/// An object's frame delta (`AnimationManager::Update` 0x0080E280, `GetFrameDelta` 0x00810340): the real delta clamped to the
/// most, then scaled; the game clock's is 0 while paused, the real one's goes on. The object's own double +0x2E8 is
/// taken as 1 (nothing here sets it).
pub(crate) fn object_delta(game: &Time<Virtual>, real: &Time<Real>, real_clock: bool) -> f32 {
    if !real_clock && game.is_paused() {
        return 0.0;
    }
    real.delta_secs().min(MOST_STEP) * game.relative_speed()
}

/// A presimulation's step (0x00AF8A3C).
const PRESIMULATE_STEP: f32 = 0.0666;

/// A sprite emitter's most particles: its index buffer's 256 quads (0x00552AFE).
const MOST_PARTICLES: usize = 256;

/// The engine's export tags (core's effect::Parameter) the clips drive.
mod tag {
    pub const ROTATION: u32 = 0;
    pub const TRANSLATION: u32 = 1;
    pub const GOB_ROTATION: u32 = 4;
    pub const GOB_TRANSLATION: u32 = 5;
    pub const LIFE: u32 = 6;
    pub const LIFE_RANGE: u32 = 7;
    pub const BIRTH_RATE: u32 = 8;
    pub const BIRTH_RATE_RANGE: u32 = 9;
    pub const INITIAL_SPEED: u32 = 10;
    pub const INITIAL_SPEED_RANGE: u32 = 11;
    pub const ACCELERATION: u32 = 12;
    pub const GRAVITY: u32 = 13;
    pub const ROTATION_SPEED: u32 = 14;
    pub const ROTATION_SPEED_RANGE: u32 = 15;
    pub const SPAWN_SPREAD_X: u32 = 16;
    pub const SPAWN_SPREAD_Y: u32 = 17;
    pub const MOVEMENT_SPREAD_X: u32 = 18;
    pub const MOVEMENT_SPREAD_Y: u32 = 19;
    pub const MOVEMENT_DELAY: u32 = 20;
    pub const SCALE_RANGE: u32 = 21;
    pub const TARGET_ATTRACTION: u32 = 22;
    pub const TARGET_RADIUS: u32 = 23;
    pub const COLOUR_MULTIPLIER: u32 = 28;
    pub const SCALE_X_MULTIPLIER: u32 = 29;
    pub const SCALE_Y_MULTIPLIER: u32 = 30;
    pub const LIGHT_COLOUR: u32 = 24;
    pub const LIGHT_RADIUS: u32 = 25;
    /// The node's own scale (node +0x110; GetExportValue 0x0055DBE0, DAOLib SCENE.md section 9).
    pub const SCALE: u32 = 27;
    pub const ROTATIONAL_ACCELERATION: u32 = 31;
    pub const WORLD_AXIS_ACCELERATION: u32 = 32;
    pub const REMOTE_TINT: u32 = 33;
    pub const REMOTE_FALLOFF: u32 = 34;
    pub const REMOTE_ALPHA: u32 = 35;
    pub const SPLAT_COLOUR_MULTIPLIER: u32 = 37;
}

/// MSVC's `rand` (`s = s * 0x343FD + 0x269EC3; r = (s >> 16) & 0x7FFF`), which every emitter
/// shares, never seeded (0x0053DF30): the distributions match the game's, not the sequence.
#[derive(Resource)]
struct Lcg(u32);

impl Default for Lcg {
    fn default() -> Self {
        Self(1)
    }
}

impl Lcg {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
        ((self.0 >> 16) & 0x7FFF) as f32
    }

    /// In [0, 1).
    fn unit(&mut self) -> f32 {
        self.next() / 32768.0
    }

    /// In [-1, 1].
    fn signed(&mut self) -> f32 {
        self.next() / 32767.0 * 2.0 - 1.0
    }

    /// In [0, 1], as the spawn volumes and the ribbon draw it (rand / 32767).
    fn u(&mut self) -> f32 {
        self.next() / 32767.0
    }

    /// The draw itself, 0 to 32767, for a choice by `%`.
    fn raw(&mut self) -> u32 {
        self.next() as u32
    }
}

/// A phase's clip: its length, the channels bound to what they drive, its events' emitters.
struct PhaseClip {
    length: f32,
    /// As the file gives it: `GetStopMode` (0x007E9AD0) and FitDurationToVisual (0x0079FA70) count a clip of no length
    /// as none.
    seconds: f32,
    channels: Vec<Channel>,
    /// (seconds, the item of the emitter an event 16 names).
    events: Vec<(f32, usize)>,
}

struct Channel {
    item: usize,
    parameter: u32,
    keys: Vec<(f32, [f32; 4])>,
}

impl PhaseClip {
    /// Time quantised to a 16-bit share of the clip's length, as its keys are.
    fn quantised(&self, time: f32) -> f32 {
        (time / self.length * 65535.0).floor() / 65535.0 * self.length
    }

    /// Its value for what a channel drives, where it keys that.
    fn value(&self, item: usize, parameter: u32, time: f32) -> Option<[f32; 4]> {
        self.channels
            .iter()
            .find(|c| c.item == item && c.parameter == parameter)
            .map(|c| c.sample(time))
    }
}

/// One step of the tree's weighted mean of a channel (0x00810E30: (acc W + v w) / (W + w); a rotation's by the running slerp,
/// 0x00811130).
fn blend_value(parameter: u32, acc: [f32; 4], v: [f32; 4], total: f32, w: f32) -> [f32; 4] {
    let s = w / (total + w);
    if matches!(parameter, tag::ROTATION | tag::GOB_ROTATION) {
        return Quat::from_array(acc).slerp(Quat::from_array(v), s).to_array();
    }
    std::array::from_fn(|i| acc[i] + (v[i] - acc[i]) * s)
}

impl Channel {
    /// The value at a time: linear between the keys, flat past the ends; rotations by nlerp's
    /// sibling, slerp (0x004CBC10 blends them so as rotations).
    fn sample(&self, t: f32) -> [f32; 4] {
        let keys = &self.keys;
        let Some(first) = keys.first() else { return [0.0; 4] };
        if t <= first.0 || keys.len() == 1 {
            return first.1;
        }
        let at = keys.partition_point(|k| k.0 <= t);
        if at >= keys.len() {
            return keys[keys.len() - 1].1;
        }
        let (a, b) = (keys[at - 1], keys[at]);
        let s = ((t - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0);
        if matches!(self.parameter, tag::ROTATION | tag::GOB_ROTATION) {
            let q = Quat::from_array(a.1).slerp(Quat::from_array(b.1), s);
            return q.to_array();
        }
        std::array::from_fn(|i| a.1[i] + (b.1[i] - a.1[i]) * s)
    }
}

/// An effect read once: its row, its model's parts, its phases' clips, each emitter's material.
pub struct EffectAsset {
    row: EffectRow,
    /// vfx_base's Priority (`CCVisualEffect::GetRowPriority` 0x007E9CA0, its column hash 0x76E5BBCB; 0 when missing).
    priority: i32,
    /// Its row's Tint, on its nodes with UseVariationTint (0x00546700).
    tint: Option<Vec4>,
    effect: Effect,
    phases: [Option<PhaseClip>; 4],
    /// By item: an emitter's material, where its family is drawn.
    materials: Vec<Option<VfxMaterial>>,
    /// By item: its splat's material, for a physics emitter with a splat of some width (the batch's maker, 0x0056110C).
    splat_materials: Vec<Option<Handle<DaoVfx>>>,
    /// Its model's mesh nodes (`mshh`) whose material's family is drawn ([`EffectLibrary::effect_meshes`]).
    meshes: Vec<EffectMesh>,
}

/// An effect model's mesh node: the item it hangs from, its chunk and its material.
struct EffectMesh {
    item: usize,
    mesh: Handle<Mesh>,
    material: Handle<DaoVfxMesh>,
}

/// An emitter's material: a sprite family's, or the distortion's.
#[derive(Clone, Debug)]
enum VfxMaterial {
    Sprite(Handle<DaoVfx>),
    Distortion(Handle<DaoDistortion>),
    /// A mesh emitter's: its model's chunks, drawn with the emitter's material ([`EffectLibrary::mesh_particle`]).
    Mesh(Vec<Handle<Mesh>>, Handle<DaoVfxMesh>),
}

/// A particle pool's numbers (`ParticleVertexPool`, constructed at 0x0054FF1B and 0x0054FF59): the 32-byte vertices' quads
/// and the 68-byte's.
const POOL_QUADS: [u32; 2] = [0x3FFF, 5000];

/// The most quads one emitter asks of a pool (+0x40; a shared index buffer's 256).
const MOST_QUADS_A_DRAW: u32 = 0x100;

/// The particle pools' budget, each frame (`ParticleVertexPool` 0x00562500, 0x00562560, 0x00562570).
#[derive(Resource)]
struct QuadBudget {
    /// This frame's share, from what the last frame asked.
    percentage: [u32; 2],
    requested: [u32; 2],
    used: [u32; 2],
}

impl Default for QuadBudget {
    fn default() -> Self {
        Self {
            percentage: [100; 2],
            requested: [0; 2],
            used: [0; 2],
        }
    }
}

impl QuadBudget {
    /// `Allocate`: an emitter's quads as granted, every ask counted, none past the pool's end or over the most a draw.
    fn allocate(&mut self, pool: usize, quads: u32) -> Option<u32> {
        if quads > MOST_QUADS_A_DRAW {
            return None;
        }
        self.requested[pool] += quads;
        let granted = (quads * self.percentage[pool] / 100).max(1);
        if self.used[pool] + granted > POOL_QUADS[pool] {
            return None;
        }
        self.used[pool] += granted;
        Some(granted)
    }

    /// `Unlock` and `Reset`: the next frame's share, a frame late, and the counts begun again.
    fn next_frame(&mut self) {
        for (pool, &capacity) in POOL_QUADS.iter().enumerate() {
            self.percentage[pool] = if self.requested[pool] > capacity {
                capacity * 100 / self.requested[pool]
            } else {
                100
            };
            self.requested[pool] = 0;
            self.used[pool] = 0;
        }
    }
}

/// Every effect and VFX material read, by row and by material object.
#[derive(Resource, Default)]
pub struct EffectLibrary {
    materials: HashMap<String, Option<VfxMaterial>>,
    /// The effect meshes' materials, by material object and tint.
    mesh_materials: HashMap<String, Option<Handle<DaoVfxMesh>>>,
    images: HashMap<String, Option<Handle<Image>>>,
    /// The model effects, by model in lower case.
    models: HashMap<String, Option<Arc<EffectAsset>>>,
    /// The rows read, by ID.
    rows: HashMap<i64, Option<EffectRow>>,
    /// The rows' effects by the model each loads, by row and model in lower case.
    sized: HashMap<(i64, String), Option<Arc<EffectAsset>>>,
    /// Each appearance's PerSpace (apr_base), by its row.
    spaces: HashMap<i32, f32>,
    blanks: Option<(Handle<Image>, Handle<Image>)>,
}

impl EffectLibrary {
    /// A row's effect for an owner of a size (its PerSpace; 0 for anything but a creature), and
    /// the scale it is drawn at: the model of ModelName1 to 3 whose Size is nearest, scaled by
    /// size over Size ([`model_for_size`]).
    fn effect(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        id: i64,
        size: f32,
    ) -> Option<(Arc<EffectAsset>, f32)> {
        let row = self
            .rows
            .entry(id)
            .or_insert_with(|| {
                install
                    .effect_row(id)
                    .map_err(|e| warn!("visual effect {id}: {e}"))
                    .ok()
            })
            .clone()?;
        let (model, ratio) = model_for_size(&row.sizes, size)?;
        let key = (id, model.to_ascii_lowercase());
        if let Some(found) = self.sized.get(&key) {
            return found.clone().map(|a| (a, ratio));
        }
        let made = self.build(install, definitions, assets, look, row, &model);
        if let Err(e) = &made {
            warn!("visual effect {id}: {e}");
        }
        let made = made.ok().map(Arc::new);
        self.sized.insert(key, made.clone());
        made.map(|a| (a, ratio))
    }

    /// A creature's size, its appearance's PerSpace (`CCCreature`'s slot 39, 0x006A21A0).
    fn space_of(&mut self, install: &daolib_sys::Index, appearance: i32) -> f32 {
        *self.spaces.entry(appearance).or_insert_with(|| {
            install
                .worksheet_cell(APPEARANCES, appearance, "PerSpace")
                .ok()
                .and_then(|c| c.number())
                .unwrap_or(0.0) as f32
        })
    }

    /// A model played as an effect, its tree the model's name (as a projectile's model's is).
    fn model_effect(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        model: &str,
    ) -> Option<Arc<EffectAsset>> {
        let key = model.trim().to_ascii_lowercase();
        if let Some(found) = self.models.get(&key) {
            return found.clone();
        }
        let row = EffectRow {
            label: key.clone(),
            kind: "D".into(),
            tree: if install.read(&format!("{key}.anb")).is_ok() {
                key.clone()
            } else {
                String::new()
            },
            ..EffectRow::default()
        };
        let made = self.build(install, definitions, assets, look, row, &key);
        if let Err(e) = &made {
            warn!("model effect {key}: {e}");
        }
        let made = made.ok().map(Arc::new);
        self.models.insert(key, made.clone());
        made
    }

    /// An effect of a row with the model it loads (trimmed, as 0x004C3310 trims it; the name
    /// as given, then with `.mmh`, as 0x005275C0 retries).
    fn build(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        row: EffectRow,
        model: &str,
    ) -> Result<EffectAsset, String> {
        let id = row.id;
        let model = model.trim().to_ascii_lowercase();
        if model.is_empty() {
            return Err("its row names no model".into());
        }
        let file = if model.ends_with(".mmh") {
            model.clone()
        } else {
            format!("{model}.mmh")
        };
        let mut effect = install
            .read(&file)
            .and_then(|b| Effect::parse(&b))
            .map_err(|e| format!("{file}: {e}"))?;
        halve_age_map_scales(&mut effect);
        let tree = format!("{}.anb", row.tree.trim().to_ascii_lowercase());
        let phases = PHASES.map(|animation| {
            if row.tree.trim().is_empty() {
                return None;
            }
            let file = install.anim_clip_in_tree(&tree, animation)?;
            phase_clip(install, &effect, &file)
                .map_err(|e| warn!("visual effect {id}: {file}: {e}"))
                .ok()
        });
        let tint = tint_of(&row.tint);
        let materials = effect
            .items
            .iter()
            .map(|item| {
                let emitter = item.emitter.as_ref()?;
                let tint = tint.filter(|_| emitter.use_variation_tint);
                self.material(install, definitions, assets, look, emitter, tint)
            })
            .collect();
        let splat_materials = effect
            .items
            .iter()
            .map(|item| {
                let emitter = item.emitter.as_ref().filter(|e| e.is_physics_emitter)?;
                let splat = emitter.splat.as_ref().filter(|s| s.width > 0.0)?;
                // A contact sheet's from the splat's flipbook, where it has one (0x00561157).
                let sheet = if splat.flipbook_type != 0 {
                    (splat.flipbook_columns, splat.flipbook_rows)
                } else {
                    (1, 1)
                };
                match self.material_object(install, definitions, assets, look, &splat.material, sheet, None)? {
                    VfxMaterial::Sprite(handle) => Some(handle),
                    _ => None,
                }
            })
            .collect();
        // A row's model only: a model played by its name (a room's placed model, whose meshes the level draws, or a
        // projectile's) keeps its emitters alone.
        let meshes = if id != 0 {
            self.effect_meshes(install, definitions, assets, look, &effect, &file)
        } else {
            Vec::new()
        };
        info!(
            "visual effect {id} {}: {model}, {} emitters, {} meshes, phases {:?}",
            row.label,
            effect.items.iter().filter(|i| i.emitter.is_some()).count(),
            meshes.len(),
            phases.iter().map(Option::is_some).collect::<Vec<_>>()
        );
        let priority = i32::try_from(id)
            .ok()
            .filter(|&id| id != 0)
            .and_then(|id| install.worksheet_cell(VISUAL_EFFECTS, id, "Priority").ok())
            .and_then(|c| c.number())
            .unwrap_or(0.0) as i32;
        Ok(EffectAsset {
            row,
            priority,
            tint,
            effect,
            phases,
            materials,
            splat_materials,
            meshes,
        })
    }

    /// An emitter's material: its material object (`<MMHMaterialObject>.mao`; the library, a
    /// `.mal`, only lists its objects' names), its definition's pass for its semantic, and the
    /// family that draws it, by the pass's shaders. None for a family not drawn yet.
    fn material(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        emitter: &Emitter,
        tint: Option<Vec4>,
    ) -> Option<VfxMaterial> {
        if !emitter.mesh_particle_model.is_empty() {
            return self.mesh_particle(install, definitions, assets, look, emitter);
        }
        self.material_object(
            install,
            definitions,
            assets,
            look,
            &emitter.material,
            (emitter.flipbook_columns, emitter.flipbook_rows),
            tint,
        )
    }

    /// A weapon trail's material (trails.rs): its node's material object, drawn by its first pass, of the sprite
    /// families (Weapontrail.mat's Pass 0: VFX0.vsh and VFX0.psh under DAEmtNorm2SC.sta, SRCALPHA and INVSRCALPHA);
    /// none where that pass is not one of them.
    pub(crate) fn trail_material(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        object: &str,
    ) -> Option<Handle<DaoVfx>> {
        match self.material_object(install, definitions, assets, look, object, (1, 1), None)? {
            VfxMaterial::Sprite(handle) => Some(handle),
            VfxMaterial::Distortion(_) | VfxMaterial::Mesh(..) => None,
        }
    }

    /// A material object's material, for a sheet of `columns` by `rows` frames (an emitter's; a trail's is 1 by 1).
    #[allow(clippy::too_many_arguments)]
    fn material_object(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        object: &str,
        (flipbook_columns, flipbook_rows): (u32, u32),
        tint: Option<Vec4>,
    ) -> Option<VfxMaterial> {
        let object = object.to_ascii_lowercase();
        let key = format!("{object}/{flipbook_columns}x{flipbook_rows}/{tint:?}");
        if let Some(found) = self.materials.get(&key) {
            return found.clone();
        }
        let made = (|| -> Result<VfxMaterial, String> {
            let mao = install
                .read(&format!("{object}.mao"))
                .and_then(|b| daolib_sys::Mao::parse(&b))
                .map_err(|e| format!("{object}.mao: {e}"))?;
            let semantic = mao.semantic();
            let pass = definitions
                .pass(&mao.material(), &semantic)
                .map_err(|e| format!("{object}.mao's pass: {e}"))?;
            let pixel = pass.pixel_shader.to_ascii_lowercase();
            let vertex = pass.vertex_shader.to_ascii_lowercase();
            let parameter = |name: &str| {
                mao.parameters()
                    .into_iter()
                    .find(|p| p.name.eq_ignore_ascii_case(name))
                    .map(|p| p.value)
                    .or_else(|| {
                        pass.parameters
                            .iter()
                            .find(|p| p.name.eq_ignore_ascii_case(name))
                            .map(|p| p.default.clone())
                    })
            };
            let texture_of = |slot: &str| {
                mao.textures()
                    .into_iter()
                    .find(|t| t.slot.eq_ignore_ascii_case(slot))
                    .map(|t| t.resource)
            };
            let (columns, rows) = (flipbook_columns.max(1) as f32, flipbook_rows.max(1) as f32);
            if pixel == "distortiongeom.psh" {
                // DADistortionMask.mat's Particle (DistortionVFX.vsh) and Particle_CS
                // (DistortionVFX_CS.vsh).
                let number = |name: &str, default: f32| {
                    parameter(name)
                        .and_then(|v| v.trim().trim_end_matches(['f', 'F']).parse::<f32>().ok())
                        .unwrap_or(default)
                };
                let normal = texture_of("mml_tDistortion").ok_or_else(|| format!("{object}.mao has no distortion"))?;
                let distortion = self
                    .image(install, &mut assets.images, &normal)
                    .ok_or_else(|| format!("{object}.mao: {normal} not read"))?;
                let (white, _) = self.blanks(&mut assets.images);
                let modifiers = texture_of("mml_tDistortionModifiers")
                    .and_then(|m| self.image(install, &mut assets.images, &m))
                    .unwrap_or(white);
                let sheet = vertex.contains("_cs");
                return Ok(VfxMaterial::Distortion(assets.distortions.add(DaoDistortion {
                    params: DaoDistortionParams {
                        params: Vec4::new(
                            number("mml_fdistortion_magnitude", 5.0),
                            number("mml_fdistortion_invert", 1.0),
                            number("mml_fdistortion_fade_distance", 50.0).max(1e-3),
                            number("mml_fdistortion_fade_multiplier", 0.0),
                        ),
                        contact_sheet: Vec4::new(columns, rows, columns * rows, if sheet { 1.0 } else { 0.0 }),
                    },
                    distortion,
                    modifiers,
                    geometry: false,
                })));
            }
            // The pixel shader's family: vfx0.psh (Blend, Blend_Atm, the _DBA's colour) or
            // vfx0_addv.psh; the alternate decals' drawn with their first decal alone.
            let (addv, volume) = match pixel.as_str() {
                "vfx0.psh" | "vfx0_atm.psh" | "vfx0_dba.psh" | "vfx0_alt.psh" => (false, false),
                "vfx0_addv.psh" | "vfx0_addv_alt.psh" => (true, false),
                "vfx0_volumetexture.psh" => (false, true),
                "vfx0_vt_addv.psh" => (true, true),
                other => return Err(format!("{object}.mao: {semantic}'s {other} is not ported")),
            };
            let lower = semantic.to_ascii_lowercase();
            let blend = if lower.contains("addv") || lower.contains("alternatedecal") {
                VfxBlend::Additive
            } else {
                VfxBlend::Alpha
            };
            // The material's own multiplier, or the effect's tint on a UseVariationTint node
            // (SetTint, 0x00546700, writes the parameter).
            let user_colour = tint.unwrap_or_else(|| {
                parameter("mml_vUserColorMultiplier")
                    .and_then(|v| crate::render::material::vector(&v))
                    .unwrap_or(Vec4::ONE)
            });
            let texture = mao
                .textures()
                .into_iter()
                .find(|t| {
                    let slot = t.slot.to_ascii_lowercase();
                    slot == "mml_tdiffuse" || slot == "mml_tdecal"
                })
                .map(|t| t.resource)
                .ok_or_else(|| format!("{object}.mao has no decal"))?;
            let read = self
                .image(install, &mut assets.images, &texture)
                .ok_or_else(|| format!("{object}.mao: {texture} not read"))?;
            let (blank_2d, blank_3d) = self.blanks(&mut assets.images);
            let (decal, volume_decal) = if volume { (blank_2d, read) } else { (read, blank_3d) };
            // The contact sheet's vertex shader takes (columns, rows, columns times rows) from
            // the emitter's blueprint (0x00560CB7).
            let sheet = vertex.contains("contactsheet") || vertex.contains("_cs");
            let mut params = DaoVfxParams {
                user_colour,
                contact_sheet: Vec4::new(columns, rows, columns * rows, if sheet { 1.0 } else { 0.0 }),
                misc: Vec4::new(
                    0.0,
                    if addv { 1.0 } else { 0.0 },
                    if volume { 1.0 } else { 0.0 },
                    if volume { 1.0 } else { 0.0 },
                ),
                ..default()
            };
            fog_into(&mut params, look);
            Ok(VfxMaterial::Sprite(assets.materials.add(DaoVfx {
                params,
                decal,
                volume: volume_decal,
                blend,
            })))
        })();
        let made = made.map_err(|e| warn!("{e}")).ok();
        self.materials.insert(key, made.clone());
        made
    }

    /// A mesh emitter's look (0x00592C60 asks for "ChunkyParticle_" + its model; 0x00583420 lays the emitter's material
    /// over the model's own): every chunk of the model's mesh. None for a model not read (fxp_spirit_spawn_p's stray "0").
    fn mesh_particle(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        emitter: &Emitter,
    ) -> Option<VfxMaterial> {
        let model = emitter.mesh_particle_model.trim().to_ascii_lowercase();
        let bytes = install.read(&format!("{model}.mmh")).ok()?;
        let parsed = daolib_sys::Model::parse(&bytes).ok()?;
        let mut file = parsed.mesh_file().trim().to_ascii_lowercase();
        if !file.ends_with(".msh") {
            file.push_str(".msh");
        }
        let mesh = install.read(&file).and_then(|b| daolib_sys::Mesh::parse(&b)).ok()?;
        let chunks: Vec<Handle<Mesh>> = (0..mesh.chunk_count())
            .filter_map(|c| crate::world::level::build_chunk(&mesh, c, false))
            .map(|(built, _, _)| assets.meshes.add(built))
            .collect();
        if chunks.is_empty() {
            return None;
        }
        let material = self.mesh_material(install, definitions, assets, look, &emitter.material)?;
        Some(VfxMaterial::Mesh(chunks, material))
    }

    /// The mesh nodes (`mshh`) of an effect's model, as any model's are read (its `.mmh`'s nodes and the chunks of its
    /// `.msh`), each hung from the effect's item of its name; those whose material's family is not drawn are left out.
    #[allow(clippy::too_many_arguments)]
    fn effect_meshes(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        effect: &Effect,
        file: &str,
    ) -> Vec<EffectMesh> {
        if !effect.items.iter().any(|i| i.kind == "mshh") {
            return Vec::new();
        }
        let Ok(bytes) = install.read(file) else {
            return Vec::new();
        };
        let Ok(model) = daolib_sys::Model::parse(&bytes) else {
            return Vec::new();
        };
        let msh = |name: &str| {
            let mut name = name.trim().to_ascii_lowercase();
            if !name.ends_with(".msh") {
                name.push_str(".msh");
            }
            name
        };
        let mesh_file = msh(&model.mesh_file());
        // A VFX mesh node (MMHMeshIsVFXMesh) names the .msh its chunk is in (MMHNodeMeshName): the aimed ability's marks
        // (fxg_aoe_p's Indicator, in fx_l_plane.msh; #340), whose model's own .msh is empty.
        let own_files = node_mesh_files(&bytes);
        let mut files: HashMap<String, Option<daolib_sys::Mesh>> = HashMap::new();
        let mut made = Vec::new();
        for node in model.nodes() {
            let Some(mesh) = node.mesh.as_ref() else { continue };
            let Some(item) = effect
                .items
                .iter()
                .position(|i| i.kind == "mshh" && i.name.eq_ignore_ascii_case(&node.name))
            else {
                continue;
            };
            let name = own_files
                .get(&node.name.to_ascii_lowercase())
                .map_or_else(|| mesh_file.clone(), |f| msh(f));
            let chunks = files.entry(name.clone()).or_insert_with(|| {
                install
                    .read(&name)
                    .and_then(|b| daolib_sys::Mesh::parse(&b))
                    .map_err(|e| warn!("{file}: its meshes' {name} not read: {e}"))
                    .ok()
            });
            let Some(chunks) = chunks.as_ref() else { continue };
            let Some(chunk) =
                (0..chunks.chunk_count()).find(|&c| chunks.chunk_name(c).eq_ignore_ascii_case(&mesh.chunk))
            else {
                continue;
            };
            let Some((built, _, _)) = crate::world::level::build_chunk(chunks, chunk, false) else {
                continue;
            };
            let Some(material) = self.mesh_material(install, definitions, assets, look, &mesh.material) else {
                continue;
            };
            made.push(EffectMesh {
                item,
                mesh: assets.meshes.add(built),
                material,
            });
        }
        made
    }

    /// An effect mesh's material: its material object's pass, drawn where it is VFX.mat's Chunky family
    /// (VFXChunky0.psh) or GeneralGui.mat's reticles (Reticle.psh, ReticleTint.psh). The row's tint is not laid on
    /// it (whether a mesh node's UseVariationTint takes it, as an emitter's does, is not read).
    fn mesh_material(
        &mut self,
        install: &daolib_sys::Index,
        definitions: &daolib_sys::Materials,
        assets: &mut VfxAssets,
        look: &AreaLook,
        object: &str,
    ) -> Option<Handle<DaoVfxMesh>> {
        let object = object.to_ascii_lowercase();
        if let Some(found) = self.mesh_materials.get(&object) {
            return found.clone();
        }
        let made = (|| -> Result<Handle<DaoVfxMesh>, String> {
            let mao = install
                .read(&format!("{object}.mao"))
                .and_then(|b| daolib_sys::Mao::parse(&b))
                .map_err(|e| format!("{object}.mao: {e}"))?;
            let semantic = mao.semantic();
            let pass = definitions
                .pass(&mao.material(), &semantic)
                .map_err(|e| format!("{object}.mao's pass: {e}"))?;
            let pixel = pass.pixel_shader.to_ascii_lowercase();
            let parameter = |name: &str| {
                mao.parameters()
                    .into_iter()
                    .find(|p| p.name.eq_ignore_ascii_case(name))
                    .map(|p| p.value)
                    .or_else(|| {
                        pass.parameters
                            .iter()
                            .find(|p| p.name.eq_ignore_ascii_case(name))
                            .map(|p| p.default.clone())
                    })
            };
            let number = |name: &str, default: f32| {
                parameter(name)
                    .and_then(|v| v.trim().trim_end_matches(['f', 'F']).parse::<f32>().ok())
                    .unwrap_or(default)
            };
            let lower = semantic.to_ascii_lowercase();
            let (family, state) = match pixel.as_str() {
                "vfxchunky0.psh" => (
                    0.0,
                    if lower.contains("addv") {
                        VfxMeshState::Additive
                    } else if lower.contains("blend") {
                        VfxMeshState::Blend
                    } else {
                        VfxMeshState::Opaque
                    },
                ),
                "reticle.psh" => (1.0, VfxMeshState::Reticle),
                "reticletint.psh" => (2.0, VfxMeshState::Reticle),
                other => {
                    return Err(format!(
                        "{object}.mao: {semantic}'s {other} is not ported for an effect's mesh"
                    ));
                }
            };
            let texture = mao
                .textures()
                .into_iter()
                .find(|t| {
                    let slot = t.slot.to_ascii_lowercase();
                    slot == "mml_tdiffuse" || slot == "mml_tdecal"
                })
                .map(|t| t.resource)
                .ok_or_else(|| format!("{object}.mao has no decal"))?;
            let decal = self
                .image(install, &mut assets.images, &texture)
                .ok_or_else(|| format!("{object}.mao: {texture} not read"))?;
            let user_colour = parameter("mml_vUserColorMultiplier")
                .and_then(|v| crate::render::material::vector(&v))
                .unwrap_or(Vec4::ONE);
            let mut fog = DaoVfxParams::default();
            fog_into(&mut fog, look);
            Ok(assets.mesh_materials.add(DaoVfxMesh {
                params: DaoVfxMeshParams {
                    user_colour,
                    external_colour: Vec4::ONE,
                    fog_colour: fog.fog_colour,
                    misc: Vec4::new(
                        fog.misc.x,
                        number("mml_fOpacityMultiplier", 1.0),
                        number("mml_fStartAlphaFresnel", 0.0),
                        number("mml_fEndAlphaFresnel", 1.0),
                    ),
                    family: Vec4::new(
                        number("mml_fInvertAlphaFresnel", 0.0),
                        family,
                        if family > 0.5 { 1.0 } else { 0.0 },
                        0.0,
                    ),
                },
                decal,
                state,
            }))
        })();
        let made = made.map_err(|e| warn!("{e}")).ok();
        self.mesh_materials.insert(object, made.clone());
        made
    }

    /// A white texel of each dimension, bound where a family samples the other.
    fn blanks(&mut self, images: &mut Assets<Image>) -> (Handle<Image>, Handle<Image>) {
        if let Some(made) = &self.blanks {
            return made.clone();
        }
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
        let mut blank = |dimension| {
            images.add(Image::new_fill(
                Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                dimension,
                &[255, 255, 255, 255],
                TextureFormat::Rgba8Unorm,
                RenderAssetUsages::RENDER_WORLD,
            ))
        };
        let made = (blank(TextureDimension::D2), blank(TextureDimension::D3));
        self.blanks = Some(made.clone());
        made
    }

    /// A texture bound as stored (the shader works in the game's gamma space), tiling.
    fn image(&mut self, install: &daolib_sys::Index, images: &mut Assets<Image>, name: &str) -> Option<Handle<Image>> {
        let mut file = name.to_ascii_lowercase();
        if !file.ends_with(".dds") {
            file.push_str(".dds");
        }
        if let Some(found) = self.images.get(&file) {
            return found.clone();
        }
        // As stored, for the game's shaders. A volume's frames loop through its depth, as the sampler's wrap loops them.
        let made = crate::world::level::read_image(install, &file, false)
            .map(|mut image| {
                image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    address_mode_u: ImageAddressMode::Repeat,
                    address_mode_v: ImageAddressMode::Repeat,
                    address_mode_w: ImageAddressMode::Repeat,
                    ..ImageSamplerDescriptor::linear()
                });
                image
            })
            .map(|image| images.add(image))
            .map_err(|e| warn!("{file}: {e}"))
            .ok();
        self.images.insert(file, made.clone());
        made
    }
}

/// The level's fog in a VFX material: mml_vFogParams as the level's shaders take it.
fn fog_into(params: &mut DaoVfxParams, look: &AreaLook) {
    match look.fog {
        Some((colour, intensity, cap)) => {
            params.fog_colour = colour.extend(intensity * intensity);
            params.misc.x = 1.0 - cap;
        }
        None => {
            params.fog_colour = Vec4::ZERO;
            params.misc.x = 0.0;
        }
    }
}

/// A phase's clip, its channels bound by the exports they name (a channel naming none is
/// ignored, as the engine ignores it), and its events (`<clip>.evt` beside it).
fn phase_clip(install: &daolib_sys::Index, effect: &Effect, file: &str) -> Result<PhaseClip, String> {
    let clip = install
        .read(file)
        .and_then(|b| daolib_sys::Clip::parse(&b))
        .map_err(|e| e.to_string())?;
    let mut channels = Vec::new();
    for channel in clip.channels {
        let name = format!("{}_{}", channel.node, channel.what);
        let bound = effect.items.iter().enumerate().find_map(|(i, item)| {
            item.exports
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(&name))
                .map(|e| (i, e.parameter))
        });
        // The splat's colour multiplier is keyed by the pools' clips with no export of tag 37 in their models; the blueprint's
        // alpha (+0x26C) is 0 there (`FillSplats` 0x00540090 multiplies by it), so the channel is taken as bound by its
        // name, by which 0x0055D770 knows it: inferred.
        let bound = bound.or_else(|| {
            channel
                .what
                .eq_ignore_ascii_case("splatcolormultiplier")
                .then(|| {
                    effect
                        .items
                        .iter()
                        .position(|i| i.emitter.is_some() && i.name.eq_ignore_ascii_case(&channel.node))
                })
                .flatten()
                .map(|i| (i, tag::SPLAT_COLOUR_MULTIPLIER))
        });
        if let Some((item, parameter)) = bound
            && !channel.keys.is_empty()
        {
            channels.push(Channel {
                item,
                parameter,
                keys: channel.keys,
            });
        }
    }
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.id == 16)
        .filter_map(|e| {
            let item = effect
                .items
                .iter()
                .position(|i| i.emitter.is_some() && i.name.eq_ignore_ascii_case(&e.text))?;
            Some((e.time as f32, item))
        })
        .collect();
    Ok(PhaseClip {
        length: clip.length.max(1e-3),
        seconds: clip.length,
        channels,
        events,
    })
}

/// An emitter's live values: the blueprint's, as the clips' channels set them (a key replaces
/// the value: the wisp's duration keys its model's own). Angles in radians.
#[derive(Clone, Debug)]
struct Live {
    birth_rate: f32,
    birth_rate_range: f32,
    life: f32,
    life_range: f32,
    scale_range: f32,
    speed: f32,
    speed_range: f32,
    acceleration: f32,
    gravity: f32,
    spin: f32,
    spin_range: f32,
    spin_acceleration: f32,
    spawn_spread: Vec2,
    movement_spread: Vec2,
    movement_delay: f32,
    colour: Vec4,
    scale_x: f32,
    scale_y: f32,
    world_acceleration: Vec3,
    /// The splat's colour multiplier (+0x260; that clip tag 37 drives it is inferred).
    splat_colour: Vec4,
    /// TargetAttraction and TargetRadius (live +0x390, +0x394; clip tags 22 and 23).
    attraction: f32,
    radius: f32,
}

impl Live {
    /// The maker's copy (0x00560A0E): the physics maker (0x00560E10) copies no acceleration or rotational acceleration
    /// and forces the movement spread to 0 (0x00560F33-0x00560F39).
    fn of(e: &Emitter) -> Self {
        let mut live = Self::blueprint(e);
        if e.is_physics_emitter {
            live.acceleration = 0.0;
            live.spin_acceleration = 0.0;
            live.movement_spread = Vec2::ZERO;
        }
        live
    }

    fn blueprint(e: &Emitter) -> Self {
        Self {
            birth_rate: e.birth_rate,
            birth_rate_range: e.birth_rate_range,
            life: e.life,
            life_range: e.life_range,
            scale_range: e.scale_range,
            speed: e.initial_speed,
            speed_range: e.initial_speed_range,
            acceleration: e.acceleration,
            gravity: e.gravity_multiplier,
            spin: e.initial_rotation_speed,
            spin_range: e.initial_rotation_speed_range,
            spin_acceleration: e.rotational_acceleration,
            // The spreads are degrees in the file, made radians (0x00592C60).
            spawn_spread: Vec2::new(e.spawn_spread_x, e.spawn_spread_y) * std::f32::consts::PI / 180.0,
            movement_spread: Vec2::new(e.movement_spread_x, e.movement_spread_y) * std::f32::consts::PI / 180.0,
            movement_delay: e.inv_movement_spread_update_delay,
            colour: Vec4::from_array(e.age_map_colour_multiplier),
            scale_x: e.age_map_scale_x_multiplier,
            scale_y: e.age_map_scale_y_multiplier,
            world_acceleration: Vec3::from_array(e.world_axis_acceleration),
            splat_colour: e
                .splat
                .as_ref()
                .map_or(Vec4::ONE, |s| Vec4::from_array(s.colour_multiplier)),
            attraction: e.target_attraction,
            radius: e.target_radius,
        }
    }

    /// What `set` writes, as a key gives it: a channel's rest for the clips that do not key it.
    fn value(&self, parameter: u32) -> [f32; 4] {
        let radians = 180.0 / std::f32::consts::PI;
        let one = |x: f32| [x, 0.0, 0.0, 0.0];
        match parameter {
            tag::LIFE => one(self.life),
            tag::LIFE_RANGE => one(self.life_range),
            tag::BIRTH_RATE => one(self.birth_rate),
            tag::BIRTH_RATE_RANGE => one(self.birth_rate_range),
            tag::INITIAL_SPEED => one(self.speed),
            tag::INITIAL_SPEED_RANGE => one(self.speed_range),
            tag::ACCELERATION => one(self.acceleration),
            tag::GRAVITY => one(self.gravity),
            tag::ROTATION_SPEED => one(self.spin),
            tag::ROTATION_SPEED_RANGE => one(self.spin_range),
            tag::SPAWN_SPREAD_X => one(self.spawn_spread.x * radians),
            tag::SPAWN_SPREAD_Y => one(self.spawn_spread.y * radians),
            tag::MOVEMENT_SPREAD_X => one(self.movement_spread.x * radians),
            tag::MOVEMENT_SPREAD_Y => one(self.movement_spread.y * radians),
            tag::MOVEMENT_DELAY => one(self.movement_delay),
            tag::SCALE_RANGE => one(self.scale_range),
            tag::COLOUR_MULTIPLIER => self.colour.to_array(),
            tag::SPLAT_COLOUR_MULTIPLIER => self.splat_colour.to_array(),
            tag::SCALE_X_MULTIPLIER => one(self.scale_x),
            tag::SCALE_Y_MULTIPLIER => one(self.scale_y),
            tag::ROTATIONAL_ACCELERATION => one(self.spin_acceleration),
            tag::WORLD_AXIS_ACCELERATION => self.world_acceleration.extend(0.0).to_array(),
            tag::TARGET_ATTRACTION => one(self.attraction),
            tag::TARGET_RADIUS => one(self.radius),
            _ => [0.0; 4],
        }
    }

    fn set(&mut self, parameter: u32, v: [f32; 4]) {
        let degrees = std::f32::consts::PI / 180.0;
        match parameter {
            tag::LIFE => self.life = v[0],
            tag::LIFE_RANGE => self.life_range = v[0],
            tag::BIRTH_RATE => self.birth_rate = v[0],
            tag::BIRTH_RATE_RANGE => self.birth_rate_range = v[0],
            tag::INITIAL_SPEED => self.speed = v[0],
            tag::INITIAL_SPEED_RANGE => self.speed_range = v[0],
            tag::ACCELERATION => self.acceleration = v[0],
            tag::GRAVITY => self.gravity = v[0],
            tag::ROTATION_SPEED => self.spin = v[0],
            tag::ROTATION_SPEED_RANGE => self.spin_range = v[0],
            tag::SPAWN_SPREAD_X => self.spawn_spread.x = v[0] * degrees,
            tag::SPAWN_SPREAD_Y => self.spawn_spread.y = v[0] * degrees,
            tag::MOVEMENT_SPREAD_X => self.movement_spread.x = v[0] * degrees,
            tag::MOVEMENT_SPREAD_Y => self.movement_spread.y = v[0] * degrees,
            tag::MOVEMENT_DELAY => self.movement_delay = v[0],
            tag::SCALE_RANGE => self.scale_range = v[0],
            tag::COLOUR_MULTIPLIER => self.colour = Vec4::from_array(v),
            tag::SPLAT_COLOUR_MULTIPLIER => self.splat_colour = Vec4::from_array(v),
            tag::SCALE_X_MULTIPLIER => self.scale_x = v[0],
            tag::SCALE_Y_MULTIPLIER => self.scale_y = v[0],
            tag::ROTATIONAL_ACCELERATION => self.spin_acceleration = v[0],
            tag::WORLD_AXIS_ACCELERATION => self.world_acceleration = Vec3::new(v[0], v[1], v[2]),
            tag::TARGET_ATTRACTION => self.attraction = v[0],
            tag::TARGET_RADIUS => self.radius = v[0],
            _ => {}
        }
    }
}

/// A particle (0x80 bytes in the engine): in the level's space.
#[derive(Clone, Copy, Debug)]
struct Particle {
    position: Vec3,
    velocity: Vec3,
    /// A physics particle's body velocity: the exe reads only the body's position back (0x00554220), so `velocity`
    /// keeps its birth value, which the facing modes read.
    body: Vec3,
    age: f32,
    /// 1 / its life; -1 for one that never ages out.
    inv_life: f32,
    size: f32,
    /// Revolutions a second.
    spin: f32,
    angle: f32,
    frame: f32,
    /// Its axes where its facing fixes them at birth (BillboardToEmitterZ).
    axes: (Vec3, Vec3),
}

/// A point light of an effect ("nplt") as it runs: its live colour and radius (its clips' tags 24
/// and 25 write them, 0x0053C890), whom it lights (MMHNodeLightAffectDomain: 1 the figures, 0 or
/// 2 the level and its props), and the enhanced path's light for it.
struct LightSim {
    item: usize,
    colour: Vec4,
    radius: f32,
    domain: u32,
    /// The effect's tint where the light takes it (`ObjectNodeLight::Color`, 0x0053CD90), else 1.
    tint: Vec4,
    enhanced: Option<Entity>,
}

/// An emitter as it runs: its particles, its live values, its place last step and now.
struct EmitterSim {
    item: usize,
    live: Live,
    /// Its live values at rest: what a channel falls back to with no clip keying it.
    rest: Live,
    particles: Vec<Particle>,
    /// The spawn count's carry (0x0053EC80).
    carry: f32,
    /// A burst's arming by an event (+0x410).
    armed: bool,
    /// Its world place and turn, and its inheritance frame's, the step before.
    previous: Option<(Affine3A, Affine3A)>,
    /// A ribbon's own state, made at its first step.
    ribbon: Option<Ribbon>,
    /// Its distance fade (+0x4F4), 1 at first: a second from shown to gone.
    fade: f32,
    /// The shapes its particles are born on, in the level's space this frame, and each one's carry of the births
    /// not yet whole (0x005420F0's per-record accumulator).
    shapes: Vec<WorldShape>,
    shares: Vec<f32>,
    /// A mesh emitter's particles as drawn, one entity each with a material of its own for its colour.
    chunky: Vec<(Entity, Handle<DaoVfxMesh>)>,
    /// Its splats, at most [`MOST_SPLATS`], and the entity drawing them.
    splats: Vec<SplatRecord>,
    splat_mesh: Option<(Entity, Handle<Mesh>)>,
    /// The entity drawing its quads, under the level's root.
    mesh_entity: Entity,
    mesh: Handle<Mesh>,
}

/// An effect playing: its asset, its phase and the time in it, the object it is on, its nodes.
#[derive(Component)]
pub struct VisualEffect {
    asset: Arc<EffectAsset>,
    phase: usize,
    time: f32,
    /// Its phase's clip's weight, from 0 at the blend rate (0x007E9950).
    weight: f32,
    /// The duration's clip fading out under the cessation's (0x007E99D0).
    leaving: Option<Leaving>,
    /// The channels (item, tag) of every clip it has played: a clip's tracks are bound the first frame its weight is
    /// above 0 (0x00814340, 0x0054D380), and from then on the channel is evaluated each frame (0x00544270), to its rest
    /// where no active clip keys it (0x00544410). That the binding outlives the clip is inferred.
    bound: Vec<(usize, u32)>,
    /// An instant effect's time left (FitDurationToVisual 0x0079FA70: made temporary), then stopped.
    stop_after: Option<f32>,
    /// Taken off its holder (the visual's handle cleared, 0x007A0150): no longer a candidate for the top effect, though an
    /// impact-only one plays on.
    removed: bool,
    /// Whether `remote_materials` has seen it attached, and removed.
    remote_attached: bool,
    remote_removed: bool,
    /// The holder and the effect's id on it in the script world; None for an instant effect.
    key: Option<(u32, i32)>,
    /// Held while its owner lasts (a model effect): past its last phase it keeps a duration.
    held: bool,
    stopping: bool,
    /// By item.
    nodes: Vec<Entity>,
    rest: Vec<Transform>,
    /// The top entity: the owner's child.
    root: Entity,
    emitters: Vec<EmitterSim>,
    /// This frame's step, for the emitters.
    step: f32,
    /// The object it is on.
    owner: Entity,
    /// Its model's scale (the owner object's +0x5C the sprite fill squares).
    scale: f32,
    /// Its model's alpha (a projectile's removal fade), times every particle's.
    opacity: f32,
    /// A room model whose owner has Object flag bit 8 (`RoomEffect::cut_away`): the area's cutoff is its emitters' opacity.
    cut_away: bool,
    lights: Vec<LightSim>,
    /// The owner's shapes the emitters with an attachment are born on, bound once at the effect's start.
    shapes: Vec<BoundShape>,
    /// The place an effect at a location is made at (its owner, gone with it): see [`LocationAnchor`].
    anchor: Option<Entity>,
    /// Its remote material's live values: the model's, as its clips' channels 33 to 35 write them (RemoteMaterialTintColor,
    /// FresnelFalloff and Alpha are bound live to the remote material's own fields: lib-agent-2's reading, 0x0055D9A0,
    /// 0x00542A50).
    remote: Option<daolib_sys::RemoteMaterial>,
}

/// The duration's clip fading out as the cessation's fades in.
struct Leaving {
    time: f32,
    weight: f32,
}

/// The place of a visual effect held by an area, applied at a location (Engine_ApplyEffectAtLocation), or of an
/// area of effect's visual: the area's slot 0x3C (`CCArea::vfunction16`, its call to 0x0079F540 at 0x0067AB96) makes it
/// with the effect's vector 0 and 1, and its slot 0x40 (`CCArea::vfunction17`) hands both to `VfxManager::Place`,
/// whose maker (0x0079E8A0) sets the effect's position (0x007E9A10) and its orientation (slot 0x1C0). The script
/// world keeps the orientation as a facing, turned about z as an object's is.
#[derive(Component)]
pub struct LocationAnchor;

/// What an effect's start reads to find its owner's shapes and the weapons drawn on it.
#[derive(bevy::ecs::system::SystemParam)]
struct Physics<'w, 's> {
    parts: Query<'w, 's, &'static PhysicsPart>,
    names: Query<'w, 's, &'static Name>,
    weapons: crate::creature::figure::Figured<'w, 's, &'static crate::world::level::Weapons>,
}

/// The shapes the owner's emitters are born on (0x0054DD80 BindEmittersToPhysics, once at the attach): the physics
/// shapes of the owner's parts that allow it. A humanoid's parts are merged into one object, each part's rigid body
/// replacing its bone's (0x00571670), so a later part's shapes under a bone take the place of an earlier part's; a
/// weapon or shield is an object of its own (`item`), with its own list.
fn bind_shapes(
    install: &daolib_sys::Index,
    owner: Entity,
    item: bool,
    children: &Query<&Children>,
    physics: &Physics,
) -> Vec<BoundShape> {
    let mut parts: Vec<&PhysicsPart> = children
        .iter_descendants(owner)
        .filter_map(|e| physics.parts.get(e).ok())
        .filter(|p| p.item == item)
        .collect();
    parts.sort_by_key(|p| p.order);
    let mut by_node: HashMap<String, Vec<BoundShape>> = HashMap::new();
    for part in parts {
        let Ok(bytes) = install.read(&format!("{}.phy", part.model.to_ascii_lowercase())) else {
            continue;
        };
        let shapes = daolib_sys::physics_shapes(&bytes);
        if shapes.is_empty() {
            continue;
        }
        let mut nodes: HashMap<String, Entity> = HashMap::new();
        for e in children.iter_descendants(part.scope) {
            if let Ok(name) = physics.names.get(e) {
                nodes.entry(name.as_str().to_ascii_lowercase()).or_insert(e);
            }
        }
        let mut own: HashMap<String, Vec<BoundShape>> = HashMap::new();
        for shape in shapes {
            let key = shape.node.to_ascii_lowercase();
            let Some(&node) = nodes.get(&key) else { continue };
            let list = own.entry(key).or_default();
            if shape.allow_emitter_spawn && shape.kind != daolib_sys::ShapeKind::Other {
                let q = shape.rotation;
                let local = Affine3A::from_rotation_translation(
                    Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize(),
                    Vec3::from_array(shape.position),
                );
                list.push(BoundShape { node, local, shape });
            }
        }
        by_node.extend(own);
    }
    by_node.into_values().flatten().collect()
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct VfxAssets<'w> {
    materials: ResMut<'w, Assets<DaoVfx>>,
    mesh_materials: ResMut<'w, Assets<DaoVfxMesh>>,
    distortions: ResMut<'w, Assets<DaoDistortion>>,
    images: ResMut<'w, Assets<Image>>,
    pub(crate) meshes: ResMut<'w, Assets<Mesh>>,
}

/// A new area's fog in every VFX material read.
fn fog_to_materials(look: Res<AreaLook>, library: Res<EffectLibrary>, mut materials: ResMut<Assets<DaoVfx>>) {
    if !look.is_changed() {
        return;
    }
    for material in library.materials.values().flatten() {
        let VfxMaterial::Sprite(handle) = material else {
            continue;
        };
        if let Some(mut m) = materials.get_mut(handle) {
            fog_into(&mut m.params, &look);
        }
    }
}

/// Starts each visual effect the script world keeps on an object drawn, and the instant ones it
/// handed over; stops each whose effect is gone from its holder (death takes a crust: effects.rs).
#[allow(clippy::too_many_arguments)]
fn start_effects(
    mut commands: Commands,
    mut world: ResMut<ScriptWorld>,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    look: Res<AreaLook>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    objects: Query<(Entity, &ScriptObject)>,
    children: Query<&Children>,
    hooks: Query<&CrustHook>,
    physics: Physics,
    roots: Query<Entity, With<LevelRoot>>,
    mut playing: Query<(Entity, &mut VisualEffect)>,
    models: Query<(Entity, &ModelEffect), Added<ModelEffect>>,
    room_models: Query<(Entity, &RoomEffect), Added<RoomEffect>>,
    mut made: Local<HashMap<(u32, i32), Option<Entity>>>,
) {
    let Ok(level_root) = roots.single() else { return };
    // The room's effect models (the candles' and statue bowls' fires): played from their placement, for as long as
    // the room lasts (lib-agent-2's dev note on the flames, 2026-10-20: 0x005CEA80 loops the .rml's records and
    // 0x0053A510 adds each to the scene, which presimulates it).
    for (owner, room) in &room_models {
        let Some(asset) = library.model_effect(&install.0, &definitions.0, &mut assets, &look, &room.model) else {
            continue;
        };
        if !asset.effect.items.iter().any(|i| i.emitter.is_some()) {
            continue;
        }
        let mut effect = spawn_effect(
            &mut commands,
            &mut assets.meshes,
            asset,
            owner,
            &[],
            level_root,
            None,
            1.0,
        );
        // The placement's scale is on the owner's transform, so the nodes' places follow it; the sprites' sizes
        // take it as the object's own (twice, as read).
        effect.scale = room.scale;
        effect.cut_away = room.cut_away;
        for sim in &mut effect.emitters {
            let name = &effect.asset.effect.items[sim.item]
                .emitter
                .as_ref()
                .map(|e| e.user_param_name.clone());
            if let Some(name) = name.as_ref().filter(|n| !n.is_empty())
                && let Some((_, value)) = room.params.iter().find(|(n, _)| n.eq_ignore_ascii_case(name))
            {
                sim.live.colour *= Vec4::from_array(*value);
                sim.rest.colour *= Vec4::from_array(*value);
            }
        }
        effect.held = true;
        if effect.asset.phases[DURATION].is_some() {
            effect.phase = DURATION;
        }
        commands.spawn((Name::new(format!("vfx {} on {owner}", room.model)), effect));
    }
    for (owner, model) in &models {
        let Some(asset) = library.model_effect(&install.0, &definitions.0, &mut assets, &look, &model.0) else {
            continue;
        };
        let mut effect = spawn_effect(
            &mut commands,
            &mut assets.meshes,
            asset,
            owner,
            &[],
            level_root,
            None,
            1.0,
        );
        effect.held = true;
        if effect.asset.phases[DURATION].is_some() {
            effect.phase = DURATION;
        }
        commands.spawn((Name::new(format!("vfx {} on {owner}", model.0)), effect));
    }
    let mut drawn: HashMap<u32, Entity> = objects.iter().map(|(e, o)| (o.0, e)).collect();
    // A weapon or shield its wielder has equipped is an owner of its own for the effects added to the item
    // (AddItemVisualEffect): the drawn model, by the slot (inventory 0 and 1, the appearance's 3 and 4).
    let mut items: std::collections::HashSet<u32> = std::collections::HashSet::new();
    for (entity, object) in &objects {
        let (Some(wielded), Some(creature)) = (physics.weapons.of(entity), world.0.get(object.0)) else {
            continue;
        };
        for (inventory, slot) in [(0, 3), (1, 4)] {
            if let Some(&item) = creature.equipped.get(&inventory)
                && let Some(w) = wielded.0.iter().find(|w| w.slot == slot)
            {
                drawn.insert(item, w.holder);
                items.insert(item);
            }
        }
    }
    // (holder, effect id, row).
    let mut wanted: Vec<(u32, i32, i64)> = Vec::new();
    for (&object, _) in &drawn {
        let Some(o) = world.0.get(object) else { continue };
        // An inactive object draws none of its effects (issue #92: the Fade's inactive wisps' 3006, demons and
        // exit's 1117 at the start). SetActive(false) (0x00698CD0) hides the object (slot +0x13C, 0x0069A950)
        // and calls slot +0x8C, which through 0x0079EC20 takes every client effect whose owner (+0x450) or crust
        // target (+0x454) it is off its owner at once (0x0079DF10: detached and pooled, no cessation); the
        // hide's slot +0x108 (0x0069A950 out of explore and combat, 0x00695A90 at the fade's end) calls +0x8C
        // again. The effect's placing (0x00697830) makes no picture unless the owner's graphics object (+0x154)
        // is placed (0x00694FC0) or its slot +0x14 answers. The game effect itself is kept, so its picture is
        // made again once the object is active: inferred (the activation's 0x006978F0 is not read through).
        if !o.active {
            continue;
        }
        for e in &o.effects {
            if let Some(row) = visual_of(e) {
                wanted.push((object, e.id, row));
            }
        }
    }
    // The effects the shown area holds, applied at a location: each drawn at its place (`LocationAnchor`).
    let mut places: HashMap<(u32, i32), ([f32; 3], f32)> = HashMap::new();
    let area = world
        .0
        .get(paragon_script::controlled(&world.0))
        .map_or(paragon_script::OBJECT_INVALID, |o| o.area);
    if let Some(a) = world.0.get(area) {
        for e in &a.effects {
            if let (Some(row), Some(&at)) = (visual_of(e), e.vectors.first()) {
                wanted.push((area, e.id, row));
                places.insert((area, e.id), (at, e.vectors.get(1).map_or(0.0, |v| v[0])));
            }
        }
    }
    let now = world.0.now;
    // A visual is made once for its effect (+0x74 kept, 0x007A00A0), so one that has played out is not made again; made
    // again only once its object has come back or its figure is another.
    made.retain(|key, owner| {
        wanted.iter().any(|w| (w.0, w.1) == *key) && owner.is_none_or(|o| drawn.get(&key.0) == Some(&o))
    });
    let mut have: std::collections::HashSet<(u32, i32)> = made.keys().copied().collect();
    for (entity, mut effect) in &mut playing {
        let Some(key) = effect.key else { continue };
        have.insert(key);
        if !wanted.iter().any(|w| (w.0, w.1) == key) {
            // Its holder deactivated: ended at once (slot +0x8C, above), its cessation not played.
            if world.0.get(key.0).is_some_and(|o| !o.active) {
                end(&mut commands, entity, &effect);
            } else if !effect.stopping {
                effect.removed = true;
                stop(&mut commands, entity, &mut effect);
            }
        }
    }
    let instants: Vec<(u32, i64, Option<([f32; 3], f32)>)> = world
        .0
        .instant_visuals
        .drain(..)
        .filter_map(|(target, e)| {
            let place = e
                .vectors
                .first()
                .map(|&at| (at, e.vectors.get(1).map_or(0.0, |v| v[0])));
            Some((target, i64::from(*e.ints.first()?), place))
        })
        .collect();
    // A visual effect taken off before it was drawn (a conjure's of 0 s) is started all the same, with its key: not wanted
    // next frame, it is stopped there and plays its cessation, as the engine's effect object does (issue #137).
    let gone: Vec<(u32, i32, i64)> = std::mem::take(&mut world.0.applied_visuals)
        .into_iter()
        .filter(|&(object, id, _)| {
            world.0.get(object).is_some_and(|o| o.active)
                && !wanted.iter().any(|w| (w.0, w.1) == (object, id))
                && !have.contains(&(object, id))
        })
        .map(|(object, id, row)| (object, id, i64::from(row)))
        .collect();
    let starts = wanted
        .into_iter()
        .filter(|w| !have.contains(&(w.0, w.1)))
        .chain(gone)
        .map(|(object, id, row)| (object, Some(id), row, places.get(&(object, id)).copied()))
        .chain(
            instants
                .into_iter()
                .map(|(object, row, place)| (object, None, row, place)),
        );
    for (object, id, row, place) in starts {
        let at_location = object == area && place.is_some();
        if !at_location && !drawn.contains_key(&object) {
            continue;
        }
        // Only a creature has a size (slot 39; every other kind's is 0).
        let appearance = world
            .0
            .get(object)
            .filter(|o| o.kind == paragon_script::ObjectType::Creature)
            .map_or(0, |o| o.appearance);
        let size = if appearance > 0 {
            library.space_of(&install.0, appearance)
        } else {
            0.0
        };
        let Some((asset, scale)) = library.effect(&install.0, &definitions.0, &mut assets, &look, row, size) else {
            continue;
        };
        // A crust row applied at a location draws nothing (DAOLib EFFECTS.md, "A crust row at a location draws
        // nothing", #225): the area's holder (0x0067C070) makes the area the owner with a crust target of 0, the maker
        // (0x0079E8A0) finds no owner (GetObjectById casts an area to null, CCArea's slot 6 0x004137B0), so never asks
        // its slot 0x10C for a target; the model load (0x007EA550) fails a CrustEffect row with no target
        // (0x007EA853) and the effect is removed at once (0x0079D9F0). The cones' visible crust is their
        // EffectConeCasting's on the caster ([`visual_of`]).
        if at_location && asset.row.crust {
            continue;
        }
        // Any other row the area holds is made at its location, an anchor of its own under the level's root, in world
        // space (0x0079D410: under the area's scene, the location's position and orientation; no hook).
        let anchor = at_location.then(|| {
            let (at, facing) = place.unwrap_or_default();
            commands
                .spawn((
                    Name::new(format!("vfx {row} at a location")),
                    LocationAnchor,
                    Transform::from_translation(Vec3::from_array(at))
                        .with_rotation(Quat::from_rotation_z(facing.to_radians())),
                    Visibility::default(),
                    ChildOf(level_root),
                ))
                .id()
        });
        let Some(owner) = anchor.or_else(|| drawn.get(&object).copied()) else {
            continue;
        };
        let owner_hooks: Vec<(u8, Entity)> = children
            .iter_descendants(owner)
            .filter_map(|e| hooks.get(e).ok().map(|h| (h.0, e)))
            .collect();
        // A crust row is made only on an owner with crust hooks (0x00579EB0 returns no object for
        // one with no crust map): on any other, nothing draws. An item without one (the kite shield) keeps its
        // remote material (the rim), which the manager lays on the item's own object (0x0079ECA0), and no particles.
        let is_item = items.contains(&object);
        if asset.row.crust && owner_hooks.is_empty() && !is_item {
            continue;
        }
        let crust = asset.row.crust;
        let mut effect = spawn_effect(
            &mut commands,
            &mut assets.meshes,
            asset,
            owner,
            &owner_hooks,
            level_root,
            id.map(|id| (object, id)),
            scale,
        );
        if crust && owner_hooks.is_empty() {
            for sim in effect.emitters.drain(..) {
                commands.entity(sim.mesh_entity).despawn();
            }
        } else if effect
            .asset
            .effect
            .items
            .iter()
            .any(|i| i.emitter.as_ref().is_some_and(|e| e.attachment.is_some()))
        {
            effect.shapes = bind_shapes(&install.0, owner, is_item, &children, &physics);
            debug!(
                "vfx {row} on {object}: {} shapes bound (item {is_item})",
                effect.shapes.len()
            );
        }
        effect.anchor = anchor;
        // FitDurationToVisual (0x0079FA70), from the effect's first age: an instant one is the host's alone, and a held
        // visual effect's duration the script world's, written back once.
        if id.is_none() {
            effect.stop_after = fitted_duration(&effect.asset, 1, 0.0).map(|(_, seconds)| seconds);
        } else if let Some(e) = world
            .0
            .get_mut(object)
            .and_then(|o| o.effects.iter_mut().find(|e| Some(e.id) == id))
            .filter(|e| e.kind == paragon_script::TYPE_VISUAL_EFFECT && !e.visual_fitted && !e.marks.contains(&5))
        {
            e.visual_fitted = true;
            if let Some((kind, seconds)) = fitted_duration(&effect.asset, e.duration_type, e.duration) {
                e.duration_type = kind;
                e.duration = seconds;
                e.ends = Some(now + f64::from(seconds));
            }
        }
        made.insert((object, id.unwrap_or(0)), (!at_location).then_some(owner));
        debug!("vfx {row} started on {object} (at a location: {at_location})");
        commands.spawn((Name::new(format!("vfx {row} on {object}")), effect));
    }
}

/// On the effect that draws a creature's selection ring: the creature it stands under, and its row. The creature's
/// [`Ring`] is the other end, so it goes with the effect (the effect's nodes are the creature's children, and a shape change
/// takes them with the figure: the ring is drawn again for the new one).
#[derive(Component)]
#[relationship(relationship_target = Ring)]
struct RingOf {
    #[relationship]
    creature: Entity,
    row: i64,
}

/// The selection ring a creature stands in: the effect drawing it (a [`RingOf`]).
#[derive(Component)]
#[relationship_target(relationship = RingOf)]
struct Ring(Entity);

/// vfx_base's "Party Member" (`SR_PTY`, its sizes 0.35, 1.3 and 2.1 to the owner's PerSpace) and "Party Member Targeted"
/// (`SR_PTYt`), the ring of the member controlled.
const RING_PARTY: i64 = 30005;
const RING_CONTROLLED: i64 = 30006;

/// The rings under the party: a creature's ring is the engine's own effect (`CCCreature` +0xA08 its handle, +0xA0C its
/// row), placed by 0x006A5F90 (the old one removed through `VfxManager::Remove`, the new made by `VfxManager::Place` on
/// the creature with no location) with the row 0x006AAC50 chooses: for a party member 30005, or 30006 for the one
/// controlled (`ForScript_IsControlled`); none for one whose slot 0x1D0 answers 1 or whose deactivation is pending
/// (+0x421). The other creatures' rings (30002 neutral, 30011 and 30012 an enemy and the one targeted, 30025 and
/// 30026 with a backstab) want flags not read (+0xB80, +0x42C, +0xA10), and are not drawn. 0x006AAC50's first test is
/// the current game mode's slot 0x40 (the client's +0x114, its +0x74), which takes every ring away where it answers
/// no: `GameModeCombat`'s answers yes (0x004137C0); `GameModeExplore`'s (0x0070B540) yes in combat (its +0x5C 1), or
/// with the explore camera in the tactical view (`CameraControllerExplore` slot 0x3C, 0x0076EF50: its +0x90, the view
/// flag zc < 0.5, CAMERA.md), or with input state 0x3A held; every other mode's (dialog, cutscene, GUI, ...) is the
/// base's no (0x005C5E80). Inferred: input state 0x3A, whose binding is not read, taken as never held; that the slot
/// 0x1D0's 1 is death.
#[allow(clippy::too_many_arguments)]
fn selection_rings(
    mut commands: Commands,
    world: Res<ScriptWorld>,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    look: Res<AreaLook>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    objects: Query<(Entity, &ScriptObject, Option<&Ring>)>,
    rings: Query<&RingOf>,
    effects: Query<&VisualEffect>,
    roots: Query<Entity, With<LevelRoot>>,
    camera: Option<Res<crate::input::camera::GameCamera>>,
) {
    let Ok(level_root) = roots.single() else { return };
    let w = &world.0;
    // The mode's slot 0x40: combat, or explore with the camera in the tactical view (0x0070B540).
    let shown = match w.interface.game_mode {
        GameMode::Combat => true,
        GameMode::Explore => camera.is_some_and(|c| c.on && c.tactical()),
        _ => false,
    };
    let members = paragon_script::party_members(w);
    let controlled = paragon_script::controlled(w);
    for (entity, object, ring) in &objects {
        let want = w
            .get(object.0)
            .filter(|o| {
                shown
                    && o.active
                    && o.kind == paragon_script::ObjectType::Creature
                    && members.contains(&object.0)
                    && !w.is_dead(object.0)
            })
            .map(|_| {
                if object.0 == controlled {
                    RING_CONTROLLED
                } else {
                    RING_PARTY
                }
            });
        if ring.and_then(|r| rings.get(r.0).ok()).map(|r| r.row) == want {
            continue;
        }
        if let Some(r) = ring
            && let Ok(effect) = effects.get(r.0)
        {
            end(&mut commands, r.0, effect);
        }
        let Some(row) = want else { continue };
        let appearance = w.get(object.0).map_or(0, |o| o.appearance);
        let size = library.space_of(&install.0, appearance);
        let Some((asset, scale)) = library.effect(&install.0, &definitions.0, &mut assets, &look, row, size) else {
            continue;
        };
        let mut effect = spawn_effect(
            &mut commands,
            &mut assets.meshes,
            asset,
            entity,
            &[],
            level_root,
            None,
            scale,
        );
        effect.held = true;
        if effect.asset.phases[DURATION].is_some() {
            effect.phase = DURATION;
        }
        commands.spawn((
            Name::new(format!("ring {row} on {}", object.0)),
            effect,
            RingOf { creature: entity, row },
        ));
    }
}

/// The aimed ability's mark (aim.rs [`crate::input::aim::Mark`]; `UpdateAim` 0x00710F80): the engine's effect `g_aimRing`
/// (0x00C0679C), made by `VfxManager::Place` at a location with the model's scale (the record's +8) when its row changes
/// or a new aim begins (0x00C35E74), else moved there (`CCObject::SetPosition`) and, a cone's, turned to its direction
/// (slot 0x1C0); taken away (`VfxManager::Remove`) when there is none. Its rows have no size models (Size1 0), so the
/// owner's size changes nothing. The direction is the location's orientation (from the point back to the caster): the
/// model's +y laid along it, so that the cone (fxg_cone_p, opening along its -y) opens toward the point. INFERRED: the
/// slot 0x1C0's turn is not read; the cone was seen opening toward the cursor in vanilla, as here.
#[allow(clippy::too_many_arguments)]
fn aim_ring(
    mut commands: Commands,
    area: Res<crate::input::aim::AimArea>,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    look: Res<AreaLook>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    effects: Query<&VisualEffect>,
    mut anchors: Query<&mut Transform, With<LocationAnchor>>,
    roots: Query<Entity, With<LevelRoot>>,
    mut placed: Local<Option<(Entity, Entity, i64, u32)>>,
) {
    let wanted = area.mark;
    let same = |p: &(Entity, Entity, i64, u32)| wanted.is_some_and(|m| (m.row, m.generation) == (p.2, p.3));
    if let Some(p) = placed.as_ref().filter(|p| !same(p)).copied() {
        if let Ok(effect) = effects.get(p.0) {
            end(&mut commands, p.0, effect);
        } else if let Ok(mut e) = commands.get_entity(p.1) {
            e.try_despawn();
        }
        *placed = None;
    }
    let Some(mark) = wanted else { return };
    let rotation = mark
        .direction
        .filter(|d| *d != Vec2::ZERO)
        .map_or(Quat::IDENTITY, |d| Quat::from_rotation_z((-d.x).atan2(d.y)));
    if let Some((_, anchor, _, _)) = *placed {
        if let Ok(mut place) = anchors.get_mut(anchor) {
            place.translation = mark.at;
            place.rotation = rotation;
        }
        return;
    }
    let Ok(level_root) = roots.single() else { return };
    let Some((asset, ratio)) = library.effect(&install.0, &definitions.0, &mut assets, &look, mark.row, 0.0) else {
        return;
    };
    let anchor = commands
        .spawn((
            Name::new(format!("aim mark {}", mark.row)),
            LocationAnchor,
            Transform::from_translation(mark.at).with_rotation(rotation),
            Visibility::default(),
            ChildOf(level_root),
        ))
        .id();
    let mut effect = spawn_effect(
        &mut commands,
        &mut assets.meshes,
        asset,
        anchor,
        &[],
        level_root,
        None,
        mark.scale * ratio,
    );
    effect.held = true;
    effect.anchor = Some(anchor);
    if effect.asset.phases[DURATION].is_some() {
        effect.phase = DURATION;
    }
    let entity = commands
        .spawn((Name::new(format!("vfx {} aim", mark.row)), effect))
        .id();
    *placed = Some((entity, anchor, mark.row, mark.generation));
}

/// The scripts' EFFECT_TYPE_AOE: an area of effect.
const EFFECT_TYPE_AOE: i32 = 5;

/// The visual effects' row an effect draws: a visual effect's own (its int 0), or an area of effect's (its int 2, where
/// EffectAreaOfEffect is given one): the area of effect's apply (0x007A0230) has 0x0079FC10 make that row's effect
/// through its holder's slot 0x40 at the area's place (the location's vector 0, or its object's position), keeping
/// its handle on the effect (+0x74). That it is stopped with the area of effect's removal (0x007A0520, not read) is
/// inferred.
///
/// Any other held effect that carries a visual is drawn from its engine int 2 (`EFFECT_INTEGER_VFX`;
/// `EffectData::visual_row`): the effects manager's apply (0x007A1920 -> 0x007A0E30) sends a type with no native
/// handler to EffectsHolder::RaiseApplyEffect (0x0079FE90), which raises its APPLY_EFFECT and then calls 0x0079FC10, which
/// reads that int (effect +0x54, `GetInteger(2)` at 0x0079FC44) and, above 0 on an effect still valid, makes that row on
/// the holder (its slot +0x40), keeping the handle at +0x74. So the cones' EffectConeCasting (1030, its vfx the ability's
/// VFX_Impact0) is drawn on the caster, its crust row at the caster's hooks (#225), and a DOT's fire on its target.
fn visual_of(e: &paragon_script::EffectData) -> Option<i64> {
    // An innate visual stopped by its holder's death draws nothing: the diff above plays its cessation, and its
    // restart at revival starts it fresh (death's apply 0x007A12E0 / 0x007A0C50, its removal 0x007A1410; DAOLib
    // EFFECTS.md 06c6d5b).
    if e.visual_stopped {
        return None;
    }
    match e.kind {
        paragon_script::TYPE_VISUAL_EFFECT => e.ints.first().map(|&r| i64::from(r)),
        EFFECT_TYPE_AOE => e.ints.get(2).filter(|&&r| r > 0).map(|&r| i64::from(r)),
        _ => None,
    }
    .or_else(|| e.visual_row().map(i64::from))
}

/// An effect's nodes spawned on its owner: the whole at the owner's root (its GOB: a crust row's
/// is attached there too, 0x00543BD0), a crust row's hooks under the owner's hooks of their ids,
/// taking their place (`NodeAttachDependency`, 0x0079D690); and each sprite emitter's drawing
/// under the level's root. `scale` is the model's (its size's ratio, 0x007E9C40).
#[allow(clippy::too_many_arguments)]
fn spawn_effect(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    asset: Arc<EffectAsset>,
    owner: Entity,
    owner_hooks: &[(u8, Entity)],
    level_root: Entity,
    key: Option<(u32, i32)>,
    scale: f32,
) -> VisualEffect {
    let asset_remote = asset.effect.remote_material;
    let root = commands
        .spawn((
            Name::new(format!("vfx {}", asset.row.label)),
            Transform::from_scale(Vec3::splat(scale)),
            Visibility::default(),
            ChildOf(owner),
        ))
        .id();
    let mut nodes: Vec<Entity> = Vec::with_capacity(asset.effect.items.len());
    let mut rest = Vec::with_capacity(asset.effect.items.len());
    for item in &asset.effect.items {
        let own = Transform {
            translation: Vec3::from_array(item.translation),
            rotation: Quat::from_array(item.rotation).normalize(),
            scale: Vec3::splat(item.scale),
        };
        let hook = item
            .crust_hook
            .filter(|_| asset.row.crust)
            // The first of its id, `inferred` (#378, #169): the exe pushes each hook onto a per-id vector without dedup
            // (0x00563450) and Instantiate (0x005B3080) makes one copy of the subtree per hook of the id, so a humanoid's
            // parts may give several copies; whether slot 0x34 is false for a crust node, and how each copy finds its
            // hook, are unread. Paragon's parts each keep their own hooks, 3 to 5 of an id on a humanoid.
            .and_then(|id| owner_hooks.iter().find(|h| h.0 == id).map(|h| h.1));
        let (parent, transform) = match hook {
            Some(hook) => (hook, Transform::from_scale(Vec3::splat(scale))),
            None => (item.parent.and_then(|p| nodes.get(p).copied()).unwrap_or(root), own),
        };
        rest.push(transform);
        nodes.push(
            commands
                .spawn((
                    Name::new(item.name.clone()),
                    transform,
                    Visibility::default(),
                    ChildOf(parent),
                ))
                .id(),
        );
    }
    // Its meshes, each under its node, so the clips' transforms carry it.
    for m in &asset.meshes {
        commands.spawn((
            Name::new(format!("mesh {}", asset.effect.items[m.item].name)),
            Mesh3d(m.mesh.clone()),
            MeshMaterial3d(m.material.clone()),
            Transform::IDENTITY,
            ChildOf(nodes[m.item]),
        ));
    }
    // Its lights; on the enhanced path the level's (domain 0 or 2) as Bevy's lights too, which
    // light everything, so the figures' twin is left to the vanilla path alone.
    let lights = asset
        .effect
        .items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let light = item.light.as_ref()?;
            let enhanced = (light.affect_domain != 1).then(|| {
                commands
                    .spawn((
                        Name::new(format!("light {}", item.name)),
                        enhanced_light(Vec4::from_array(light.colour), light.radius),
                        crate::render::render_path::PathLight,
                        Transform::IDENTITY,
                        ChildOf(nodes[i]),
                    ))
                    .id()
            });
            Some(LightSim {
                item: i,
                colour: Vec4::from_array(light.colour),
                radius: light.radius,
                domain: light.affect_domain,
                tint: asset.tint.filter(|_| light.use_variation_tint).unwrap_or(Vec4::ONE),
                enhanced,
            })
        })
        .collect();
    let emitters = asset
        .effect
        .items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let emitter = item.emitter.as_ref()?;
            let material = asset.materials.get(i)?.clone()?;
            if skipped_emitter(&item.name) {
                return None;
            }
            let mesh = meshes.add(empty_mesh());
            let mut drawn = commands.spawn((
                Name::new(format!("particles {}", item.name)),
                Mesh3d(mesh.clone()),
                Transform::IDENTITY,
                Visibility::Hidden,
                NoFrustumCulling,
                ChildOf(level_root),
            ));
            match material {
                VfxMaterial::Sprite(m) => drawn.insert(MeshMaterial3d(m)),
                VfxMaterial::Distortion(m) => drawn.insert(MeshMaterial3d(m)),
                // Its own entities draw it ([`draw_mesh_particles`]).
                VfxMaterial::Mesh(..) => drawn.remove::<Mesh3d>(),
            };
            let mesh_entity = drawn.id();
            let splat_mesh = asset.splat_materials.get(i).cloned().flatten().map(|material| {
                let mesh = meshes.add(empty_mesh());
                let entity = commands
                    .spawn((
                        Name::new(format!("splats {}", item.name)),
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material),
                        Transform::IDENTITY,
                        Visibility::Hidden,
                        NoFrustumCulling,
                        ChildOf(level_root),
                    ))
                    .id();
                (entity, mesh)
            });
            Some(EmitterSim {
                item: i,
                live: Live::of(emitter),
                rest: Live::of(emitter),
                particles: Vec::new(),
                carry: 0.0,
                armed: false,
                previous: None,
                ribbon: None,
                fade: 1.0,
                shapes: Vec::new(),
                shares: Vec::new(),
                chunky: Vec::new(),
                splats: Vec::new(),
                splat_mesh,
                mesh_entity,
                mesh,
            })
        })
        .collect();
    let mut effect = VisualEffect {
        asset,
        phase: 0,
        time: 0.0,
        weight: 0.0,
        leaving: None,
        bound: Vec::new(),
        stop_after: None,
        removed: false,
        remote_attached: false,
        remote_removed: false,
        key,
        held: false,
        stopping: false,
        nodes,
        rest,
        root,
        owner,
        scale,
        opacity: 1.0,
        cut_away: false,
        lights,
        emitters,
        step: 0.0,
        shapes: Vec::new(),
        anchor: None,
        remote: asset_remote,
    };
    effect.phase = next_phase(&effect, 0, false);
    effect
}

/// An owner whose character materials carry an effect's remote material (`remote_materials`).
#[derive(Component)]
struct RemoteOn;

/// One remote material on a figure, whichever the crust attaches and the top effect's choice laid last (0x0079F7A0), kept
/// through its effect's cessation until something else is laid or the effect is gone. A crust effect's remote material
/// on the figure it is a crust of (the Spirit of Valor's ghost, 3007): the engine
/// lays it on every material of the target that takes it, in the creature's own pass (0x00546350, 0x004F8F50; lib-agent-2's
/// ghost-remote note, 2026-10-20), and takes it off when the effect is gone (0x00546490). Here its two vectors are
/// set on the figure's character materials while the effect plays, and put back to none after: on each mesh, the one
/// bound, its render path's own (which a mesh lit by an effect's light, `light_meshes`, gets back when the light goes)
/// and, for a mesh the camera has faded, the one it had before the fade (#237: the level-up flash's light gave the
/// hero's meshes copies for its 5 s, and the reset reached only those, so the materials they got back stayed red).
fn remote_materials(
    mut commands: Commands,
    mut laid: Local<HashMap<Entity, Entity>>,
    mut effects: Query<(Entity, &mut VisualEffect)>,
    children: Query<&Children>,
    handles: Query<&MeshMaterial3d<crate::render::material::DaoCharacter>>,
    paths: Query<&crate::render::render_path::PathMaterials>,
    faded: Query<&crate::input::camera_fade::CameraFaded>,
    marked: Query<Entity, With<RemoteOn>>,
    mut materials: ResMut<Assets<crate::render::material::DaoCharacter>>,
) {
    // The holder's effects in its list's order (ids rise as they are applied).
    let mut list: Vec<Candidate> = effects
        .iter()
        .map(|(entity, e)| Candidate {
            entity,
            owner: e.owner,
            id: e.key.map_or(i32::MAX, |k| k.1),
            held: e.key.is_some() && !e.removed,
            priority: e.asset.priority,
            lays: crust_attached(&e.asset) && e.remote.is_some(),
        })
        .collect();
    list.sort_by_key(|c| c.id);
    // An effect gone takes its material off, if it is the one laid (0x00546490); nothing is chosen then.
    laid.retain(|_, effect| effects.contains(*effect));
    for c in &list {
        let Ok((_, mut e)) = effects.get_mut(c.entity) else {
            continue;
        };
        // The crust attach lays its material (0x0054D860's dependency, slot 7: 0x00568C90); then the apply's selection
        // (0x007A00A0: flag set) lays another's only where its Priority is strictly above this one's.
        if !e.remote_attached {
            e.remote_attached = true;
            if c.lays {
                laid.insert(c.owner, c.entity);
            }
            if e.key.is_some() {
                top_effect(&list, c.owner, c.priority, &mut laid);
            }
        }
        // Its removal's selection (0x007A0150: flag clear) chooses among the others from a baseline of 0.
        if e.removed && !e.remote_removed {
            e.remote_removed = true;
            top_effect(&list, c.owner, 0, &mut laid);
        }
    }
    let mut wanted: HashMap<Entity, [Vec4; 2]> = HashMap::new();
    for (&owner, &effect) in laid.iter() {
        let Some(r) = effects.get(effect).ok().and_then(|(_, e)| e.remote) else {
            continue;
        };
        // The effect's own colour (RM.owner + 0x2D4) is taken as white, its default.
        wanted.insert(
            owner,
            [
                Vec4::new(r.tint[0], r.tint[1], r.tint[2], 1.0),
                Vec4::new(r.alpha, r.falloff, if r.invert { 1.0 } else { 0.0 }, 1.0),
            ],
        );
    }
    let none = [Vec4::ONE, Vec4::new(0.0, 1.0, 0.0, 1.0)];
    let mut set = |owner: Entity, rmp: [Vec4; 2]| {
        for e in std::iter::once(owner).chain(children.iter_descendants(owner)) {
            let bound = handles.get(e).ok().map(|h| &h.0);
            let path = paths.get(e).ok().and_then(|p| match &p.vanilla {
                crate::render::render_path::Vanilla::Character(h) => Some(h),
                _ => None,
            });
            let before = faded.get(e).ok().and_then(|f| f.original_character());
            for handle in bound.into_iter().chain(path).chain(before) {
                if materials.get(handle).is_some_and(|m| m.params.rmp != rmp)
                    && let Some(mut m) = materials.get_mut(handle)
                {
                    m.params.rmp = rmp;
                }
            }
        }
    };
    for (&owner, &rmp) in &wanted {
        set(owner, rmp);
        commands.entity(owner).try_insert(RemoteOn);
    }
    for owner in &marked {
        if !wanted.contains_key(&owner) {
            set(owner, none);
            commands.entity(owner).try_remove::<RemoteOn>();
        }
    }
}

/// An effect as the top effect's choice sees it.
#[derive(Clone, Copy)]
struct Candidate {
    entity: Entity,
    owner: Entity,
    id: i32,
    /// On its holder's list with its visual.
    held: bool,
    priority: i32,
    /// Crust-attached with a remote material: the only kind 0x0079ECA0 and slot 79 (0x00549970) lay.
    lays: bool,
}

/// Whether an effect's attach is a crust's (0x0079D690: the row's CrustEffect and a crust map in its model; effect +0x440).
fn crust_attached(asset: &EffectAsset) -> bool {
    asset.row.crust && asset.effect.items.iter().any(|i| i.crust_hook.is_some())
}

/// `SelectTopEffectVisual` (0x0079F7A0): of the holder's effects, the highest Priority strictly above `baseline`, the
/// first of equals (`jle` 0x0079F8BD); it lays its material if it has one.
fn top_effect(list: &[Candidate], owner: Entity, baseline: i32, laid: &mut HashMap<Entity, Entity>) {
    let mut top: Option<&Candidate> = None;
    let mut best = baseline;
    for c in list.iter().filter(|c| c.owner == owner && c.held) {
        if c.priority > best {
            best = c.priority;
            top = Some(c);
        }
    }
    if let Some(c) = top.filter(|c| c.lays) {
        laid.insert(owner, c.entity);
    }
}

/// PARAGON_VFX_SKIP="smoke,glow" leaves the emitters of those node names out, to see which of an effect's
/// emitters a difference from the game comes from.
fn skipped_emitter(name: &str) -> bool {
    static SKIP: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    SKIP.get_or_init(|| {
        std::env::var("PARAGON_VFX_SKIP")
            .map(|v| {
                v.split(',')
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    })
    .iter()
    .any(|s| s.eq_ignore_ascii_case(name))
}

fn empty_mesh() -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32; 2]; 4])
        .with_inserted_attribute(ATTRIBUTE_VFX_FRAME, vec![[0.0f32; 2]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[1.0f32, 0.0, 0.0, 1.0]; 4])
        .with_inserted_indices(Indices::U32(vec![0, 1, 2, 2, 3, 0]))
}

/// The first phase from `from` the tree has (0x007EAC30 advances past the ones it lacks); a
/// stopping effect skips to its cessation. An effect whose tree has no phase at all keeps a
/// clipless duration while it lasts (its emitters at their blueprint's values).
fn next_phase(effect: &VisualEffect, from: usize, stopping: bool) -> usize {
    let phases = &effect.asset.phases;
    if phases.iter().all(Option::is_none) {
        return if stopping { DONE } else { DURATION };
    }
    let from = if stopping { from.max(CESSATION) } else { from };
    (from..DONE).find(|&p| phases[p].is_some()).unwrap_or(DONE)
}

/// `GetStopMode` (0x007E9AD0): 1 for a tree with an impact and no duration, a clip of no length counting as none; else 2.
fn impact_only(asset: &EffectAsset) -> bool {
    let seconds = |phase: usize| asset.phases[phase].as_ref().map_or(0.0, |c| c.seconds);
    seconds(DURATION) <= 0.0 && seconds(IMPACT) > 0.0
}

/// What FitDurationToVisual (0x0079FA70, once the effect has started; AgeEffect 0x007A0B10) makes of an effect's duration
/// for its visual, for a visual effect (type 4) without its flag 5 (0x0079F380): instant with a duration clip, or
/// lasting with an impact only, it becomes temporary, for the impact and duration clips; temporary, it ends the
/// cessation's length early, an impact-only one no later than its clips. None: unchanged.
fn fitted_duration(asset: &EffectAsset, duration_type: i32, duration: f32) -> Option<(i32, f32)> {
    const INSTANT: i32 = 1;
    let only = impact_only(asset);
    match duration_type {
        INSTANT if only => return None,
        INSTANT | paragon_script::DURATION_TEMPORARY => {}
        _ if !only => return None,
        _ => {}
    }
    let seconds = |phase: usize| asset.phases[phase].as_ref().map_or(0.0, |c| c.seconds.max(0.0));
    let clips = seconds(IMPACT) + seconds(DURATION);
    if duration_type != paragon_script::DURATION_TEMPORARY {
        return Some((paragon_script::DURATION_TEMPORARY, clips));
    }
    let lasting = if only { duration.min(clips) } else { duration };
    Some((
        paragon_script::DURATION_TEMPORARY,
        (lasting - seconds(CESSATION)).max(0.0),
    ))
}

/// The stop (`VfxManager::StopEffect` 0x0079E3E0; its destroying cases, a done, unstarted or `immediate` effect, are
/// [`end`]'s callers): nothing for an impact-only tree, which plays out, or one in its cessation; else the cast's and
/// the impact's clips stop outright, the duration's fades, and the cessation fades in, or the effect goes where it
/// has none. Whether it went.
fn stop(commands: &mut Commands, entity: Entity, effect: &mut VisualEffect) -> bool {
    if impact_only(&effect.asset) || effect.phase == CESSATION {
        return false;
    }
    if effect.phase == DURATION && effect.asset.phases[DURATION].is_some() {
        effect.leaving = Some(Leaving {
            time: effect.time,
            weight: effect.weight,
        });
    }
    effect.stopping = true;
    effect.time = 0.0;
    effect.weight = 0.0;
    if effect.asset.phases[CESSATION].is_some() {
        effect.phase = CESSATION;
        false
    } else {
        effect.phase = DONE;
        end(commands, entity, effect);
        true
    }
}

/// Destroys an effect: its nodes, those on the owner's hooks with them, and its drawing.
fn end(commands: &mut Commands, entity: Entity, effect: &VisualEffect) {
    for e in effect
        .nodes
        .iter()
        .chain([&effect.root])
        .copied()
        .chain(effect.emitters.iter().map(|e| e.mesh_entity))
        .chain(effect.emitters.iter().flat_map(|e| e.chunky.iter().map(|c| c.0)))
        .chain(
            effect
                .emitters
                .iter()
                .filter_map(|e| e.splat_mesh.as_ref().map(|s| s.0)),
        )
        .chain(effect.anchor)
        .chain([entity])
    {
        if let Ok(mut e) = commands.get_entity(e) {
            e.try_despawn();
        }
    }
}

/// Moves each effect's phase on by the frame's step and puts its clip's values on its nodes and
/// emitters; fires its clip's events. The step is the engine's (at most 0.1 s), none while the
/// game is paused unless the row animates when paused (PauseAnimate).
fn advance_effects(
    mut commands: Commands,
    time: Res<Time<Virtual>>,
    real: Res<Time<Real>>,
    mut effects: Query<(Entity, &mut VisualEffect)>,
    mut transforms: Query<&mut Transform>,
) {
    for (entity, mut effect) in &mut effects {
        // The owner gone (destroyed: 0x0079EC20 ends its effects at once).
        if transforms.get(effect.root).is_err() {
            end(&mut commands, entity, &effect);
            continue;
        }
        // The real clock's for a PauseAnimate row (object flag 0x2000, 0x007EA9CA; 0x005502D0), else the game's.
        let step = object_delta(&time, &real, effect.asset.row.pause_animate);
        effect.step = step;
        if effect.phase >= DONE {
            end(&mut commands, entity, &effect);
            continue;
        }
        let asset = effect.asset.clone();
        // An instant effect made temporary runs out (AgeEffect 0x007A0B9E, its end 0x007A0A90).
        if let Some(left) = effect.stop_after.as_mut() {
            *left -= step;
            if *left <= 0.0 {
                effect.stop_after = None;
                effect.removed = true;
                if stop(&mut commands, entity, &mut effect) {
                    continue;
                }
            }
        }
        // A frame's weights move before its times (0x00546B90: 0x100, then 1), by the rate (0x008151F0); a clip at no
        // weight is out of the blend (0x008149D0).
        effect.weight = (effect.weight + BLEND_RATE * step).min(1.0);
        let fading = effect.leaving.as_mut().map(|l| {
            l.weight -= BLEND_RATE * step;
            l.time += step;
            l.weight
        });
        if fading.is_some_and(|w| w <= 0.0) {
            effect.leaving = None;
        }
        let before = effect.time;
        effect.time += step;
        let mut fired: Vec<usize> = Vec::new();
        if let Some(clip) = &asset.phases[effect.phase]
            && step > 0.0
        {
            // The events the step passes; one at the phase's start with its first step.
            fired.extend(
                clip.events
                    .iter()
                    .filter(|(at, _)| *at > before && *at <= effect.time || (before == 0.0 && *at == 0.0))
                    .map(|(_, item)| *item),
            );
        }
        if let Some(clip) = &asset.phases[effect.phase]
            && effect.time >= clip.length
        {
            if effect.phase == DURATION && !effect.stopping {
                // The duration loops; the events at its start fire again.
                effect.time -= clip.length;
                let t = effect.time;
                fired.extend(clip.events.iter().filter(|(at, _)| *at <= t).map(|(_, item)| *item));
            } else {
                // The clips a phase leaves behind stop outright (0x007EAC30); its own starts at the blend rate.
                let (phase, stopping) = (effect.phase, effect.stopping);
                effect.phase = next_phase(&effect, phase + 1, stopping);
                effect.time = 0.0;
                effect.weight = (BLEND_RATE * step).min(1.0);
                if effect.phase >= DONE && effect.held && !stopping {
                    effect.phase = DURATION;
                }
                if effect.phase >= DONE {
                    end(&mut commands, entity, &effect);
                    continue;
                }
            }
        }
        for item in fired {
            if let Some(e) = effect.emitters.iter_mut().find(|e| e.item == item) {
                e.armed = true;
            }
        }
        // The active clips, heaviest last as the tree's list has them: the cessation over the fading duration.
        let mut active: Vec<(&PhaseClip, f32, f32)> = Vec::with_capacity(2);
        if let (Some(l), Some(clip)) = (&effect.leaving, &asset.phases[DURATION]) {
            active.push((clip, clip.quantised(l.time % clip.length), l.weight));
        }
        if let Some(clip) = &asset.phases[effect.phase]
            && effect.weight > 0.0
        {
            active.push((clip, clip.quantised(effect.time), effect.weight));
        }
        for &(clip, _, _) in &active {
            for c in &clip.channels {
                if !effect.bound.contains(&(c.item, c.parameter)) {
                    effect.bound.push((c.item, c.parameter));
                }
            }
        }
        // Each bound channel, the active clips' weighted mean (0x00544F30, 0x00544410), a clip that does not key it
        // counting as the channel's rest, as nothing active does: so a phase's values do not outlast it (#237).
        for at in 0..effect.bound.len() {
            let (item, parameter) = effect.bound[at];
            let rest = rest_value(&effect, item, parameter);
            let (mut value, mut total) = (rest, 0.0);
            for &(clip, t, w) in &active {
                let v = clip.value(item, parameter, t).unwrap_or(rest);
                value = if total > 0.0 {
                    blend_value(parameter, value, v, total, w)
                } else {
                    v
                };
                total += w;
            }
            match parameter {
                tag::ROTATION | tag::GOB_ROTATION | tag::TRANSLATION | tag::GOB_TRANSLATION | tag::SCALE => {
                    let Some(&node) = effect.nodes.get(item) else {
                        continue;
                    };
                    let rest = effect.rest[item];
                    if let Ok(mut transform) = transforms.get_mut(node) {
                        match parameter {
                            tag::ROTATION | tag::GOB_ROTATION => {
                                transform.rotation = Quat::from_array(value).normalize();
                            }
                            // A key is the node's scale (+0x110).
                            tag::SCALE => transform.scale = Vec3::new(value[0], value[1], value[2]),
                            // A translation key is an offset from the node's rest (core's Clip.h).
                            _ => transform.translation = rest.translation + Vec3::new(value[0], value[1], value[2]),
                        }
                    }
                }
                tag::REMOTE_TINT | tag::REMOTE_FALLOFF | tag::REMOTE_ALPHA => {
                    if let Some(r) = effect.remote.as_mut() {
                        match parameter {
                            tag::REMOTE_TINT => r.tint = value,
                            tag::REMOTE_FALLOFF => r.falloff = value[0],
                            _ => r.alpha = value[0],
                        }
                    }
                }
                tag::LIGHT_COLOUR | tag::LIGHT_RADIUS => {
                    if let Some(l) = effect.lights.iter_mut().find(|l| l.item == item) {
                        if parameter == tag::LIGHT_COLOUR {
                            l.colour = Vec4::from_array(value);
                        } else {
                            l.radius = value[0];
                        }
                    }
                }
                parameter => {
                    if let Some(e) = effect.emitters.iter_mut().find(|e| e.item == item) {
                        e.live.set(parameter, value);
                    }
                }
            }
        }
    }
}

/// A channel's rest (the first word of its entry, 0x00544410): what it drives as the model gives it. A translation's
/// is no offset.
fn rest_value(effect: &VisualEffect, item: usize, parameter: u32) -> [f32; 4] {
    let model = &effect.asset.effect;
    match parameter {
        tag::ROTATION | tag::GOB_ROTATION => effect.rest[item].rotation.to_array(),
        tag::TRANSLATION | tag::GOB_TRANSLATION => [0.0; 4],
        tag::SCALE => effect.rest[item].scale.extend(0.0).to_array(),
        tag::REMOTE_TINT => model.remote_material.map_or([0.0; 4], |r| r.tint),
        tag::REMOTE_FALLOFF => [model.remote_material.map_or(1.0, |r| r.falloff), 0.0, 0.0, 0.0],
        tag::REMOTE_ALPHA => [model.remote_material.map_or(0.0, |r| r.alpha), 0.0, 0.0, 0.0],
        tag::LIGHT_COLOUR => model.items[item].light.as_ref().map_or([0.0; 4], |l| l.colour),
        tag::LIGHT_RADIUS => [
            model.items[item].light.as_ref().map_or(0.0, |l| l.radius),
            0.0,
            0.0,
            0.0,
        ],
        parameter => effect
            .emitters
            .iter()
            .find(|e| e.item == item)
            .map_or([0.0; 4], |e| e.rest.value(parameter)),
    }
}

/// vfx_base's Tint as the row loader takes it (0x007E9EF2, 0x007EA5D5): `wcstoul(s, 0, 0)`, so
/// decimal, `0x` hex or `0` octal, read as 0xAARRGGBB and made (R, G, B, A) / 255; 0 for none.
fn tint_of(text: &str) -> Option<Vec4> {
    let s = text.trim();
    let value = if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok()?
    } else if s.len() > 1 && s.starts_with('0') {
        u32::from_str_radix(&s[1..], 8).ok()?
    } else {
        s.parse::<u32>().ok()?
    };
    (value != 0).then(|| {
        let [a, r, g, b] = value.to_be_bytes();
        Vec4::new(f32::from(r), f32::from(g), f32::from(b), f32::from(a)) / 255.0
    })
}

/// The distance an emitter fades out past, by its MMHNodeEmitLod, at the game's highest detail
/// (GraphicsDetailLevel 3, 0x00458EB0): 1000, 80 and 30 m.
const LOD_DISTANCES: [f32; 3] = [1000.0, 80.0, 30.0];

/// m2da_base's Appearances, apr_base.
const APPEARANCES: i32 = 2;

/// m2da_base's Visual Effects, vfx_base.
const VISUAL_EFFECTS: i32 = 8;

/// The model of ModelName1 to 3 an owner of a size takes, and its scale (0x007EA550): the first
/// unless size and Size1 are both above 0; then the one whose Size is nearest (a tie the smaller,
/// one larger than all the last), scaled by size over its Size. ModelName2 and 3 count only with
/// Size1 above 0 (the row loader, 0x007E9E00).
fn model_for_size(sizes: &[(String, f32)], size: f32) -> Option<(String, f32)> {
    let (first, s0) = sizes.first()?;
    let mut chosen = (first.clone(), *s0);
    if size > 0.0 && *s0 > 0.0 && sizes.len() > 1 && size > *s0 {
        for i in 1..sizes.len() {
            let (name, s) = &sizes[i];
            if size <= *s {
                let (below, sb) = &sizes[i - 1];
                chosen = if s - size < size - sb {
                    (name.clone(), *s)
                } else {
                    (below.clone(), *sb)
                };
                break;
            }
            if i == sizes.len() - 1 {
                chosen = (name.clone(), *s);
            }
        }
    }
    let ratio = if size > 0.0 && chosen.1 > 0.0 {
        size / chosen.1
    } else {
        1.0
    };
    Some((chosen.0.trim().to_owned(), ratio))
}

/// Each arrived projectile's stay, removal and fade; deleted at the end, its effect with it.
fn land_projectiles(
    mut commands: Commands,
    time: Res<Time>,
    mut landed: Query<(Entity, &mut Landed)>,
    mut effects: Query<(Entity, &mut VisualEffect)>,
) {
    let step = time.delta_secs().min(MOST_STEP);
    for (owner, mut l) in &mut landed {
        l.t += step;
        match l.ceasing {
            None if l.t >= l.timeout => {
                // The removal: the model's cessation if its tree has one (its length in T),
                // at least 0.75 s with AlphaFade.
                let mut length: f32 = 0.0;
                for (entity, mut effect) in &mut effects {
                    if effect.owner != owner {
                        continue;
                    }
                    if let Some(clip) = &effect.asset.phases[CESSATION] {
                        length = length.max(clip.length);
                    }
                    if !effect.stopping {
                        stop(&mut commands, entity, &mut effect);
                    }
                }
                if l.alpha_fade {
                    length = length.max(ALPHA_FADE);
                }
                l.ceasing = Some(length);
                l.t = 0.0;
            }
            Some(length) => {
                if let Some(alpha) = l.alpha() {
                    for (_, mut effect) in &mut effects {
                        if effect.owner == owner {
                            effect.opacity = alpha;
                        }
                    }
                }
                if l.t >= length
                    && let Ok(mut e) = commands.get_entity(owner)
                {
                    e.try_despawn();
                }
            }
            None => {}
        }
    }
}

/// Where a caster holds a projectile before its release (0x007E6DA0): the first of its crust
/// hooks of abi_base's Crust_ID, or with 0 its node `Prop01` (the right hand's); in the level's
/// space. None where the caster has neither.
pub fn hold_point(
    caster: Entity,
    crust: i32,
    children: &Query<&Children>,
    hooks: &Query<&CrustHook>,
    names: &Query<&Name>,
    globals: &Query<&GlobalTransform>,
    to_level: Affine3A,
) -> Option<Vec3> {
    let node = children.iter_descendants(caster).find(|e| {
        if crust > 0 {
            hooks.get(*e).is_ok_and(|h| i32::from(h.0) == crust)
        } else {
            names.get(*e).is_ok_and(|n| n.as_str().eq_ignore_ascii_case("Prop01"))
        }
    })?;
    let at = globals.get(node).ok()?.translation();
    Some(to_level.transform_point3(at))
}

/// An effect light as the enhanced path's: the level lamps' conversion (level.rs), the colour's
/// peak the intensity, its hue the colour.
fn enhanced_light(colour: Vec4, radius: f32) -> PointLight {
    let peak = colour.truncate().max_element().max(1e-4);
    let half = radius * 0.5;
    let lumens = 4.0 * std::f32::consts::PI * (std::f32::consts::PI * 0.5 * peak * half * half);
    let hue = colour.truncate() / peak;
    PointLight {
        color: Color::srgb(hue.x, hue.y, hue.z),
        intensity: lumens,
        range: radius.max(0.01),
        radius: 0.05,
        ..default()
    }
}

/// A mesh lit by an effect's light: its own copy of its material while lit, and the shared one it
/// had, put back when no effect light reaches it.
#[derive(Component)]
pub struct EffectLit<M: Material> {
    shared: Handle<M>,
    own: Handle<M>,
}

/// An effect light as a mesh's dynamic light takes it: its place (Bevy's space), radius, colour.
#[derive(Clone, Copy)]
struct Lamp {
    at: Vec3,
    radius: f32,
    colour: Vec3,
}

/// Each mesh's effect light, as the engine chooses one per object into its dynamic light
/// ([9]/[11], `LightList::ChooseFor`, 0x00463E40; lib-agent-2's reading): of the lights of its
/// domain (the figures' for a character, the level's for a level mesh or prop), the best by
/// version 0's score, |intensity| (reach - d) with reach the light's radius plus the object's
/// bounding radius, none past its reach. The shaders read the one ([9]/[11]). The enhanced path's
/// lights follow the live colour and radius. Not yet: the 0.25 s fade in and out, the flicker
/// (IntensityVariation), CanBeOccluded's room test.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn light_meshes(
    mut commands: Commands,
    effects: Query<&VisualEffect>,
    globals: Query<&GlobalTransform>,
    mut enhanced: Query<&mut PointLight>,
    statics: Query<(
        Entity,
        &MeshMaterial3d<crate::render::material::DaoStatic>,
        &GlobalTransform,
        &bevy::camera::primitives::Aabb,
        Option<&EffectLit<crate::render::material::DaoStatic>>,
    )>,
    characters: Query<(
        Entity,
        &MeshMaterial3d<crate::render::material::DaoCharacter>,
        &GlobalTransform,
        &bevy::camera::primitives::Aabb,
        Option<&EffectLit<crate::render::material::DaoCharacter>>,
    )>,
    mut static_materials: ResMut<Assets<crate::render::material::DaoStatic>>,
    mut character_materials: ResMut<Assets<crate::render::material::DaoCharacter>>,
) {
    let (mut level, mut figures) = (Vec::new(), Vec::new());
    for effect in &effects {
        for l in &effect.lights {
            let Some(at) = effect.nodes.get(l.item).and_then(|n| globals.get(*n).ok()) else {
                continue;
            };
            let lamp = Lamp {
                at: at.translation(),
                radius: l.radius,
                colour: (l.colour * l.tint).truncate(),
            };
            if l.domain == 1 {
                figures.push(lamp);
            } else {
                level.push(lamp);
            }
            if let Some(mut light) = l.enhanced.and_then(|e| enhanced.get_mut(e).ok()) {
                let made = enhanced_light(l.colour, l.radius);
                if light.intensity != made.intensity || light.range != made.range || light.color != made.color {
                    *light = made;
                }
            }
        }
    }
    light_kind(&mut commands, &statics, &mut static_materials, &level);
    light_kind(&mut commands, &characters, &mut character_materials, &figures);
}

/// The best lamp of `lamps` for each mesh of a material, given as its dynamic light.
#[allow(clippy::type_complexity)]
fn light_kind<M: crate::render::material::TakesDynamicLight>(
    commands: &mut Commands,
    meshes: &Query<(
        Entity,
        &MeshMaterial3d<M>,
        &GlobalTransform,
        &bevy::camera::primitives::Aabb,
        Option<&EffectLit<M>>,
    )>,
    materials: &mut Assets<M>,
    lamps: &[Lamp],
) {
    for (entity, material, global, aabb, lit) in meshes {
        // A copy put aside by the render path's swap (F2) is let go.
        let lit = match lit {
            Some(lit) if lit.own == material.0 => Some(lit),
            Some(lit) => {
                materials.remove(&lit.own);
                commands.entity(entity).remove::<EffectLit<M>>();
                None
            }
            None => None,
        };
        if lamps.is_empty() && lit.is_none() {
            continue;
        }
        let centre = global.transform_point(Vec3::from(aabb.center));
        let size = Vec3::from(aabb.half_extents).length() * global.scale().max_element();
        let best = lamps
            .iter()
            .filter_map(|l| {
                let reach = l.radius + size;
                let d = l.at.distance(centre);
                (d < reach).then_some((reach - d, l))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, l)| [l.at.extend(l.radius), l.colour.extend(1.0)]);
        match (best, lit) {
            (Some(light), Some(lit)) => {
                if materials.get(&lit.own).is_some_and(|m| m.dynamic_light() != light)
                    && let Some(mut m) = materials.get_mut(&lit.own)
                {
                    m.set_dynamic_light(light);
                }
            }
            (Some(light), None) => {
                let Some(mut own) = materials.get(&material.0).cloned() else {
                    continue;
                };
                own.set_dynamic_light(light);
                let own = materials.add(own);
                commands.entity(entity).insert((
                    MeshMaterial3d(own.clone()),
                    EffectLit {
                        shared: material.0.clone(),
                        own,
                    },
                ));
            }
            (None, Some(lit)) => {
                commands
                    .entity(entity)
                    .insert(MeshMaterial3d(lit.shared.clone()))
                    .remove::<EffectLit<M>>();
                materials.remove(&lit.own);
            }
            (None, None) => {}
        }
    }
}

/// The camera in the level's space: its place, forward, up and right.
struct Eye {
    at: Vec3,
    forward: Vec3,
    up: Vec3,
    right: Vec3,
}

/// What an emitter's drawing writes.
#[derive(bevy::ecs::system::SystemParam)]
struct EmitterDraw<'w> {
    budget: ResMut<'w, QuadBudget>,
    mesh_materials: ResMut<'w, Assets<DaoVfxMesh>>,
    meshes: ResMut<'w, Assets<Mesh>>,
}

/// Each emitter's step and its quads, after the frame's transforms are propagated: particles in
/// the level's space, the emitter's place read from its node.
#[allow(clippy::too_many_arguments)]
fn simulate_emitters(
    mut commands: Commands,
    mut effects: Query<&mut VisualEffect>,
    globals: Query<&GlobalTransform>,
    parents: Query<&ChildOf>,
    roots: Query<(Entity, &GlobalTransform), With<LevelRoot>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut draw: EmitterDraw,
    cameras: Query<&GlobalTransform, With<PathCamera>>,
    mut visibility: Query<&mut Visibility>,
    mut random: ResMut<Lcg>,
    real: Res<Time<Real>>,
    cutoff: Res<crate::input::camera_fade::SceneCutoff>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    world: Res<ScriptWorld>,
    objects: Query<&ScriptObject>,
) {
    let (Ok((root_entity, root)), Ok(camera)) = (roots.single(), cameras.single()) else {
        return;
    };
    let EmitterDraw {
        budget,
        mesh_materials,
        meshes,
    } = &mut draw;
    budget.next_frame();
    let ground = ground.as_deref();
    // The party's effects stop their births in a cut, but for the cut's own actors (SuspendForCutscene 0x0067C980: slot
    // 0x134 with 0 and +0x23D = 0 for party members, 1 for the rest; then 1 for each of the cut's bound objects,
    // 0x007E3FD9-0x007E4037), and go on when it is let go (ResumeAfterCutscene 0x0067CAD0): the emit bit, tested before
    // the spawn count (0x005530DC; DAOLib EFFECTS.md, "The emit bit"). What is alive goes on ageing.
    let silent = cutscenes
        .playing
        .as_ref()
        .map(|p| silenced_in_cut(paragon_script::party_members(&world.0), &p.bound_objects()))
        .unwrap_or_default();
    let real_step = real.delta_secs();
    let to_level = root.affine().inverse();
    let eye_affine = to_level * camera.affine();
    let eye = Eye {
        at: eye_affine.translation.into(),
        forward: eye_affine.transform_vector3(Vec3::NEG_Z).normalize_or_zero(),
        up: eye_affine.transform_vector3(Vec3::Y).normalize_or_zero(),
        right: eye_affine.transform_vector3(Vec3::X).normalize_or_zero(),
    };
    for mut effect in &mut effects {
        let effect = &mut *effect;
        let step = effect.step;
        let asset = effect.asset.clone();
        let holder = effect
            .key
            .map(|(holder, _)| holder)
            .or_else(|| objects.get(effect.owner).ok().map(|o| o.0));
        let emit = !holder.is_some_and(|h| silent.contains(&h));
        // The bound shapes where the owner's nodes are now (the sampler reads PhysX's world getters).
        let world_shapes: Vec<WorldShape> = effect
            .shapes
            .iter()
            .filter_map(|b| {
                let at = to_level * globals.get(b.node).ok()?.affine() * b.local;
                let s = &b.shape;
                Some(match s.kind {
                    daolib_sys::ShapeKind::Capsule => WorldShape {
                        kind: s.kind,
                        a: at.transform_point3(Vec3::new(0.0, -s.height * 0.5, 0.0)),
                        b: at.transform_point3(Vec3::new(0.0, s.height * 0.5, 0.0)),
                        radius: s.radius * at.matrix3.y_axis.length(),
                        half: Vec3::ZERO,
                        volume: s.volume,
                    },
                    _ => WorldShape {
                        kind: s.kind,
                        a: Vec3::from(at.translation),
                        b: Vec3::from(at.translation),
                        radius: s.radius * at.matrix3.y_axis.length(),
                        half: Vec3::from_array(s.dimensions),
                        volume: s.volume,
                    },
                })
            })
            .collect();
        for sim in &mut effect.emitters {
            let item = &asset.effect.items[sim.item];
            let Some(emitter) = item.emitter.as_ref() else { continue };
            // Type 4 is the shapes of the skeleton parent of the node the owner is attached to (0x00548A70: the owner's
            // first ObjectAttachDependency's node's parent's physics actor; lib-agent-2's emat4 note): a creature's crust
            // has no such attach, so nothing binds and the emitters emit at their nodes, which is every type-4 model
            // (fire_crust, ice_imp, stealth, sylvan_fire, ashwraith, all crusts); a weapon in a gloved hand's wrist capsule
            // is not ported. Type 1 is the owner's own shapes.
            if emitter.attachment.is_some_and(|a| a.kind != 4) && emitter.spawn_volume.is_none() {
                sim.shapes.clone_from(&world_shapes);
                sim.shares.resize(sim.shapes.len(), 0.0);
            }
            let Some(&node) = effect.nodes.get(sim.item) else {
                continue;
            };
            let Ok(global) = globals.get(node) else { continue };
            let now = to_level * global.affine();
            // The inheritance frame: 1 the emitter, 2 its parent, 3 the model's root.
            let frame_entity = match emitter.particle_inheritance {
                2 => parents.get(node).map_or(node, ChildOf::parent),
                3 => effect.root,
                _ => node,
            };
            let frame = globals.get(frame_entity).map_or(now, |g| to_level * g.affine());
            // The emitter's target (blueprint slot 6, 0x00560370; written each update, 0x00542440): the world place of
            // the first `emtg` node of its own effect named exactly so, else the world's origin; none without a name.
            let target = (!emitter.target_name.is_empty()).then(|| {
                asset
                    .effect
                    .items
                    .iter()
                    .position(|i| i.kind == "emtg" && i.name == emitter.target_name)
                    .and_then(|i| effect.nodes.get(i))
                    .and_then(|&n| globals.get(n).ok())
                    .map_or(Vec3::ZERO, |g| Vec3::from((to_level * g.affine()).translation))
            });
            // A mesh emitter has no visibility, emit-bit or opacity gate on its update, so it ages and spawns culled or faded
            // (0x00583F80), and its presimulation has no minimum step.
            let chunky = matches!(asset.materials.get(sim.item), Some(Some(VfxMaterial::Mesh(..))));
            if sim.previous.is_none()
                && asset.effect.presimulate_time > 0.0
                && (chunky || !emitter.update_only_when_visible)
            {
                // The presimulation, as the effect is added to the scene (0x00548320): its
                // emitters run max(1, trunc(T / 0.0666)) steps of 0.0666 s where they are,
                // with the blueprint's values, emitting, no clip and no vertices; an emitter
                // updated only when seen is not run (not yet seen then).
                let whole = (asset.effect.presimulate_time / PRESIMULATE_STEP) as u32;
                let steps = if chunky { whole } else { whole.max(1) };
                for _ in 0..steps {
                    step_emitter(
                        sim,
                        emitter,
                        PRESIMULATE_STEP,
                        now,
                        now,
                        frame,
                        frame,
                        target,
                        true,
                        ground,
                        effect.scale,
                        &mut random,
                    );
                }
            }
            let (previous, previous_frame) = sim.previous.unwrap_or((now, frame));
            step_emitter(
                sim,
                emitter,
                step,
                previous,
                now,
                previous_frame,
                frame,
                target,
                emit || chunky,
                ground,
                effect.scale,
                &mut random,
            );
            sim.previous = Some((now, frame));
            let at = Vec3::from(now.translation);
            // The distance fade (0x00467380): toward 1 within its LOD's distance of the eye, toward
            // 0 past it, at most 0.1 a frame (a second whole); at 0 it is hidden.
            let reach = LOD_DISTANCES[(emitter.lod as usize).min(2)];
            let toward = if at.distance_squared(eye.at) < reach * reach {
                1.0
            } else {
                -1.0
            };
            sim.fade = (sim.fade + toward * real_step.min(MOST_STEP)).clamp(0.0, 1.0);
            // The cutoff's walk (0x004670C0) sets the emitter nodes' opacity (+0x4E0) to the area's cutoff for an owner with
            // Object flag bit 8; at 0 they are drawn at 0 (DAOLib dev/CAMERA.md, "The cutoff").
            let cut = if effect.cut_away { cutoff.0 } else { 1.0 };
            let opacity = effect.opacity * sim.fade * cut;
            draw_splats(sim, emitter, &mut *meshes, &mut visibility);
            let material = asset.materials.get(sim.item).and_then(Option::as_ref);
            if let Some(VfxMaterial::Mesh(chunks, base)) = material {
                draw_mesh_particles(
                    &mut commands,
                    sim,
                    emitter,
                    chunks,
                    base,
                    // The emitter's opacity alone (+0x4E0; no LOD fade, 0x00583807).
                    effect.opacity * cut,
                    asset.tint.filter(|_| emitter.use_variation_tint),
                    root_entity,
                    mesh_materials,
                );
                continue;
            }
            // A material whose vertices take tangents (a vertex stream of kind 6, D3DDECLUSAGE_TANGENT: 0x00553D4D): the
            // distortion's, DistortionVFX.vsh, the only such family of the emitters drawn.
            let tangents = matches!(material, Some(VfxMaterial::Distortion(_)));
            // A cleared emit bit skips the fill, so nothing of the emitter draws (0x00553C69, render's filled byte 0x0055012A).
            let shown = emit
                && sim.fade > 0.0
                && cut > 0.0
                && fill(sim, emitter, &eye, at, effect.scale, opacity, tangents, budget, meshes);
            if let Ok(mut v) = visibility.get_mut(sim.mesh_entity) {
                let want = if shown {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                if *v != want {
                    *v = want;
                }
            }
        }
    }
}

/// Live splats an emitter keeps: the batch's capacity (0x00AF7EA0, read at 0x00561129); a further one is dropped (0x00562B40).
const MOST_SPLATS: usize = 5;

/// A decal a landed particle left (`SpawnSplat` 0x005405E0): a grid of the splat's samples on the ground.
#[derive(Clone, Debug)]
struct SplatRecord {
    age: f32,
    inv_life: f32,
    frame: f32,
    /// By row, then column: the place, and whether it is shown.
    vertices: Vec<(Vec3, f32)>,
}

/// A splat's grid: turned about z by a draw of the birth stream times the orientation range; each point on the ground below
/// it, lifted 0.05; shown only where it found ground and its largest step to its eight neighbours is at most 0.75 of the larger
/// of the grid's steps, so slopes and holes drop out. No ground puts it at the particle's height, not shown.
fn spawn_splat(
    records: &mut Vec<SplatRecord>,
    splat: &daolib_sys::Splat,
    at: Vec3,
    ground: Option<&crate::movement::ground::Ground>,
    random: &mut Lcg,
) {
    let a = random.signed() * splat.orientation_range;
    let (columns, rows) = (splat.samples_width as usize, splat.samples_height as usize);
    if records.len() >= MOST_SPLATS || columns < 2 || rows < 2 {
        return;
    }
    let (x_axis, y_axis) = (Vec3::new(a.cos(), -a.sin(), 0.0), Vec3::new(-a.sin(), -a.cos(), 0.0));
    let (step_x, step_y) = (splat.width / (columns - 1) as f32, splat.height / (rows - 1) as f32);
    let origin = at - x_axis * (splat.width * 0.5) - y_axis * (splat.height * 0.5);
    let heights: Vec<(Vec3, Option<f32>)> = (0..rows)
        .flat_map(|r| (0..columns).map(move |c| (r, c)))
        .map(|(r, c)| {
            let p = origin + x_axis * (c as f32 * step_x) + y_axis * (r as f32 * step_y);
            (p, ground.and_then(|g| g.splat_ground(p.to_array())).map(|z| z + 0.05))
        })
        .collect();
    let most = 0.75 * step_x.max(step_y);
    let vertices = valid_splat_vertices(&heights, columns, rows, most, at.z);
    records.push(SplatRecord {
        age: 0.0,
        inv_life: 1.0 / splat.life,
        frame: if splat.flipbook_random_start_frame {
            random.u()
        } else {
            0.0
        },
        vertices,
    });
}

/// The grid's vertices from its heights: the neighbours' test, a neighbour with no ground failing it.
fn valid_splat_vertices(
    heights: &[(Vec3, Option<f32>)],
    columns: usize,
    rows: usize,
    most: f32,
    fallback: f32,
) -> Vec<(Vec3, f32)> {
    (0..rows)
        .flat_map(|r| (0..columns).map(move |c| (r, c)))
        .map(|(r, c)| {
            let (p, z) = heights[r * columns + c];
            let Some(z) = z else {
                return (Vec3::new(p.x, p.y, fallback), 0.0);
            };
            let steady = (r.saturating_sub(1)..(r + 2).min(rows))
                .flat_map(|nr| (c.saturating_sub(1)..(c + 2).min(columns)).map(move |nc| (nr, nc)))
                .all(|(nr, nc)| {
                    heights[nr * columns + nc]
                        .1
                        .is_some_and(|other| (other - z).abs() <= most)
                });
            (Vec3::new(p.x, p.y, z), if steady { 1.0 } else { 0.0 })
        })
        .collect()
}

/// `UpdateSplats` (0x005411B0): each ages; gone when below 0 or past its life; its flipbook moves on, a held one stopping on
/// its last frame.
fn update_splats(records: &mut Vec<SplatRecord>, splat: &daolib_sys::Splat, h: f32) {
    records.retain_mut(|r| {
        if r.age >= 0.0 {
            r.age += h;
        }
        if r.age < 0.0 || r.age * r.inv_life >= 1.0 {
            return false;
        }
        if splat.flipbook_type != 0 {
            let cells = (splat.flipbook_rows.max(1) * splat.flipbook_columns.max(1)) as f32;
            r.frame += splat.flipbook_frames_per_second * h / cells;
            if splat.hold_last_frame && r.frame >= 1.0 {
                r.frame = cells / (cells + 1.0);
            }
        }
        true
    });
}

/// An emitter's splats into their mesh (`FillSplats` 0x00540090, `SetSlotColour` 0x00562C90; the slot's vertices 0x00562760):
/// u, v the sample's share of the grid, the frame the record's, the colour the splat's own age map by the batch's multiplier,
/// its alpha by the vertex's validity; each square's diagonal alternating with (i xor j).
fn draw_splats(
    sim: &EmitterSim,
    emitter: &Emitter,
    meshes: &mut Assets<Mesh>,
    visibility: &mut Query<&mut Visibility>,
) {
    let (Some((entity, handle)), Some(splat)) = (&sim.splat_mesh, emitter.splat.as_ref()) else {
        return;
    };
    let want = if sim.splats.is_empty() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    if let Ok(mut v) = visibility.get_mut(*entity)
        && *v != want
    {
        *v = want;
    }
    if sim.splats.is_empty() {
        return;
    }
    let Some(mut mesh) = meshes.get_mut(handle) else { return };
    let (columns, rows) = (splat.samples_width as usize, splat.samples_height as usize);
    let (mut positions, mut uvs, mut frames, mut colours) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut indices: Vec<u32> = Vec::new();
    for record in &sim.splats {
        let (colour, _, _) = age_map(&splat.age_map, record.age * record.inv_life);
        let colour = (colour * sim.live.splat_colour).clamp(Vec4::ZERO, Vec4::ONE);
        let base = positions.len() as u32;
        for (at, (place, valid)) in record.vertices.iter().enumerate() {
            positions.push(place.to_array());
            uvs.push([
                (at % columns) as f32 / (columns - 1) as f32,
                (at / columns) as f32 / (rows - 1) as f32,
            ]);
            frames.push([record.frame, 0.0]);
            colours.push([colour.x, colour.y, colour.z, colour.w * valid]);
        }
        for j in 0..rows - 1 {
            for i in 0..columns - 1 {
                let corner = |r: usize, c: usize| base + (r * columns + c) as u32;
                let (a, b, c, d) = (corner(j, i), corner(j, i + 1), corner(j + 1, i), corner(j + 1, i + 1));
                if (i ^ j) & 1 == 0 {
                    indices.extend([a, b, d, a, d, c]);
                } else {
                    indices.extend([a, b, c, b, d, c]);
                }
            }
        }
    }
    let n = positions.len();
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(ATTRIBUTE_VFX_FRAME, frames);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; n]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[1.0f32, 0.0, 0.0, 1.0]; n]);
    mesh.insert_indices(Indices::U32(indices));
}

/// A mesh emitter's particles (`ObjectNodeEmitterMesh<MeshParticle>`: 0x00583640, 0x00583960, no vertex fill): the model
/// re-posed for each, at its place, the model's UpAxis turned onto its velocity, or (0, 0, 1) with none, then rolled about
/// its RollAxis by its angle (`GetOrientation` 0x005ACA20; OrientationBehavior unused). One uniform scale, the age map's
/// ScaleX by its multiplier and the particle's size, no owner's scale. Its colour the age map's by the multiplier, its
/// alpha by the emitter's opacity (written to the submission's +0xD0; that it is the shader's `aur_vExternalColor` is
/// inferred, DAOLib EFFECTS.md). A particle's roll is InitialRotation + randS * range (`InitRoll` 0x005AC9A0, read:
/// 0x005AC9EE-0x005ACA09), as [`birth`] draws an angle; its own streams (0x00C32230, 0x00C323A4) are this one's here.
/// The frame (ctx+0xE0) is left: no reader of it is read.
#[allow(clippy::too_many_arguments)]
fn draw_mesh_particles(
    commands: &mut Commands,
    sim: &mut EmitterSim,
    emitter: &Emitter,
    chunks: &[Handle<Mesh>],
    base: &Handle<DaoVfxMesh>,
    opacity: f32,
    tint: Option<Vec4>,
    root: Entity,
    materials: &mut Assets<DaoVfxMesh>,
) {
    let up = Vec3::from_array(emitter.mesh_up_axis).normalize_or(Vec3::Z);
    let live = &sim.live;
    let shown = if opacity > 0.0 { sim.particles.len() } else { 0 };
    while sim.chunky.len() < shown {
        let Some(material) = materials.get(base).cloned().map(|m| materials.add(m)) else {
            return;
        };
        let slot = commands
            .spawn((
                Name::new("mesh particle"),
                Transform::IDENTITY,
                Visibility::Hidden,
                ChildOf(root),
            ))
            .id();
        for chunk in chunks {
            commands.spawn((
                Mesh3d(chunk.clone()),
                MeshMaterial3d(material.clone()),
                NoFrustumCulling,
                Transform::IDENTITY,
                ChildOf(slot),
            ));
        }
        sim.chunky.push((slot, material));
    }
    for (i, (slot, material)) in sim.chunky.iter().enumerate() {
        let Some(p) = sim.particles.get(i).filter(|_| i < shown) else {
            commands.entity(*slot).try_insert(Visibility::Hidden);
            continue;
        };
        let (colour, scale_x, _) = age_map(&emitter.age_map, life_share(p));
        // Not saturated (0x00583807); the owner's colour only with UseVariationTint.
        let mut colour = colour * live.colour * tint.unwrap_or(Vec4::ONE);
        colour.w *= opacity;
        if let Some(mut m) = materials.get_mut(material) {
            m.params.external_colour = colour;
        }
        let direction = p.velocity.normalize_or(Vec3::Z);
        let turn =
            Quat::from_axis_angle(p.axes.0.normalize_or(Vec3::Z), p.angle) * Quat::from_rotation_arc(up, direction);
        commands.entity(*slot).try_insert((
            Visibility::Inherited,
            Transform {
                translation: p.position,
                rotation: turn,
                scale: Vec3::splat(scale_x * live.scale_x * p.size),
            },
        ));
    }
}

/// The party members whose effects a cut stops: those it has not bound.
fn silenced_in_cut(party: impl IntoIterator<Item = u32>, bound: &[u32]) -> Vec<u32> {
    party.into_iter().filter(|m| !bound.contains(m)).collect()
}

/// The age map at a share of life (0x005607C0): linear between keys, flat beyond the ends.
fn age_map(keys: &[daolib_sys::AgeKey], t: f32) -> (Vec4, f32, f32) {
    let value = |k: &daolib_sys::AgeKey| (Vec4::from_array(k.colour), k.scale_x, k.scale_y);
    let Some(first) = keys.first() else {
        return (Vec4::ONE, 1.0, 1.0);
    };
    if t <= first.life_elapsed {
        return value(first);
    }
    for pair in keys.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if t <= b.life_elapsed {
            let s = ((t - a.life_elapsed) / (b.life_elapsed - a.life_elapsed).max(1e-6)).clamp(0.0, 1.0);
            let (ca, xa, ya) = value(a);
            let (cb, xb, yb) = value(b);
            return (ca.lerp(cb, s), xa + (xb - xa) * s, ya + (yb - ya) * s);
        }
    }
    value(&keys[keys.len() - 1])
}

/// A ribbon's own state (`ObjectNodeEmitterSpriteLinked`, 0x00586090): its frame, one for the
/// whole ribbon (+0x52C), and its UV counter (+0x528, -1 at first).
#[derive(Clone, Copy, Debug)]
struct Ribbon {
    frame: f32,
    uv_count: i64,
}

/// A ribbon holds at most 255 particles: a ring of 256 whose spawn is dropped when full.
const MOST_LINKED: usize = 255;

/// One step of an emitter (`Sprite<SpriteParticle>`'s update, 0x00552CF0, which the ribbon shares):
/// its particles carried with its inheritance frame, moved, aged and killed (0x005528E0,
/// 0x0057BF30; a ribbon's 0x00584C20), then the step's births (0x0053EC80; 0x00552AF0, a
/// ribbon's 0x00584A90).
#[allow(clippy::too_many_arguments)]
fn step_emitter(
    sim: &mut EmitterSim,
    emitter: &Emitter,
    h: f32,
    previous: Affine3A,
    now: Affine3A,
    previous_frame: Affine3A,
    frame: Affine3A,
    target: Option<Vec3>,
    emit: bool,
    ground: Option<&crate::movement::ground::Ground>,
    scale: f32,
    random: &mut Lcg,
) {
    if h <= 0.0 {
        return;
    }
    let live = sim.live.clone();
    let linked = is_ribbon(emitter);
    if linked && sim.ribbon.is_none() {
        sim.ribbon = Some(Ribbon {
            frame: if emitter.flipbook_random_start_frame {
                random.u()
            } else {
                0.0
            },
            uv_count: -1,
        });
    }
    // Carried with the frame (0x00542440, 0x0053EBC0): p = R_now R_prev^-1 (p - prev) + now.
    if emitter.particle_inheritance != 0 && !emitter.inherit_velocity_instead_of_pos {
        let carry = frame * previous_frame.inverse();
        for p in &mut sim.particles {
            p.position = carry.transform_point3(p.position);
            p.velocity = carry.transform_vector3(p.velocity);
            p.body = carry.transform_vector3(p.body);
        }
    }
    let x_axis = now.transform_vector3(Vec3::X).normalize_or(Vec3::X);
    let y_axis = now.transform_vector3(Vec3::Y).normalize_or(Vec3::Y);
    let acceleration = if emitter.object_space_acceleration {
        now.transform_vector3(live.world_acceleration)
    } else {
        live.world_acceleration
    };
    let fps_step = emitter.flipbook_frames_per_second * h
        / (emitter.flipbook_rows.max(1) * emitter.flipbook_columns.max(1)) as f32;
    let mut landed: Vec<Vec3> = Vec::new();
    let mut moving = |p: &mut Particle, random: &mut Lcg| {
        // A physics particle is a PhysX sphere of its own (CreatePhysicsActor 0x00554080, from 0x005525B0): each frame the
        // emitter's world axis acceleration is added as an acceleration (0x00554220; the mode, and that the gravity
        // multiplier scales the world's -9.8, are inferred), and its place taken from the pose; radius max(scale A, B)
        // times the object's scale, once (0x00551908). Its material is the emitter's (0x00550370): at a touch the velocity's
        // normal part is reversed by the restitution and its tangent part lessened by the friction, as a swept sphere
        // (`Ground::particle_sweep`) takes them, which is inferred: this scene does not simulate. One that can splat
        // (group 6, the one group that reports a contact) lands there, 0.01 off the surface (0x00554280), and goes
        // (0x0055248A); the rest bounce until they age out.
        // The orientation updates after it (UpdateFromPhysics, then UpdateOrientation 0x0057C7B0, from 0x005523E0): the
        // spin and angle below run for it too.
        if emitter.is_physics_emitter {
            'body: {
                let world = live.world_acceleration + Vec3::new(0.0, 0.0, -9.8 * live.gravity);
                let v = p.body + world * h;
                let to = p.position + v * h;
                let (_, sa, sb) = age_map(&emitter.age_map, life_share(p));
                let radius = (sa.abs() * live.scale_x.abs()).max(sb.abs() * live.scale_y.abs()) * p.size.abs() * scale;
                // 0.1 at its creation (0x00554080), its fill's after.
                let radius = if p.age <= h { 0.1 } else { radius.max(1e-3) };
                if emitter.can_particles_splat
                    && ground.is_some_and(|g| g.particle_touches(p.position.to_array(), radius))
                {
                    landed.push(p.position);
                    p.age = -1.0;
                    break 'body;
                }
                let touch = ground.and_then(|g| g.particle_sweep(p.position.to_array(), to.to_array(), radius));
                let Some((centre, normal)) = touch else {
                    p.position = to;
                    p.body = v;
                    break 'body;
                };
                let n = Vec3::from_array(normal);
                let centre = Vec3::from_array(centre);
                if emitter.can_particles_splat {
                    landed.push(centre - n * radius + n * 0.01);
                    p.age = -1.0;
                    break 'body;
                }
                let along = v.dot(n);
                let tangent = v - n * along;
                p.position = centre;
                p.body = tangent * (1.0 - emitter.friction).clamp(0.0, 1.0) - n * along * emitter.bounciness;
            }
            p.spin += live.spin_acceleration * h;
            p.angle += p.spin * h * std::f32::consts::TAU;
            return;
        }
        // SpriteParticle::Update: acceleration along the velocity and the world axis' into dv;
        // gravity never enters the velocity.
        let t = p.age;
        let dv = live.acceleration * h * p.velocity + acceleration * h;
        let v = p.velocity + dv;
        p.position += h * (v + 0.5 * h * dv);
        p.position.z += -9.8 * live.gravity * 0.5 * (t * t - (t - h) * (t - h));
        p.velocity = v;
        // The pull toward the emitter's target (SpriteParticle::Update 0x0057BF30, after the step's motion; DAOLib
        // dev/EFFECTS.md "An emitter's target", bf55a81): the position moved, the velocity untouched; radius -1 reaches
        // everywhere, 0 (the file's default) nowhere, else a linear falloff to its edge; a negative attraction repels.
        // A hit (0x0057C2D9) is the target nearer than the velocity carries the particle in a step; with
        // KillParticleWhenTargetHit the particle is aged -1 and goes at the next pass.
        if let Some(target) = target {
            let d = target - p.position;
            let distance = d.length();
            let s = if live.radius == -1.0 {
                live.attraction
            } else if distance * distance < live.radius * live.radius {
                live.attraction * (1.0 - distance / live.radius)
            } else {
                0.0
            };
            if distance > 0.0 {
                p.position += d / distance * s * h;
            }
            if emitter.kill_particle_when_target_hit && distance * distance < p.velocity.length_squared() * h * h {
                p.age = -1.0;
            }
        }
        p.spin += live.spin_acceleration * h;
        p.angle += p.spin * h * std::f32::consts::TAU;
        // The velocity turned now and then by the movement spread (0x0057C340).
        if live.movement_delay > 0.0 && random.unit() < live.movement_delay * h {
            let turn = Quat::from_axis_angle(x_axis, random.signed() * live.movement_spread.x)
                * Quat::from_axis_angle(y_axis, random.signed() * live.movement_spread.y);
            p.velocity = turn * p.velocity;
        }
    };
    let dies = |p: &Particle| p.age < 0.0 || (p.inv_life >= 0.0 && p.age * p.inv_life >= 1.0);
    if linked {
        // In birth order; a death takes every older particle with it (popped from the head).
        let mut dead = None;
        for (i, p) in sim.particles.iter_mut().enumerate() {
            if p.age >= 0.0 {
                p.age += h;
            }
            if dies(p) {
                dead = Some(i);
            }
        }
        if let Some(i) = dead {
            sim.particles.drain(..=i);
        }
        for p in &mut sim.particles {
            moving(p, random);
        }
        if let Some(r) = sim.ribbon.as_mut()
            && emitter.flipbook_type != 0
        {
            r.frame += fps_step;
        }
    } else {
        let mut i = 0;
        while i < sim.particles.len() {
            let p = &mut sim.particles[i];
            if p.age >= 0.0 {
                p.age += h;
            }
            if dies(p) {
                // The last particle takes a dead one's slot (0x005529A0).
                sim.particles.swap_remove(i);
                continue;
            }
            p.frame += fps_step;
            moving(p, random);
            i += 1;
        }
    }

    // Those landed become splats (0x00552491, SpawnSplat 0x005405E0), and the splats age.
    if let Some(splat) = emitter.splat.as_ref().filter(|s| s.width > 0.0) {
        for at in landed {
            spawn_splat(&mut sim.splats, splat, at, ground, random);
        }
        update_splats(&mut sim.splats, splat, h);
    }
    // The emit bit (0x005530DC-0x005530EF, 0x005538BD-0x00553C69): clear, neither the spawn count nor the spawns, so a
    // burst stays armed, nor the fill: what is alive goes on ageing unseen (`simulate_emitters` hides it).
    if !emit {
        return;
    }
    // The spawn count (0x0053EC80).
    let from = Vec3::from(previous.translation);
    let to = Vec3::from(now.translation);
    let count = if emitter.kind == 1 {
        if sim.armed {
            sim.armed = false;
            (live.birth_rate + random.signed() * live.birth_rate_range).max(0.0) as usize
        } else {
            0
        }
    } else if live.birth_rate <= 0.0 {
        sim.carry = 0.0;
        0
    } else if emitter.birth_rate_per_meter {
        sim.carry += (to - from).length();
        let r = live.birth_rate + random.signed() * live.birth_rate_range;
        if r > 0.0 {
            let n = (sim.carry * r).floor();
            sim.carry -= n / r;
            n as usize
        } else {
            0
        }
    } else if live.birth_rate_range == 0.0 {
        // The remainder is dropped once any is born, as the engine drops it.
        sim.carry += h;
        let n = (sim.carry * live.birth_rate).floor();
        if n > 0.0 {
            sim.carry = 0.0;
        }
        n as usize
    } else {
        let x = (live.birth_rate + random.signed() * live.birth_rate_range) * h;
        if x >= 1.0 {
            x as usize
        } else {
            usize::from(random.unit() <= x)
        }
    };
    // Born on the owner's shapes (0x005420F0): the births, unchanged in number, split over the shapes by volume, each
    // shape's share carried between steps. A spawn volume wins; without shapes the emitter emits where it is.
    let attach = emitter
        .attachment
        .filter(|_| emitter.spawn_volume.is_none() && !sim.shapes.is_empty());
    let sources: Vec<Option<usize>> = match attach {
        Some(_) => {
            let total: f32 = sim.shapes.iter().map(|s| s.volume).sum();
            let mut sources = Vec::new();
            for (i, shape) in sim.shapes.iter().enumerate() {
                sim.shares[i] += count as f32 * if total > 0.0 { shape.volume / total } else { 0.0 };
                let whole = sim.shares[i].floor();
                sim.shares[i] -= whole;
                sources.extend(std::iter::repeat_n(Some(i), whole as usize));
            }
            sources
        }
        None => vec![None; count],
    };
    let count = sources.len();
    for (i, source) in sources.into_iter().enumerate() {
        if linked {
            // The UV counter moves on before the full test: a dropped spawn still counts.
            if let Some(r) = sim.ribbon.as_mut()
                && emitter.uv_distribution_size > 0
            {
                r.uv_count = (r.uv_count + 1).rem_euclid(i64::from(emitter.uv_distribution_size));
            }
            if sim.particles.len() >= MOST_LINKED {
                continue;
            }
        } else if sim.particles.len() >= MOST_PARTICLES {
            break;
        }
        // A linked emitter born by the metre lays its joints evenly along its move, the last on
        // its place (0x00553330); any other is born at a random point of the move.
        let along = if linked && emitter.birth_rate_per_meter {
            (i + 1) as f32 / count as f32
        } else {
            random.unit()
        };
        let placed = source.zip(attach).map(|(at, a)| {
            let (p, n) = sample_shape(&sim.shapes[at], a.surface, random);
            let along_z = now.transform_vector3(Vec3::Z).normalize_or(Vec3::Z);
            (p, if a.use_normal { n } else { along_z })
        });
        // InheritVelocityInsteadOfPos: the frame's move over the step (0x0053FCB8-0x0053FD11; the post-load clears the
        // flag with no inheritance, 0x00561EA4). That the divisor, the graphics singleton's +0x3C, is the step is inferred.
        let inherited = if emitter.inherit_velocity_instead_of_pos && emitter.particle_inheritance != 0 {
            (Vec3::from(frame.translation) - Vec3::from(previous_frame.translation)) / h
        } else {
            Vec3::ZERO
        };
        let mut p = birth(
            emitter,
            &live,
            from + (to - from) * along,
            placed,
            now,
            x_axis,
            y_axis,
            linked,
            target.filter(|_| emitter.spawn_direction_tracks_target),
            inherited,
            random,
        );
        // A mesh particle's roll axis, turned by the emitter's rotation at its birth (`InitRoll` 0x005AC9A0).
        if !emitter.mesh_particle_model.is_empty() {
            let rotation = now.to_scale_rotation_translation().1;
            p.axes.0 = rotation * Vec3::from_array(emitter.mesh_roll_axis);
        }
        sim.particles.push(p);
    }
}

/// Whether an emitter is a ribbon: linked, and no mesh particles (the instance maker 0x005609E0
/// takes a mesh emitter over the link).
fn is_ribbon(emitter: &Emitter) -> bool {
    emitter.link_particles_together && emitter.mesh_particle_model.is_empty()
}

/// A point on or in an owner's shape and its normal, as the attachment's sampler draws it (SampleSurface
/// 0x0081D190, SampleInside 0x0081CE60; lib-agent-2's emat2 note). The direction is any unit vector (the engine's
/// 162-vertex table stands for a uniform one). A box is sampled axis-aligned, as the engine does; inside, a shape
/// gives no normal.
fn sample_shape(shape: &WorldShape, surface: bool, random: &mut Lcg) -> (Vec3, Vec3) {
    let w = {
        let z = random.signed();
        let phi = random.u() * std::f32::consts::TAU;
        let r = (1.0 - z * z).max(0.0).sqrt();
        Vec3::new(r * phi.cos(), r * phi.sin(), z)
    };
    match shape.kind {
        daolib_sys::ShapeKind::Capsule => {
            let (a, b, r) = (shape.a, shape.b, shape.radius);
            if surface {
                let u1 = random.u();
                let u2 = random.u();
                let x = a * u1 + b * (1.0 - u1) + w * (u2 * r);
                let d = b - a;
                if d.length_squared() <= 0.0 {
                    return (x, (x - a).normalize_or(Vec3::X));
                }
                let t = ((x - a).dot(d) / d.length_squared()).clamp(0.0, 1.0);
                let k = a + d * t;
                let n = (x - k).normalize_or(Vec3::X);
                (if (x - k).length() < r { k + n * r } else { x }, n)
            } else {
                let t = random.u();
                let h = random.u() * r;
                (a * (1.0 - t) + b * t + w * h, Vec3::ZERO)
            }
        }
        daolib_sys::ShapeKind::Sphere => {
            if surface {
                (shape.a + w * shape.radius, w)
            } else {
                (shape.a + w * (random.u() * shape.radius), Vec3::ZERO)
            }
        }
        daolib_sys::ShapeKind::Box => {
            let (c, h) = (shape.a, shape.half);
            if surface {
                let face = random.raw() % 6;
                let (s, t) = (random.signed(), random.signed());
                let sign = if face.is_multiple_of(2) { -1.0 } else { 1.0 };
                match face / 2 {
                    0 => (c + Vec3::new(sign * h.x, h.y * s, h.z * t), Vec3::X * sign),
                    1 => (c + Vec3::new(h.x * s, sign * h.y, h.z * t), Vec3::Y * sign),
                    _ => (c + Vec3::new(h.x * s, h.y * t, sign * h.z), Vec3::Z * sign),
                }
            } else {
                let (x, y, z) = (random.signed(), random.signed(), random.signed());
                (c + h * Vec3::new(x, y, z), Vec3::ZERO)
            }
        }
        daolib_sys::ShapeKind::Other => (shape.a, Vec3::ZERO),
    }
}

/// A point of an emitter's spawn volume and its normal, in the emitter's space, as each shape's
/// sampler draws them (slot 2, called from 0x00560010; lib-agent-2's reading): none of them is
/// uniform over its volume or surface, and the formulas are kept so. u is in [0, 1], s in
/// [-1, 1]; without NormalsAsDirection the normal is (0, 0, 1).
fn sample_volume(v: &daolib_sys::SpawnVolume, random: &mut Lcg) -> (Vec3, Vec3) {
    let as_direction = |n: Vec3| match (v.normals_as_direction, v.invert_normals) {
        (false, _) => Vec3::Z,
        (true, false) => n,
        (true, true) => -n,
    };
    match v.kind {
        // The sphere (0x0053E380): the radius, times u within (crowding the centre); yaw u * 360,
        // pitch u * 180 (crowding the poles).
        1 => {
            let mut r = v.radius;
            if v.within {
                r *= random.u();
            }
            let a = random.u() * std::f32::consts::TAU;
            let b = random.u() * std::f32::consts::PI;
            let n = (Quat::from_rotation_z(a) * Quat::from_rotation_x(b) * Vec3::Z).normalize_or(Vec3::Z);
            (n * r, as_direction(n))
        }
        // The cylinder's side (0x0053E540), centred on the node along its axis (unnormalized: its
        // length scales the height).
        2 => {
            let axis = Vec3::from_array(v.cylinder_axis);
            let h = (random.u() * 2.0 - 1.0) * v.cylinder_length * 0.5;
            let mut r = v.radius;
            if v.within {
                r *= random.u();
            }
            let theta = random.u() * std::f32::consts::TAU;
            let across = Vec3::Z.cross(axis);
            let across = if across.length_squared() <= 1e-6 {
                Vec3::X
            } else {
                across.normalize()
            };
            let n = (Quat::from_axis_angle(axis.normalize_or(Vec3::Z), theta) * across).normalize_or(Vec3::X);
            (n * r + axis * h, as_direction(n))
        }
        // The box (0x0053E790): a point within, or on a face drawn rand % 6 (each face alike,
        // whatever its area); within, the normal is the nearer face of a random axis.
        3 => {
            let (min, max) = (Vec3::from_array(v.box_min), Vec3::from_array(v.box_max));
            let mut p = Vec3::new(
                min.x + (max.x - min.x) * random.u(),
                min.y + (max.y - min.y) * random.u(),
                min.z + (max.z - min.z) * random.u(),
            );
            let mut face = Vec3::Z;
            // Five draws always (0x0053E7B0-0x0053E83A): the face's even within.
            let f = random.raw() % 6;
            if !v.within {
                let axis = (f / 2) as usize;
                let high = f % 2 == 1;
                p[axis] = if high { max[axis] } else { min[axis] };
                face = Vec3::ZERO;
                face[axis] = if high { 1.0 } else { -1.0 };
            }
            let k = random.raw();
            let normal = if !v.normals_as_direction {
                Vec3::Z
            } else if !v.within {
                // The invert is ignored on the surface, as read.
                face
            } else {
                let axis = (k % 3) as usize;
                let mut n = Vec3::ZERO;
                n[axis] = if max[axis] - p[axis] <= p[axis] - min[axis] {
                    1.0
                } else {
                    -1.0
                };
                if v.invert_normals { -n } else { n }
            };
            (p, normal)
        }
        // A mesh (0x0053F440), its own points: within, a point between two of them (the last never
        // picked); on its surface, a triangle drawn rand % T, at three draws' weights.
        _ => {
            let points = &v.points;
            let n = points.len();
            if v.within && n > 1 {
                let i = (random.raw() as usize) % (n - 1);
                let j = (random.raw() as usize) % (n - 1);
                let t = random.u();
                let (a, b) = (Vec3::from_array(points[j]), Vec3::from_array(points[i]));
                return (a * (1.0 - t) + b * t, as_direction((a - b).normalize_or(Vec3::Z)));
            }
            let triangles = v.indices.len() / 3;
            if triangles == 0 {
                return (Vec3::ZERO, Vec3::Z);
            }
            let tri = (random.raw() as usize) % triangles;
            let (r1, r2, r3) = (random.u(), random.u(), random.u());
            let sum = (r1 + r2 + r3).max(1e-6);
            let at = |k: usize| {
                points
                    .get(usize::from(v.indices[tri * 3 + k]))
                    .map_or(Vec3::ZERO, |p| Vec3::from_array(*p))
            };
            // The vertex normals it weighs are the post-load's (0x00561E30, 0x00561F3B-0x0056220A: the normalised sum
            // of the unit normals of the triangles at each vertex, (1, 0, 0) for a degenerate one; the cross's sign is
            // inferred). Vanilla's mesh volumes all leave NormalsAsDirection off, so only a mod's take this.
            let normal = |k: usize| vertex_normal(v, usize::from(v.indices[tri * 3 + k]));
            let weighed = normal(0) * r1 + normal(1) * r2 + normal(2) * r3;
            (
                (at(0) * r1 + at(1) * r2 + at(2) * r3) / sum,
                as_direction((weighed / sum).normalize_or(Vec3::Z)),
            )
        }
    }
}

/// A mesh volume's vertex normal, as the blueprint's post-load fills them (0x00561E30).
fn vertex_normal(v: &daolib_sys::SpawnVolume, vertex: usize) -> Vec3 {
    let point = |i: u16| {
        v.points
            .get(usize::from(i))
            .map_or(Vec3::ZERO, |p| Vec3::from_array(*p))
    };
    let sum: Vec3 = v
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|t| t.iter().any(|&i| usize::from(i) == vertex))
        .map(|t| {
            (point(t[1]) - point(t[0]))
                .cross(point(t[2]) - point(t[0]))
                .normalize_or_zero()
        })
        .sum();
    sum.normalize_or(Vec3::X)
}

/// A particle's birth (0x00552AF0 and 0x0057C520 for a sprite, 0x00584A90 for a ribbon's joint,
/// both through 0x0053F980): at `at` on the emitter's move, or with a spawn volume at its sample
/// in the emitter's space; its direction the emitter's +z or the volume's normal, spread.
#[allow(clippy::too_many_arguments)]
fn birth(
    emitter: &Emitter,
    live: &Live,
    at: Vec3,
    placed: Option<(Vec3, Vec3)>,
    now: Affine3A,
    x_axis: Vec3,
    y_axis: Vec3,
    linked: bool,
    aim: Option<Vec3>,
    inherited: Vec3,
    random: &mut Lcg,
) -> Particle {
    let rotation = now.to_scale_rotation_translation().1;
    let (position, direction) = match (&emitter.spawn_volume, placed) {
        (Some(volume), _) => {
            let (p, n) = sample_volume(volume, random);
            (now.transform_point3(p), rotation * n)
        }
        // On an owner's shape: a point and the direction, both in the level's space.
        (None, Some((p, d))) => (p, d),
        // The node's matrix times (0, 0, 1), not normalised (0x0053FA72-0x0053FA95; 0x004D4650 divides by w alone): a
        // scaled model's particles fly the faster. That the matrix at +0x60 holds the scale is inferred (0x0055E9D0 makes
        // the node's world with it).
        (None, None) => (at, now.transform_vector3(Vec3::Z)),
    };
    // SpawnDirectionTracksTarget (0x0053FAA0-0x0053FAC8), then the spreads, X first, a spread of 0 drawing nothing
    // (0x0053FADA, 0x0053FB97).
    let mut direction = aim.map_or(direction, |target| (target - position).normalize_or_zero());
    if live.spawn_spread.x != 0.0 {
        direction = Quat::from_axis_angle(x_axis, random.signed() * live.spawn_spread.x) * direction;
    }
    if live.spawn_spread.y != 0.0 {
        direction = Quat::from_axis_angle(y_axis, random.signed() * live.spawn_spread.y) * direction;
    }
    let velocity = direction * (live.speed + random.signed() * live.speed_range) + inherited;
    if linked {
        // A joint: Life alone (no range, no guard), no initial rotation, no axes set at birth.
        return Particle {
            position,
            velocity,
            body: velocity,
            age: 0.0,
            inv_life: 1.0 / live.life,
            size: 1.0 + random.signed() * live.scale_range,
            spin: live.spin + random.signed() * live.spin_range,
            angle: 0.0,
            frame: 0.0,
            axes: (Vec3::ZERO, Vec3::ZERO),
        };
    }
    let mut life = live.life + random.signed() * live.life_range;
    if life <= 0.0 {
        life = live.life;
    }
    Particle {
        position,
        velocity,
        body: velocity,
        age: 0.0,
        inv_life: if life > 0.0 { 1.0 / life } else { -1.0 },
        size: 1.0 + random.signed() * live.scale_range,
        spin: live.spin + random.signed() * live.spin_range,
        angle: emitter.initial_rotation + random.signed() * emitter.initial_rotation_range,
        frame: if emitter.flipbook_random_start_frame {
            random.unit()
        } else {
            0.0
        },
        axes: (x_axis, y_axis),
    }
}

/// A particle's axes A and B by the emitter's facing (`OrientationBehaviour`, 0x0057C7B0).
fn axes_of(emitter: &Emitter, p: &Particle, eye: &Eye) -> (Vec3, Vec3) {
    match emitter.orientation_behavior {
        // Screen-aligned: A = -up, B = right, turned about -forward by the angle.
        0 => {
            let turn = Quat::from_axis_angle(-eye.forward, p.angle);
            (turn * -eye.up, turn * eye.right)
        }
        // Flat to the emitter's Z at its birth, or the world's: spun about that Z (a ribbon's
        // joint has no axes set at birth, so it has no width so).
        1 | 2 => {
            let (a, b) = if emitter.orientation_behavior == 1 || is_ribbon(emitter) {
                p.axes
            } else {
                (Vec3::X, Vec3::Y)
            };
            let normal = a.cross(b).normalize_or(Vec3::Z);
            let turn = Quat::from_axis_angle(normal, p.angle);
            (turn * a, turn * b)
        }
        // Along its velocity, or the world's Z: A = -D, B = normalize(-D x (P - eye)).
        _ => {
            let d = if emitter.orientation_behavior == 3 {
                p.velocity.normalize_or(Vec3::Z)
            } else {
                Vec3::Z
            };
            (-d, (-d).cross(p.position - eye.at).normalize_or(Vec3::X))
        }
    }
}

/// A particle's place in its life, for its age map.
fn life_share(p: &Particle) -> f32 {
    // `GetPercentLifeElapsed` (0x0053F380): 1 for an age below 0, 0 for one that never ages out.
    if p.age < 0.0 {
        1.0
    } else if p.inv_life < 0.0 {
        0.0
    } else {
        (p.age * p.inv_life).min(1.0)
    }
}

/// An emitter's quads (the fill, 0x00550860): each particle's colour and two scales from the age
/// map times the live multipliers and its size, its axes by the emitter's facing, corners
/// P -/+ A -/+ B; a ribbon's by its own fill. Returns whether there is anything to draw.
#[allow(clippy::too_many_arguments)]
fn fill(
    sim: &EmitterSim,
    emitter: &Emitter,
    eye: &Eye,
    emitter_at: Vec3,
    scale: f32,
    opacity: f32,
    tangents: bool,
    budget: &mut QuadBudget,
    meshes: &mut Assets<Mesh>,
) -> bool {
    if sim.particles.is_empty() {
        return false;
    }
    let Some(mut mesh) = meshes.get_mut(&sim.mesh) else {
        return false;
    };
    let mut quads = if is_ribbon(emitter) {
        ribbon_quads(sim, emitter, eye, emitter_at, opacity)
    } else {
        sprite_quads(sim, emitter, eye, scale, opacity, tangents)
    };
    // The pool's grant (0x00562570): the first so many particles; a refusal draws nothing this frame. A ribbon's are the
    // 32-byte pool's whatever its material (0x00585234).
    let pool = usize::from(tangents && !is_ribbon(emitter));
    let Some(granted) = budget.allocate(pool, quads.len() as u32) else {
        return false;
    };
    quads.truncate(granted as usize);
    let n = quads.len();
    let (mut positions, mut uvs, mut frames, mut colours) = (
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
    );
    let (mut normals, mut tangents) = (Vec::with_capacity(n * 4), Vec::with_capacity(n * 4));
    let mut indices = Vec::with_capacity(n * 6);
    for quad in quads {
        let base = positions.len() as u32;
        for v in quad {
            positions.push(v.at.to_array());
            uvs.push([v.texcoord.x, v.texcoord.y]);
            frames.push([v.texcoord.z, v.texcoord.w]);
            colours.push(v.colour.to_array());
            normals.push(v.normal.to_array());
            tangents.push(v.tangent.to_array());
        }
        indices.extend([base, base + 1, base + 2, base + 2, base + 3, base]);
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(ATTRIBUTE_VFX_FRAME, frames);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents);
    mesh.insert_indices(Indices::U32(indices));
    true
}

/// The emitter blueprint's post-load (0x00561E30, ID 8425) walks its age map (0x00560620, ID 8402) and halves every
/// key's ScaleX and ScaleY (the double 0.5 at 0xAE70F8; lib-agent-2's reading, 2026-10-20), so a key is a half
/// extent by the time the fills read it: the corners P -/+ A -/+ B (0x00550BBB) on unit axes make a sprite's full
/// edge key x multiplier x size x S squared as the file gives the key, a ribbon's full width key y x multiplier x
/// size. elgara-agent's captures of the unmodified game agree (the Fade fire's FireTall 3.46 x 1.73 m and Glow 3.75
/// x 2.75 m, the tower candle's glow 0.19 x 0.15 m and ribbons 0.035 to 0.025 m). The post-load's second call
/// (0x00561E9F) halves the splat's own age map (+0x250) when its width (+0x210) is above 0; a splat's size is its width and
/// height, its map's scales unread, so that one is left.
fn halve_age_map_scales(effect: &mut Effect) {
    for emitter in effect.items.iter_mut().filter_map(|i| i.emitter.as_mut()) {
        for key in &mut emitter.age_map {
            key.scale_x *= 0.5;
            key.scale_y *= 0.5;
        }
    }
}

/// A vertex of the engine's 32-byte particle vertex: place, TEXCOORD0 (u, v, frame, alternate),
/// colour.
#[derive(Clone, Copy)]
struct Corner {
    at: Vec3,
    texcoord: Vec4,
    colour: Vec4,
    /// The quad's facing and its u's way, for the distortion's vertex (the 68-byte vertex's normal
    /// and tangent; their contents in the exe aren't read).
    normal: Vec3,
    tangent: Vec4,
}

/// A sprite emitter's quads (0x00550860).
///
/// A material with tangents takes the 68-byte fill (0x00550D80): no object's scale, TEXCOORD0.w 1.0 (0x00550EEE), and each
/// vertex the particle's raw axes: TANGENT axis A (+0x40), BINORMAL axis B (+0x50), NORMAL the facing (+0x60).
fn sprite_quads(
    sim: &EmitterSim,
    emitter: &Emitter,
    eye: &Eye,
    scale: f32,
    opacity: f32,
    tangents: bool,
) -> Vec<[Corner; 4]> {
    let live = &sim.live;
    sim.particles
        .iter()
        .map(|p| {
            let (colour, sa, sb) = age_map(&emitter.age_map, life_share(p));
            let mut colour = colour * live.colour;
            colour.w *= opacity;
            let colour = colour.clamp(Vec4::ZERO, Vec4::ONE);
            // The object's scale twice, as read (0x00550B0A), for the 32-byte fill alone.
            let object = if tangents { 1.0 } else { scale * scale };
            let (sa, sb) = (sa * live.scale_x * p.size * object, sb * live.scale_y * p.size * object);
            let (axis_a, axis_b) = axes_of(emitter, p, eye);
            let (a, b) = (axis_a * sa, axis_b * sb);
            let pc = p.position;
            let normal = axis_a.cross(axis_b).normalize_or(Vec3::Z);
            // Binormal is made in the vertex shader from the normal, the tangent and the tangent's w.
            let sign = if axis_a.cross(normal).dot(axis_b) < 0.0 {
                -1.0
            } else {
                1.0
            };
            let tangent = axis_a.extend(sign);
            let alternate = if tangents { 1.0 } else { 0.0 };
            let corner = |at: Vec3, u: f32, v: f32| Corner {
                at,
                texcoord: Vec4::new(u, v, p.frame, alternate),
                colour,
                normal,
                tangent,
            };
            [
                corner(pc - a - b, 0.0, 0.0),
                corner(pc + a - b, 0.0, 1.0),
                corner(pc + a + b, 1.0, 1.0),
                corner(pc - a + b, 1.0, 0.0),
            ]
        })
        .collect()
}

/// A ribbon's quads (0x005850E0): one between each pair of joints, oldest first, and one from the
/// newest to the emitter; the half-width each joint's axis B (averaged and renormalised at a
/// joint) times the older's age-map ScaleY; u across (1 on +W), v along, 0 to 1 over the ribbon
/// or repeating every UvDistributionSize joints with the particles. As read, only the oldest's
/// colour is faded by the emitter and clamped; the later ones, which the engine leaves to wrap
/// in their bytes above 1, are clamped here (a departure: the wrap is a fault). The object's
/// scale isn't applied.
fn ribbon_quads(sim: &EmitterSim, emitter: &Emitter, eye: &Eye, emitter_at: Vec3, opacity: f32) -> Vec<[Corner; 4]> {
    let live = &sim.live;
    let count = sim.particles.len();
    let Some(ribbon) = sim.ribbon else {
        return Vec::new();
    };
    let n = i64::from(emitter.uv_distribution_size);
    let (d, mut k) = if n == 0 {
        (count as i64, 0)
    } else {
        (n, (ribbon.uv_count - (count as i64 % n) + n + 1).rem_euclid(n))
    };
    let sample = |p: &Particle| {
        let (colour, _, sy) = age_map(&emitter.age_map, life_share(p));
        (
            (colour * live.colour).clamp(Vec4::ZERO, Vec4::ONE),
            sy * live.scale_y * p.size,
        )
    };
    let axis_b = |p: &Particle| axes_of(emitter, p, eye).1;
    let first = &sim.particles[0];
    let (_, mut sy) = sample(first);
    let (raw, _, _) = age_map(&emitter.age_map, life_share(first));
    let mut colour = raw * live.colour;
    colour.w *= opacity;
    colour = colour.clamp(Vec4::ZERO, Vec4::ONE);
    let mut w = axis_b(first) * sy;
    let mut at = first.position;
    let mut u_prev = 0.0;
    let mut quads = Vec::with_capacity(count);
    for i in 0..count {
        let c = &sim.particles[i];
        let u0 = if n > 0 { k as f32 / d as f32 } else { u_prev };
        let u1 = (k + 1) as f32 / d as f32;
        u_prev = u1;
        // Across is u, along v; the facing their cross.
        let tangent = w.normalize_or(Vec3::X);
        let normal = tangent.cross(c.velocity).normalize_or(Vec3::Z);
        let tangent = tangent.extend(1.0);
        let corner = |at: Vec3, u: f32, v: f32, colour: Vec4| Corner {
            at,
            texcoord: Vec4::new(u, v, ribbon.frame, 1.0),
            colour,
            normal,
            tangent,
        };
        let v0 = corner(at + w, 1.0, u0, colour);
        let v1 = corner(at - w, 0.0, u0, colour);
        if let Some(next) = sim.particles.get(i + 1) {
            w = ((axis_b(c) + axis_b(next)) / 2.0).normalize_or(Vec3::X) * sy;
            at = next.position;
            (colour, sy) = sample(next);
        } else {
            w = axis_b(c) * sy;
            at = emitter_at;
        }
        quads.push([v0, v1, corner(at - w, 0.0, u1, colour), corner(at + w, 1.0, u1, colour)]);
        k = (k + 1) % d.max(1);
    }
    quads
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capsules_surface_points_lie_on_it() {
        let shape = WorldShape {
            kind: daolib_sys::ShapeKind::Capsule,
            a: Vec3::new(0.0, 0.0, 0.0),
            b: Vec3::new(0.0, 0.0, 1.0),
            radius: 0.25,
            half: Vec3::ZERO,
            volume: 1.0,
        };
        let mut random = Lcg::default();
        for _ in 0..200 {
            let (p, n) = sample_shape(&shape, true, &mut random);
            let k = Vec3::new(0.0, 0.0, p.z.clamp(0.0, 1.0));
            assert!(((p - k).length() - 0.25).abs() < 1e-4, "{p:?}");
            assert!((n.length() - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn a_ribbons_death_takes_every_older_joint() {
        let emitter = Emitter {
            link_particles_together: true,
            life: 1.0,
            ..Emitter::default()
        };
        let joint = |age: f32, inv_life: f32| Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            body: Vec3::ZERO,
            age,
            inv_life,
            size: 1.0,
            spin: 0.0,
            angle: 0.0,
            frame: 0.0,
            axes: (Vec3::ZERO, Vec3::ZERO),
        };
        let mut sim = EmitterSim {
            item: 0,
            live: Live::of(&emitter),
            rest: Live::of(&emitter),
            chunky: Vec::new(),
            splats: Vec::new(),
            splat_mesh: None,
            // The middle one dies (0.6 of a 0.5 s life); the oldest, alive, goes with it.
            particles: vec![joint(0.5, 1.0), joint(0.5, 2.0), joint(0.2, 1.0)],
            carry: 0.0,
            armed: false,
            previous: None,
            ribbon: None,
            fade: 1.0,
            shapes: Vec::new(),
            shares: Vec::new(),
            mesh_entity: Entity::PLACEHOLDER,
            mesh: Handle::default(),
        };
        let a = Affine3A::IDENTITY;
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a,
            a,
            None,
            true,
            None,
            1.0,
            &mut Lcg::default(),
        );
        assert_eq!(sim.particles.len(), 1);
        assert!((sim.particles[0].age - 0.3).abs() < 1e-6);
    }

    #[test]
    fn a_target_pulls_with_a_falloff_and_a_hit_kills() {
        let emitter = Emitter {
            life: 10.0,
            target_attraction: 2.0,
            target_radius: 4.0,
            kill_particle_when_target_hit: true,
            ..Emitter::default()
        };
        let particle = |x: f32, vx: f32| Particle {
            position: Vec3::new(x, 0.0, 0.0),
            velocity: Vec3::new(vx, 0.0, 0.0),
            body: Vec3::new(vx, 0.0, 0.0),
            age: 0.0,
            inv_life: 0.1,
            size: 1.0,
            spin: 0.0,
            angle: 0.0,
            frame: 0.0,
            axes: (Vec3::ZERO, Vec3::ZERO),
        };
        let mut sim = EmitterSim {
            item: 0,
            live: Live::of(&emitter),
            rest: Live::of(&emitter),
            chunky: Vec::new(),
            splats: Vec::new(),
            splat_mesh: None,
            // 2 m from the target: pulled at 2 x (1 - 2/4) = 1 m/s; 5 m off: out of reach; 0.05 m off and moving
            // at 1 m/s toward it: a hit within the step.
            particles: vec![particle(2.0, 0.0), particle(5.0, 0.0), particle(0.05, -1.0)],
            carry: 0.0,
            armed: false,
            previous: None,
            ribbon: None,
            fade: 1.0,
            shapes: Vec::new(),
            shares: Vec::new(),
            mesh_entity: Entity::PLACEHOLDER,
            mesh: Handle::default(),
        };
        let a = Affine3A::IDENTITY;
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a,
            a,
            Some(Vec3::ZERO),
            true,
            None,
            1.0,
            &mut Lcg::default(),
        );
        let xs: Vec<f32> = sim.particles.iter().map(|p| p.position.x).collect();
        assert!((xs[0] - 1.9).abs() < 1e-4, "{xs:?}");
        assert!((xs[1] - 5.0).abs() < 1e-4, "{xs:?}");
        assert!(sim.particles[2].age < 0.0, "the hit one is aged -1");
    }

    #[test]
    fn the_spawn_volumes_shapes() {
        let mut random = Lcg::default();
        let cylinder = daolib_sys::SpawnVolume {
            kind: 2,
            radius: 2.0,
            cylinder_length: 4.0,
            cylinder_axis: [0.0, 0.0, 1.0],
            ..Default::default()
        };
        let boxed = daolib_sys::SpawnVolume {
            kind: 3,
            normals_as_direction: true,
            box_min: [-1.0, -2.0, -3.0],
            box_max: [1.0, 2.0, 3.0],
            ..Default::default()
        };
        for _ in 0..100 {
            // On the side: at the radius, within half the length.
            let (p, n) = sample_volume(&cylinder, &mut random);
            assert!(
                (p.truncate().length() - 2.0).abs() < 1e-4 && p.z.abs() <= 2.0 + 1e-4,
                "{p}"
            );
            assert_eq!(n, Vec3::Z);
            // On a face, its normal that face's.
            let (p, n) = sample_volume(&boxed, &mut random);
            let face = n.abs().max_element();
            assert_eq!(face, 1.0);
            let axis = if n.x != 0.0 {
                0
            } else if n.y != 0.0 {
                1
            } else {
                2
            };
            let bound = if n[axis] > 0.0 {
                boxed.box_max[axis]
            } else {
                boxed.box_min[axis]
            };
            assert_eq!(p[axis], bound);
        }
    }

    #[test]
    fn the_rows_tint() {
        // Heal (90091) 4283203583 = 0xFF4C7FFF, light blue; War Cry 0xFFCC0000; none.
        let heal = tint_of("4283203583").unwrap();
        assert_eq!((heal * 255.0).round(), Vec4::new(76.0, 127.0, 255.0, 255.0));
        assert_eq!(tint_of("0xFFCC0000").unwrap(), Vec4::new(0.8, 0.0, 0.0, 1.0));
        assert_eq!(tint_of("0"), None);
        assert_eq!(tint_of(""), None);
    }

    #[test]
    fn a_model_by_its_owners_size() {
        let rings = [
            ("SR_PTY".to_owned(), 0.35),
            ("SR_PTY_M".to_owned(), 1.3),
            ("SR_PTY_L".to_owned(), 2.1),
        ];
        // lib-agent-2's worked cases: at 0.70 the small ring at twice; at 1.0 the medium at 0.77.
        let (m, r) = model_for_size(&rings, 0.7).unwrap();
        assert_eq!((m.as_str(), (r * 100.0).round()), ("SR_PTY", 200.0));
        let (m, r) = model_for_size(&rings, 1.0).unwrap();
        assert_eq!((m.as_str(), (r * 100.0).round()), ("SR_PTY_M", 77.0));
        assert_eq!(model_for_size(&rings, 9.0).unwrap().0, "SR_PTY_L");
        assert_eq!(model_for_size(&rings, 0.0).unwrap(), ("SR_PTY".to_owned(), 1.0));
        // One model, scaled all the same (the berserk crust on a giant spider).
        assert_eq!(
            model_for_size(&[("fxa_berserk_c".to_owned(), 0.35)], 0.7).unwrap().1,
            2.0
        );
        // Size1 0: the first alone, unscaled.
        assert_eq!(
            model_for_size(&[(" fxe_x".to_owned(), 0.0), ("b".to_owned(), 1.0)], 3.0).unwrap(),
            ("fxe_x".to_owned(), 1.0)
        );
    }

    #[test]
    fn the_age_map_is_linear_and_flat_past_its_ends() {
        let key = |t: f32, s: f32, a: f32| daolib_sys::AgeKey {
            life_elapsed: t,
            scale_x: s,
            scale_y: s,
            colour: [1.0, 1.0, 1.0, a],
        };
        // The wisp's glow: transparent at birth, opaque at a tenth, gone at its death.
        let keys = [key(0.0, 0.6, 0.0), key(0.1, 0.56, 1.0), key(1.0, 0.2, 0.0)];
        assert_eq!(age_map(&keys, 0.0).0.w, 0.0);
        assert!((age_map(&keys, 0.05).0.w - 0.5).abs() < 1e-5);
        assert!((age_map(&keys, 0.55).1 - 0.38).abs() < 1e-5);
        assert_eq!(age_map(&keys, 2.0).1, 0.2);
    }

    #[test]
    fn a_steady_emitter_drops_its_remainder() {
        // 7 a second at a 0.1 s step: one every two steps (0.2 s carries 1.4, the 0.4 dropped).
        let emitter = Emitter {
            birth_rate: 7.0,
            life: 1.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim {
            item: 0,
            live: Live::of(&emitter),
            rest: Live::of(&emitter),
            chunky: Vec::new(),
            splats: Vec::new(),
            splat_mesh: None,
            particles: Vec::new(),
            carry: 0.0,
            armed: false,
            previous: None,
            ribbon: None,
            fade: 1.0,
            shapes: Vec::new(),
            shares: Vec::new(),
            mesh_entity: Entity::PLACEHOLDER,
            mesh: Handle::default(),
        };
        let mut random = Lcg::default();
        let a = Affine3A::IDENTITY;
        let mut born = Vec::new();
        for _ in 0..10 {
            step_emitter(&mut sim, &emitter, 0.1, a, a, a, a, None, true, None, 1.0, &mut random);
            born.push(sim.particles.len());
        }
        assert_eq!(born, [0, 1, 1, 2, 2, 3, 3, 4, 4, 5]);
    }

    #[test]
    fn a_burst_fires_once_when_armed() {
        let emitter = Emitter {
            kind: 1,
            birth_rate: 3.0,
            life: 1.5,
            ..Emitter::default()
        };
        let mut sim = EmitterSim {
            item: 0,
            live: Live::of(&emitter),
            rest: Live::of(&emitter),
            chunky: Vec::new(),
            splats: Vec::new(),
            splat_mesh: None,
            particles: Vec::new(),
            carry: 0.0,
            armed: true,
            previous: None,
            ribbon: None,
            fade: 1.0,
            shapes: Vec::new(),
            shares: Vec::new(),
            mesh_entity: Entity::PLACEHOLDER,
            mesh: Handle::default(),
        };
        let mut random = Lcg::default();
        let a = Affine3A::IDENTITY;
        step_emitter(&mut sim, &emitter, 0.05, a, a, a, a, None, true, None, 1.0, &mut random);
        step_emitter(&mut sim, &emitter, 0.05, a, a, a, a, None, true, None, 1.0, &mut random);
        assert_eq!(sim.particles.len(), 3);
        assert!(!sim.armed);
    }

    #[test]
    fn gravity_moves_the_place_not_the_velocity() {
        let emitter = Emitter {
            kind: 1,
            birth_rate: 1.0,
            life: 10.0,
            gravity_multiplier: 1.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim {
            item: 0,
            live: Live::of(&emitter),
            rest: Live::of(&emitter),
            chunky: Vec::new(),
            splats: Vec::new(),
            splat_mesh: None,
            particles: Vec::new(),
            carry: 0.0,
            armed: true,
            previous: None,
            ribbon: None,
            fade: 1.0,
            shapes: Vec::new(),
            shares: Vec::new(),
            mesh_entity: Entity::PLACEHOLDER,
            mesh: Handle::default(),
        };
        let mut random = Lcg::default();
        let a = Affine3A::IDENTITY;
        step_emitter(&mut sim, &emitter, 0.1, a, a, a, a, None, true, None, 1.0, &mut random);
        for _ in 0..10 {
            step_emitter(&mut sim, &emitter, 0.1, a, a, a, a, None, true, None, 1.0, &mut random);
        }
        let p = sim.particles[0];
        // One second fallen: 0.5 * 9.8 * 1^2.
        assert!((p.position.z + 4.9).abs() < 1e-3, "{}", p.position.z);
        assert_eq!(p.velocity, Vec3::ZERO);
    }

    #[test]
    fn a_cut_silences_the_party_but_its_own_actors_and_a_silent_emitter_keeps_its_burst() {
        assert_eq!(silenced_in_cut([1, 2, 3], &[2, 9]), vec![1, 3]);
        let emitter = Emitter {
            kind: 1,
            life: 1.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim {
            item: 0,
            live: Live::of(&emitter),
            rest: Live::of(&emitter),
            chunky: Vec::new(),
            splats: Vec::new(),
            splat_mesh: None,
            particles: Vec::new(),
            carry: 0.0,
            armed: true,
            previous: None,
            ribbon: None,
            fade: 1.0,
            shapes: Vec::new(),
            shares: Vec::new(),
            mesh_entity: Entity::PLACEHOLDER,
            mesh: Handle::default(),
        };
        let a = Affine3A::IDENTITY;
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a,
            a,
            None,
            false,
            None,
            1.0,
            &mut Lcg::default(),
        );
        assert!(sim.armed);
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a,
            a,
            None,
            true,
            None,
            1.0,
            &mut Lcg::default(),
        );
        assert!(!sim.armed);
    }
}

/// The sounds of the effects playing (#30; DAOLib dev/AUDIO.md Q9, lib-agent-2's reading of
/// `CCVisualEffect` 0x007EA220): each phase an effect enters plays its row's sound if it has one,
/// the impact's and the cessation's as one-shots at the effect, the duration's as one instance
/// that follows the effect and stops at the next phase or when the effect is gone. The volume and
/// pitch columns are 0 in every row but one, so they are not read.
#[derive(Resource, Default)]
struct EffectSounds {
    /// By effect: the phase last sounded and the duration's voice.
    seen: HashMap<Entity, (usize, Vec<crate::audio::mixer::VoiceId>)>,
}

fn effect_sounds(
    mut sounds: ResMut<EffectSounds>,
    mut mixer: ResMut<crate::audio::mixer::Mixer>,
    listener: Res<crate::audio::mixer::Listener>,
    effects: Query<(Entity, &VisualEffect)>,
    globals: Query<&GlobalTransform>,
    world: Res<ScriptWorld>,
) {
    if mixer.off {
        return;
    }
    let loading = world.0.interface.game_mode == GameMode::Loading;
    for (entity, effect) in &effects {
        let (seen, voice) = sounds.seen.entry(entity).or_insert((usize::MAX, Vec::new()));
        // The effect's position, or with x and y both 0 its model's animated one (0x007EA2C9-0x007EA2E6): the root's is both.
        let at = globals
            .get(effect.root)
            .map_or(Vec3::ZERO, |g| crate::audio::mixer::to_game(g.translation()));
        for &v in voice.iter() {
            mixer.set_at(v, at);
        }
        if *seen == effect.phase {
            continue;
        }
        *seen = effect.phase;
        // Every change stops the duration's instance first (0x007EA220).
        for v in voice.drain(..) {
            mixer.fade_out(v, 0.1);
        }
        // None in the Loading mode (0x007EA26F), none for a phase whose clip the tree lacks (SetPhase 0x007EAB50: an
        // effect with no clips at all keeps a duration only here).
        if loading || effect.phase >= DONE || effect.asset.phases[effect.phase].is_none() {
            continue;
        }
        let row = &effect.asset.row;
        let (path, what) = match effect.phase {
            1 => (row.sound_impact.trim(), "spell impact"),
            2 => (row.sound_duration.trim(), "spell duration"),
            3 => (row.sound_cessation.trim(), "spell cessation"),
            _ => continue,
        };
        if path.is_empty() {
            continue;
        }
        *voice = crate::audio::creature_sound::start_event(
            &mut mixer,
            &listener,
            path,
            at,
            true,
            effect.phase == DURATION,
            &[],
            what,
        );
    }
    // An effect gone stops its duration.
    let gone: Vec<Entity> = sounds
        .seen
        .keys()
        .copied()
        .filter(|e| effects.get(*e).is_err())
        .collect();
    for e in gone {
        for v in sounds.seen.remove(&e).map(|(_, v)| v).unwrap_or_default() {
            mixer.fade_out(v, 0.1);
        }
    }
}

#[cfg(test)]
mod phase_tests {
    use super::*;

    fn clip(seconds: f32) -> Option<PhaseClip> {
        Some(PhaseClip {
            length: seconds.max(1e-3),
            seconds,
            channels: Vec::new(),
            events: Vec::new(),
        })
    }

    fn asset(phases: [Option<PhaseClip>; 4]) -> EffectAsset {
        EffectAsset {
            row: EffectRow::default(),
            priority: 0,
            tint: None,
            effect: Effect::default(),
            phases,
            materials: Vec::new(),
            splat_materials: Vec::new(),
            meshes: Vec::new(),
        }
    }

    /// `GetStopMode`: an impact and no duration, a clip of no length counting as none.
    #[test]
    fn an_impact_alone_plays_out() {
        assert!(impact_only(&asset([None, clip(1.0), None, None])));
        assert!(impact_only(&asset([None, clip(1.0), clip(0.0), None])));
        assert!(!impact_only(&asset([None, clip(1.0), clip(2.0), None])));
        assert!(!impact_only(&asset([None, None, None, None])));
    }

    /// FitDurationToVisual: every branch of 0x0079FA70.
    #[test]
    fn a_visuals_length_fits_its_effect() {
        const INSTANT: i32 = 1;
        const TEMPORARY: i32 = 2;
        const PERMANENT: i32 = 3;
        let looping = asset([None, clip(1.0), clip(2.0), clip(0.5)]);
        let flash = asset([None, clip(1.0), None, clip(0.5)]);
        // Instant: temporary for its clips, unless impact-only.
        assert_eq!(fitted_duration(&looping, INSTANT, 0.0), Some((TEMPORARY, 3.0)));
        assert_eq!(fitted_duration(&flash, INSTANT, 0.0), None);
        // Lasting: only an impact-only one is cut to its clips.
        assert_eq!(fitted_duration(&looping, PERMANENT, 0.0), None);
        assert_eq!(fitted_duration(&flash, PERMANENT, 0.0), Some((TEMPORARY, 1.0)));
        // Temporary: the cessation's length early, no less than 0; impact-only no later than its clips.
        assert_eq!(fitted_duration(&looping, TEMPORARY, 10.0), Some((TEMPORARY, 9.5)));
        assert_eq!(fitted_duration(&looping, TEMPORARY, 0.2), Some((TEMPORARY, 0.0)));
        assert_eq!(fitted_duration(&flash, TEMPORARY, 10.0), Some((TEMPORARY, 0.5)));
    }

    /// The top effect: strictly above the baseline, the first of equals; a winner with no material lays nothing.
    #[test]
    fn the_top_effect_is_the_first_of_the_highest() {
        let mut world = World::new();
        let (owner, a, b, c, d) = (
            world.spawn_empty().id(),
            world.spawn_empty().id(),
            world.spawn_empty().id(),
            world.spawn_empty().id(),
            world.spawn_empty().id(),
        );
        let candidate = |entity, priority, lays| Candidate {
            entity,
            owner,
            id: 0,
            held: true,
            priority,
            lays,
        };
        let list = [candidate(a, 500, true), candidate(b, 500, true), candidate(c, 0, true)];
        let mut laid = HashMap::new();
        top_effect(&list, owner, 0, &mut laid);
        assert_eq!(laid.get(&owner), Some(&a));
        // Applied with its own Priority as the baseline, an equal does not replace the one laid.
        laid.insert(owner, b);
        top_effect(&list, owner, 500, &mut laid);
        assert_eq!(laid.get(&owner), Some(&b));
        // A Priority of 0 never wins from the baseline of 0.
        let mut alone = HashMap::new();
        top_effect(&[candidate(c, 0, true)], owner, 0, &mut alone);
        assert!(alone.is_empty());
        // The highest lays nothing without a material, and the one laid stays.
        laid.insert(owner, a);
        top_effect(
            &[candidate(a, 100, true), candidate(d, 900, false)],
            owner,
            0,
            &mut laid,
        );
        assert_eq!(laid.get(&owner), Some(&a));
    }

    /// The tree's weighted mean: a lone clip is itself whatever its weight; the fade moves between two.
    #[test]
    fn channels_blend_by_weight() {
        let v = blend_value(tag::BIRTH_RATE, [10.0, 0.0, 0.0, 0.0], [0.0; 4], 0.75, 0.25);
        assert!((v[0] - 7.5).abs() < 1e-5);
    }

    /// A splat's grid: a vertex over a step or with no ground drops out.
    #[test]
    fn a_splats_vertices_drop_out_at_a_step() {
        let flat = |z: Option<f32>, x: f32| (Vec3::new(x, 0.0, 0.0), z);
        let row: Vec<_> = vec![
            flat(Some(0.0), 0.0),
            flat(Some(0.0), 1.0),
            flat(Some(5.0), 2.0),
            flat(None, 3.0),
        ];
        let mut grid = row.clone();
        grid.extend(row);
        let v = valid_splat_vertices(&grid, 4, 2, 0.75, 9.0);
        assert_eq!(v[0].1, 1.0, "flat, its neighbours within the step");
        assert_eq!(v[1].1, 0.0, "beside the step");
        assert_eq!(v[2].1, 0.0, "the step itself, and no ground beside it");
        assert_eq!(
            (v[3].0.z, v[3].1),
            (9.0, 0.0),
            "no ground: the particle's height, not shown"
        );
    }

    /// At most five live, a sixth dropped; each goes at its life's end; a held flipbook stops on its last frame.
    #[test]
    fn a_splat_ages_and_a_sixth_is_dropped() {
        let splat = daolib_sys::Splat {
            width: 1.0,
            height: 1.0,
            samples_width: 2,
            samples_height: 2,
            life: 1.0,
            flipbook_type: 1,
            flipbook_frames_per_second: 4.0,
            flipbook_rows: 2,
            flipbook_columns: 2,
            hold_last_frame: true,
            ..Default::default()
        };
        let mut records = Vec::new();
        let mut random = Lcg::default();
        for _ in 0..6 {
            spawn_splat(&mut records, &splat, Vec3::ZERO, None, &mut random);
        }
        assert_eq!(records.len(), MOST_SPLATS);
        update_splats(&mut records, &splat, 0.5);
        assert!((records[0].frame - 0.5).abs() < 1e-5);
        update_splats(&mut records, &splat, 0.25);
        assert!((records[0].frame - 0.75).abs() < 1e-5);
        update_splats(&mut records, &splat, 0.2);
        update_splats(&mut records, &splat, 0.1);
        assert!(records.is_empty());
    }

    /// The budget: over the pool, the next frame's share falls, at least a quad each; a refusal past its end.
    #[test]
    fn the_quad_budget_thins_a_frame_late() {
        let mut budget = QuadBudget::default();
        assert_eq!(budget.allocate(1, 257), None);
        for _ in 0..19 {
            assert_eq!(budget.allocate(1, 256), Some(256));
        }
        assert_eq!(budget.allocate(1, 256), None, "past the 5000 quads");
        budget.next_frame();
        assert_eq!(budget.percentage[1], 5000 * 100 / (256 * 20));
        assert_eq!(budget.allocate(1, 256), Some(256 * 97 / 100));
        assert_eq!(budget.allocate(1, 1), Some(1));
        budget.next_frame();
        assert_eq!(budget.percentage[1], 100);
    }

    /// A zero spread draws nothing; the box draws its face within.
    #[test]
    fn a_zero_spread_keeps_the_stream() {
        let emitter = Emitter {
            life: 1.0,
            ..Default::default()
        };
        let mut live = Live::of(&emitter);
        let a = Affine3A::IDENTITY;
        let mut random = Lcg::default();
        birth(
            &emitter,
            &live,
            Vec3::ZERO,
            None,
            a,
            Vec3::X,
            Vec3::Y,
            false,
            None,
            Vec3::ZERO,
            &mut random,
        );
        let plain = random.0;
        live.spawn_spread = Vec2::new(0.1, 0.1);
        let mut random = Lcg::default();
        birth(
            &emitter,
            &live,
            Vec3::ZERO,
            None,
            a,
            Vec3::X,
            Vec3::Y,
            false,
            None,
            Vec3::ZERO,
            &mut random,
        );
        let mut stepped = Lcg(plain);
        stepped.next();
        stepped.next();
        assert_eq!(random.0, stepped.0);
    }

    /// With no volume the direction is the node's matrix times z, not normalised: a scaled model's flies the faster.
    #[test]
    fn a_scaled_node_scales_the_speed() {
        let emitter = Emitter {
            life: 1.0,
            initial_speed: 2.0,
            ..Default::default()
        };
        let live = Live::of(&emitter);
        let a = Affine3A::from_scale(Vec3::splat(3.0));
        let mut random = Lcg::default();
        let p = birth(
            &emitter,
            &live,
            Vec3::ZERO,
            None,
            a,
            Vec3::X,
            Vec3::Y,
            false,
            None,
            Vec3::ZERO,
            &mut random,
        );
        assert!((p.velocity.z - 6.0).abs() < 1e-5);
    }

    /// A physics emitter has no blueprint acceleration or movement spread (0x00560E10).
    #[test]
    fn a_physics_emitter_ignores_acceleration() {
        let emitter = Emitter {
            acceleration: 5.0,
            rotational_acceleration: 5.0,
            movement_spread_x: 30.0,
            gravity_multiplier: 2.0,
            is_physics_emitter: true,
            ..Default::default()
        };
        let live = Live::of(&emitter);
        assert_eq!(live.acceleration, 0.0);
        assert_eq!(live.spin_acceleration, 0.0);
        assert_eq!(live.movement_spread, Vec2::ZERO);
        assert_eq!(live.gravity, 2.0);
    }
}

#[cfg(test)]
mod ring_tests {
    use super::*;

    /// A creature's ring is the other end of its effect's relationship: the effect gone (its root a child of the creature, so
    /// taken by a shape change), the creature has no ring left to keep, and the ring system draws it for the new figure.
    #[test]
    fn a_ring_goes_with_its_effect() {
        let mut world = World::new();
        let creature = world.spawn_empty().id();
        let effect = world
            .spawn(RingOf {
                creature,
                row: RING_PARTY,
            })
            .id();
        assert_eq!(world.get::<Ring>(creature).map(|r| r.0), Some(effect));
        world.entity_mut(effect).despawn();
        assert!(world.get::<Ring>(creature).is_none());
    }
}

/// The mesh nodes of a model hierarchy that name a .msh of their own (MMHNodeMeshName, 6307; a VFX mesh's), by node name
/// (MMHName, 6000) in lower case, walked through MMHChildren (6999). Read with core's generic GFF4 reader, as core's model
/// reader does not give the field.
fn node_mesh_files(bytes: &[u8]) -> HashMap<String, String> {
    const NAME: u32 = 6000;
    const NODE_MESH_NAME: u32 = 6307;
    const CHILDREN: u32 = 6999;
    let mut found = HashMap::new();
    let Ok(file) = daolib_sys::Gff4::parse(bytes) else {
        return found;
    };
    let mut stack: Vec<daolib_sys::Gff4Node<'_>> = file.root().into_iter().collect();
    while let Some(node) = stack.pop() {
        if let (Some(name), Some(mesh)) = (node.string(NAME), node.string(NODE_MESH_NAME))
            && !mesh.trim().is_empty()
        {
            found.insert(name.to_ascii_lowercase(), mesh);
        }
        stack.extend(node.list(CHILDREN));
    }
    found
}
