//! A level's files by their names.

/// The detail level a terrain tile's own room file is of; its far detail, drawn in its tile's stead from a distance, is
/// 1.
const NEAR_DETAIL: &str = "0";

/// Whether a resource of the install is a room of the level (`level` in lower case): `<level>.rml` or
/// `<level>_<room>.rml`, without a terrain tile's far detail (`<level>_<x>_<y>_1.rml`: three numbers, the last not 0).
pub fn is_room_file(level: &str, name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".rml") else {
        return false;
    };
    if stem == level {
        return true;
    }
    let Some(rest) = stem.strip_prefix(level).and_then(|r| r.strip_prefix('_')) else {
        return false;
    };
    let parts: Vec<&str> = rest.split('_').collect();
    let tile = parts.len() == 3 && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()));
    !tile || parts[2] == NEAR_DETAIL
}

/// `EC::CExteriorChunk::LoadRml` (0x005CEA80): the records of a room file's model list (EnvRoomModelList, 3050) that
/// get a model object placed, each with the object made for it, in the list's order. A record whose model name is
/// empty asks for no object (`EC::ModelPlacement::CreateObject` 0x005CC5D0, the length test at 0x005CC5D7), and one
/// whose object `create` cannot make is skipped (0x005CECD2); the loop goes on to the next either way. A file with
/// no list is no records (0x005CEC3B). Not ported: the loop's second list, EnvScatterInstanceList (3365, read by
/// `World::ReadScatterObject` 0x00A288E0), empty in all 3,526 shipped .rml (dev/exe_ledger.csv, 0x00A288E0).
pub fn load_rml<R, O>(
    models: Vec<R>,
    name: impl Fn(&R) -> &str,
    mut create: impl FnMut(&R) -> Option<O>,
) -> Vec<(R, O)> {
    models
        .into_iter()
        .filter_map(|record| {
            if name(&record).is_empty() {
                return None;
            }
            let object = create(&record)?;
            Some((record, object))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{is_room_file, load_rml};

    /// LoadRml (0x005CEA80) visits named models in file order, skips failed creations and continues.
    /// CreateObject (0x005CC5D0) skips empty names before attempting to create a model.
    #[test]
    fn load_rml_places_only_created_models_in_list_order() {
        let cases: [(&[&str], &[&str], &[(&str, usize)]); 3] = [
            (
                &["fxe_candle", "prp_table", "plc_statue"],
                &["fxe_candle", "prp_table", "plc_statue"],
                &[("fxe_candle", 1), ("prp_table", 2), ("plc_statue", 3)],
            ),
            (
                &["", "missing", "prp_table"],
                &["missing", "prp_table"],
                &[("prp_table", 2)],
            ),
            (&[], &[], &[]),
        ];
        for (records, requests, placed) in cases {
            let mut asked = Vec::new();
            let made = load_rml(
                records.to_vec(),
                |r| *r,
                |r| {
                    asked.push(*r);
                    (*r != "missing").then_some(asked.len())
                },
            );
            assert_eq!(asked, requests, "{records:?}");
            assert_eq!(made, placed, "{records:?}");
        }
    }

    /// The host level loader filters the install’s RML resources before placing room models.
    #[test]
    fn a_levels_rooms_are_its_own_file_and_its_rooms_without_a_tiles_far_detail() {
        assert!(is_room_file("cir220d", "cir220d.rml"));
        assert!(is_room_file("cir220d", "cir220d_ri_0.rml"));
        assert!(is_room_file("ost100d", "ost100d_3_4_0.rml"), "a terrain tile");
        assert!(!is_room_file("ost100d", "ost100d_3_4_1.rml"), "its far detail");
        assert!(
            !is_room_file("cir220d", "cir220dx.rml"),
            "another level whose name begins the same"
        );
        assert!(!is_room_file("cir220d", "cir220d_ri_0.msh"));
        assert!(!is_room_file("cir220d", "cir210d_ri_0.rml"));
    }
}
