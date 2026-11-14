//! An emitter's blueprint as the simulation reads it: the model's "nemt" node with its age map, spawn volume, attachment
//! and splat, plain data. The app fills these from the shim's structs of the same names when an effect's model is loaded;
//! the three-float fields are the file's own arrays.

/// A key of an emitter's age map: a particle's scale and colour at a share of its life.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AgeKey {
    /// 0 at its birth, 1 at its death.
    pub life_elapsed: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub colour: [f32; 4],
}

/// What an emitter's particles are born on (DAOLib's effect::Attachment): 1 the owner's physics shapes, 4 a
/// scene-level source (read as the owner's, an inference).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Attachment {
    pub kind: u32,
    /// On the shapes' surface, else inside them.
    pub surface: bool,
    /// Flying along the surface normal, else the emitter's +z.
    pub use_normal: bool,
}

/// Where an emitter's particles are born, its shape's numbers (DAOLib's effect::SpawnVolume).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpawnVolume {
    /// 0 a mesh, 1 a sphere, 2 a cylinder, 3 a box.
    pub kind: u8,
    pub within: bool,
    pub invert_normals: bool,
    pub normals_as_direction: bool,
    pub radius: f32,
    pub cylinder_length: f32,
    pub cylinder_axis: [f32; 3],
    pub box_min: [f32; 3],
    pub box_max: [f32; 3],
    /// A mesh volume's own points and its triangle list's indices into them.
    pub points: Vec<[f32; 3]>,
    pub indices: Vec<u16>,
}

/// An emitter ("nemt"), named as DAOLib's effect::Emitter names its fields: angles in degrees as
/// the file has them, rotation speeds in revolutions a second, times in seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Emitter {
    /// 0 emits at its birth rate; 1 a burst, `birth_rate` particles each time an event arms it.
    pub kind: u32,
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
    pub birth_rate_per_meter: bool,
    pub link_particles_together: bool,
    pub update_only_when_visible: bool,
    pub inherit_velocity_instead_of_pos: bool,
    /// 0 the screen, 1 flat to the emitter's Z at birth, 2 flat to the world's Z, 3 along its
    /// velocity, 4 along the world's Z.
    pub orientation_behavior: u32,
    /// 0 none, 1 the emitter, 2 its parent, 3 the model's root.
    pub particle_inheritance: u32,
    pub flipbook_type: u32,
    pub flipbook_frames_per_second: f32,
    pub flipbook_rows: u32,
    pub flipbook_columns: u32,
    pub flipbook_random_start_frame: bool,
    pub target_attraction: f32,
    pub target_radius: f32,
    pub kill_particle_when_target_hit: bool,
    pub age_map_colour_multiplier: [f32; 4],
    pub age_map_scale_x_multiplier: f32,
    pub age_map_scale_y_multiplier: f32,
    pub age_map: Vec<AgeKey>,
    pub spawn_volume: Option<SpawnVolume>,
    /// A ribbon's v repeats every so many joints (UvDistributionSize); 0 runs once along it.
    pub uv_distribution_size: u32,
    /// MMHNodeEmitLod: its distance fade's class (0 to 2).
    pub lod: u32,
    /// MMHUseVariationTint: the effect's tint is its colour multiplier.
    pub use_variation_tint: bool,
    /// What its particles are born on (the first "emat" of type 1 or 4), if anything.
    pub attachment: Option<Attachment>,
    /// MMHEmitterIsPhysicsEmitter: built by the physics maker (0x00560E10), with its contact's numbers.
    pub is_physics_emitter: bool,
    pub bounciness: f32,
    pub friction: f32,
    /// A mesh particle's UpAxis and RollAxis.
    pub mesh_up_axis: [f32; 3],
    pub mesh_roll_axis: [f32; 3],
    /// SpawnDirectionTracksTarget: a birth aims at the emitter's target.
    pub spawn_direction_tracks_target: bool,
    /// MMHNodeEmitCanParticlesSplat, and its splat's width (0 with no splat).
    pub can_particles_splat: bool,
    pub splat_width: f32,
    /// Its splat ("spla"), where it has one.
    pub splat: Option<Splat>,
    /// Its material object: a .mao of that name (the library, a .mal, only lists its names).
    pub material: String,
    pub material_library: String,
    /// A model each particle is, for a mesh emitter; "" for sprites.
    pub mesh_particle_model: String,
    pub user_param_name: String,
    pub target_name: String,
}

/// Where a physics particle lands: an emitter's splat (DAOLib's effect::Splat).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Splat {
    pub material: String,
    pub width: f32,
    pub height: f32,
    pub samples_width: u32,
    pub samples_height: u32,
    pub orientation_range: f32,
    pub life: f32,
    pub flipbook_type: u32,
    pub flipbook_frames_per_second: f32,
    pub flipbook_rows: u32,
    pub flipbook_columns: u32,
    pub flipbook_random_start_frame: bool,
    pub hold_last_frame: bool,
    pub colour_multiplier: [f32; 4],
    pub age_map: Vec<AgeKey>,
}

/// A shape's kind (MMHShapeType).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Sphere,
    Box,
    Capsule,
    Other,
}
