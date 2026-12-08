//! A visual effect out of the game's files, over bytes: the effects table's row naming it (`vfx_base.gda` and its
//! add-ins, merged), its model's emitters (`nemt`), point lights (`nplt`), crust hooks (`crst`), emitter groups
//! (`nemg`), target groups (`emtg`), meshes (`mshh`) and plain nodes with every parameter as the file has it, and how
//! its clips name them.
//!
//! Sources: DAOLib's reading (`src/dao/core/Effect.h`, `Effect.cpp`, DAOLib #181), over all 600 effect models the game
//! takes (`fx*.mmh`) and `vfx_base.gda`'s 993 rows, and the exe's runtime readers it cites (`ReadEmitterBlueprint`
//! 0x00592C60, `ReadEmitterSplatParams` 0x005902D0, remote material 0x005960E8, model size choice 0x007EA550).

use crate::bytes::ReadError;
use crate::gda::{self, Cell};
use crate::gff4::{self, Type};
use crate::m2da;
use crate::model;

/// The tree's nodes that are an effect's phases, each a clip.
pub const IMPACT: &str = "vfximpact";
pub const DURATION: &str = "vfxduration";
pub const CESSATION: &str = "vfxcessation";

// The fields' labels (DAOLib dev/gff4_fields.csv).
const UINT16_LIST: u32 = 8;
const VECTOR3_LIST: u32 = 16;
const MMH_NAME: u32 = 6000;
const MATERIAL_OBJECT: u32 = 6001;
const MATERIAL_LIBRARY: u32 = 6002;
const LIGHT_COLOUR: u32 = 6007;
const LIGHT_RADIUS: u32 = 6008;
const LIGHT_IS_STATIC: u32 = 6009;
const BIRTH_RATE: u32 = 6011;
const BIRTH_RATE_RANGE: u32 = 6012;
const LIFE: u32 = 6013;
const LIFE_RANGE: u32 = 6014;
const SCALE_RANGE: u32 = 6015;
const INITIAL_SPEED: u32 = 6016;
const INITIAL_SPEED_RANGE: u32 = 6017;
const ACCELERATION: u32 = 6018;
const INITIAL_ROTATION_SPEED: u32 = 6019;
const INITIAL_ROTATION_SPEED_RANGE: u32 = 6020;
const ROTATIONAL_ACCELERATION: u32 = 6021;
const INV_MOVEMENT_SPREAD_UPDATE_DELAY: u32 = 6022;
const SPAWN_SPREAD_X: u32 = 6023;
const SPAWN_SPREAD_Y: u32 = 6024;
const MOVEMENT_SPREAD_X: u32 = 6025;
const MOVEMENT_SPREAD_Y: u32 = 6026;
const PER_METER: u32 = 6028;
const WIND: u32 = 6030;
const GRAVITY_MULTIPLIER: u32 = 6031;
const FOLLOW_PATH: u32 = 6032;
const LINK_TOGETHER: u32 = 6033;
const ONLY_WHEN_VISIBLE: u32 = 6034;
const COLLISIONS: u32 = 6035;
const INHERIT_VELOCITY: u32 = 6036;
const ORIENTATION_BEHAVIOR: u32 = 6037;
const PARTICLE_INHERITANCE: u32 = 6038;
const AGE_LIFE: u32 = 6040;
const AGE_SCALE_X: u32 = 6041;
const AGE_SCALE_Y: u32 = 6042;
const AGE_COLOUR: u32 = 6043;
const WITHIN_VOLUME: u32 = 6045;
const INVERT_NORMALS: u32 = 6046;
const BOX_MIN: u32 = 6054;
const BOX_MAX: u32 = 6055;
const DATA_IS_INDEX_STREAM: u32 = 6168;
const FLIPBOOK_FPS: u32 = 6180;
const FLIPBOOK_ROWS: u32 = 6181;
const FLIPBOOK_COLUMNS: u32 = 6182;
const FLIPBOOK_RANDOM_START: u32 = 6183;
const TARGET_NAME: u32 = 6184;
const TARGET_ATTRACTION: u32 = 6185;
const TARGET_RADIUS: u32 = 6186;
const TRACKS_TARGET: u32 = 6187;
const KILL_WHEN_HIT: u32 = 6188;
const FLIPBOOK_TYPE: u32 = 6189;
const EMIT_TYPE: u32 = 6234;
const PHYSICS_EMITTER: u32 = 6239;
const PHYSICS_OBJECT_SPAWN: u32 = 6243;
const ATTACHMENT_TYPE: u32 = 6246;
const ATTACHMENT_NAME: u32 = 6247;
const INTENSITY_VARIATION: u32 = 6249;
const INTENSITY_PERIOD: u32 = 6250;
const INTENSITY_PERIOD_DELTA: u32 = 6251;
const TOTAL_EXPORTS: u32 = 6275;
const AGE_COLOUR_MULTIPLIER: u32 = 6279;
const AGE_SCALE_X_MULTIPLIER: u32 = 6280;
const AGE_SCALE_Y_MULTIPLIER: u32 = 6281;
const BOUNCINESS: u32 = 6282;
const FRICTION: u32 = 6283;
const MESH_PARTICLE_MODEL: u32 = 6284;
const VOLUME_TYPE: u32 = 6285;
const VOLUME_RADIUS: u32 = 6286;
const CYLINDER_LENGTH: u32 = 6287;
const CYLINDER_AXIS: u32 = 6288;
const VOLUME_BOX_MIN: u32 = 6289;
const VOLUME_BOX_MAX: u32 = 6290;
const NORMALS_AS_DIRECTION: u32 = 6291;
const WORLD_AXIS_ACCELERATION: u32 = 6294;
const AFFECT_DOMAIN: u32 = 6296;
const VERTEX_FORMAT: u32 = 6297;
const OBJECT_SPACE_ACCELERATION: u32 = 6298;
const INITIAL_ROTATION: u32 = 6299;
const INITIAL_ROTATION_RANGE: u32 = 6300;
const MESH_UP_AXIS: u32 = 6302;
const MESH_ROLL_AXIS: u32 = 6303;
const UV_DISTRIBUTION_SIZE: u32 = 6308;
const IGNORE_DISTORTION: u32 = 6309;
const SPLAT_WIDTH: u32 = 6310;
const SPLAT_HEIGHT: u32 = 6311;
const SPLAT_SAMPLES_WIDTH: u32 = 6312;
const SPLAT_SAMPLES_HEIGHT: u32 = 6313;
const SPLAT_ORIENTATION_RANGE: u32 = 6314;
const SPLAT_LIFE: u32 = 6315;
const SPLAT_FLIPBOOK_TYPE: u32 = 6316;
const SPLAT_FLIPBOOK_FPS: u32 = 6317;
const SPLAT_FLIPBOOK_ROWS: u32 = 6318;
const SPLAT_FLIPBOOK_COLUMNS: u32 = 6319;
const SPLAT_FLIPBOOK_RANDOM_START: u32 = 6320;
const CAN_SPLAT: u32 = 6321;
const LOD: u32 = 6323;
const SPLAT_MATERIAL: u32 = 6324;
const USER_PARAM_NAME: u32 = 6325;
const REMOTE_DECAL: u32 = 6327;
const REMOTE_FRESNEL_FALLOFF: u32 = 6328;
const REMOTE_INVERT_FRESNEL: u32 = 6329;
const REMOTE_ALPHA: u32 = 6331;
const REMOTE_TINT: u32 = 6332;
const PRESIMULATE_TIME: u32 = 6333;
const CAN_BE_OCCLUDED: u32 = 6339;
const VARIATION_TINT: u32 = 6340;
const SPLAT_HOLD_LAST_FRAME: u32 = 6341;
const SPAWN_ON_SURFACE: u32 = 6342;
const NORMAL_FOR_VELOCITY: u32 = 6343;
const SPLAT_COLOUR_MULTIPLIER: u32 = 6344;
const LIGHT_VERSION: u32 = 6345;
const CHILDREN: u32 = 6999;

