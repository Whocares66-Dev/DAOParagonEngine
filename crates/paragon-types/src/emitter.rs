//! The normalized emitter blueprint shared by the asset reader and particle simulation.
//! The model owns the age map, spawn geometry and splat data for all its instances.
//!
//! # The blank values
//!
//! Each type's `Default` is the blank value one is built up from, every number 0 and every flag off. It is not what a
//! file's emitter holds where the file leaves a field out: those values are the reader's
//! (`ModelHierarchyReader::ReadSpawnVolume` 0x00590740 gives a volume NormalsAsDirection on and a radius and a
//! cylinder length of 1; `ReadEmitterBlueprint` 0x00592C60 gives a UvDistributionSize of 1), and they are applied where
//! the file is read (`paragon_formats::effect`), which hands these types every field. The exe keeps the two apart the
//! same way: the blueprint its constructor makes (0x00561B10) has a ribbon cycle of 0 and every option off, and only the
//! reader's missing fields take 1.

/// A key of an emitter's age map: a particle's scale and colour at a share of its life. A key the file gives no scale
/// or colour has 0 for it (`ReadAgeMapElement` 0x0058D0A0), as the blank key does.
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
    /// MMHNodeEmitType as the file has it: [`Emitter::emit_type`] says what it means.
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
    /// A ribbon's v repeats every so many joints (UvDistributionSize); 0 runs once along it. An emitter read from a
    /// file that gives none has 1 (the reader's, see the module's "The blank values").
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

/// When an emitter bears particles (MMHNodeEmitType, the node's +0x414, read by `ComputeSpawnCount` 0x0053EC80).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmitType {
    /// 0: at its birth rate, every step.
    Continuous,
    /// 1: once each time an animation's event 16 arms it (`TriggerEmitterBurst` 0x00549800).
    Burst,
    /// Any other number: never.
    Never,
}

impl EmitType {
    /// The type the file's number stands for.
    pub fn from_file(value: u32) -> Self {
        match value {
            0 => Self::Continuous,
            1 => Self::Burst,
            _ => Self::Never,
        }
    }
}

/// The kind of node the blueprint's maker builds (`CreateStandardEmitter` 0x005609E0, `CreatePhysicsEmitter`
/// 0x00560E10): each has its own way of stepping its particles and bearing one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    /// Sprites, each a quad (`ObjectNodeEmitterSprite<SpriteParticle>`).
    Sprite,
    /// A ribbon through its particles, a ring of them in birth order (`ObjectNodeEmitterSpriteLinked`).
    Ribbon,
    /// Small models (`ObjectNodeEmitterMesh<MeshParticle>`): no gate, no emit bit, no quads.
    Mesh,
}

impl Emitter {
    /// What its emit type means.
    pub fn emit_type(&self) -> EmitType {
        EmitType::from_file(self.kind)
    }

    /// The node its maker builds: a physics emitter is a sprite node, linked or plain, whatever model it names (the
    /// physics maker never looks at the model, 0x00560E3E); a standard one with a mesh particle model is a mesh node
    /// (0x00560A0E), else linked or plain (0x00560A29).
    pub fn node_kind(&self) -> NodeKind {
        if !self.is_physics_emitter && !self.mesh_particle_model.is_empty() {
            NodeKind::Mesh
        } else if self.link_particles_together {
            NodeKind::Ribbon
        } else {
            NodeKind::Sprite
        }
    }

    /// The contact sheet its material instance is given (`mml_vContactSheetParams`, `CreateStandardEmitter` 0x005609E0
    /// at 0x00560C5F-0x00560CD9; the physics maker's the same, 0x00561066-0x005610E4): with a flipbook type, (columns,
    /// rows, rows times columns, 0), the counts as they are; without one, none, and the material keeps its own.
    pub fn contact_sheet(&self) -> Option<[f32; 4]> {
        contact_sheet(self.flipbook_type, self.flipbook_rows, self.flipbook_columns)
    }

