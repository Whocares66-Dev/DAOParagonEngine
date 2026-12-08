//! A visual effect (core's `dao/core/Effect.h`, DAOLib #181, its `dev/EFFECTS.md`): the visual
//! effects table's row naming its model and tree, and the model's nodes with what each is, an
//! emitter, a point light or a crust hook; and a clip's events (`clip::EventsOf`), parsed in pure
//! Rust via `paragon_formats`.

use crate::{Cell, Error, Index, Result, Row};
use paragon_formats::{clip as fmt_clip, effect as fmt_effect, gda};

/// An effect's row of the visual effects table (table 8).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectRow {
    pub id: i64,
    pub label: String,
    /// "D" duration, "F" fire and forget, "T", "C".
    pub kind: String,
    /// ModelName: the .mmh without its extension, as written (one has a leading space).
    pub model: String,
    /// BlendTreeName: the .anb without its extension.
    pub tree: String,
    pub crust: bool,
    pub fixed_orientation: bool,
    pub align_to_ground: bool,
    pub pause_animate: bool,
    pub sound_impact: String,
    pub sound_duration: String,
    pub sound_cessation: String,
    /// SoundImpactVolume and SoundImpactPitch, each where the row loader read one (`load_row`): `None` for a row
    /// whose SoundImpact is empty, or with no such cell.
    pub sound_impact_volume: Option<f32>,
    pub sound_impact_pitch: Option<f32>,
    /// SoundDurationVolume and SoundDurationPitch, as the impact's.
    pub sound_duration_volume: Option<f32>,
    pub sound_duration_pitch: Option<f32>,
    /// SoundCessationVolume and SoundCessationPitch, as the impact's.
    pub sound_cessation_volume: Option<f32>,
    pub sound_cessation_pitch: Option<f32>,
    /// ModelName1 to 3 with Size1 to 3, those that name a model: the engine loads the one whose
    /// size is nearest its owner's (lib-agent-2's reading of 0x007EA550; it never reads ModelName).
    pub sizes: Vec<(String, f32)>,
    /// Tint as written ("0xAARRGGBB" or decimal); "" or "0" for none.
    pub tint: String,
    /// ShowInPaperDoll: the paperdoll copies the effect from the hero (`CopyEquipmentToPaperCreature` 0x007B8950).
    pub show_in_paper_doll: bool,
}

/// m2da_base's Visual Effects, vfx_base: the table the row loader asks `GdaStore::FindTable` for (`PUSH 0x8` at
/// 0x007E9E10).
const VISUAL_EFFECTS: i32 = 8;

/// The impact sound's columns by their hashes: SoundImpact (0x007E9F0C), SoundImpactVolume (0x007E9F31) and
/// SoundImpactPitch (0x007E9F4A).
const SOUND_IMPACT_COLUMNS: [u32; 3] = [0x1416_9941, 0x4F23_F2A0, 0xF068_B861];

/// The duration sound's columns by their hashes: SoundDuration (0x007E9F60), SoundDurationVolume (0x007E9F7F) and
/// SoundDurationPitch (0x007E9F95).
const SOUND_DURATION_COLUMNS: [u32; 3] = [0x17FB_7406, 0x1CE8_F87B, 0x6E4A_E829];

/// The cessation sound's columns by their hashes: SoundCessation (0x007E9FAE), SoundCessationVolume (0x007E9FD3) and
/// SoundCessationPitch (0x007E9FEC).
const SOUND_CESSATION_COLUMNS: [u32; 3] = [0x896C_1D4F, 0xBB9B_D79B, 0x6697_4335];

