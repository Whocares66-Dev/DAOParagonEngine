//! A level's files by their names.

/// The detail level a terrain tile's own room file is of; its far detail, drawn in its tile's stead from a distance, is 1.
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

#[cfg(test)]
mod tests {
    use super::is_room_file;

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