/// A [`Part`]'s structs deeper than this are left out: the game's go three deep under a node.
const PARTS_DEEP: usize = 8;

/// A sound a row plays: its event's name and its volume and pitch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    pub name: String,
    pub volume: f32,
    pub pitch: f32,
}

/// A model a row takes at a size.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SizedModel {
    /// `ModelNameN` trimmed of spaces and tabs, as the engine loads it, without `.mmh`.
    pub model: String,
    /// `SizeN`.
    pub size: f32,
}

impl SizedModel {
    /// Returns the model's file, e.g. `"fxc_wisp_c.mmh"`; empty if [`SizedModel::model`] is empty.
    pub fn file(&self) -> String {
        with_extension(&self.model, ".mmh")
    }
}

/// The model an effect is drawn with and how much it is scaled.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    pub model: SizedModel,
    /// The owner's size over the model's: 1 where either is 0.
    pub scale: f32,
}

impl Default for Chosen {
    fn default() -> Self {
        Self {
            model: SizedModel::default(),
            scale: 1.0,
        }
    }
}

/// An effect's row of the visual effects table (`vfx_base.gda`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub id: i32,
    pub label: String,
    /// `"D"`, `"F"`, `"T"`, `"C"`.
    pub kind: String,
    pub fixed_orientation: bool,
    pub align_to_ground: bool,
    /// `ModelName1..3` with `Size1..3`: the leading ones that name a model, and `ModelName2` and `3` only when
    /// `Size1` is above 0, as the engine's row loader reads them.
    pub sizes: Vec<SizedModel>,
    /// `BlendTreeName`: the `.anb` without its extension.
    pub tree: String,
    /// `CrustEffect`.
    pub crust: bool,
    pub impact: Sound,
    pub duration: Sound,
    pub cessation: Sound,
    pub tint: String,
    pub load_global: i64,
    pub pause_animate: bool,
    pub priority: i64,
    pub show_in_paper_doll: bool,
}

impl Row {
    /// Returns the model the engine takes for an owner of a size (0x007EA550): with a size and `Size1` above 0 and
    /// several models, the one whose size is nearest the owner's (a tie the smaller, one past the last size the last),
    /// else the first; scaled by owner size over its size. `None` for a row with no model.
    pub fn model_for(&self, owner_size: f32) -> Option<Chosen> {
        if self.sizes.is_empty() {
            return None;
        }
        let mut at = 0;
        if owner_size > 0.0 && self.sizes[0].size > 0.0 && self.sizes.len() > 1 && owner_size > self.sizes[0].size {
            at = self.sizes.len() - 1;
            for i in 1..self.sizes.len() {
                if owner_size <= self.sizes[i].size {
                    let upper = self.sizes[i].size - owner_size < owner_size - self.sizes[i - 1].size;
                    at = if upper { i } else { i - 1 };
                    break;
                }
            }
        }
        let taken = self.sizes[at].clone();
        let scale = if owner_size > 0.0 && taken.size > 0.0 {
            owner_size / taken.size
        } else {
            1.0
        };
        Some(Chosen { model: taken, scale })
    }

    /// Returns the tree's file, e.g. `"fxc_wisp_c.anb"`; empty for a row with no tree.
    pub fn tree_file(&self) -> String {
        with_extension(&self.tree, ".anb")
    }
}

/// Returns an effect's row from the merged visual effects table (`vfx_`), or `None` if `id` is absent.
pub fn row_of(effects: &m2da::Merged, id: i32) -> Option<Row> {
    let row = effects.find_row(id)?;
    let number = |column: &str| cell_number(effects, row, column);
    let text = |column: &str| cell_text(effects, row, column);
    let mut out = Row {
        id,
        label: text("Label"),
        kind: text("Type"),
        fixed_orientation: number("FixedOrientation") != 0.0,
        align_to_ground: number("AlignToGround") != 0.0,
        sizes: Vec::new(),
        tree: text("BlendTreeName"),
        crust: number("CrustEffect") != 0.0,
        impact: sound_of(effects, row, "SoundImpact"),
        duration: sound_of(effects, row, "SoundDuration"),
        cessation: sound_of(effects, row, "SoundCessation"),
        tint: text("Tint"),
        load_global: number("LoadGlobal") as i64,
        pause_animate: number("PauseAnimate") != 0.0,
        priority: number("Priority") as i64,
        show_in_paper_doll: number("ShowInPaperDoll") != 0.0,
    };
    for (model_col, size_col) in [
        ("ModelName1", "Size1"),
        ("ModelName2", "Size2"),
        ("ModelName3", "Size3"),
    ] {
        let name = text(model_col).trim_matches([' ', '\t']).to_owned();
        if name.is_empty() || (!out.sizes.is_empty() && out.sizes[0].size <= 0.0) {
            break;
        }
        out.sizes.push(SizedModel {
            model: name,
            size: number(size_col) as f32,
        });
    }
    Some(out)
}