/// `VisualEffectCache::VisualEffectEntry::LoadRow` (0x007E9E00), its sounds' volumes and pitches: each of the row's
/// three sounds, the impact's (0x007E9F00), the duration's (0x007E9F54) and the cessation's (0x007E9F9F), has its
/// volume and its pitch read only when its name was read and is not empty (`TEST AL, AL` and the length's `CMP` at
/// 0x007E9F16, 0x007E9F6A and 0x007E9FB8), the name as written: one of only spaces is a name. The float getter
/// (`M2DA::GetFloatByRowId` 0x004EBDD0, the table's slot +0x24) answers false and writes nothing where the table has
/// no row of the ID or no column of the hash (`C2DASource::FindRowAndColumn` 0x004EBBF0, `JZ` at 0x004EBDF0), and
/// the loader drops its answer, so each of the two values is read or skipped on its own. A value skipped is `None`:
/// the exe's entry keeps what it held (an entry is reused from the cache's queue as it is,
/// `TwoDimArrayCache::GetEntry` 0x004E1140), and `PlayPhaseSound` (0x007EA220) plays no impact or cessation sound
/// without a name (0x007EA32A, 0x007EA487).
///
/// Left to core's `effect::RowOf`, which [`Index::effect_row`] takes the rest of the row from, the same cells of
/// the same table: PauseAnimate (0x007E9E9E), CrustEffect (0x007E9EB4), FixedOrientation (0x007E9ECA), BlendTreeName
/// (0x007E9EE0), Tint (0x007E9EF6) and the sounds' names. ModelName1 to 3 with Size1 to 3 too: the exe keeps three
/// slots whatever the names (0x007EA001, 0x007EA010) and reads the second and third only with Size1 above 0
/// (0x007EA063), where `RowOf` keeps the names up to the first empty one; `LoadFromRow` (0x007EA550), the slots' one
/// reader known, counts the names up to the first empty one itself and takes the first slot unless Size1 is above 0,
/// so it chooses the same model from either.
///
/// Left: the byte at the entry's +0x0C, set when any of three int cells is above 0 (0x007E9E74 to 0x007E9E96), their
/// columns' hashes 0xBB94F826, 0xB7C35E1B and 0xADBB18BD (0x007E9E30, 0x007E9E53, 0x007E9E6A). The game's vfx_base
/// has no column of those hashes (DAOLib dev/gda_schema.csv lists table 8's), so the getter writes none and the byte
/// is 0 in every row; no reader of it is known.
///
/// Left: what the getters answer for a cell of another type than they ask for, a name column holding a number or a
/// volume or pitch column holding text. The game's vfx_base holds text in the three name columns and floats in the
/// six others (DAOLib dev/gda_schema.csv, table 8), so no row of it reaches that; here such a cell is skipped. It
/// rests on `M2DA::GetStringByRowId` (0x004EBD80, slot +0x20) and `M2DA::GetFloatByIndices` (0x004EC370, called at
/// 0x004EBE08), code the facts store does not hold.
pub(crate) fn load_row(cells: &Row, out: &mut EffectRow) {
    let levels = |[name, volume, pitch]: [u32; 3]| {
        let named = cells.hashed(name).and_then(Cell::text).is_some_and(|n| !n.is_empty());
        let number = |column: u32| {
            named
                .then(|| cells.hashed(column).and_then(Cell::number))
                .flatten()
                .map(|n| n as f32)
        };
        (number(volume), number(pitch))
    };
    (out.sound_impact_volume, out.sound_impact_pitch) = levels(SOUND_IMPACT_COLUMNS);
    (out.sound_duration_volume, out.sound_duration_pitch) = levels(SOUND_DURATION_COLUMNS);
    (out.sound_cessation_volume, out.sound_cessation_pitch) = levels(SOUND_CESSATION_COLUMNS);
}

