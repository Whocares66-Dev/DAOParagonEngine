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
    // The name cut of spaces and tabs at its ends only (`ECString::Trim` 0x004C3310 with 0x00ADEE0C, at 0x007EA817).
    let name = crate::trim(&chosen.0, &crate::SPACE_AND_TAB)?;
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

    /// Fixture: three models of Sizes 1, 2 and 4.
    fn three() -> [(String, f32); 3] {
        [("a".to_owned(), 1.0), ("b".to_owned(), 2.0), ("c".to_owned(), 4.0)]
    }

    /// 0x007EA6FF: an owner of no size (0 or below) takes the first model, unscaled (0x007EAA13).
    #[test]
    fn load_from_row_0x007ea550_no_size_takes_the_first_unscaled() {
        for size in [0.0, -3.0] {
            assert_eq!(
                model_for_size(&three(), size),
                Some(("a".to_owned(), 1.0)),
                "size {size}"
            );
        }
    }

    /// 0x007EA70E: Size1 not above 0 takes the first model whatever the owner's size, unscaled (0x007EAA38).
    #[test]
    fn load_from_row_0x007ea550_size1_not_above_zero_takes_the_first_unscaled() {
        for s0 in [0.0, -1.0] {
            let sizes = [("a".to_owned(), s0), ("b".to_owned(), 2.0)];
            assert_eq!(model_for_size(&sizes, 3.0), Some(("a".to_owned(), 1.0)), "Size1 {s0}");
        }
    }

    /// 0x007EA78D: an owner no larger than Size1 takes the first model, scaled by size over Size1.
    #[test]
    fn load_from_row_0x007ea550_an_owner_up_to_size1_takes_the_first_scaled() {
        assert_eq!(model_for_size(&three(), 0.5), Some(("a".to_owned(), 0.5)));
        assert_eq!(model_for_size(&three(), 1.0), Some(("a".to_owned(), 1.0)));
    }

    /// 0x007EA8BF: between two Sizes the nearer is taken; a tie takes the smaller (JNZ 0x007EA91B only where the larger
    /// is strictly nearer).
    #[test]
    fn load_from_row_0x007ea550_between_two_sizes_the_nearer_a_tie_the_smaller() {
        assert_eq!(model_for_size(&three(), 1.25).unwrap().0, "a");
        assert_eq!(model_for_size(&three(), 1.75).unwrap().0, "b");
        assert_eq!(model_for_size(&three(), 1.5).unwrap().0, "a", "a tie");
        assert_eq!(model_for_size(&three(), 3.0).unwrap().0, "b", "a tie");
        assert_eq!(model_for_size(&three(), 3.5).unwrap().0, "c");
        assert_eq!(model_for_size(&three(), 2.0), Some(("b".to_owned(), 1.0)), "on Size2");
    }

    /// 0x007EA7AF-0x007EA7E9: an owner larger than every Size takes the last model, scaled by size over its Size.
    #[test]
    fn load_from_row_0x007ea550_larger_than_all_takes_the_last() {
        assert_eq!(model_for_size(&three(), 8.0), Some(("c".to_owned(), 2.0)));
    }

    /// 0x007EA73B: the names are counted up to the first empty one; a model after it is never chosen, and one name alone is
    /// taken whatever the size (0x007EA75B).
    #[test]
    fn load_from_row_0x007ea550_names_count_up_to_the_first_empty() {
        let sizes = [("a".to_owned(), 1.0), (String::new(), 2.0), ("c".to_owned(), 4.0)];
        assert_eq!(model_for_size(&sizes, 4.0), Some(("a".to_owned(), 4.0)));
        assert_eq!(
            model_for_size(&[(String::new(), 1.0), ("b".to_owned(), 2.0)], 2.0),
            None
        );
        assert_eq!(model_for_size(&[], 2.0), None);
    }

    /// 0x007EAA3A: the scale is size over the chosen model's Size (not Size1's), where both are above 0.
    #[test]
    fn load_from_row_0x007ea550_the_scale_is_size_over_the_chosen_size() {
        assert_eq!(model_for_size(&three(), 1.75).unwrap().1, 1.75 / 2.0);
        assert_eq!(model_for_size(&three(), 3.5).unwrap().1, 3.5 / 4.0);
    }

    /// 0x007EA817: the name is cut of spaces and tabs at its ends only (the set at 0x00ADEE0C); inner spaces, newlines and
    /// carriage returns are kept, and a name of only spaces and tabs is none (Trim throws).
    #[test]
    fn load_from_row_0x007ea550_the_name_is_cut_of_spaces_and_tabs_only() {
        let one = |name: &str| model_for_size(&[(name.to_owned(), 0.0)], 1.0).map(|m| m.0);
        assert_eq!(one(" \tfx a\t "), Some("fx a".to_owned()));
        assert_eq!(one("fx\r\n"), Some("fx\r\n".to_owned()));
        assert_eq!(one("\nfx"), Some("\nfx".to_owned()));
        assert_eq!(one(" \t "), None);
    }

    /// Tables of the test's own: each cell (table, column hash, row ID, value), read by the int getter by row ID and
    /// column hash. Any other table, column or row reads none, as a missing one does.
    fn cells(cells: Vec<(i32, u32, i32, i32)>) -> crate::test_support::TableRows {
        cells.into_iter().fold(
            crate::test_support::TableRows::default(),
            |t, (table, column, row, value)| t.int_hashed(table, column as i32, row, value),
        )
    }

    /// A vfx_base of (row ID, Priority) rows.
    fn vfx_base(rows: &[(i32, i32)]) -> crate::test_support::TableRows {
        cells(
            rows.iter()
                .map(|&(id, p)| (VISUAL_EFFECTS, PRIORITY_HASH, id, p))
                .collect(),
        )
    }

    /// 0x007E9CA0: a row's priority is its Priority cell in vfx_base (table 8, 0x007E9CB0) by the column hash 0x76E5BBCB
    /// (0x007E9CC8), as stored: a negative one and 0 too (0x007E9CD2).
    #[test]
    fn get_row_priority_0x007e9ca0_reads_the_rows_priority_cell() {
        assert_eq!(VISUAL_EFFECTS, 8);
        assert_eq!(PRIORITY_HASH, 0x76E5_BBCB);
        let table = vfx_base(&[(5, 30), (6, -4), (7, 0)]);
        assert_eq!(get_row_priority(&table, 5), 30);
        assert_eq!(get_row_priority(&table, 6), -4);
        assert_eq!(get_row_priority(&table, 7), 0);
    }

    /// 0x007E9CA0: the row is found by its ID (passed as it is, 0x007E9CC4), not its position: a table whose rows are
    /// 100 and 200 answers each its own and nothing at positions 0 and 1.
    #[test]
    fn get_row_priority_0x007e9ca0_finds_the_row_by_its_id_not_its_position() {
        let table = vfx_base(&[(100, 11), (200, 22)]);
        assert_eq!(get_row_priority(&table, 100), 11);
        assert_eq!(get_row_priority(&table, 200), 22);
        assert_eq!(get_row_priority(&table, 0), 0);
        assert_eq!(get_row_priority(&table, 1), 0);
    }

    /// 0x007E9CA0: a row ID the table has not gives 0, the value the answer starts at (0x007E9CA6).
    #[test]
    fn get_row_priority_0x007e9ca0_gives_0_for_a_row_the_table_has_not() {
        let table = vfx_base(&[(5, 30)]);
        assert_eq!(get_row_priority(&table, 9), 0);
        assert_eq!(get_row_priority(&table, u32::MAX), 0);
    }

    /// 0x007E9CA0: a vfx_base without the Priority column gives 0 (0x007E9CA6), whatever its row holds under another.
    #[test]
    fn get_row_priority_0x007e9ca0_gives_0_without_the_priority_column() {
        let table = cells(vec![(VISUAL_EFFECTS, 0x1234, 5, 30)]);
        assert_eq!(get_row_priority(&table, 5), 0);
    }

    /// 0x007E9CA0: with no table 8 any row gives 0 (`JZ` at 0x007E9CB9); another table's cell under the same hash
    /// gives nothing.
    #[test]
    fn get_row_priority_0x007e9ca0_gives_0_without_the_table() {
        let other = cells(vec![(9, PRIORITY_HASH, 5, 30)]);
        assert_eq!(get_row_priority(&other, 5), 0);
        assert_eq!(get_row_priority(&cells(Vec::new()), 5), 0);
    }

    fn ids(names: &[&str]) -> Vec<Option<u32>> {
        names.iter().map(|n| tag::get_export_value_id(n)).collect()
    }

    #[test]
    fn export_ids_of_the_node_and_its_box() {
        assert_eq!(
            ids(&[
                "Rotation",
                "Translation",
                "Scale",
                "GOBRotation",
                "GOBTranslation",
                "GOBScale",
                "MinBBox",
                "MaxBBox"
            ]),
            [
                tag::ROTATION,
                tag::TRANSLATION,
                tag::SCALE,
                tag::GOB_ROTATION,
                tag::GOB_TRANSLATION,
                tag::GOB_SCALE,
                tag::MIN_BBOX,
                tag::MAX_BBOX
            ]
            .map(Some)
        );
        assert_eq!(
            ids(&["Rotation", "Scale", "GOBScale", "MaxBBox"]),
            [0, 27, 26, 3].map(Some)
        );
    }

    #[test]
    fn export_ids_of_life_birth_speed_and_rotation() {
        assert_eq!(
            ids(&[
                "Life",
                "LifeRange",
                "Birthrate",
                "BirthrateRange",
                "InitialSpeed",
                "InitialSpeedRange",
                "Acceleration",
                "GravityMultiplier",
                "InitialRotationSpeed",
                "InitialRotationSpeedRange",
                "RotationalAcceleration",
            ]),
            [
                tag::LIFE,
                tag::LIFE_RANGE,
                tag::BIRTH_RATE,
                tag::BIRTH_RATE_RANGE,
                tag::INITIAL_SPEED,
                tag::INITIAL_SPEED_RANGE,
                tag::ACCELERATION,
                tag::GRAVITY,
                tag::ROTATION_SPEED,
                tag::ROTATION_SPEED_RANGE,
                tag::ROTATIONAL_ACCELERATION,
            ]
            .map(Some)
        );
        assert_eq!(
            ids(&["Life", "InitialRotationSpeedRange", "RotationalAcceleration"]),
            [6, 15, 31].map(Some)
        );
    }

    #[test]
    fn export_ids_of_spread_scale_range_and_target() {
        assert_eq!(
            ids(&[
                "SpawnSpreadX",
                "SpawnSpreadY",
                "MovementSpreadX",
                "MovementSpreadY",
                "InvMovementSpreadUpdateDelay",
                "ScaleRange",
                "TargetAttraction",
                "TargetRadius",
            ]),
            [
                tag::SPAWN_SPREAD_X,
                tag::SPAWN_SPREAD_Y,
                tag::MOVEMENT_SPREAD_X,
                tag::MOVEMENT_SPREAD_Y,
                tag::MOVEMENT_DELAY,
                tag::SCALE_RANGE,
                tag::TARGET_ATTRACTION,
                tag::TARGET_RADIUS,
            ]
            .map(Some)
        );
        assert_eq!(ids(&["SpawnSpreadX", "TargetRadius"]), [16, 23].map(Some));
    }

    #[test]
    fn export_ids_of_age_map_world_axis_and_light() {
        assert_eq!(
            ids(&[
                "AgeMapColorMultiplier",
                "AgeMapScaleXMultiplier",
                "AgeMapScaleYMultiplier",
                "WorldAxisAcceleration",
                "Color",
                "Radius",
            ]),
            [
                tag::COLOUR_MULTIPLIER,
                tag::SCALE_X_MULTIPLIER,
                tag::SCALE_Y_MULTIPLIER,
                tag::WORLD_AXIS_ACCELERATION,
                tag::LIGHT_COLOUR,
                tag::LIGHT_RADIUS,
            ]
            .map(Some)
        );
        assert_eq!(
            ids(&["AgeMapColorMultiplier", "WorldAxisAcceleration", "Color", "Radius"]),
            [28, 32, 24, 25].map(Some)
        );
    }

    #[test]
    fn export_ids_of_materials_and_splats() {
        assert_eq!(
            ids(&[
                "RemoteMaterialTintColor",
                "RemoteMaterialFresnelFalloff",
                "RemoteMaterialAlpha",
                "MaterialColor",
                "SplatColorMultiplier",
            ]),
            [
                tag::REMOTE_TINT,
                tag::REMOTE_FALLOFF,
                tag::REMOTE_ALPHA,
                tag::MATERIAL_COLOUR,
                tag::SPLAT_COLOUR_MULTIPLIER,
            ]
            .map(Some)
        );
        assert_eq!(
            ids(&["RemoteMaterialTintColor", "MaterialColor", "SplatColorMultiplier"]),
            [33, 36, 37].map(Some)
        );
    }

    #[test]
    fn export_ids_ignore_case() {
        assert_eq!(
            tag::get_export_value_id("splatcolormultiplier"),
            Some(tag::SPLAT_COLOUR_MULTIPLIER)
        );
        assert_eq!(tag::get_export_value_id("ROTATION"), Some(tag::ROTATION));
        assert_eq!(tag::get_export_value_id("gobScale"), Some(tag::GOB_SCALE));
        assert_eq!(tag::get_export_value_id("minbbox"), Some(tag::MIN_BBOX));
    }

    #[test]
    fn export_ids_match_whole_names() {
        assert_eq!(
            ids(&["Rotations", "Rot", "ScaleRangeX", "Rotation ", " Scale"]),
            [None; 5]
        );
        // A longer name is its own, not the shorter one it begins with.
        assert_eq!(tag::get_export_value_id("ScaleRange"), Some(tag::SCALE_RANGE));
        assert_eq!(tag::get_export_value_id("GOBRotation"), Some(tag::GOB_ROTATION));
    }

    #[test]
    fn unknown_export_names_have_no_id() {
        assert_eq!(ids(&["", "Opacity", "Colour", "SplatColor"]), [None; 4]);
    }

    /// `SetEmitterCutoffOpacity` (0x0053D790) stores the opacity it is given into each emitter's +0x4E0 as it is
    /// (0x0053D7DC): no clamp and no scale, at 0, between, at 1 and past either end.
    #[test]
    fn a_cut_away_effects_emitters_take_the_scenes_cutoff_as_given() {
        for scene in [0.0, 0.12, 0.5, 1.0, 1.5, -0.25] {
            assert_eq!(emitter_cutoff_opacity(true, scene), scene);
        }
    }

    /// The loop (0x0053D7D7-0x0053D7E4) stores the one float loaded at 0x0053D7D3 into every emitter of the group's
    /// list: each emitter of the effect, however many, has the same value.
    #[test]
    fn every_emitter_of_a_cut_away_effect_takes_the_same_cutoff() {
        let scene = 0.3;
        let emitters: Vec<f32> = (0..5).map(|_| emitter_cutoff_opacity(true, scene)).collect();
        assert_eq!(emitters, vec![scene; 5]);
    }

    /// The visitor calls it only for an owner whose flags have bit 8 (TEST AL, 0x8 at 0x00466FBD): any other
    /// effect's emitters are never written and stay at 1 whatever the scene's cutoff.
    #[test]
    fn an_effect_not_cut_away_keeps_its_emitters_at_one() {
        for scene in [0.0, 0.5, 1.0] {
            assert_eq!(emitter_cutoff_opacity(false, scene), 1.0);
        }
    }

    /// The emitter branches return false (0x00466FD0, 0x00466FF4), so the cutoff never hides an emitter: at the cutoff
    /// that hides a mesh (0) a cut-away effect's emitters are given an opacity of 0 and nothing more, whatever their kind.
    #[test]
    fn a_cut_away_effects_emitters_at_zero_are_drawn_at_zero_not_hidden() {
        let scene = crate::rendering::material_instance::CUTOFF_HIDDEN;
        assert_eq!(emitter_cutoff_opacity(true, scene), 0.0);
        assert_eq!(emitter_cutoff_opacity(false, scene), 1.0);
    }
}
