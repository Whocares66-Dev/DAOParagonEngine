//! The character creator's pre-release characters, from the player's SEEDEDCHARACTERS directory.

use paragon_core::game_modes::chargen::gui_paperdoll::{self, CharFields};
use paragon_core::gui::tree::{Tree, lists::List};
use paragon_formats::gff4;
use std::path::Path;

/// ReadCharFile (0x007BA7F0) reads the appearance. LoadHeadFromCharFile (0x007B4210)
/// reads the preset name from the root, beside the embedded head.
pub fn read(bytes: &[u8], filename: &str) -> Option<(CharFields, String)> {
    let file = gff4::File::parse(bytes).ok()?;
    if file.version() != gff4::Version::V40 {
        return None;
    }
    let root = file.root()?;
    let preset = root.string(0x3D0FD).unwrap_or_default();
    let mut fields = CharFields {
        filename: filename.to_owned(),
        ..Default::default()
    };
    if let Some(appearance) = root.child(0x3D0F5) {
        fields.gender = appearance.u8(0x3D0F6).unwrap_or_default();
        fields.race = appearance.int(0x3D0F7).unwrap_or_default() as u32;
        fields.class = appearance.int(0x3D0F8).unwrap_or_default() as u32;
        fields.background = appearance.int(0x3D0F9).unwrap_or_default() as u32;
        fields.name = appearance.string(0x3D0FC).unwrap_or_default();
        fields.attributes = appearance
            .structs(0x3D0FA)
            .iter()
            .map(|s| (s.u32(0x3D0FE).unwrap_or_default(), s.i32(0x3D0FF).unwrap_or_default()))
            .collect();
        fields.abilities = appearance.numbers(0x3D0FB);
        fields.portrait = appearance.float_list(0x3D100);
    }
    Some((fields, preset))
}

pub fn bytes(folder: Option<&Path>, name: &str) -> Option<Vec<u8>> {
    if !paragon_assets::save::is_single_normal_component(name) {
        return None;
    }
    std::fs::read(folder?.join(name)).ok()
}

/// LoadSeededCharacters calls FindFiles with sorting enabled (0x004C97C0, 0x004C8E30).
pub fn load(tree: &mut Tree, folder: Option<&Path>) {
    let active = tree.front_end == 1;
    let mut files = Vec::new();
    if active && let Some(entries) = folder.and_then(|p| std::fs::read_dir(p).ok()) {
        let extension = &gui_paperdoll::SEEDED_CHARACTERS_PATTERN[2..];
        for entry in entries.flatten() {
            if entry
                .path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case(extension))
                && let Ok(name) = entry.file_name().into_string()
            {
                files.push(name);
            }
        }
        files.sort_by_cached_key(|name| name.to_lowercase());
    }
    gui_paperdoll::handle_message_load_seeded_characters(&mut tree.paperdoll.seeded, active, &files, |name| {
        read(&bytes(folder, name)?, name).map(|(fields, _)| fields)
    });
    tree.lists.notify(List::SeededCharacters);
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec as F, Writer};

    #[test]
    fn seeded_character_list_exposes_the_saved_name_attributes_abilities_and_head_immediately() {
        let mut w = Writer::new("CHAR", "V0.1");
        let head = w.add_template("MOP ", &[F::typed(23000, Type::String, LIST)]);
        let points = w.add_template("ABLT", &[F::scalar(0x3D0FE, Type::U32), F::scalar(0x3D0FF, Type::S32)]);
        let look = w.add_template(
            "APPR",
            &[
                F::scalar(0x3D0F6, Type::U8),
                F::scalar(0x3D0F7, Type::S32),
                F::scalar(0x3D0F8, Type::S32),
                F::scalar(0x3D0F9, Type::S32),
                F::of_struct(0x3D0FA, points, LIST),
                F::typed(0x3D0FB, Type::S32, LIST),
                F::scalar(0x3D0FC, Type::String),
                F::typed(0x3D100, Type::F32, LIST),
            ],
        );
        let top = w.root(
            "TOP ",
            &[
                F::of_struct(0x3D0F4, head, 0),
                F::of_struct(0x3D0F5, look, 0),
                F::scalar(0x3D0FD, Type::String),
            ],
        );
        let app = w.child(top, 0x3D0F5);
        w.u8(app, 0x3D0F6, 2);
        w.i32(app, 0x3D0F7, 3);
        w.i32(app, 0x3D0F8, 1);
        w.i32(app, 0x3D0F9, 4);
        let row = w.structs(app, 0x3D0FA, 1)[0];
        w.u32(row, 0x3D0FE, 6);
        w.i32(row, 0x3D0FF, -2);
        w.numbers(app, 0x3D0FB, &[42, 42, 116]);
        w.string(app, 0x3D0FC, "Élise");
        w.floats(app, 0x3D100, &[-4.0, 23.0, 0.6, 0.01, 0.04, 3.0, 0.2]);
        w.strings(w.child(top, 0x3D0F4), 23000, &["face"]);
        w.string(top, 0x3D0FD, "hf_cps_p01.mop");
        let file = w.save();
        let (fields, preset) = read(&file, "alpha.CHR").unwrap();
        assert_eq!(
            (fields.gender, fields.race, fields.class, fields.background),
            (2, 3, 1, 4)
        );
        assert_eq!(preset, "hf_cps_p01.mop");
        let dir = std::env::temp_dir().join(format!("paragon-seeded-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Zed.chr"), b"bad file").unwrap();
        std::fs::write(dir.join("other.mop"), &file).unwrap();
        std::fs::write(dir.join("alpha.CHR"), &file).unwrap();
        let index = paragon_assets::Index::build(&dir, None, None).unwrap();
        let head = paragon_assets::HeadPreset::parse(&file)
            .unwrap()
            .compose(&index)
            .unwrap();
        assert_eq!(head.parts[0], "face");
        let mut tree = Tree {
            front_end: 1,
            ..Default::default()
        };
        let before = tree.lists.notices(List::SeededCharacters);
        load(&mut tree, Some(&dir));
        assert_ne!(before, tree.lists.notices(List::SeededCharacters));
        let path = "Paperdoll.SeededCharacters";
        assert_eq!(tree.count(path), 2);
        let first = |tail| tree.get(&format!("{path}.0.{tail}")).unwrap();
        assert_eq!(first("Name"), "Élise");
        assert_eq!(first("Filename"), "alpha.CHR");
        assert_eq!(first("AttributeIDs.0"), "6");
        assert_eq!(first("AttributePoints.0"), "-2");
        assert_eq!(tree.count(&format!("{path}.0.Abilities")), 2);
        assert_eq!(first("Abilities.1"), "116");
        assert_eq!(tree.paperdoll.seeded[0].seeded_portrait().unwrap().expression, 0.2);
        assert_eq!(tree.paperdoll.seeded[1], Default::default());
        tree.front_end = 0;
        load(&mut tree, Some(&dir));
        assert_eq!(tree.count(path), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