/// The value held in a [`Raw`] field.
#[derive(Clone, Debug, PartialEq)]
pub enum RawValue {
    /// A whole number (or a talk-table string's strref).
    Int(i64),
    /// The floats of a float, double (cast to f32), or vector/matrix field.
    Floats(Vec<f32>),
    Text(String),
}

/// A field as the file has it, kept for what the typed members do not read.
#[derive(Clone, Debug, PartialEq)]
pub struct Raw {
    pub label: u32,
    pub kind: Type,
    pub value: RawValue,
}

/// A struct of a node that the typed members do not read: its label and fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub label: String,
    pub fields: Vec<Raw>,
    pub parts: Vec<Self>,
}

/// What a node's export drives: its `MMHExportTagVariableType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parameter {
    Rotation,
    Translation,
    GobRotation,
    GobTranslation,
    Life,
    LifeRange,
    BirthRate,
    BirthRateRange,
    InitialSpeed,
    InitialSpeedRange,
    Acceleration,
    GravityMultiplier,
    InitialRotationSpeed,
    InitialRotationSpeedRange,
    SpawnSpreadX,
    SpawnSpreadY,
    MovementSpreadX,
    MovementSpreadY,
    InvMovementSpreadUpdateDelay,
    ScaleRange,
    TargetAttraction,
    TargetRadius,
    Colour,
    Radius,
    Scale,
    AgeMapColourMultiplier,
    AgeMapScaleXMultiplier,
    AgeMapScaleYMultiplier,
    RotationalAcceleration,
    WorldAxisAcceleration,
    RemoteMaterialTintColour,
    RemoteMaterialFresnelFalloff,
    RemoteMaterialAlpha,
    MaterialColour,
    SplatColourMultiplier,
    /// Any other `variable_type` number not in the known table.
    Other(u32),
}

impl Parameter {
    pub fn of(raw: u32) -> Self {
        match raw {
            0 => Self::Rotation,
            1 => Self::Translation,
            4 => Self::GobRotation,
            5 => Self::GobTranslation,
            6 => Self::Life,
            7 => Self::LifeRange,
            8 => Self::BirthRate,
            9 => Self::BirthRateRange,
            10 => Self::InitialSpeed,
            11 => Self::InitialSpeedRange,
            12 => Self::Acceleration,
            13 => Self::GravityMultiplier,
            14 => Self::InitialRotationSpeed,
            15 => Self::InitialRotationSpeedRange,
            16 => Self::SpawnSpreadX,
            17 => Self::SpawnSpreadY,
            18 => Self::MovementSpreadX,
            19 => Self::MovementSpreadY,
            20 => Self::InvMovementSpreadUpdateDelay,
            21 => Self::ScaleRange,
            22 => Self::TargetAttraction,
            23 => Self::TargetRadius,
            24 => Self::Colour,
            25 => Self::Radius,
            27 => Self::Scale,
            28 => Self::AgeMapColourMultiplier,
            29 => Self::AgeMapScaleXMultiplier,
            30 => Self::AgeMapScaleYMultiplier,
            31 => Self::RotationalAcceleration,
            32 => Self::WorldAxisAcceleration,
            33 => Self::RemoteMaterialTintColour,
            34 => Self::RemoteMaterialFresnelFalloff,
            35 => Self::RemoteMaterialAlpha,
            36 => Self::MaterialColour,
            37 => Self::SplatColourMultiplier,
            other => Self::Other(other),
        }
    }

    pub fn as_u32(self) -> u32 {
        match self {
            Self::Rotation => 0,
            Self::Translation => 1,
            Self::GobRotation => 4,
            Self::GobTranslation => 5,
            Self::Life => 6,
            Self::LifeRange => 7,
            Self::BirthRate => 8,
            Self::BirthRateRange => 9,
            Self::InitialSpeed => 10,
            Self::InitialSpeedRange => 11,
            Self::Acceleration => 12,
            Self::GravityMultiplier => 13,
            Self::InitialRotationSpeed => 14,
            Self::InitialRotationSpeedRange => 15,
            Self::SpawnSpreadX => 16,
            Self::SpawnSpreadY => 17,
            Self::MovementSpreadX => 18,
            Self::MovementSpreadY => 19,
            Self::InvMovementSpreadUpdateDelay => 20,
            Self::ScaleRange => 21,
            Self::TargetAttraction => 22,
            Self::TargetRadius => 23,
            Self::Colour => 24,
            Self::Radius => 25,
            Self::Scale => 27,
            Self::AgeMapColourMultiplier => 28,
            Self::AgeMapScaleXMultiplier => 29,
            Self::AgeMapScaleYMultiplier => 30,
            Self::RotationalAcceleration => 31,
            Self::WorldAxisAcceleration => 32,
            Self::RemoteMaterialTintColour => 33,
            Self::RemoteMaterialFresnelFalloff => 34,
            Self::RemoteMaterialAlpha => 35,
            Self::MaterialColour => 36,
            Self::SplatColourMultiplier => 37,
            Self::Other(v) => v,
        }
    }
}

/// A key of an emitter's age map: a particle's scale and colour at a share of its life.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgeKey {
    /// 0 at birth, 1 at death.
    pub life_elapsed: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub colour: [f32; 4],
}

impl Default for AgeKey {
    fn default() -> Self {
        Self {
            life_elapsed: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            colour: [1.0; 4],
        }
    }
}

/// Where an emitter's particles are born (`spnv`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpawnVolume {
    /// 0 a mesh (its points and indices), 1 a sphere (its radius), 2 a cylinder (its radius, length and axis), 3 a box
    /// (its corners); a shape's other fields are NaN in the files.
    pub kind: u8,
    pub spawn_within_volume: bool,
    pub invert_normals: bool,
    pub normals_as_direction: bool,
    pub radius: f32,
    pub cylinder_length: f32,
    pub cylinder_axis: [f32; 3],
    pub box_min: [f32; 3],
    pub box_max: [f32; 3],
    pub points: Vec<[f32; 3]>,
    pub indices: Vec<u16>,
}

/// What an emitter's particles are born on: an `emat`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attachment {
    pub kind: u32,
    pub name: String,
    pub spawn_on_surface: bool,
    pub use_normal_for_velocity: bool,
}

/// Where a particle lands: an emitter's splat (`spla`).
#[derive(Clone, Debug, PartialEq)]
pub struct Splat {
    pub material: String,
    pub width: f32,
    pub height: f32,
    pub samples_width: u32,
    pub samples_height: u32,
    pub orientation_range: f32,
    pub life: f32,
    pub flipbook_type: u8,
    pub flipbook_frames_per_second: f32,
    pub flipbook_rows: u8,
    pub flipbook_columns: u8,
    pub flipbook_random_start_frame: bool,
    pub hold_last_frame: bool,
    pub age_map_colour_multiplier: [f32; 4],
    pub age_map: Vec<AgeKey>,
}

