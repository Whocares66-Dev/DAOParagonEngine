//! What this crate's tests over the player's install share: the install's index, built once per process.

use paragon_assets::Index;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// The install's index, built once per process; none where the game is not installed (the test then has nothing to read
/// and returns). The install is `paragon_assets::game_install`'s.
pub(crate) fn install() -> Option<Arc<Index>> {
    static INSTALL: OnceLock<Option<Arc<Index>>> = OnceLock::new();
    INSTALL
        .get_or_init(|| {
            let game = game()?;
            let cache = std::env::temp_dir().join("paragon-index");
            Some(Arc::new(Index::build(&game, None, Some(&cache)).expect("index")))
        })
        .clone()
}

pub(crate) fn game() -> Option<PathBuf> {
    let path = paragon_assets::game_install();
    path.join("bin_ship").exists().then_some(path)
}

/// A G2DA with an integer ID and a text column, as in m2da_base and prj_base.
pub(crate) fn gda_rows(column: &str, rows: &[(i32, &str)]) -> Vec<u8> {
    use paragon_formats::gda;
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec as Field, Writer};

    let mut writer = Writer::new("G2DA", "V0.2");
    let col = writer.add_template(
        "colm",
        &[Field::scalar(10001, Type::U32), Field::scalar(10999, Type::U8)],
    );
    let row = writer.add_template(
        "rows",
        &[Field::scalar(10005, Type::S32), Field::scalar(10006, Type::String)],
    );
    let root = writer.root(
        "gtop",
        &[Field::of_struct(10002, col, LIST), Field::of_struct(10003, row, LIST)],
    );
    for (at, (name, kind)) in writer.structs(root, 10002, 2).into_iter().zip([("ID", 1), (column, 0)]) {
        writer.u32(at, 10001, gda::hash(name));
        writer.u8(at, 10999, kind);
    }
    for (at, &(id, text)) in writer.structs(root, 10003, rows.len()).into_iter().zip(rows) {
        writer.i32(at, 10005, id);
        writer.string(at, 10006, text);
    }
    writer.save()
}
