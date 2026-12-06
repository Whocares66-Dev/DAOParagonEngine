//! Emitters: the nodes of a model that make particles (`GraphicsStructures::ObjectNodeEmitter` and its kinds), and the
//! particles' whole life: how many are born in a step, where and with what velocity, how each moves, turns and ages,
//! when it dies, and what it leaves (a splat). Nothing here is read by a script or written to a save; what a player
//! sees over more than a frame is the area's contract (`contract_tests`).
//!
//! The flow, each frame, for each emitter the host runs ([`sim::EmitterSim::update`] with the frame's [`sim::Frame`]):
//! 1. The gate: an emitter with no opacity, or updated only when seen and not seen, does nothing (a mesh emitter has no
//!    gate).
//! 2. Its motion frames: where its node and the frame its particles are carried with were at its last update, and now.
//! 3. The step (one; a presimulation runs many at the scene's add): the living particles aged, killed, carried, moved
//!    and turned, by its kind (`step`, `particle`, `orientation`, `physics`); then, with its Object's emit bit, the
//!    births: how many (`spawn_count`), and each one placed and launched (`birth`).
//! 4. Its quads asked of the frame's particle pools and filled (`fill`, through [`sim::EmitterSim::fill`]); the host
//!    draws them, the splats (`splats`) and the mesh particles (`mesh`).
//!
//! The blueprint (`blueprint`) is the node as read; what the maker resolves once is `instancing`; the distance fade
//! (`fade`) is the renderer's own.
//!
//! The rest of this file is not the emitters': the export tags a model's clips drive, the visual effect's row priority
//! and model by size, the cutoff's opacity and a remote material's decal, kept where their callers in other areas find
//! them.

pub mod birth;
pub mod blueprint;
#[cfg(test)]
mod contract_tests;
pub mod fade;
pub mod fill;
pub mod instancing;
pub mod mesh;
pub mod orientation;
pub mod particle;
pub mod physics;
pub mod sim;
pub mod spawn_count;
pub mod splats;
pub mod step;
#[cfg(test)]
mod test_frames;

/// The engine's export tags (core's effect::Parameter) the clips drive.
pub mod tag {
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
    pub const REMOTE_TINT: u32 = crate::rendering::remote_material::REMOTE_TINT_CHANNEL;
    pub const REMOTE_FALLOFF: u32 = crate::rendering::remote_material::REMOTE_FALLOFF_CHANNEL;
    pub const REMOTE_ALPHA: u32 = crate::rendering::remote_material::REMOTE_ALPHA_CHANNEL;
    pub const SPLAT_COLOUR_MULTIPLIER: u32 = 37;
    /// The bounding box's lower corner (`MinBBox`: 0x0055D80C).
    pub const MIN_BBOX: u32 = 2;
    /// The bounding box's upper corner (`MaxBBox`: 0x0055D823).
    pub const MAX_BBOX: u32 = 3;
    /// The GOB's scale (`GOBScale`: 0x0055D7F5).
    pub const GOB_SCALE: u32 = 26;
    /// A material's colour (`MaterialColor`: 0x0055DABE).
    pub const MATERIAL_COLOUR: u32 = 36;

