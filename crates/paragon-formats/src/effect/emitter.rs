use super::fields::*;
use crate::gff4::{self, Type};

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
            scale_x: 0.0,
            scale_y: 0.0,
            colour: [0.0; 4],
        }
    }
}

/// Where an emitter's particles are born (`spnv`).
#[derive(Clone, Debug, PartialEq)]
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

impl Default for SpawnVolume {
    fn default() -> Self {
        Self {
            kind: 0,
            spawn_within_volume: false,
            invert_normals: false,
            normals_as_direction: true,
            radius: 1.0,
            cylinder_length: 1.0,
            cylinder_axis: [0.0; 3],
            box_min: [0.0; 3],
            box_max: [0.0; 3],
            points: Vec::new(),
            indices: Vec::new(),
        }
    }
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
            uv_distribution_size: 1,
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

fn age_map_of(owner: &gff4::Struct<'_>) -> Vec<AgeKey> {
    let mut keys = Vec::new();
    for map in owner.structs_iter(CHILDREN) {
        if map.label() != "amap" {
            continue;
        }
        for key in map.structs_iter(CHILDREN) {
            keys.push(AgeKey {
                life_elapsed: f(&key, AGE_LIFE, 0.0),
                scale_x: f(&key, AGE_SCALE_X, 0.0),
                scale_y: f(&key, AGE_SCALE_Y, 0.0),
                colour: floats_or(&key, AGE_COLOUR, [0.0; 4]),
            });
        }
    }
    keys
}

fn mesh_of(volume: &gff4::Struct<'_>, out: &mut SpawnVolume) {
    for data in volume.structs_iter(CHILDREN) {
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
        normals_as_direction: volume.read_byte(NORMALS_AS_DIRECTION).unwrap_or(1) != 0,
        radius: f(volume, VOLUME_RADIUS, 1.0),
        cylinder_length: f(volume, CYLINDER_LENGTH, 1.0),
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
    for child in node.structs_iter(CHILDREN) {
        match child.label() {
            "spnv" => out.spawn_volume = Some(spawn_volume_of(&child)),
            "spla" => out.splat = Some(splat_of(&child)),
            "emas" => {
                for attachment in child.structs_iter(CHILDREN) {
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

pub(super) fn emitter_of(node: &gff4::Struct<'_>) -> Emitter {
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
        uv_distribution_size: node.u32(UV_DISTRIBUTION_SIZE).unwrap_or(1),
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

#[cfg(test)]
mod emitter_tests {
    use super::*;
    use crate::effect::read;
    use crate::gff4::GENERIC;
    use crate::gff4::test_file::{GENERIC_REFS, Gff4, STRING, U8};

    #[test]
    fn omitted_emitter_spawn_volume_and_age_key_fields_use_vanilla_defaults() {
        assert_eq!(AgeKey::default().scale_x, 0.0);
        assert_eq!(AgeKey::default().scale_y, 0.0);
        assert!(SpawnVolume::default().normals_as_direction);
        assert_eq!(SpawnVolume::default().radius, 1.0);
        assert_eq!(SpawnVolume::default().cylinder_length, 1.0);
        assert_eq!(Emitter::default().uv_distribution_size, 1);

        let mut g = Gff4::new(*b"MMH ", *b"V0.1");
        let root_t = g.template(*b"mdlh", &[(6005, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);
        let nemt_t = g.template(*b"nemt", &[(MMH_NAME, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);
        let spnv_t = g.template(*b"spnv", &[(VOLUME_TYPE, U8, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);
        let amap_t = g.template(*b"amap", &[(CHILDREN, GENERIC, GENERIC_REFS)]);
        let agek_t = g.template(*b"agek", &[]);

        let root = g.add(root_t);
        let emit = g.add(nemt_t);
        let spnv = g.add(spnv_t);
        let amap = g.add(amap_t);
        let agek = g.add(agek_t);

        g.string(emit, MMH_NAME, "bare_emitter");
        g.put(spnv, VOLUME_TYPE, &[2]);
        g.generic_structs(spnv, CHILDREN, &[]);
        g.generic_structs(amap, CHILDREN, &[agek]);
        g.generic_structs(emit, CHILDREN, &[spnv, amap]);
        g.generic_structs(root, CHILDREN, &[emit]);

        let effect = read(&g.bytes()).expect("effect");
        let e = effect.items[0].emitter.as_ref().expect("emitter");
        assert_eq!(e.uv_distribution_size, 1);
        let vol = e.spawn_volume.as_ref().expect("spawn volume");
        assert_eq!(vol.kind, 2);
        assert!(vol.normals_as_direction);
        assert_eq!(vol.radius, 1.0);
        assert_eq!(vol.cylinder_length, 1.0);
        assert_eq!(e.age_map.len(), 1);
        assert_eq!(e.age_map[0].scale_x, 0.0);
        assert_eq!(e.age_map[0].scale_y, 0.0);
        assert_eq!(e.age_map[0].colour, [0.0; 4]);
    }
}
