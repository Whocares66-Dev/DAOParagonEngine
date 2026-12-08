//! paragon-formats' template views over the install: every creature, item, placeable, store and trigger template read
//! by `paragon_formats::template`, and what a few are known to hold checked. Skipped where there is no install
//! (PARAGON_GAME names another).
//!
//! DAOLib's typed views were their oracle until the templates' switch (#565), which found the two equal over every
//! template of the install, but where the exe reads a variable's Value otherwise than DAOLib (a String alone for a
//! string or resource, a Float alone for a float, `ScriptVariableTable::ReadFromGff3` 0x00704240); what that comparison
//! stated of the format is the reader's own tests now (`paragon_formats::template`).

use std::collections::BTreeSet;
use std::path::PathBuf;

use paragon_assets::Index;
use paragon_formats::gff3::NO_STRREF;
use paragon_formats::template::{Kind, Template};

fn install() -> Option<Index> {
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        PathBuf::from,
    );
    if !game.join("bin_ship").exists() {
        return None;
    }
    let cache = std::env::temp_dir().join("paragon-index");
    Some(Index::build(&game, None, Some(&cache)).expect("index"))
}

fn names(index: &Index, extension: &str) -> BTreeSet<String> {
    index
        .names()
        .filter(|n| {
            n.rsplit_once('.')
                .is_some_and(|(_, e)| e.eq_ignore_ascii_case(extension))
        })
        .collect()
}

/// Every template of the install shall read as a GFF3 of its kind's type, its kind's view reading its VarTable.
#[test]
fn the_installs_templates_read() {
    let Some(index) = install() else { return };
    let (mut files, mut variables) = (0usize, 0usize);
    let mut wrong = Vec::new();
    for kind in [Kind::Creature, Kind::Item, Kind::Placeable, Kind::Store, Kind::Trigger] {
        for name in names(&index, kind.extension()) {
            let Ok(bytes) = index.read(&name) else { continue };
            files += 1;
            let t = match Template::parse(&bytes) {
                Ok(t) => t,
                Err(e) => {
                    wrong.push(format!("{name}: {e}"));
                    continue;
                }
            };
            if t.kind() != Some(kind) {
                wrong.push(format!("{name}: of the type {:?}", t.file().file_type()));
            }
            variables += match kind {
                Kind::Creature => t.creature().var_table().len(),
                Kind::Item => t.item().var_table().len(),
                Kind::Placeable => t.placeable().var_table().len(),
                Kind::Store => t.store().var_table().len(),
                Kind::Trigger => t.trigger().var_table().len(),
            };
        }
    }
    println!("{files} templates read, {variables} variables");
    assert!(
        wrong.is_empty(),
        "{} of {} templates are refused or of another type, the first: {:#?}",
        wrong.len(),
        files,
        &wrong[..wrong.len().min(10)]
    );
    assert!(files > 0, "the install has templates");
}

/// #52: CharType, which IsHero reads (DAOLib dev/script_commands/players.md): aluviandarkstar.utc has it, 1;
/// default_player.utc, the hero's template, has none (its 1 is set in code, 0x0069D910).
#[test]
fn char_type_is_in_one_template() {
    let Some(index) = install() else { return };
    let char_type = |name: &str| {
        let bytes = index.read(name).expect(name);
        Template::parse(&bytes).expect(name).creature().char_type()
    };
    assert_eq!(char_type("aluviandarkstar.utc"), Some(1));
    assert_eq!(char_type("default_player.utc"), None);
}

/// Alistair's template: its tag, a name by string id, variables, a template for every item it wears, and an
/// appearance.
#[test]
fn alistairs_template_has_its_known_values() {
    let Some(index) = install() else { return };
    let bytes = index.read("gen00fl_alistair.utc").expect("utc");
    let t = Template::parse(&bytes).expect("a template");
    let alistair = t.creature();
    assert_eq!(alistair.tag().as_deref(), Some("gen00fl_alistair"));
    assert!(alistair.loc_name().is_some_and(|l| l.strref != NO_STRREF));
    assert!(!alistair.var_table().is_empty());
    assert!(
        alistair
            .equip_item_list()
            .iter()
            .all(|e| e.template_res_ref().is_some())
    );
    assert!(alistair.appearance_data().and_then(|l| l.appearance_type()).is_some());
}