impl Default for Splat {
    fn default() -> Self {
        Self {
            material: String::new(),
            width: 0.0,
            height: 0.0,
            samples_width: 0,
            samples_height: 0,
            orientation_range: 0.0,
            life: 0.0,
            flipbook_type: 0,
            flipbook_frames_per_second: 0.0,
            flipbook_rows: 0,
            flipbook_columns: 0,
            flipbook_random_start_frame: false,
            hold_last_frame: false,
            age_map_colour_multiplier: [1.0; 4],
            age_map: Vec::new(),
        }
    }
}

/// An emitter: a `nemt` node's fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Emitter {
    pub material: String,
    pub material_library: String,
    /// 0 emits at its birth rate all the time; 1 is a burst.
    pub kind: u8,
    pub birth_rate: f32,
    pub birth_rate_range: f32,
    pub life: f32,
    pub life_range: f32,
    pub scale_range: f32,
    pub initial_speed: f32,
    pub initial_speed_range: f32,
    pub acceleration: f32,
    pub initial_rotation: f32,
    pub initial_rotation_range: f32,
    pub initial_rotation_speed: f32,
    pub initial_rotation_speed_range: f32,
    pub rotational_acceleration: f32,
    pub inv_movement_spread_update_delay: f32,
    pub spawn_spread_x: f32,
    pub spawn_spread_y: f32,
    pub movement_spread_x: f32,
    pub movement_spread_y: f32,
    pub gravity_multiplier: f32,
    pub world_axis_acceleration: [f32; 3],
    pub object_space_acceleration: bool,
    pub birth_rate_in_particles_per_meter: bool,
    pub affected_by_wind: bool,
    pub follow_path: bool,
    pub link_particles_together: bool,
    pub update_only_when_visible: bool,
    pub enable_collisions: bool,
    pub inherit_velocity_instead_of_pos: bool,
    pub bounciness: f32,
    pub friction: f32,
    pub orientation_behavior: u32,
    pub particle_inheritance: u32,
    pub flipbook_type: u8,
    pub flipbook_frames_per_second: f32,
    pub flipbook_rows: u8,
    pub flipbook_columns: u8,
    pub flipbook_random_start_frame: bool,
    pub target_name: String,
    pub target_attraction: f32,
    pub target_radius: f32,
    pub spawn_direction_tracks_target: bool,
    pub kill_particle_when_target_hit: bool,
    pub is_physics_emitter: bool,
    pub is_physics_object_spawn_emitter: bool,
    pub mesh_particle_model: String,
    pub mesh_particle_up_axis: [f32; 3],
    pub mesh_particle_roll_axis: [f32; 3],
    pub vertex_format: u8,
    pub uv_distribution_size: u32,
    pub ignore_distortion: bool,
    pub can_particles_splat: bool,
    pub lod: u8,
    pub user_param_name: String,
    pub use_variation_tint: bool,
    pub age_map_colour_multiplier: [f32; 4],
    pub age_map_scale_x_multiplier: f32,
    pub age_map_scale_y_multiplier: f32,
    pub age_map: Vec<AgeKey>,
    pub spawn_volume: Option<SpawnVolume>,
    pub attachments: Vec<Attachment>,
    pub splat: Option<Splat>,
}

impl Default for Emitter {
    fn default() -> Self {
        Self {
            material: String::new(),
            material_library: String::new(),
            kind: 0,
            birth_rate: 0.0,
            birth_rate_range: 0.0,
            life: 0.0,
            life_range: 0.0,
            scale_range: 0.0,
            initial_speed: 0.0,
            initial_speed_range: 0.0,
            acceleration: 0.0,
            initial_rotation: 0.0,
            initial_rotation_range: 0.0,
            initial_rotation_speed: 0.0,
            initial_rotation_speed_range: 0.0,
            rotational_acceleration: 0.0,
            inv_movement_spread_update_delay: 0.0,
            spawn_spread_x: 0.0,
            spawn_spread_y: 0.0,
            movement_spread_x: 0.0,
            movement_spread_y: 0.0,
            gravity_multiplier: 0.0,
            world_axis_acceleration: [0.0; 3],
            object_space_acceleration: false,
            birth_rate_in_particles_per_meter: false,
            affected_by_wind: false,
            follow_path: false,
            link_particles_together: false,
            update_only_when_visible: false,
            enable_collisions: false,
            inherit_velocity_instead_of_pos: false,
            bounciness: 0.0,
            friction: 0.0,
            orientation_behavior: 0,
            particle_inheritance: 0,
            flipbook_type: 0,
            flipbook_frames_per_second: 0.0,
            flipbook_rows: 0,
            flipbook_columns: 0,
            flipbook_random_start_frame: false,
            target_name: String::new(),
            target_attraction: 0.0,
            target_radius: 0.0,
            spawn_direction_tracks_target: false,
            kill_particle_when_target_hit: false,
            is_physics_emitter: false,
            is_physics_object_spawn_emitter: false,
            mesh_particle_model: String::new(),
            mesh_particle_up_axis: [0.0; 3],
            mesh_particle_roll_axis: [0.0; 3],
            vertex_format: 0,
            uv_distribution_size: 0,
            ignore_distortion: false,
            can_particles_splat: false,
            lod: 0,
            user_param_name: String::new(),
            use_variation_tint: false,
            age_map_colour_multiplier: [1.0; 4],
            age_map_scale_x_multiplier: 1.0,
            age_map_scale_y_multiplier: 1.0,
            age_map: Vec::new(),
            spawn_volume: None,
            attachments: Vec::new(),
            splat: None,
        }
    }
}

/// A point light: an `nplt` node's fields.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Light {
    pub colour: [f32; 4],
    pub radius: f32,
    pub is_static: bool,
    pub intensity_variation: f32,
    pub intensity_period: f32,
    pub intensity_period_delta: f32,
    pub affect_domain: u8,
    pub can_be_occluded: bool,
    pub use_variation_tint: bool,
    pub version: u8,
}