    /// GraphicsStructures::GetExportValueId (0x0055D770): the tag an export's value name stands for, in any case; none
    /// (the exe's -1, 0x0055DAD9) for a name it does not know. Each name is tried in the exe's order, its tag the
    /// `MOV EAX` of its branch.
    pub fn get_export_value_id(name: &str) -> Option<u32> {
        const NAMES: [(&str, u32); 38] = [
            ("Rotation", ROTATION),                              // 0x0055D785
            ("Translation", TRANSLATION),                        // 0x0055D799
            ("Scale", SCALE),                                    // 0x0055D7B0
            ("GOBRotation", GOB_ROTATION),                       // 0x0055D7C7
            ("GOBTranslation", GOB_TRANSLATION),                 // 0x0055D7DE
            ("GOBScale", GOB_SCALE),                             // 0x0055D7F5
            ("MinBBox", MIN_BBOX),                               // 0x0055D80C
            ("MaxBBox", MAX_BBOX),                               // 0x0055D823
            ("Life", LIFE),                                      // 0x0055D83A
            ("LifeRange", LIFE_RANGE),                           // 0x0055D851
            ("Birthrate", BIRTH_RATE),                           // 0x0055D868
            ("BirthrateRange", BIRTH_RATE_RANGE),                // 0x0055D87F
            ("InitialSpeed", INITIAL_SPEED),                     // 0x0055D896
            ("InitialSpeedRange", INITIAL_SPEED_RANGE),          // 0x0055D8AD
            ("Acceleration", ACCELERATION),                      // 0x0055D8C4
            ("GravityMultiplier", GRAVITY),                      // 0x0055D8DB
            ("InitialRotationSpeed", ROTATION_SPEED),            // 0x0055D8F2
            ("InitialRotationSpeedRange", ROTATION_SPEED_RANGE), // 0x0055D909
            ("RotationalAcceleration", ROTATIONAL_ACCELERATION), // 0x0055D920
            ("SpawnSpreadX", SPAWN_SPREAD_X),                    // 0x0055D937
            ("SpawnSpreadY", SPAWN_SPREAD_Y),                    // 0x0055D94E
            ("MovementSpreadX", MOVEMENT_SPREAD_X),              // 0x0055D965
            ("MovementSpreadY", MOVEMENT_SPREAD_Y),              // 0x0055D97C
            ("InvMovementSpreadUpdateDelay", MOVEMENT_DELAY),    // 0x0055D993
            ("ScaleRange", SCALE_RANGE),                         // 0x0055D9AA
            ("TargetAttraction", TARGET_ATTRACTION),             // 0x0055D9C1
            ("TargetRadius", TARGET_RADIUS),                     // 0x0055D9D8
            ("AgeMapColorMultiplier", COLOUR_MULTIPLIER),        // 0x0055D9EF
            ("AgeMapScaleXMultiplier", SCALE_X_MULTIPLIER),      // 0x0055DA06
            ("AgeMapScaleYMultiplier", SCALE_Y_MULTIPLIER),      // 0x0055DA1D
            ("WorldAxisAcceleration", WORLD_AXIS_ACCELERATION),  // 0x0055DA34
            ("Color", LIGHT_COLOUR),                             // 0x0055DA4B
            ("Radius", LIGHT_RADIUS),                            // 0x0055DA62
            ("RemoteMaterialTintColor", REMOTE_TINT),            // 0x0055DA79
            ("RemoteMaterialFresnelFalloff", REMOTE_FALLOFF),    // 0x0055DA90
            ("RemoteMaterialAlpha", REMOTE_ALPHA),               // 0x0055DAA7
            ("MaterialColor", MATERIAL_COLOUR),                  // 0x0055DABE
            ("SplatColorMultiplier", SPLAT_COLOUR_MULTIPLIER),   // 0x0055DAD6: 0x26 - 1
        ];
        NAMES
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|&(_, id)| id)
    }
}

/// m2da_base's Visual Effects, vfx_base (the table `GetRowPriority` asks `GdaStore::FindTable` for, 0x007E9CB0).
pub const VISUAL_EFFECTS: i32 = 8;

/// The hash of the name of vfx_base's Priority, the immediate the exe hands the table's getter (0x007E9CC8).
pub const PRIORITY_HASH: u32 = 0x76E5_BBCB;

/// `CCVisualEffect::GetRowPriority` (0x007E9CA0): vfx_base's Priority of the row with this ID, read by the table's int
/// getter by row ID and column hash (its slot +0x28, `CALL EDX` at 0x007E9CD0, the one `GETHASHEDM2DAINT` 0x00654700
/// calls); 0, the value the answer starts at (0x007E9CA6), where the install has no such table (`JZ` at 0x007E9CB9) or
/// the getter writes none (no such row or column).
///
/// Left: the exe reaches its table store through the global at 0x00C1D090 (0x007E9CA1), and `FindTable` (0x004DF580)
/// loads a table's worksheet on its first use (0x004DF5FC); here the tables are the host's `Data`. The getter's own
/// answer is dropped (nothing reads EAX after 0x007E9CD0), as `unwrap_or` drops it here.
pub fn get_row_priority(data: &dyn crate::world::game::Data, row: u32) -> i32 {
    data.m2da_int_hashed(VISUAL_EFFECTS, PRIORITY_HASH as i32, row as i32)
        .unwrap_or(0)
}

