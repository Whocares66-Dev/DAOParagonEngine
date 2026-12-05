//! Prints, for an appearance row of apr_base (default 1, the humans), its combat movement tree, the clip each combat movement
//! node names in it (the strafe set `walkf`, `walkfl`, `walkfr`, `walkb`, `walkbl`, `walkbr` and `runf`), and the speeds the
//! controller picks from (`Game_CbtSpeed`, `Game_CbtStrFSpeed`, `Anim_CbtSpeed`, `Anim_CbtStrFSpeed`): `cargo run -p
//! paragon-data --example strafe_nodes [appearance]`. For DAOLib dev/ANIMATION.md, "Movement animation".
use daolib_sys::Index;
use paragon_data::tables::{Cell, Tables};

fn main() {
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        std::path::PathBuf::from,
    );
    let appearance: i32 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(1);
    let index = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).unwrap();
    for column in ["MovementTree", "CombatMoveTree"] {
        match index.table_cell("apr_base.gda", appearance, column) {
            Ok(Cell::Text(t)) => println!("{column} = {t}"),
            other => println!("{column}: {other:?}"),
        }
    }
    let tree = match index.table_cell("apr_base.gda", appearance, "CombatMoveTree") {
        Ok(Cell::Text(t)) => t,
        _ => return,
    };
    for node in [
        "walkf",
        "walkfl",
        "walkfr",
        "walkb",
        "walkbl",
        "walkbr",
        "runf",
        "Transition",
    ] {
        println!("{node:>8}: {:?}", index.tree_node_clip(&tree, node));
    }
    for gender in 0..2 {
        println!(
            "combat row 70, gender {gender}: {:?}",
            index.anim_clip_combat(appearance, gender, 70)
        );
    }
    for column in [
        "Game_WalkSpeed",
        "Game_RunSpeed",
        "Game_CbtSpeed",
        "Game_CbtStrFSpeed",
        "Anim_CbtSpeed",
        "Anim_CbtStrFSpeed",
    ] {
        println!(
            "{column} = {:?}",
            index.table_number("apr_base.gda", appearance, column)
        );
    }
}