/// One node of the effect's model, and what its kind makes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub node: model::Node,
    pub emitter: Option<Emitter>,
    pub light: Option<Light>,
    /// A `nemg`'s or a `mshh`'s `MMHMaterialObject`.
    pub material: String,
    /// Its `bbox`: the least and most corners.
    pub bounds: Option<[[f32; 4]; 2]>,
    /// Every field of its struct that is no list nor struct, as the file has it.
    pub fields: Vec<Raw>,
    /// Its structs no typed member reads.
    pub parts: Vec<Part>,
}

/// What a clip's channel drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Driven<'a> {
    /// Index in [`Effect::items`].
    pub item: usize,
    pub exported: &'a model::Export,
    pub parameter: Parameter,
}

/// The remote material an effect puts on what it is a crust of: the model's own fields. The exe reads it only when the
/// model has the tint, each other field with the default given here.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteMaterial {
    pub decal: String,
    pub fresnel_falloff: f32,
    pub invert_fresnel: bool,
    pub alpha: f32,
    pub tint: [f32; 4],
}

impl Default for RemoteMaterial {
    fn default() -> Self {
        Self {
            decal: String::new(),
            fresnel_falloff: 1.0,
            invert_fresnel: false,
            alpha: 0.0,
            tint: [1.0; 4],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effect {
    pub name: String,
    /// `MMHEmitterPresimulateTime`, seconds.
    pub presimulate_time: f32,
    pub remote_material: Option<RemoteMaterial>,
    /// The model's nodes, in [`model::read`]'s order.
    pub items: Vec<Item>,
    pub total_exports: u32,
}

impl Effect {
    /// Returns the item of a name, in any case; `None` for none.
    pub fn find(&self, node: &str) -> Option<&Item> {
        self.items.iter().find(|item| same_name(&item.node.name, node))
    }

    /// Returns what a clip's channel drives: the export of its name, in any case. `None` for a channel no item exports.
    pub fn drives(&self, channel: &str) -> Option<Driven<'_>> {
        for (i, item) in self.items.iter().enumerate() {
            for exported in &item.node.exports {
                if same_name(&exported.name, channel) {
                    return Some(Driven {
                        item: i,
                        exported,
                        parameter: Parameter::of(exported.variable_type),
                    });
                }
            }
        }
        None
    }
}

/// Reads an effect's model (`.mmh`) as its parts. Refuses bytes that are no model hierarchy.
pub fn read(bytes: &[u8]) -> Result<Effect, ReadError> {
    let hierarchy = model::read(bytes)?;
    let file = gff4::File::parse(bytes)?;
    let root = file.root().ok_or(ReadError {
        at: 0,
        what: "an effect model: a top struct",
    })?;
    let mut effect = Effect {
        name: hierarchy.name,
        presimulate_time: f(&root, PRESIMULATE_TIME, 0.0),
        remote_material: None,
        items: Vec::new(),
        total_exports: u32_of(&root, TOTAL_EXPORTS),
    };
    if root.has(REMOTE_TINT) {
        let none = RemoteMaterial::default();
        effect.remote_material = Some(RemoteMaterial {
            decal: text(&root, REMOTE_DECAL),
            fresnel_falloff: f(&root, REMOTE_FRESNEL_FALLOFF, none.fresnel_falloff),
            invert_fresnel: flag(&root, REMOTE_INVERT_FRESNEL),
            alpha: f(&root, REMOTE_ALPHA, none.alpha),
            tint: floats_or(&root, REMOTE_TINT, none.tint),
        });
    }
    let mut structs = Vec::new();
    for top in root.structs(CHILDREN) {
        if is_node(&top) {
            collect_node_structs(&top, 0, &mut structs);
        }
    }
    for (node, s) in hierarchy.nodes.into_iter().zip(structs.iter()) {
        effect.items.push(item_of(node, s));
    }
    Ok(effect)
}

fn same_name(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

fn f(from: &gff4::Struct<'_>, label: u32, otherwise: f32) -> f32 {
    from.f32(label).unwrap_or(otherwise)
}

fn u8_of(from: &gff4::Struct<'_>, label: u32) -> u8 {
    from.u8(label).unwrap_or(0)
}

fn flag(from: &gff4::Struct<'_>, label: u32) -> bool {
    u8_of(from, label) != 0
}

fn u32_of(from: &gff4::Struct<'_>, label: u32) -> u32 {
    from.u32(label).unwrap_or(0)
}

fn text(from: &gff4::Struct<'_>, label: u32) -> String {
    from.string(label).unwrap_or_default()
}

fn floats_or<const N: usize>(from: &gff4::Struct<'_>, label: u32, otherwise: [f32; N]) -> [f32; N] {
    let mut out = otherwise;
    if let Some(read) = from.floats(label) {
        for (o, v) in out.iter_mut().zip(read.iter()) {
            *o = *v;
        }
    }
    out
}

fn raw_of(from: &gff4::Struct<'_>, field: &gff4::Field) -> Option<Raw> {
    let kind = Type::of(field.kind)?;
    let value = match kind {
        Type::U8 => RawValue::Int(i64::from(from.u8(field.label)?)),
        Type::S8 => RawValue::Int(i64::from(from.i8(field.label)?)),
        Type::U16 => RawValue::Int(i64::from(from.u16(field.label)?)),
        Type::S16 => RawValue::Int(i64::from(from.i16(field.label)?)),
        Type::U32 => RawValue::Int(i64::from(from.u32(field.label)?)),
        Type::S32 => RawValue::Int(i64::from(from.i32(field.label)?)),
        Type::U64 => RawValue::Int(from.u64(field.label)? as i64),
        Type::S64 => RawValue::Int(from.i64(field.label)?),
        Type::F64 => RawValue::Floats(vec![from.f64(field.label)? as f32]),
        Type::String => RawValue::Text(from.string(field.label)?),
        Type::TlkString => RawValue::Int(i64::from(from.tlk(field.label)?.strref)),
        Type::F32 | Type::Vector3 | Type::Vector4 | Type::Quaternion | Type::Color | Type::Matrix => {
            let floats = from.floats(field.label)?;
            if floats.is_empty() {
                return None;
            }
            RawValue::Floats(floats.to_vec())
        }
    };
    Some(Raw {
        label: field.label,
        kind,
        value,
    })
}

fn fields_of(from: &gff4::Struct<'_>) -> Vec<Raw> {
    let mut out = Vec::new();
    for field in from.fields() {
        if (field.flags & (gff4::LIST | gff4::STRUCT)) != 0 || field.kind == gff4::GENERIC {
            continue;
        }
        if let Some(raw) = raw_of(from, field) {
            out.push(raw);
        }
    }
    out
}

fn part_of(from: &gff4::Struct<'_>, deep: usize) -> Part {
    let mut parts = Vec::new();
    if deep < PARTS_DEEP {
        for child in from.structs(CHILDREN) {
            parts.push(part_of(&child, deep + 1));
        }
    }
    Part {
        label: from.label().to_owned(),
        fields: fields_of(from),
        parts,
    }
}

fn is_node(from: &gff4::Struct<'_>) -> bool {
    from.has(CHILDREN) && from.has(MMH_NAME)
}

fn collect_node_structs<'f>(s: &gff4::Struct<'f>, deep: usize, out: &mut Vec<gff4::Struct<'f>>) {
    if deep > model::NODES_DEEP {
        return;
    }
    out.push(*s);
    for child in s.structs(CHILDREN) {
        if is_node(&child) {
            collect_node_structs(&child, deep + 1, out);
        }
    }
}

fn age_map_of(owner: &gff4::Struct<'_>) -> Vec<AgeKey> {
    let mut keys = Vec::new();
    for map in owner.structs(CHILDREN) {
        if map.label() != "amap" {
            continue;
        }
        for key in map.structs(CHILDREN) {
            keys.push(AgeKey {
                life_elapsed: f(&key, AGE_LIFE, 0.0),
                scale_x: f(&key, AGE_SCALE_X, 1.0),
                scale_y: f(&key, AGE_SCALE_Y, 1.0),
                colour: floats_or(&key, AGE_COLOUR, [0.0; 4]),
            });
        }
    }
    keys
}

fn mesh_of(volume: &gff4::Struct<'_>, out: &mut SpawnVolume) {
    for data in volume.structs(CHILDREN) {
        if data.label() != "data" {
            continue;
        }
        if flag(&data, DATA_IS_INDEX_STREAM) {
            let bytes = data.list_bytes(UINT16_LIST, Type::U16).unwrap_or_default();
            out.indices = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            continue;
        }
        let bytes = data.list_bytes(VECTOR3_LIST, Type::Vector3).unwrap_or_default();
        for chunk in bytes.as_chunks::<16>().0 {
            let x = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            let y = f32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            let z = f32::from_le_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]);
            out.points.push([x, y, z]);
        }
    }
}

