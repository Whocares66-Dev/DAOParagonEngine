//! Engine asset blueprints and target bindings for core's emitter simulation.

use paragon_core::rendering::emitter::{blueprint::Emitter, instancing::Target};

/// One emitter's blueprint as core's.
pub(crate) fn blueprint(e: &paragon_assets::Emitter) -> Emitter {
    use paragon_core::rendering::emitter::blueprint as core;
    let age_key = |k: &paragon_assets::AgeKey| core::AgeKey {
        life_elapsed: k.life_elapsed,
        scale_x: k.scale_x,
        scale_y: k.scale_y,
        colour: k.colour,
    };
    Emitter {
        kind: e.kind,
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
        birth_rate_per_meter: e.birth_rate_per_meter,
        link_particles_together: e.link_particles_together,
        update_only_when_visible: e.update_only_when_visible,
        inherit_velocity_instead_of_pos: e.inherit_velocity_instead_of_pos,
        orientation_behavior: e.orientation_behavior,
        particle_inheritance: e.particle_inheritance,
        flipbook_type: e.flipbook_type,
        flipbook_frames_per_second: e.flipbook_frames_per_second,
        flipbook_rows: e.flipbook_rows,
        flipbook_columns: e.flipbook_columns,
        flipbook_random_start_frame: e.flipbook_random_start_frame,
        target_attraction: e.target_attraction,
        target_radius: e.target_radius,
        kill_particle_when_target_hit: e.kill_particle_when_target_hit,
        age_map_colour_multiplier: e.age_map_colour_multiplier,
        age_map_scale_x_multiplier: e.age_map_scale_x_multiplier,
        age_map_scale_y_multiplier: e.age_map_scale_y_multiplier,
        age_map: e.age_map.iter().map(age_key).collect(),
        spawn_volume: e.spawn_volume.as_ref().map(|v| core::SpawnVolume {
            kind: v.kind,
            within: v.within,
            invert_normals: v.invert_normals,
            normals_as_direction: v.normals_as_direction,
            radius: v.radius,
            cylinder_length: v.cylinder_length,
            cylinder_axis: v.cylinder_axis,
            box_min: v.box_min,
            box_max: v.box_max,
            points: v.points.clone(),
            indices: v.indices.clone(),
        }),
        uv_distribution_size: e.uv_distribution_size,
        lod: e.lod,
        use_variation_tint: e.use_variation_tint,
        attachment: e.attachment.map(|a| core::Attachment {
            kind: a.kind,
            surface: a.surface,
            use_normal: a.use_normal,
        }),
        is_physics_emitter: e.is_physics_emitter,
        bounciness: e.bounciness,
        friction: e.friction,
        mesh_up_axis: e.mesh_up_axis,
        mesh_roll_axis: e.mesh_roll_axis,
        spawn_direction_tracks_target: e.spawn_direction_tracks_target,
        can_particles_splat: e.can_particles_splat,
        splat_width: e.splat_width,
        splat: e.splat.as_ref().map(|s| core::Splat {
            material: s.material.clone(),
            width: s.width,
            height: s.height,
            samples_width: s.samples_width,
            samples_height: s.samples_height,
            orientation_range: s.orientation_range,
            life: s.life,
            flipbook_type: s.flipbook_type,
            flipbook_frames_per_second: s.flipbook_frames_per_second,
            flipbook_rows: s.flipbook_rows,
            flipbook_columns: s.flipbook_columns,
            flipbook_random_start_frame: s.flipbook_random_start_frame,
            hold_last_frame: s.hold_last_frame,
            colour_multiplier: s.colour_multiplier,
            age_map: s.age_map.iter().map(age_key).collect(),
        }),
        material: e.material.clone(),
        material_library: e.material_library.clone(),
        mesh_particle_model: e.mesh_particle_model.clone(),
        user_param_name: e.user_param_name.clone(),
        target_name: e.target_name.clone(),
    }
}

/// The target an emitter of item `item` of this effect's model is given when its model is made (core's
/// [`Target::resolve`], 0x00560370): looked for once, by name, among the model's nodes.
pub(crate) fn resolve_target(effect: &paragon_assets::Effect, emitter: &Emitter) -> Target {
    let items = &effect.items;
    let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
    let parents: Vec<Option<usize>> = items.iter().map(|i| i.parent).collect();
    Target::resolve(
        &names,
        &parents,
        |i| items[i].kind == paragon_assets::NodeKind::EmitterTarget,
        &emitter.target_name,
    )
}
