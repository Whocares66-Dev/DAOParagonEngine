use crate::{Error, Result};
use paragon_formats::effect as fmt_effect;

/// A key of an emitter's age map: a particle's scale and colour at a share of its life.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AgeKey {
    /// 0 at its birth, 1 at its death.
    pub life_elapsed: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub colour: [f32; 4],
}

/// What an emitter's particles are born on (core's effect::Attachment): 1 the owner's physics shapes, 4 a
/// scene-level source (read as the owner's, an inference).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attachment {
    pub kind: u32,
    /// On the shapes' surface, else inside them.
    pub surface: bool,
    /// Flying along the surface normal, else the emitter's +z.
    pub use_normal: bool,
}

/// Where an emitter's particles are born, its shape's numbers (core's effect::SpawnVolume).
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

/// An emitter ("nemt"), named as core's effect::Emitter names its fields: angles in degrees as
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

/// Where a physics particle lands: an emitter's splat (core's effect::Splat).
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

/// A point light ("nplt").
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectLight {
    pub colour: [f32; 4],
    pub radius: f32,
    pub intensity_variation: f32,
    pub intensity_period: f32,
    pub intensity_period_delta: f32,
    pub affect_domain: u32,
    /// Its colour times the effect's tint.
    pub use_variation_tint: bool,
}

/// A node's export: the name a clip's channel goes by and what it drives (core's
/// effect::Parameter: 0 rotation, 1 translation, 6 life, 8 birth rate, 24 a light's colour, 25 its
/// radius, 28 the age map's colour multiplier ...).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffectExport {
    pub name: String,
    pub parameter: u32,
}

/// A node of an effect's model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectItem {
    pub name: String,
    /// "nemt", "nplt", "crst", "node", "nemg", "emtg", "mshh".
    pub kind: String,
    pub parent: Option<usize>,
    pub translation: [f32; 3],
    /// x, y, z, w.
    pub rotation: [f32; 4],
    pub scale: f32,
    /// A crust hook's id (crusts.gda's: 1 Default, 2 Right Cast ...).
    pub crust_hook: Option<u8>,
    pub exports: Vec<EffectExport>,
    pub emitter: Option<Emitter>,
    pub light: Option<EffectLight>,
}

/// An effect's model read as its parts; any model hierarchy reads, a creature's giving its hooks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effect {
    /// MMHEmitterPresimulateTime, seconds.
    pub presimulate_time: f32,
    /// The remote material it lays on what it is a crust of, where the model has one.
    pub remote_material: Option<RemoteMaterial>,
    /// The texture its remote material lays (`MMHRemoteMaterialDecalName`): White.dds in most models, rock_body in
    /// Rock Armor's fxa_crt_pet_c; empty where the model names none.
    pub remote_decal: String,
    /// In the model's node order, each before its children.
    pub items: Vec<EffectItem>,
}

/// An effect model's remote material (MMHRemoteMaterialTint, FresnelFalloff, InvertFresnel, Alpha; its decal is
/// [`Effect::remote_decal`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RemoteMaterial {
    pub tint: [f32; 4],
    pub falloff: f32,
    pub invert: bool,
    pub alpha: f32,
}

impl Effect {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let parsed = fmt_effect::read(bytes).map_err(|e| Error(e.to_string()))?;
        let (remote_material, remote_decal) = parsed.remote_material.map_or_default(|r| {
            (
                Some(RemoteMaterial {
                    tint: r.tint,
                    falloff: r.fresnel_falloff,
                    invert: r.invert_fresnel,
                    alpha: r.alpha,
                }),
                r.decal,
            )
        });
        let items = parsed.items.into_iter().map(item_of).collect();
        Ok(Self {
            presimulate_time: parsed.presimulate_time,
            remote_material,
            remote_decal,
            items,
        })
    }

    /// The item of a name, in any case.
    pub fn find(&self, name: &str) -> Option<&EffectItem> {
        self.items.iter().find(|i| i.name.eq_ignore_ascii_case(name))
    }
}

fn age_key_of(k: fmt_effect::AgeKey) -> AgeKey {
    AgeKey {
        life_elapsed: k.life_elapsed,
        scale_x: k.scale_x,
        scale_y: k.scale_y,
        colour: k.colour,
    }
}

fn item_of(item: fmt_effect::Item) -> EffectItem {
    let exports = item
        .node
        .exports
        .into_iter()
        .map(|e| EffectExport {
            name: e.name,
            parameter: e.variable_type,
        })
        .collect();
    let emitter = item.emitter.map(emitter_of);
    let light = item.light.map(|l| EffectLight {
        colour: l.colour,
        radius: l.radius,
        intensity_variation: l.intensity_variation,
        intensity_period: l.intensity_period,
        intensity_period_delta: l.intensity_period_delta,
        affect_domain: u32::from(l.affect_domain),
        use_variation_tint: l.use_variation_tint,
    });
    EffectItem {
        name: item.node.name,
        kind: item.node.kind,
        parent: item.node.parent,
        translation: item.node.translation,
        rotation: item.node.rotation,
        scale: item.node.scale.unwrap_or(1.0),
        crust_hook: item.node.crust_hook,
        exports,
        emitter,
        light,
    }
}