fn spawn_volume_of(volume: &gff4::Struct<'_>) -> SpawnVolume {
    let mut out = SpawnVolume {
        kind: u8_of(volume, VOLUME_TYPE),
        spawn_within_volume: flag(volume, WITHIN_VOLUME),
        invert_normals: flag(volume, INVERT_NORMALS),
        normals_as_direction: flag(volume, NORMALS_AS_DIRECTION),
        radius: f(volume, VOLUME_RADIUS, 0.0),
        cylinder_length: f(volume, CYLINDER_LENGTH, 0.0),
        cylinder_axis: floats_or(volume, CYLINDER_AXIS, [0.0; 3]),
        box_min: floats_or(volume, VOLUME_BOX_MIN, [0.0; 3]),
        box_max: floats_or(volume, VOLUME_BOX_MAX, [0.0; 3]),
        points: Vec::new(),
        indices: Vec::new(),
    };
    mesh_of(volume, &mut out);
    out
}

fn splat_of(splat: &gff4::Struct<'_>) -> Splat {
    Splat {
        material: text(splat, SPLAT_MATERIAL),
        width: f(splat, SPLAT_WIDTH, 0.0),
        height: f(splat, SPLAT_HEIGHT, 0.0),
        samples_width: u32_of(splat, SPLAT_SAMPLES_WIDTH),
        samples_height: u32_of(splat, SPLAT_SAMPLES_HEIGHT),
        orientation_range: f(splat, SPLAT_ORIENTATION_RANGE, 0.0),
        life: f(splat, SPLAT_LIFE, 0.0),
        flipbook_type: u8_of(splat, SPLAT_FLIPBOOK_TYPE),
        flipbook_frames_per_second: f(splat, SPLAT_FLIPBOOK_FPS, 0.0),
        flipbook_rows: u8_of(splat, SPLAT_FLIPBOOK_ROWS),
        flipbook_columns: u8_of(splat, SPLAT_FLIPBOOK_COLUMNS),
        flipbook_random_start_frame: flag(splat, SPLAT_FLIPBOOK_RANDOM_START),
        hold_last_frame: flag(splat, SPLAT_HOLD_LAST_FRAME),
        age_map_colour_multiplier: floats_or(splat, SPLAT_COLOUR_MULTIPLIER, [1.0; 4]),
        age_map: age_map_of(splat),
    }
}

fn emitter_parts_of(node: &gff4::Struct<'_>, out: &mut Emitter) {
    out.age_map = age_map_of(node);
    for child in node.structs(CHILDREN) {
        match child.label() {
            "spnv" => out.spawn_volume = Some(spawn_volume_of(&child)),
            "spla" => out.splat = Some(splat_of(&child)),
            "emas" => {
                for attachment in child.structs(CHILDREN) {
                    out.attachments.push(Attachment {
                        kind: u32_of(&attachment, ATTACHMENT_TYPE),
                        name: text(&attachment, ATTACHMENT_NAME),
                        spawn_on_surface: flag(&attachment, SPAWN_ON_SURFACE),
                        use_normal_for_velocity: flag(&attachment, NORMAL_FOR_VELOCITY),
                    });
                }
            }
            _ => {}
        }
    }
}

