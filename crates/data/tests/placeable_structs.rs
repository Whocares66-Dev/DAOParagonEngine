//! Every placeable struct (PLC1) of a save of the original read back by the placeable's class and written again, compared
//! label by label with the save's (family 5's contract for `CCPlaceable` and `CCObject`). Each struct goes through the
//! object's load as the area's load runs it: the object made under the struct's ObjectID from its TemplateResRef, its
//! template read by its class (`CCPlaceable::ReadFields` 0x00750370 over the `.utp`), then `CCPlaceable::LoadFromStruct`
//! (0x0074FE30) over the struct, in a world with nothing else; then `CCPlaceable::SaveToStruct` (0x0074D600) into a fresh
//! struct of the struct's template. The source and the sink note every label asked and set, so a label neither reaches
//! fails by name; the lists (items, effects, variables, commands), which stay on DAOLib's typed path in the pilot, are
//! noted as reached where the class hands them to their own loads and writes.
//!
//! PARAGON_TEST_SAVE names the save (`<character>/<slot>`, found as the game finds them: PARAGON_DOCUMENTS), PARAGON_GAME the
//! install; skipped where either is missing.

use daolib_sys::{Gff4, Gff4Node, Index};
use paragon_core::save::labels;
use paragon_core::scripting::commands::Functions;
use paragon_core::world::World;
use paragon_core::world::game::Data;
use paragon_core::world::objects::placeable::saved::{SAVE, load_from_struct, read_fields, save_to_struct};
use paragon_core::world::state::object::ObjectType;
use paragon_core::world::state::object::saved::{LoadLists, OBJECT_ID, SaveLists, TEMPLATE_RES_REF};
use paragon_core::world::state::record::{Label, Sink, Source, Value, Width};
use paragon_data::fields::SaveFields;
use paragon_data::install_data::InstallData;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// A save's struct read through paragon-data's source, each label asked noted.
struct Asked<'a> {
    fields: SaveFields<'a>,
    asked: RefCell<BTreeSet<u32>>,
}

impl Source for Asked<'_> {
    fn get(&self, label: Label, width: Width) -> Option<Value> {
        if let Label::Number(n) = label {
            self.asked.borrow_mut().insert(n);
        }
        self.fields.get(label, width)
    }
}

/// A fresh struct of a template: the labels the template has, each one set noted with its width and value.
struct Fresh {
    labels: BTreeSet<u32>,
    set: BTreeMap<u32, (Width, Value)>,
}

impl Sink for Fresh {
    fn set(&mut self, label: Label, width: Width, value: &Value) -> bool {
        let Label::Number(n) = label else { return false };
        if !self.labels.contains(&n) {
            return false;
        }
        self.set.insert(n, (width, value.clone()));
        true
    }
}

/// The lists' labels the class reached on its load and on its write, each where it hands the list to its own load or
/// write.
#[derive(Default)]
struct Lists {
    loaded: BTreeSet<u32>,
    saved: BTreeSet<u32>,
}

const EFFECTS: &[u32] = &[labels::EFFECT_LIST];
const VARIABLES: &[u32] = &[labels::SCRIPT_VAR_TABLE];
const COMMANDS: &[u32] = &[labels::COMMAND_LIST, labels::CURRENT_ACTION_QUEUE];
const ITEMS: &[u32] = &[labels::ITEMS, labels::MAX_ITEMS];

impl LoadLists for Lists {
    fn effects(&mut self, _: &mut Functions<'_>, _: u32) {
        self.loaded.extend(EFFECTS);
    }
    fn variables(&mut self, _: &mut Functions<'_>, _: u32) {
        self.loaded.extend(VARIABLES);
    }
    fn commands(&mut self, _: &mut Functions<'_>, _: u32) {
        self.loaded.extend(COMMANDS);
    }
    fn items(&mut self, _: &mut Functions<'_>, _: u32) {
        self.loaded.extend(ITEMS);
    }
}

impl SaveLists for Lists {
    fn effects(&mut self, _: &World, _: u32, _: &mut dyn Sink) {
        self.saved.extend(EFFECTS);
    }
    fn variables(&mut self, _: &World, _: u32, _: &mut dyn Sink) {
        self.saved.extend(VARIABLES);
    }
    fn commands(&mut self, _: &World, _: u32, _: &mut dyn Sink) {
        self.saved.extend(COMMANDS);
    }
    fn items(&mut self, _: &World, _: u32, _: &mut dyn Sink) {
        self.saved.extend(ITEMS);
    }
}

