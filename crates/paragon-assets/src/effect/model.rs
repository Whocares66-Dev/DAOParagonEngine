use crate::{Error, Result};
use paragon_formats::effect as fmt_effect;

pub use paragon_types::emitter::{AgeKey, Attachment, Emitter, SpawnVolume, Splat};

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
    pub kind: crate::NodeKind,
    pub parent: Option<usize>,
    pub translation: [f32; 3],
    /// x, y, z, w.
    pub rotation: [f32; 4],
    pub scale: f32,
    /// A crust hook's id (crusts.gda's: 1 Default, 2 Right Cast ...).
    pub crust_hook: Option<u8>,
    pub exports: Vec<EffectExport>,
    pub emitter: Option<Emitter>,
    /// `MMHEmitterIsPhysicsObjectSpawnEmitter`: `Object::BindEmittersToPhysics` (0x0054DD80) only binds
    /// [`Self::emitter_attachments`] when this flag is set.
    pub is_physics_object_spawn_emitter: bool,
    /// Every `emat` physics-bind rule from the emitter's `emas` list (`ReadEmitterAttachments` 0x0058E8F0):
    /// kinds 1 (all shapes), 2 (by node `name`), 3 (by shape `name`), and 4 (followed actor).
    pub emitter_attachments: Vec<fmt_effect::Attachment>,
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
    /// In depth-first order, as collected by the model reader.
    pub items: Vec<EffectItem>,
    /// The blueprint's remote-material exports (`ReadExport` 0x0058F690, tags 33/34/35: tint colour, fresnel falloff,
    /// and alpha), bound by `ObjectBlueprint::BuildExportValues` (0x005665B0).
    pub exports: Vec<EffectExport>,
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
        let exports = parsed.exports.into_iter().map(export_of).collect();
        Ok(Self {
            presimulate_time: parsed.presimulate_time,
            remote_material,
            remote_decal,
            items,
            exports,
        })
    }

    /// The item of a name, in any case.
    pub fn find(&self, name: &str) -> Option<&EffectItem> {
        self.find_index(name).map(|i| &self.items[i])
    }

    /// First match in the model's depth-first order, even when a later node has the same name.
    pub fn find_index(&self, name: &str) -> Option<usize> {
        self.items.iter().position(|i| i.name.eq_ignore_ascii_case(name))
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

fn export_of(e: paragon_formats::model::Export) -> EffectExport {
    EffectExport {
        name: e.name,
        parameter: e.variable_type,
    }
}

fn item_of(item: fmt_effect::Item) -> EffectItem {
    let exports = item.node.exports.into_iter().map(export_of).collect();
    let (is_physics_object_spawn_emitter, emitter_attachments, emitter) = match item.emitter {
        Some(mut e) => {
            let spawn = e.is_physics_object_spawn_emitter;
            let attachments = std::mem::take(&mut e.attachments);
            let converted = emitter_of(e, spawn, &attachments);
            (spawn, attachments, Some(converted))
        }
        None => (false, Vec::new(), None),
    };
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
        is_physics_object_spawn_emitter,
        emitter_attachments,
        light,
    }
}

fn emitter_of(
    e: fmt_effect::Emitter,
    is_physics_object_spawn_emitter: bool,
    attachments: &[fmt_effect::Attachment],
) -> Emitter {
    let attachment = is_physics_object_spawn_emitter
        .then(|| {
            // `Object::BindEmittersToPhysics` (0x0054DD80) binds rules of kinds 1 (all shapes), 2 (by node),
            // 3 (by shape), and 4 (followed actor). Prefer kind 1/4 when present, falling back to kind 2/3 so
            // emitters authored with only node/shape rules still enter `BoundShape::bind_emitters_to_physics`.
            attachments
                .iter()
                .find(|a| a.kind == 1 || a.kind == 4)
                .or_else(|| attachments.iter().find(|a| a.kind == 2 || a.kind == 3))
                .map(|a| Attachment {
                    kind: a.kind,
                    surface: a.spawn_on_surface,
                    use_normal: a.use_normal_for_velocity,
                })
        })
        .flatten();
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

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(kind: u32, name: &str, surface: bool, use_normal: bool) -> fmt_effect::Attachment {
        fmt_effect::Attachment {
            kind,
            name: name.to_owned(),
            spawn_on_surface: surface,
            use_normal_for_velocity: use_normal,
        }
    }

    #[test]
    fn item_of_gates_emitter_attachment_on_physics_spawn_flag_and_keeps_all_rules() {
        let rules = vec![
            rule(2, "HeadBone", true, false),
            rule(3, "BladeShape", false, true),
            rule(1, "", true, true),
            rule(4, "", false, false),
        ];

        // Flag false: `BindEmittersToPhysics` (0x0054DD80) skips the emitter even with `emat` rules present.
        let disabled = item_of(fmt_effect::Item {
            emitter: Some(fmt_effect::Emitter {
                is_physics_object_spawn_emitter: false,
                attachments: rules.clone(),
                ..fmt_effect::Emitter::default()
            }),
            ..fmt_effect::Item::default()
        });
        assert!(!disabled.is_physics_object_spawn_emitter);
        assert_eq!(disabled.emitter_attachments, rules);
        assert_eq!(disabled.emitter.as_ref().unwrap().attachment, None);

        // Flag true: `emitter.attachment` keeps the first kind 1/4 rule while `emitter_attachments` keeps every rule.
        let enabled = item_of(fmt_effect::Item {
            emitter: Some(fmt_effect::Emitter {
                is_physics_object_spawn_emitter: true,
                attachments: rules.clone(),
                ..fmt_effect::Emitter::default()
            }),
            ..fmt_effect::Item::default()
        });
        assert!(enabled.is_physics_object_spawn_emitter);
        assert_eq!(enabled.emitter_attachments, rules);
        assert_eq!(
            enabled.emitter.as_ref().unwrap().attachment,
            Some(Attachment {
                kind: 1,
                surface: true,
                use_normal: true,
            })
        );

        // Kind 2/3 only (no kind 1/4 rule): falls back to the first kind 2 or 3 rule.
        let by_node_or_shape = vec![rule(2, "HeadBone", true, false), rule(3, "BladeShape", false, true)];
        let fallback_node = item_of(fmt_effect::Item {
            emitter: Some(fmt_effect::Emitter {
                is_physics_object_spawn_emitter: true,
                attachments: by_node_or_shape.clone(),
                ..fmt_effect::Emitter::default()
            }),
            ..fmt_effect::Item::default()
        });
        assert_eq!(fallback_node.emitter_attachments, by_node_or_shape);
        assert_eq!(
            fallback_node.emitter.as_ref().unwrap().attachment,
            Some(Attachment {
                kind: 2,
                surface: true,
                use_normal: false,
            })
        );

        let by_shape_only = vec![rule(0, "", false, false), rule(3, "BladeShape", false, true)];
        let fallback_shape = item_of(fmt_effect::Item {
            emitter: Some(fmt_effect::Emitter {
                is_physics_object_spawn_emitter: true,
                attachments: by_shape_only,
                ..fmt_effect::Emitter::default()
            }),
            ..fmt_effect::Item::default()
        });
        assert_eq!(
            fallback_shape.emitter.as_ref().unwrap().attachment,
            Some(Attachment {
                kind: 3,
                surface: false,
                use_normal: true,
            })
        );
    }
}