fn emitter_of(node: &gff4::Struct<'_>) -> Emitter {
    let mut out = Emitter {
        material: text(node, MATERIAL_OBJECT),
        material_library: text(node, MATERIAL_LIBRARY),
        kind: u8_of(node, EMIT_TYPE),
        birth_rate: f(node, BIRTH_RATE, 0.0),
        birth_rate_range: f(node, BIRTH_RATE_RANGE, 0.0),
        life: f(node, LIFE, 0.0),
        life_range: f(node, LIFE_RANGE, 0.0),
        scale_range: f(node, SCALE_RANGE, 0.0),
        initial_speed: f(node, INITIAL_SPEED, 0.0),
        initial_speed_range: f(node, INITIAL_SPEED_RANGE, 0.0),
        acceleration: f(node, ACCELERATION, 0.0),
        initial_rotation: f(node, INITIAL_ROTATION, 0.0),
        initial_rotation_range: f(node, INITIAL_ROTATION_RANGE, 0.0),
        initial_rotation_speed: f(node, INITIAL_ROTATION_SPEED, 0.0),
        initial_rotation_speed_range: f(node, INITIAL_ROTATION_SPEED_RANGE, 0.0),
        rotational_acceleration: f(node, ROTATIONAL_ACCELERATION, 0.0),
        inv_movement_spread_update_delay: f(node, INV_MOVEMENT_SPREAD_UPDATE_DELAY, 0.0),
        spawn_spread_x: f(node, SPAWN_SPREAD_X, 0.0),
        spawn_spread_y: f(node, SPAWN_SPREAD_Y, 0.0),
        movement_spread_x: f(node, MOVEMENT_SPREAD_X, 0.0),
        movement_spread_y: f(node, MOVEMENT_SPREAD_Y, 0.0),
        gravity_multiplier: f(node, GRAVITY_MULTIPLIER, 0.0),
        world_axis_acceleration: floats_or(node, WORLD_AXIS_ACCELERATION, [0.0; 3]),
        object_space_acceleration: flag(node, OBJECT_SPACE_ACCELERATION),
        birth_rate_in_particles_per_meter: flag(node, PER_METER),
        affected_by_wind: flag(node, WIND),
        follow_path: flag(node, FOLLOW_PATH),
        link_particles_together: flag(node, LINK_TOGETHER),
        update_only_when_visible: flag(node, ONLY_WHEN_VISIBLE),
        enable_collisions: flag(node, COLLISIONS),
        inherit_velocity_instead_of_pos: flag(node, INHERIT_VELOCITY),
        bounciness: f(node, BOUNCINESS, 0.0),
        friction: f(node, FRICTION, 0.0),
        orientation_behavior: u32_of(node, ORIENTATION_BEHAVIOR),
        particle_inheritance: u32_of(node, PARTICLE_INHERITANCE),
        flipbook_type: u8_of(node, FLIPBOOK_TYPE),
        flipbook_frames_per_second: f(node, FLIPBOOK_FPS, 0.0),
        flipbook_rows: u8_of(node, FLIPBOOK_ROWS),
        flipbook_columns: u8_of(node, FLIPBOOK_COLUMNS),
        flipbook_random_start_frame: flag(node, FLIPBOOK_RANDOM_START),
        target_name: text(node, TARGET_NAME),
        target_attraction: f(node, TARGET_ATTRACTION, 0.0),
        target_radius: f(node, TARGET_RADIUS, 0.0),
        spawn_direction_tracks_target: flag(node, TRACKS_TARGET),
        kill_particle_when_target_hit: flag(node, KILL_WHEN_HIT),
        is_physics_emitter: flag(node, PHYSICS_EMITTER),
        is_physics_object_spawn_emitter: flag(node, PHYSICS_OBJECT_SPAWN),
        mesh_particle_model: text(node, MESH_PARTICLE_MODEL),
        mesh_particle_up_axis: floats_or(node, MESH_UP_AXIS, [0.0; 3]),
        mesh_particle_roll_axis: floats_or(node, MESH_ROLL_AXIS, [0.0; 3]),
        vertex_format: u8_of(node, VERTEX_FORMAT),
        uv_distribution_size: u32_of(node, UV_DISTRIBUTION_SIZE),
        ignore_distortion: flag(node, IGNORE_DISTORTION),
        can_particles_splat: flag(node, CAN_SPLAT),
        lod: u8_of(node, LOD),
        user_param_name: text(node, USER_PARAM_NAME),
        use_variation_tint: flag(node, VARIATION_TINT),
        age_map_colour_multiplier: floats_or(node, AGE_COLOUR_MULTIPLIER, [1.0; 4]),
        age_map_scale_x_multiplier: f(node, AGE_SCALE_X_MULTIPLIER, 1.0),
        age_map_scale_y_multiplier: f(node, AGE_SCALE_Y_MULTIPLIER, 1.0),
        age_map: Vec::new(),
        spawn_volume: None,
        attachments: Vec::new(),
        splat: None,
    };
    emitter_parts_of(node, &mut out);
    out
}

fn light_of(node: &gff4::Struct<'_>) -> Light {
    Light {
        colour: floats_or(node, LIGHT_COLOUR, [0.0; 4]),
        radius: f(node, LIGHT_RADIUS, 0.0),
        is_static: flag(node, LIGHT_IS_STATIC),
        intensity_variation: f(node, INTENSITY_VARIATION, 0.0),
        intensity_period: f(node, INTENSITY_PERIOD, 0.0),
        intensity_period_delta: f(node, INTENSITY_PERIOD_DELTA, 0.0),
        affect_domain: u8_of(node, AFFECT_DOMAIN),
        can_be_occluded: flag(node, CAN_BE_OCCLUDED),
        use_variation_tint: flag(node, VARIATION_TINT),
        version: u8_of(node, LIGHT_VERSION),
    }
}

fn is_read(kind: &str, child: &str) -> bool {
    if matches!(child, "trsl" | "rota" | "scal" | "xprt" | "bbox") {
        return true;
    }
    kind == "nemt" && matches!(child, "amap" | "spnv" | "emas" | "spla")
}

fn item_of(node: model::Node, from: &gff4::Struct<'_>) -> Item {
    let kind = node.kind.clone();
    let mut item = Item {
        node,
        emitter: (kind == "nemt").then(|| emitter_of(from)),
        light: (kind == "nplt").then(|| light_of(from)),
        material: if kind == "nemg" || kind == "mshh" {
            text(from, MATERIAL_OBJECT)
        } else {
            String::new()
        },
        bounds: None,
        fields: fields_of(from),
        parts: Vec::new(),
    };
    for child in from.structs(CHILDREN) {
        if is_node(&child) {
            continue;
        }
        if child.label() == "bbox" {
            item.bounds = Some([
                floats_or(&child, BOX_MIN, [0.0; 4]),
                floats_or(&child, BOX_MAX, [0.0; 4]),
            ]);
        }
        if !is_read(&kind, child.label()) {
            item.parts.push(part_of(&child, 0));
        }
    }
    item
}

fn cell_text(table: &m2da::Merged, row: usize, column: &str) -> String {
    let Some(col) = table.find_column(gda::hash(column)) else {
        return String::new();
    };
    match table.cell(row, col) {
        Some(Cell::Text(s)) => s,
        _ => String::new(),
    }
}

fn cell_number(table: &m2da::Merged, row: usize, column: &str) -> f64 {
    let Some(col) = table.find_column(gda::hash(column)) else {
        return 0.0;
    };
    match table.cell(row, col) {
        Some(Cell::Int(n)) => n as f64,
        Some(Cell::Float(v)) => v,
        _ => 0.0,
    }
}