/// Whether a value set equals the save's at the width it was set: whole numbers by their bits at the width (a flag as 1 or
/// 0, an object as its id or OBJECT_INVALID), floats by their bits, a text and a talk-table string as they are.
fn same(saved: Option<&Value>, set: &Value, width: Width) -> bool {
    let Some(saved) = saved else { return false };
    match (saved, set) {
        (Value::Float(a), Value::Float(b)) => a.to_bits() == b.to_bits(),
        (Value::Floats(a), Value::Floats(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
        }
        (Value::Text(a), Value::Text(b)) => a == b,
        (Value::Tlk(a), Value::Tlk(b)) => a == b,
        (a, b) => match (a.as_int(), b.as_int()) {
            (Some(a), Some(b)) => width.narrow(i64::from(a)) == width.narrow(i64::from(b)),
            _ => false,
        },
    }
}

fn install() -> Option<Index> {
    let game = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
    if !game.join("bin_ship").exists() {
        return None;
    }
    Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).ok()
}

/// What the walk found of one label, over every struct.
#[derive(Default)]
struct Tally {
    differ: usize,
    unreached: usize,
    example: String,
}

/// When an original's placeable struct is loaded over the object its template made and saved into a fresh struct with
/// nothing run between, the placeable's class shall reach every label of the struct's template and write each with the
/// value the save holds. [CCPlaceable::LoadFromStruct 0x0074FE30, CCObject::LoadFromStruct 0x00698ED0,
/// CCPlaceable::SaveToStruct 0x0074D600, CCObject::SaveToStruct 0x00697EE0, CGameObject::SaveToStruct 0x00A582C0]
#[test]
fn every_placeable_struct_is_written_as_it_was_read() {
    let Some(name) = std::env::var("PARAGON_TEST_SAVE").ok() else {
        return;
    };
    let (Some(index), Some(path)) = (install(), daolib_sys::save::find_save(&name)) else {
        return;
    };
    let bytes = std::fs::read(&path).expect("the save");
    let file = Gff4::parse(&bytes).expect("a GFF4 file");
    let data = InstallData::new(&index, None);
    let mut tally: BTreeMap<u32, Tally> = BTreeMap::new();
    let mut structs = 0;
    let areas: Vec<Gff4Node<'_>> = file.root().expect("the top struct").list(labels::AREA_LIST);
    for area in areas {
        for at in area.list(labels::AREA_PLACEABLES) {
            assert_eq!(at.label(), SAVE);
            structs += 1;
            let source = Asked {
                fields: SaveFields(at),
                asked: RefCell::default(),
            };
            // The area's load: the object made under the struct's id from its template (`CCArea::ReadFromSave` 0x006882C0).
            let id = OBJECT_ID
                .read_save(&source)
                .and_then(|v| v.as_int())
                .expect("an ObjectID") as u32;
            let template = TEMPLATE_RES_REF
                .read_save(&source)
                .and_then(|v| v.as_text().map(str::to_owned))
                .unwrap_or_default();
            let mut world = World::default();
            let p = world.add_as(
                Some(id),
                ObjectType::Placeable,
                "",
                &template,
                0,
                paragon_core::math::Vec3::ZERO,
            );
            assert_eq!(p, id);
            let mut lists = Lists::default();
            {
                let mut f = paragon_core::scripting::delivery::functions(&mut world);
                f.game.tables = Some(&data);
                data.with_template_fields(&format!("{template}.utp"), &mut |s| read_fields(&mut f, p, s));
                load_from_struct(&mut f, p, &source, &mut lists);
            }
            let fields = at.fields();
            let mut fresh = Fresh {
                labels: fields.iter().map(|f| f.label).collect(),
                set: BTreeMap::new(),
            };
            save_to_struct(&world, p, &mut fresh, &mut lists);
            let asked = source.asked.into_inner();
            for field in fields {
                let label = field.label;
                let t = tally.entry(label).or_default();
                if lists.loaded.contains(&label) || lists.saved.contains(&label) {
                    if !(lists.loaded.contains(&label) && lists.saved.contains(&label)) {
                        t.unreached += 1;
                    }
                    continue;
                }
                let Some((width, value)) = fresh.set.get(&label).filter(|_| asked.contains(&label)) else {
                    t.unreached += 1;
                    if t.example.is_empty() {
                        t.example = format!(
                            "{template} #{id}: asked {}, set {}",
                            asked.contains(&label),
                            fresh.set.contains_key(&label)
                        );
                    }
                    continue;
                };
                let saved = SaveFields(at).get(Label::Number(label), *width);
                if !same(saved.as_ref(), value, *width) {
                    t.differ += 1;
                    if t.example.is_empty() {
                        t.example = format!("{template} #{id}: {saved:?} -> {value:?}");
                    }
                }
            }
        }
    }
    eprintln!("{name}: {structs} {SAVE} structs");
    let mut wrong = Vec::new();
    for (label, t) in &tally {
        let list = if [EFFECTS, VARIABLES, COMMANDS, ITEMS].concat().contains(label) {
            " (a list's: DAOLib's typed path)"
        } else {
            ""
        };
        eprintln!(
            "  {label:>6}{list}: {} differ, {} unreached  {}",
            t.differ, t.unreached, t.example
        );
        if t.differ + t.unreached > 0 {
            wrong.push(*label);
        }
    }
    assert!(structs > 0, "the save has no placeables");
    assert!(wrong.is_empty(), "labels not written as read: {wrong:?}");
}