impl Index {
    /// The row the game takes for a visual effect's ID; an error for an ID the table has none of.
    pub fn effect_row(&self, id: i64) -> Result<EffectRow> {
        let row_id = i32::try_from(id).map_err(|_| Error(format!("the visual effects table has no row {id}")))?;
        let cells = self.worksheet_cells(VISUAL_EFFECTS, row_id)?;
        let cell_text = |column: &str| {
            cells
                .hashed(gda::hash(column))
                .and_then(Cell::text)
                .unwrap_or_default()
                .to_owned()
        };
        let cell_number = |column: &str| cells.hashed(gda::hash(column)).and_then(Cell::number).unwrap_or(0.0);
        let mut sizes: Vec<(String, f32)> = Vec::new();
        for (model_col, size_col) in [
            ("ModelName1", "Size1"),
            ("ModelName2", "Size2"),
            ("ModelName3", "Size3"),
        ] {
            let name = cell_text(model_col).trim_matches([' ', '\t']).to_owned();
            if name.is_empty() || (!sizes.is_empty() && sizes[0].1 <= 0.0) {
                break;
            }
            sizes.push((name, cell_number(size_col) as f32));
        }
        // The model the engine takes for no owner size (core's ModelFor(0.0): ModelName was never read,
        // DAOLib #193); a creature's own is chosen by size from `sizes`.
        let model = sizes.first().map_or_default(|(name, _)| name.clone());
        let mut row = EffectRow {
            id,
            label: cell_text("Label"),
            kind: cell_text("Type"),
            model,
            tree: cell_text("BlendTreeName"),
            crust: cell_number("CrustEffect") != 0.0,
            fixed_orientation: cell_number("FixedOrientation") != 0.0,
            align_to_ground: cell_number("AlignToGround") != 0.0,
            pause_animate: cell_number("PauseAnimate") != 0.0,
            sound_impact: cell_text("SoundImpact"),
            sound_duration: cell_text("SoundDuration"),
            sound_cessation: cell_text("SoundCessation"),
            sizes,
            tint: cell_text("Tint"),
            show_in_paper_doll: cell_number("ShowInPaperDoll") != 0.0,
            ..EffectRow::default()
        };
        // The sounds' volumes and pitches by the row loader's rule (0x007E9E00), from the row's own cells.
        load_row(&cells, &mut row);
        Ok(row)
    }
}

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
        let remote_decal = parsed.remote_material.as_ref().map_or_default(|r| r.decal.clone());
        let remote_material = parsed.remote_material.map(|r| RemoteMaterial {
            tint: r.tint,
            falloff: r.fresnel_falloff,
            invert: r.invert_fresnel,
            alpha: r.alpha,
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

/// An event a clip raises as it plays (its `.evt`): an effect's are id 16, naming an emitter
/// that fires.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipEvent {
    /// Seconds into the clip.
    pub time: f64,
    pub id: u32,
    pub target: u32,
    pub text: String,
}

/// Reads a clip's events (`<clip>.evt`), in the file's order.
pub fn clip_events(bytes: &[u8]) -> Result<Vec<ClipEvent>> {
    let events = fmt_clip::events(bytes).map_err(|e| Error(e.to_string()))?;
    Ok(events
        .into_iter()
        .map(|e| ClipEvent {
            time: e.time,
            id: e.id,
            target: e.target,
            text: e.text,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(column: u32, value: &str) -> (u32, Cell) {
        (column, Cell::Text(value.to_owned()))
    }

    fn number(column: u32, value: f64) -> (u32, Cell) {
        (column, Cell::Number(value))
    }

    /// A sound's three cells: its name, its volume and its pitch.
    fn sound(columns: [u32; 3], name: &str, volume: f64, pitch: f64) -> Vec<(u32, Cell)> {
        vec![
            text(columns[0], name),
            number(columns[1], volume),
            number(columns[2], pitch),
        ]
    }

    fn loaded(cells: Vec<(u32, Cell)>) -> EffectRow {
        let mut row = EffectRow::default();
        load_row(&Row(cells), &mut row);
        row
    }

    /// `LoadRow` 0x007E9E00 (0x007E9F16..0x007E9F52, 0x007E9F6A..0x007E9F9D, 0x007E9FB8..0x007E9FF4): a named sound's
    /// volume and pitch come from that sound's own two columns, each sound apart from the other two.
    #[test]
    fn load_row_0x007e9e00_reads_each_named_sounds_volume_and_pitch() {
        let mut cells = sound(SOUND_IMPACT_COLUMNS, "impact", 0.5, 2.0);
        cells.extend(sound(SOUND_DURATION_COLUMNS, "duration", 0.25, 3.0));
        cells.extend(sound(SOUND_CESSATION_COLUMNS, "cessation", 0.75, 4.0));
        let row = loaded(cells);
        assert_eq!(
            (row.sound_impact_volume, row.sound_impact_pitch),
            (Some(0.5), Some(2.0))
        );
        assert_eq!(
            (row.sound_duration_volume, row.sound_duration_pitch),
            (Some(0.25), Some(3.0))
        );
        assert_eq!(
            (row.sound_cessation_volume, row.sound_cessation_pitch),
            (Some(0.75), Some(4.0))
        );
    }

    /// `LoadRow` 0x007E9E00 (`JZ` at 0x007E9F18 and 0x007E9F20, 0x007E9F6C and 0x007E9F71, 0x007E9FBA and 0x007E9FC2):
    /// a sound with an empty name, or with no name cell, has neither value read though the row has both cells, and
    /// the sound beside it is read all the same.
    #[test]
    fn load_row_0x007e9e00_reads_no_volume_or_pitch_of_an_unnamed_sound() {
        let mut cells = sound(SOUND_IMPACT_COLUMNS, "", 0.5, 2.0);
        cells.extend(sound(SOUND_DURATION_COLUMNS, "duration", 0.25, 3.0));
        // The cessation's name cell is missing: its two numbers alone.
        cells.extend(sound(SOUND_CESSATION_COLUMNS, "cessation", 0.75, 4.0).split_off(1));
        let row = loaded(cells);
        assert_eq!((row.sound_impact_volume, row.sound_impact_pitch), (None, None));
        assert_eq!(
            (row.sound_duration_volume, row.sound_duration_pitch),
            (Some(0.25), Some(3.0))
        );
        assert_eq!((row.sound_cessation_volume, row.sound_cessation_pitch), (None, None));
    }

    /// `LoadRow` 0x007E9E00 (the length's `CMP` at 0x007E9F1A, 0x007E9F6E, 0x007E9FBC): the name is tested by its
    /// length as written, so one of only spaces is a name.
    #[test]
    fn load_row_0x007e9e00_takes_a_name_of_only_spaces_as_a_name() {
        let mut cells = sound(SOUND_IMPACT_COLUMNS, " ", 0.5, 2.0);
        cells.extend(sound(SOUND_DURATION_COLUMNS, "  ", 0.25, 3.0));
        cells.extend(sound(SOUND_CESSATION_COLUMNS, " \t", 0.75, 4.0));
        let row = loaded(cells);
        assert_eq!(
            (row.sound_impact_volume, row.sound_impact_pitch),
            (Some(0.5), Some(2.0))
        );
        assert_eq!(
            (row.sound_duration_volume, row.sound_duration_pitch),
            (Some(0.25), Some(3.0))
        );
        assert_eq!(
            (row.sound_cessation_volume, row.sound_cessation_pitch),
            (Some(0.75), Some(4.0))
        );
    }

    /// `LoadRow` 0x007E9E00 (the two float reads at 0x007E9F39 and 0x007E9F52, neither's answer tested): a missing
    /// volume or pitch cell leaves that value unread and the other of the pair read.
    #[test]
    fn load_row_0x007e9e00_reads_a_volume_and_a_pitch_apart() {
        let row = loaded(vec![
            text(SOUND_IMPACT_COLUMNS[0], "impact"),
            number(SOUND_IMPACT_COLUMNS[2], 2.0),
            text(SOUND_CESSATION_COLUMNS[0], "cessation"),
            number(SOUND_CESSATION_COLUMNS[1], 0.75),
        ]);
        assert_eq!((row.sound_impact_volume, row.sound_impact_pitch), (None, Some(2.0)));
        assert_eq!(
            (row.sound_cessation_volume, row.sound_cessation_pitch),
            (Some(0.75), None)
        );
        assert_eq!((row.sound_duration_volume, row.sound_duration_pitch), (None, None));
    }

    /// `LoadRow` 0x007E9E00 (`JZ` at 0x007E9E1D): with no table there is no cell to read, and the entry is left as it
    /// was. Here that is a row of no cells: `Index::effect_row` hands the loader none when the install has no table.
    #[test]
    fn load_row_0x007e9e00_reads_nothing_where_there_are_no_cells() {
        let before = EffectRow {
            id: 7,
            sound_impact: "impact".to_owned(),
            sound_duration: "duration".to_owned(),
            sound_cessation: "cessation".to_owned(),
            ..EffectRow::default()
        };
        let mut row = before.clone();
        load_row(&Row(Vec::new()), &mut row);
        assert_eq!(row, before);
    }

    /// `load_row` beside `Index::effect_row`, which calls it on the row it took from the table: the sounds' numbers
    /// alone are written, and the names, the flags and the models are as they were.
    #[test]
    fn load_row_0x007e9e00_leaves_the_rest_of_the_row() {
        let before = EffectRow {
            id: 7,
            tree: "tree".to_owned(),
            crust: true,
            sound_impact: "impact".to_owned(),
            sizes: vec![("model".to_owned(), 1.5)],
            ..EffectRow::default()
        };
        let mut row = before.clone();
        load_row(&Row(sound(SOUND_IMPACT_COLUMNS, "impact", 0.5, 2.0)), &mut row);
        let expected = EffectRow {
            sound_impact_volume: Some(0.5),
            sound_impact_pitch: Some(2.0),
            ..before
        };
        assert_eq!(row, expected);
    }
}