/// The model of ModelName1 to 3 an owner of a size takes, and its scale (0x007EA550): the first
/// unless size and Size1 are both above 0; then the one whose Size is nearest (a tie the smaller,
/// one larger than all the last), scaled by size over its Size. ModelName2 and 3 count only with
/// Size1 above 0 (the row loader, 0x007E9E00). The name is cut of spaces and tabs at its ends, nothing else; a name of
/// only those is none (`ECString::Trim` 0x004C3310 throws there, [`crate::trim`]). Only the names before the
/// first empty one count (the length test at 0x007EA73B ends the count), and with none there is no model.
pub fn model_for_size(sizes: &[(String, f32)], size: f32) -> Option<(String, f32)> {
    let named = sizes.iter().take_while(|(name, _)| !name.is_empty()).count();
    let sizes = &sizes[..named];
    let first = sizes.first()?;
    let (name, chosen) = if size > 0.0 && first.1 > 0.0 && size > first.1 {
        match sizes.windows(2).find(|w| size <= w[1].1) {
            Some([below, above]) => {
                if above.1 - size < size - below.1 {
                    above
                } else {
                    below
                }
            }
            _ => sizes.last()?,
        }
    } else {
        first
    };
    let ratio = if size > 0.0 && *chosen > 0.0 {
        size / chosen
    } else {
        1.0
    };
    // The name cut of spaces and tabs at its ends only (`ECString::Trim` 0x004C3310 with 0x00ADEE0C, at 0x007EA817).
    let name = crate::trim(name, &crate::SPACE_AND_TAB)?;
    Some((name.to_owned(), ratio))
}

/// The cutoff opacity (+0x4E0) of an effect's emitters, the emitters of its emitter groups among them
/// (`ObjectNodeEmitterGroup::SetEmitterCutoffOpacity` 0x0053D790 writes the opacity it is given into each emitter of
/// the group's list, +0x240, as the visitor 0x00466F40 writes it into a lone emitter's): for an effect whose owner has
/// Object flag bit 8 (`cut_away`) the scene's cutoff (`scene`, EclipseUmbraScene +0x48, which 0x004670C0 holds at 1
/// while the level's cutoff system is off), whatever it is; for any other the opacity is never written, 1. An effect's
/// emitters are one list here, a group's with the rest, so every emitter of the effect takes the one value.
pub fn emitter_cutoff_opacity(cut_away: bool, scene: f32) -> f32 {
    if cut_away { scene } else { 1.0 }
}