fn emitter_of(e: fmt_effect::Emitter) -> Emitter {
    let attachment = e
        .attachments
        .into_iter()
        .find(|a| a.kind == 1 || a.kind == 4)
        .map(|a| Attachment {
            kind: a.kind,
            surface: a.spawn_on_surface,
            use_normal: a.use_normal_for_velocity,
        });
    let splat_width = e.splat.as_ref().map_or(0.0, |s| s.width);
    let splat = e.splat.map(|s| Splat {
        material: s.material,
        width: s.width,
        height: s.height,
        samples_width: s.samples_width,
        samples_height: s.samples_height,
        orientation_range: s.orientation_range,
        life: s.life,
        flipbook_type: u32::from(s.flipbook_type),
        flipbook_frames_per_second: s.flipbook_frames_per_second,
        flipbook_rows: u32::from(s.flipbook_rows),
        flipbook_columns: u32::from(s.flipbook_columns),
        flipbook_random_start_frame: s.flipbook_random_start_frame,
        hold_last_frame: s.hold_last_frame,
        colour_multiplier: s.age_map_colour_multiplier,
        age_map: s.age_map.into_iter().map(age_key_of).collect(),
    });
    let spawn_volume = e.spawn_volume.map(|v| SpawnVolume {
        kind: v.kind,
        within: v.spawn_within_volume,
        invert_normals: v.invert_normals,
        normals_as_direction: v.normals_as_direction,
        radius: v.radius,
        cylinder_length: v.cylinder_length,
        cylinder_axis: v.cylinder_axis,
        box_min: v.box_min,
        box_max: v.box_max,
        points: v.points,
        indices: v.indices,
    });
    Emitter {
        kind: u32::from(e.kind),
        birth_rate: e.birth_rate,
        birth_rate_range: e.birth_rate_range,
        life: e.life,
        life_range: e.life_range,
        scale_range: e.scale_range,
        initial_speed: e.initial_speed,
        initial_speed_range: e.initial_speed_range,
        acceleration: e.acceleration,
        initial_rotation: e.initial_rotation,
        initial_rotation_range: e.initial_rotation_range,
        initial_rotation_speed: e.initial_rotation_speed,
        initial_rotation_speed_range: e.initial_rotation_speed_range,
        rotational_acceleration: e.rotational_acceleration,
        inv_movement_spread_update_delay: e.inv_movement_spread_update_delay,
        spawn_spread_x: e.spawn_spread_x,
        spawn_spread_y: e.spawn_spread_y,
        movement_spread_x: e.movement_spread_x,
        movement_spread_y: e.movement_spread_y,
        gravity_multiplier: e.gravity_multiplier,
        world_axis_acceleration: e.world_axis_acceleration,
        object_space_acceleration: e.object_space_acceleration,
        birth_rate_per_meter: e.birth_rate_in_particles_per_meter,
        link_particles_together: e.link_particles_together,
        update_only_when_visible: e.update_only_when_visible,
        inherit_velocity_instead_of_pos: e.inherit_velocity_instead_of_pos,
        orientation_behavior: e.orientation_behavior,
        particle_inheritance: e.particle_inheritance,
        flipbook_type: u32::from(e.flipbook_type),
        flipbook_frames_per_second: e.flipbook_frames_per_second,
        flipbook_rows: u32::from(e.flipbook_rows),
        flipbook_columns: u32::from(e.flipbook_columns),
        flipbook_random_start_frame: e.flipbook_random_start_frame,
        target_attraction: e.target_attraction,
        target_radius: e.target_radius,
        kill_particle_when_target_hit: e.kill_particle_when_target_hit,
        age_map_colour_multiplier: e.age_map_colour_multiplier,
        age_map_scale_x_multiplier: e.age_map_scale_x_multiplier,
        age_map_scale_y_multiplier: e.age_map_scale_y_multiplier,
        age_map: e.age_map.into_iter().map(age_key_of).collect(),
        spawn_volume,
        uv_distribution_size: e.uv_distribution_size,
        lod: u32::from(e.lod),
        use_variation_tint: e.use_variation_tint,
        attachment,
        is_physics_emitter: e.is_physics_emitter,
        bounciness: e.bounciness,
        friction: e.friction,
        mesh_up_axis: e.mesh_particle_up_axis,
        mesh_roll_axis: e.mesh_particle_roll_axis,
        spawn_direction_tracks_target: e.spawn_direction_tracks_target,
        can_particles_splat: e.can_particles_splat,
        splat_width,
        splat,
        material: e.material,
        material_library: e.material_library,
        mesh_particle_model: e.mesh_particle_model,
        user_param_name: e.user_param_name,
        target_name: e.target_name,
    }
}