    /// The splat a physics emitter makes, only for a splat width above 0 (`CreatePhysicsEmitter` 0x00560E10 at
    /// 0x005610F9: 0, below or NaN makes none).
    pub fn made_splat(&self) -> Option<&Splat> {
        self.splat.as_ref().filter(|_| self.splat_width > 0.0)
    }
}

impl Splat {
    /// The contact sheet its material instance is given (0x00561171-0x005611E4): the emitter's rule on its own
    /// flipbook.
    pub fn contact_sheet(&self) -> Option<[f32; 4]> {
        contact_sheet(self.flipbook_type, self.flipbook_rows, self.flipbook_columns)
    }
}

/// (columns, rows, rows times columns, 0) for a flipbook with a type, none without one.
fn contact_sheet(flipbook_type: u32, rows: u32, columns: u32) -> Option<[f32; 4]> {
    (flipbook_type != 0).then(|| [columns as f32, rows as f32, (rows * columns) as f32, 0.0])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The contact sheet of an emitter with that flipbook.
    fn sheet_of(flipbook_type: u32, flipbook_rows: u32, flipbook_columns: u32) -> Option<[f32; 4]> {
        Emitter {
            flipbook_type,
            flipbook_rows,
            flipbook_columns,
            ..Emitter::default()
        }
        .contact_sheet()
    }

    /// The splat sheet of a physics emitter with a splat of that width and flipbook: none where no splat is made.
    fn splat_sheet_of(
        splat_width: f32,
        flipbook_type: u32,
        flipbook_rows: u32,
        flipbook_columns: u32,
    ) -> Option<Option<[f32; 4]>> {
        let emitter = Emitter {
            is_physics_emitter: true,
            splat_width,
            splat: Some(Splat {
                flipbook_type,
                flipbook_rows,
                flipbook_columns,
                ..Splat::default()
            }),
            ..Emitter::default()
        };
        emitter.made_splat().map(Splat::contact_sheet)
    }

    /// A blank emitter, volume and key shall hold 0 and off in every field a file's reader gives another value where
    /// the file leaves it out: a ribbon cycle of 0 and NormalsAsDirection off as the blueprint's constructor leaves
    /// them (0x00561B10: `ribbonCycleLength(0)`, the options zeroed), and no radius or length. The reader's 1, on, 1.0
    /// and 1.0 (0x00592C60, 0x00590740) are `paragon_formats::effect`'s, not these.
    #[test]
    fn the_blank_values_are_zero_and_leave_the_missing_fields_to_the_reader() {
        let emitter = Emitter::default();
        assert_eq!(emitter.uv_distribution_size, 0);
        assert_eq!(emitter.spawn_volume, None);
        let volume = SpawnVolume::default();
        assert!(!volume.normals_as_direction);
        assert_eq!((volume.radius, volume.cylinder_length), (0.0, 0.0));
        // A key with no scale or colour is 0 in both the blank and the read one (0x0058D0A0's defaults).
        let key = AgeKey::default();
        assert_eq!((key.scale_x, key.scale_y, key.colour), (0.0, 0.0, [0.0; 4]));
    }

    /// MMHNodeEmitType: 0 continuous, 1 a burst, any other never (0x0053EC80).
    #[test]
    fn the_emit_type_is_continuous_burst_or_never() {
        assert_eq!(EmitType::from_file(0), EmitType::Continuous);
        assert_eq!(EmitType::from_file(1), EmitType::Burst);
        assert_eq!(EmitType::from_file(2), EmitType::Never);
        assert_eq!(EmitType::from_file(u32::MAX), EmitType::Never);
    }

    /// The contact sheet `CreateStandardEmitter` 0x005609E0 and `CreatePhysicsEmitter` 0x00560E10 give the node, each
    /// rule's asserts under its sentence.
    #[test]
    fn create_standard_emitter_0x005609e0_sets_the_contact_sheet() {
        // CreateStandardEmitter 0x005609E0: the parameter is set only where the flipbook's type byte (+0x200) is not 0
        // (`CMP byte ptr [ESI + 0x200], BL; JZ` at 0x00560C5F); a type of 0 leaves the material's own value, whatever
        // the counts.
        assert_eq!(sheet_of(0, 4, 2), None);
        assert_eq!(sheet_of(0, 0, 0), None);
        assert!(sheet_of(1, 4, 2).is_some());
        assert!(sheet_of(3, 4, 2).is_some());
        // CreateStandardEmitter 0x005609E0: (columns, rows, rows times columns, 0). x is the byte +0x202 (FILD at
        // 0x00560CAA, the first float pushed), y the byte +0x201 (0x00560CA2), z their product (0x00560C8E), w 0
        // (0x00560C72). 3 rows of 5 columns; swapped, the components swap: columns lead; the largest byte counts:
        // 255 x 255 = 65025, exact.
        assert_eq!(sheet_of(1, 3, 5), Some([5.0, 3.0, 15.0, 0.0]));
        assert_eq!(sheet_of(1, 5, 3), Some([3.0, 5.0, 15.0, 0.0]));
        assert_eq!(sheet_of(2, 255, 255), Some([255.0, 255.0, 65025.0, 0.0]));
        // CreateStandardEmitter 0x005609E0: the counts are written as they are (0x00560C6B-0x00560CAE have no
        // minimum): a zero count gives 0 in its place and in the product, not 1.
        assert_eq!(sheet_of(1, 0, 4), Some([4.0, 0.0, 0.0, 0.0]));
        assert_eq!(sheet_of(1, 4, 0), Some([0.0, 4.0, 0.0, 0.0]));
        assert_eq!(sheet_of(1, 0, 0), Some([0.0, 0.0, 0.0, 0.0]));
        // CreatePhysicsEmitter 0x00560E10: the node's own sheet is the standard maker's rule on the same bytes (+0x200
        // type, +0x201 rows, +0x202 columns; 0x00561066-0x005610E4): none with type 0, else (columns, rows, product, 0)
        // unclamped.
        assert_eq!(sheet_of(0, 3, 5), None);
        assert_eq!(sheet_of(1, 3, 5), Some([5.0, 3.0, 15.0, 0.0]));
        assert_eq!(sheet_of(1, 0, 5), Some([5.0, 0.0, 0.0, 0.0]));
    }

    /// The splat `CreatePhysicsEmitter` 0x00560E10 makes and its contact sheet, each rule's asserts under its sentence.
    #[test]
    fn create_physics_emitter_0x00560e10_makes_a_splat_and_its_sheet() {
        // A splat is made only for a width above 0 (`FLDZ; FCOMP; TEST AH, 0x5; JP` at 0x005610F9): 0, a negative width
        // and NaN make none, whatever its flipbook.
        assert_eq!(splat_sheet_of(0.0, 1, 2, 2), None);
        assert_eq!(splat_sheet_of(-1.0, 1, 2, 2), None);
        assert_eq!(splat_sheet_of(f32::NAN, 1, 2, 2), None);
        assert!(splat_sheet_of(0.5, 1, 2, 2).is_some());
        assert!(splat_sheet_of(f32::INFINITY, 0, 2, 2).is_some());
        // A splat whose flipbook type (+0x228) is 0 is given no parameter (`JZ` at 0x0056116B) and keeps its
        // material's own, not 1 by 1.
        assert_eq!(splat_sheet_of(1.0, 0, 4, 2), Some(None));
        assert_eq!(splat_sheet_of(1.0, 0, 0, 0), Some(None));
        // The splat's sheet is (columns +0x22A, rows +0x229, rows times columns, 0) (0x00561171-0x005611E4), its counts
        // not raised to 1.
        assert_eq!(splat_sheet_of(1.0, 1, 3, 5), Some(Some([5.0, 3.0, 15.0, 0.0])));
        assert_eq!(splat_sheet_of(1.0, 2, 5, 3), Some(Some([3.0, 5.0, 15.0, 0.0])));
        assert_eq!(splat_sheet_of(1.0, 1, 0, 4), Some(Some([4.0, 0.0, 0.0, 0.0])));
        assert_eq!(splat_sheet_of(1.0, 1, 4, 0), Some(Some([0.0, 4.0, 0.0, 0.0])));
    }
}