/// The file of a remote material's decal: the model's `MMHRemoteMaterialDecalName`, which `ApplyRemoteMaterial`
/// (0x00546350) sets as the figure's materials' `mml_tRMPDecal` (`SetTextureParameter`): White.dds for most models,
/// rock_body for Rock Armor's fxa_crt_pet_c, whose figure Paragon drew white for a decal taken as white. A model that
/// names none gives an empty name, taken as default_missing.dds. INFERRED (#169): that an empty name is looked up like
/// any other; no model of the install is known to have the Tint field and no name.
pub fn decal_file(name: &str) -> String {
    let name = name.trim().to_ascii_lowercase();
    match name.as_str() {
        "" => "default_missing.dds".to_owned(),
        n if n.ends_with(".dds") => name,
        _ => format!("{name}.dds"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Models of Sizes 1, 2 and 4.
    const THREE: &[(&str, f32)] = &[("a", 1.0), ("b", 2.0), ("c", 4.0)];

    /// `LoadFromRow` 0x007EA550 on the party's selection rings (SR_PTY 0.35, SR_PTY_M 1.3, SR_PTY_L 2.1), on one model
    /// and on a Size1 of 0: the worked cases.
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

    /// `LoadFromRow` 0x007EA550's model and scale for an owner's size: (ModelName and Size rows, the owner's size, the
    /// model and scale taken), the rows of each rule under its sentence.
    #[test]
    fn load_from_row_0x007ea550_takes_the_model_and_scale_for_a_size() {
        let cases: &[(&[(&str, f32)], f32, Option<(&str, f32)>)] = &[
            // 0x007EA6FF: an owner of no size (0 or below) takes the first model, unscaled (0x007EAA13).
            (THREE, 0.0, Some(("a", 1.0))),
            (THREE, -3.0, Some(("a", 1.0))),
            // 0x007EA70E: Size1 not above 0 takes the first model whatever the owner's size, unscaled (0x007EAA38).
            (&[("a", 0.0), ("b", 2.0)], 3.0, Some(("a", 1.0))),
            (&[("a", -1.0), ("b", 2.0)], 3.0, Some(("a", 1.0))),
            // 0x007EA78D: an owner no larger than Size1 takes the first model, scaled by size over Size1.
            (THREE, 0.5, Some(("a", 0.5))),
            (THREE, 1.0, Some(("a", 1.0))),
            // 0x007EA8BF: between two Sizes the nearer is taken; a tie takes the smaller (JNZ 0x007EA91B only where the
            // larger is strictly nearer).
            (THREE, 1.25, Some(("a", 1.25))),
            (THREE, 1.75, Some(("b", 0.875))),
            (THREE, 1.5, Some(("a", 1.5))),
            (THREE, 3.0, Some(("b", 1.5))),
            (THREE, 3.5, Some(("c", 0.875))),
            (THREE, 2.0, Some(("b", 1.0))),
            // 0x007EA7AF-0x007EA7E9: an owner larger than every Size takes the last model, scaled by size over its
            // Size.
            (THREE, 8.0, Some(("c", 2.0))),
            // 0x007EA73B: the names are counted up to the first empty one; a model after it is never chosen, and one
            // name alone is taken whatever the size (0x007EA75B).
            (&[("a", 1.0), ("", 2.0), ("c", 4.0)], 4.0, Some(("a", 4.0))),
            (&[("", 1.0), ("b", 2.0)], 2.0, None),
            (&[], 2.0, None),
            // 0x007EAA3A: the scale is size over the chosen model's Size (not Size1's), where both are above 0.
            (THREE, 1.75, Some(("b", 1.75 / 2.0))),
            (THREE, 3.5, Some(("c", 3.5 / 4.0))),
            // 0x007EA817: the name is cut of spaces and tabs at its ends only (the set at 0x00ADEE0C); inner spaces,
            // newlines and carriage returns are kept, and a name of only spaces and tabs is none (Trim throws).
            (&[(" \tfx a\t ", 0.0)], 1.0, Some(("fx a", 1.0))),
            (&[("fx\r\n", 0.0)], 1.0, Some(("fx\r\n", 1.0))),
            (&[("\nfx", 0.0)], 1.0, Some(("\nfx", 1.0))),
            (&[(" \t ", 0.0)], 1.0, None),
        ];
        for &(sizes, size, want) in cases {
            let sizes: Vec<(String, f32)> = sizes.iter().map(|&(name, s)| (name.to_owned(), s)).collect();
            let got = model_for_size(&sizes, size);
            assert_eq!(
                got.as_ref().map(|(name, s)| (name.as_str(), *s)),
                want,
                "{sizes:?} at {size}"
            );
        }
    }

    /// `CCVisualEffect::GetRowPriority` 0x007E9CA0: (vfx_base's cells as (table, column hash, row ID, value), the row
    /// ID asked, its priority), the rows of each rule under its sentence.
    #[test]
    fn get_row_priority_0x007e9ca0_reads_vfx_bases_priority_by_row_id() {
        const T: i32 = VISUAL_EFFECTS;
        const P: u32 = PRIORITY_HASH;

        assert_eq!((VISUAL_EFFECTS, PRIORITY_HASH), (8, 0x76E5_BBCB));
        let cases: &[(&[(i32, u32, i32, i32)], u32, i32)] = &[
            // A row's priority is its Priority cell in vfx_base (table 8, 0x007E9CB0) by the column hash 0x76E5BBCB
            // (0x007E9CC8), as stored: a negative one and 0 too (0x007E9CD2).
            (&[(T, P, 5, 30), (T, P, 6, -4), (T, P, 7, 0)], 5, 30),
            (&[(T, P, 5, 30), (T, P, 6, -4), (T, P, 7, 0)], 6, -4),
            (&[(T, P, 5, 30), (T, P, 6, -4), (T, P, 7, 0)], 7, 0),
            // The row is found by its ID (passed as it is, 0x007E9CC4), not its position: a table whose rows are 100
            // and 200 answers each its own and nothing at positions 0 and 1.
            (&[(T, P, 100, 11), (T, P, 200, 22)], 100, 11),
            (&[(T, P, 100, 11), (T, P, 200, 22)], 200, 22),
            (&[(T, P, 100, 11), (T, P, 200, 22)], 0, 0),
            (&[(T, P, 100, 11), (T, P, 200, 22)], 1, 0),
            // A row ID the table has not gives 0, the value the answer starts at (0x007E9CA6).
            (&[(T, P, 5, 30)], 9, 0),
            (&[(T, P, 5, 30)], u32::MAX, 0),
            // A vfx_base without the Priority column gives 0 (0x007E9CA6), whatever its row holds under another.
            (&[(T, 0x1234, 5, 30)], 5, 0),
            // With no table 8 any row gives 0 (`JZ` at 0x007E9CB9); another table's cell under the same hash gives
            // nothing.
            (&[(9, P, 5, 30)], 5, 0),
            (&[], 5, 0),
        ];
        for &(cells, row, want) in cases {
            let table = cells.iter().fold(
                crate::test_support::TableRows::default(),
                |t, &(table, column, row, value)| t.int_hashed(table, column as i32, row, value),
            );
            assert_eq!(get_row_priority(&table, row), want, "{cells:?}, row {row}");
        }
    }

    /// `GetExportValueId` 0x0055D770: each name the exe tries, by the `MOV EAX` of its branch.
    #[test]
    fn get_export_value_id_0x0055d770_gives_each_names_tag() {
        let tags = [
            ("Rotation", 0),
            ("Translation", 1),
            ("MinBBox", 2),
            ("MaxBBox", 3),
            ("GOBRotation", 4),
            ("GOBTranslation", 5),
            ("Life", 6),
            ("LifeRange", 7),
            ("Birthrate", 8),
            ("BirthrateRange", 9),
            ("InitialSpeed", 10),
            ("InitialSpeedRange", 11),
            ("Acceleration", 12),
            ("GravityMultiplier", 13),
            ("InitialRotationSpeed", 14),
            ("InitialRotationSpeedRange", 15),
            ("SpawnSpreadX", 16),
            ("SpawnSpreadY", 17),
            ("MovementSpreadX", 18),
            ("MovementSpreadY", 19),
            ("InvMovementSpreadUpdateDelay", 20),
            ("ScaleRange", 21),
            ("TargetAttraction", 22),
            ("TargetRadius", 23),
            ("Color", 24),
            ("Radius", 25),
            ("GOBScale", 26),
            ("Scale", 27),
            ("AgeMapColorMultiplier", 28),
            ("AgeMapScaleXMultiplier", 29),
            ("AgeMapScaleYMultiplier", 30),
            ("RotationalAcceleration", 31),
            ("WorldAxisAcceleration", 32),
            ("RemoteMaterialTintColor", 33),
            ("RemoteMaterialFresnelFalloff", 34),
            ("RemoteMaterialAlpha", 35),
            ("MaterialColor", 36),
            ("SplatColorMultiplier", 37),
        ];
        for (name, id) in tags {
            assert_eq!(tag::get_export_value_id(name), Some(id), "{name}");
        }
    }

    /// `GetExportValueId` 0x0055D770 compares without case; a name that is not one of its whole names, or none of
    /// them, has no tag (the exe's -1, 0x0055DAD9).
    #[test]
    fn get_export_value_id_0x0055d770_ignores_case_and_matches_whole_names() {
        for (name, id) in [
            ("splatcolormultiplier", tag::SPLAT_COLOUR_MULTIPLIER),
            ("ROTATION", tag::ROTATION),
            ("gobScale", tag::GOB_SCALE),
            ("minbbox", tag::MIN_BBOX),
        ] {
            assert_eq!(tag::get_export_value_id(name), Some(id), "{name}");
        }
        for name in [
            "Rotations",
            "Rot",
            "ScaleRangeX",
            "Rotation ",
            " Scale",
            "",
            "Opacity",
            "Colour",
            "SplatColor",
        ] {
            assert_eq!(tag::get_export_value_id(name), None, "{name}");
        }
    }

    /// `SetEmitterCutoffOpacity` 0x0053D790 and the visitor 0x00466F40, each rule's asserts under its sentence.
    #[test]
    fn set_emitter_cutoff_opacity_0x0053d790_gives_a_cut_away_effects_emitters_the_scenes_cutoff() {
        // It stores the opacity it is given into each emitter's +0x4E0 as it is (0x0053D7DC): no clamp and no scale, at
        // 0, between, at 1 and past either end.
        for scene in [0.0, 0.12, 0.5, 1.0, 1.5, -0.25] {
            assert_eq!(emitter_cutoff_opacity(true, scene), scene);
        }
        // The loop (0x0053D7D7-0x0053D7E4) stores the one float loaded at 0x0053D7D3 into every emitter of the group's
        // list: each emitter of the effect, however many, has the same value.
        let emitters: Vec<f32> = (0..5).map(|_| emitter_cutoff_opacity(true, 0.3)).collect();
        assert_eq!(emitters, vec![0.3; 5]);
        // The visitor calls it only for an owner whose flags have bit 8 (TEST AL, 0x8 at 0x00466FBD): any other
        // effect's emitters are never written and stay at 1 whatever the scene's cutoff.
        for scene in [0.0, 0.5, 1.0] {
            assert_eq!(emitter_cutoff_opacity(false, scene), 1.0);
        }
        // The emitter branches return false (0x00466FD0, 0x00466FF4), so the cutoff never hides an emitter: at the
        // cutoff that hides a mesh (0) a cut-away effect's emitters are given an opacity of 0 and nothing more,
        // whatever their kind.
        let hidden = crate::rendering::material_instance::CUTOFF_HIDDEN;
        assert_eq!(emitter_cutoff_opacity(true, hidden), 0.0);
        assert_eq!(emitter_cutoff_opacity(false, hidden), 1.0);
    }
}