fn sound_of(table: &m2da::Merged, row: usize, column: &str) -> Sound {
    Sound {
        name: cell_text(table, row, column),
        volume: cell_number(table, row, &format!("{column}Volume")) as f32,
        pitch: cell_number(table, row, &format!("{column}Pitch")) as f32,
    }
}

fn with_extension(stem: &str, extension: &str) -> String {
    if stem.is_empty() {
        String::new()
    } else {
        format!("{stem}{extension}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::GENERIC;
    use crate::mesh::tests::{F32, GENERIC_REFS, Gff, STRING, U8, U32, VECTOR4};

    #[test]
    fn row_model_for_chooses_nearest_and_scales() {
        let row = Row {
            sizes: vec![
                SizedModel {
                    model: "fx_s".into(),
                    size: 1.0,
                },
                SizedModel {
                    model: "fx_m".into(),
                    size: 2.0,
                },
                SizedModel {
                    model: "fx_l".into(),
                    size: 4.0,
                },
            ],
            tree: "fx_tree".into(),
            ..Row::default()
        };
        assert_eq!(row.tree_file(), "fx_tree.anb");
        // Tie at 1.5 picks the smaller (fx_s).
        let tie = row.model_for(1.5).expect("tie");
        assert_eq!(tie.model.file(), "fx_s.mmh");
        assert_eq!(tie.scale, 1.5);
        // 1.6 is closer to 2.0 -> fx_m.
        let mid = row.model_for(1.6).expect("mid");
        assert_eq!(mid.model.model, "fx_m");
        assert_eq!(mid.scale, 1.6 / 2.0);
        // Past last picks last.
        let big = row.model_for(6.0).expect("big");
        assert_eq!(big.model.model, "fx_l");
        assert_eq!(big.scale, 1.5);
        // Zero owner size picks first with scale 1.
        let zero = row.model_for(0.0).expect("zero");
        assert_eq!(zero.model.model, "fx_s");
        assert_eq!(zero.scale, 1.0);
    }

    #[test]
    fn reads_emitter_light_remote_material_and_exports() {
        let mut g = Gff::new(*b"MMH ");
        let root_t = g.template(
            *b"mmh ",
            &[
                (MMH_NAME, STRING, 0),
                (6005, STRING, 0), // MODEL_MESH_FILE
                (PRESIMULATE_TIME, F32, 0),
                (TOTAL_EXPORTS, U32, 0),
                (REMOTE_DECAL, STRING, 0),
                (REMOTE_ALPHA, F32, 0),
                (REMOTE_TINT, VECTOR4, 0),
                (CHILDREN, GENERIC, GENERIC_REFS),
            ],
        );
        let nemt_t = g.template(
            *b"nemt",
            &[
                (MMH_NAME, STRING, 0),
                (MATERIAL_OBJECT, STRING, 0),
                (BIRTH_RATE, F32, 0),
                (EMIT_TYPE, U8, 0),
                (CHILDREN, GENERIC, GENERIC_REFS),
            ],
        );
        let nplt_t = g.template(
            *b"nplt",
            &[
                (MMH_NAME, STRING, 0),
                (LIGHT_COLOUR, VECTOR4, 0),
                (LIGHT_RADIUS, F32, 0),
                (CHILDREN, GENERIC, GENERIC_REFS),
            ],
        );
        let xprt_t = g.template(
            *b"xprt",
            &[
                (6052, STRING, 0), // EXPORT_NAME
                (6053, U32, 0),    // EXPORT_CONTROLLER_TYPE
                (6238, U32, 0),    // EXPORT_VARIABLE_TYPE
                (6274, U32, 0),    // EXPORT_CONTROLLER_INDEX
            ],
        );

        let root = g.add(root_t);
        let emit = g.add(nemt_t);
        let light = g.add(nplt_t);
        let xprt = g.add(xprt_t);

        g.string(root, MMH_NAME, "fxc_wisp_c");
        g.string(root, 6005, "");
        g.f32s(root, PRESIMULATE_TIME, &[1.5]);
        g.u32(root, TOTAL_EXPORTS, 1);
        g.string(root, REMOTE_DECAL, "White.dds");
        g.f32s(root, REMOTE_ALPHA, &[0.5]);
        g.f32s(root, REMOTE_TINT, &[0.2, 0.4, 0.6, 1.0]);
        g.generic_refs(root, CHILDREN, &[emit, light]);

        g.string(emit, MMH_NAME, "Glow");
        g.string(emit, MATERIAL_OBJECT, "fx_glow");
        g.f32s(emit, BIRTH_RATE, &[7.0]);
        g.put(emit, EMIT_TYPE, &[1]);
        g.generic_refs(emit, CHILDREN, &[xprt]);

        g.string(xprt, 6052, "Glow_BirthRate");
        g.u32(xprt, 6053, 1);
        g.u32(xprt, 6238, 8); // BirthRate
        g.u32(xprt, 6274, 0);

        g.string(light, MMH_NAME, "PointLight");
        g.f32s(light, LIGHT_COLOUR, &[0.6, 1.4, 2.0, 1.0]);
        g.f32s(light, LIGHT_RADIUS, &[5.0]);
        g.generic_refs(light, CHILDREN, &[]);

        let effect = read(&g.bytes()).expect("effect");
        assert_eq!(effect.name, "fxc_wisp_c");
        assert_eq!(effect.presimulate_time, 1.5);
        assert_eq!(effect.total_exports, 1);
        let rm = effect.remote_material.as_ref().expect("remote material");
        assert_eq!(rm.decal, "White.dds");
        assert_eq!(rm.fresnel_falloff, 1.0);
        assert_eq!(rm.alpha, 0.5);
        assert_eq!(rm.tint, [0.2, 0.4, 0.6, 1.0]);

        let glow = effect.find("glow").expect("glow emitter");
        let e = glow.emitter.as_ref().expect("emitter");
        assert_eq!(e.material, "fx_glow");
        assert_eq!(e.birth_rate, 7.0);
        assert_eq!(e.kind, 1);
        assert_eq!(e.age_map_colour_multiplier, [1.0; 4]);
        assert_eq!(e.age_map_scale_x_multiplier, 1.0);

        let driven = effect.drives("GLOW_BIRTHRATE").expect("driven");
        assert_eq!(driven.item, 0);
        assert_eq!(driven.parameter, Parameter::BirthRate);

        let pl = effect.find("pointlight").expect("light").light.expect("light data");
        assert_eq!(pl.colour, [0.6, 1.4, 2.0, 1.0]);
        assert_eq!(pl.radius, 5.0);
    }
}
