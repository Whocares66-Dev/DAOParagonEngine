//! Core's record walkers answered from the install's files: a template's fields by name over paragon-formats' GFF3
//! reader, an area's instance by name over DAOLib's typed view of it, a save's struct by number over paragon-formats'
//! GFF4 reader, and a save's struct written through DAOLib's GFF4 editor
//! ([`paragon_core::world::state::record::Source`] and [`Sink`]). Each reads or sets what the file has at a label and
//! knows nothing of what the field is for; a record's declaration or a class's handle says which label a field is and
//! at what width. A save's placeable structs are kept with their records by the save's read (paragon-data's
//! [`crate::savegame`]), read for the load ([`with_saved_struct`]) and written again by the placeable's class over
//! DAOLib's typed writer ([`write_placeables`]); a save's creatures' looping animations, which the typed writer does
//! not carry, are written over its ([`write_looping_animations`]).

use paragon_assets::{Gff4Editor, Gff4Node};
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::state::object::TlkString;
use paragon_core::world::state::record::{Label, Sink, Source, Value, Width};
use paragon_formats::{gff3, gff4};

/// A template's fields by name (`.utp`, `.utc`, ...), as `CResGFF::ReadField*` reads them: its top struct.
pub struct TemplateFields<'a>(pub gff3::Struct<'a>);

impl Source for TemplateFields<'_> {
    fn get(&self, label: Label, width: Width) -> Option<Value> {
        let Label::Name(name) = label else {
            return None;
        };
        match width {
            Width::Text => self.0.text(name).map(Value::Text),
            // A LocString's string id; the field is not taken where it names none.
            Width::Tlk => self
                .0
                .loc(name)
                .map(|l| l.strref)
                .filter(|strref| *strref != gff3::NO_STRREF)
                .map(|strref| {
                    Value::Tlk(TlkString {
                        strref: (strref != OBJECT_INVALID).then_some(strref as i32),
                        text: None,
                    })
                }),
            Width::F32 => self
                .0
                .f32(name)
                .or_else(|| self.0.f64(name).map(|v| v as f32))
                .map(Value::Float),
            Width::Vec3 | Width::Quat => None,
            _ => self.0.int(name).map(|v| Value::Int(width.narrow(v))),
        }
    }
}

/// A template's fields by name (`<resref>` with its extension), handed to `read` over the file as paragon-formats' GFF3
/// reader reads it ([`TemplateFields`]): what a class's template read walks (`CCObject::ReadFields` 0x0069AAD0 and the
/// classes' own over it). False, nothing read, where the install has no such file or it is no GFF3 file.
pub fn with_template_fields(install: &paragon_assets::Index, resref: &str, read: &mut dyn FnMut(&dyn Source)) -> bool {
    let Ok(bytes) = install.read(resref) else {
        return false;
    };
    let Ok(file) = gff3::File::parse(&bytes) else {
        return false;
    };
    read(&TemplateFields(file.root()));
    true
}

/// An area's instance of an object (`.are`'s placeable or creature struct) by name, for the fields DAOLib's typed view
/// of it carries ([`paragon_assets::InstanceFields`]): the instance's read (`CCPlaceable::ReadFields` 0x00750370 with
/// flag 2) asks it as it asks a template. A field the view does not carry is none, as one the instance lacks.
pub struct InstanceFields<'a>(pub &'a paragon_assets::InstanceFields);

impl Source for InstanceFields<'_> {
    fn get(&self, label: Label, width: Width) -> Option<Value> {
        let Label::Name(name) = label else {
            return None;
        };
        let f = self.0;
        let int = match name {
            "InteractRadius" => return f.interact_radius.map(Value::Float),
            "TreasureCategory" => f.treasure_category,
            "PickLock" => f.pick_lock,
            "TrapDetection" => f.trap_detection,
            "TrapDisarm" => f.trap_disarm,
            "IsSelectable" => f.is_selectable.map(i32::from),
            "Trackable" => f.trackable,
            "TeamId" => f.team,
            "Rank" => f.rank,
            "Useable" => f.useable.map(i32::from),
            _ => None,
        };
        int.map(|v| Value::Int(width.narrow(i64::from(v))))
    }
}

/// A save's struct by number (a PLC1, a CRE1, ...), as `Gff4::BlockRef::Get*` reads it.
pub struct SaveFields<'a>(pub gff4::Struct<'a>);

impl Source for SaveFields<'_> {
    fn get(&self, label: Label, width: Width) -> Option<Value> {
        let Label::Number(number) = label else {
            return None;
        };
        if !self.0.has(number) {
            return None;
        }
        match width {
            Width::Text => self.0.string(number).map(Value::Text),
            Width::Tlk => {
                let strref = self.0.tlk(number)?.strref;
                Some(Value::Tlk(TlkString {
                    strref: (strref != OBJECT_INVALID).then_some(strref as i32),
                    text: self.0.tlk_text(number).filter(|t| !t.is_empty()),
                }))
            }
            Width::F32 => self.0.floats(number).and_then(|f| f.first().copied()).map(Value::Float),
            Width::Vec3 | Width::Quat => {
                let floats = self.0.floats(number)?;
                (Some(floats.len()) == width.floats()).then(|| Value::Floats(floats.to_vec()))
            }
            _ => self.0.int(number).map(|v| Value::Int(width.narrow(v))),
        }
    }
}

/// The struct a placeable's record was read from ([`paragon_assets::save::SavedPlaceable::fields`]), its fields given to
/// `then`: none where the file's bytes do not parse or name no such template (then the record stands for it).
pub fn with_saved_struct<R>(
    saved: &paragon_assets::save::SavedStruct,
    then: impl FnOnce(&SaveFields<'_>) -> R,
) -> Option<R> {
    let file = gff4::File::parse(&saved.file).ok()?;
    let at = file.struct_at(saved.template, saved.offset)?;
    Some(then(&SaveFields(at)))
}

/// A save's struct being written, through the file's editor: a field set where the struct's template has it, at the
/// field's own width in the file.
pub struct SaveStruct<'a, 'e> {
    pub at: Gff4Node<'a>,
    pub editor: &'e mut Gff4Editor<'a>,
}

impl Sink for SaveStruct<'_, '_> {
    fn set(&mut self, label: Label, width: Width, value: &Value) -> bool {
        let Label::Number(number) = label else {
            return false;
        };
        if !self.at.has(number) {
            return false;
        }
        let whole = |v: i32| match width {
            Width::U8 => i64::from(v as u8),
            Width::U16 => i64::from(v as u16),
            Width::U32 => i64::from(v as u32),
            _ => i64::from(v),
        };
        match value {
            Value::Text(t) => self.editor.string(&self.at, number, t),
            Value::Tlk(t) => {
                let strref = t.strref.map_or(OBJECT_INVALID, |s| s as u32);
                self.editor.tlk(&self.at, number, strref, t.text.as_deref())
            }
            Value::Object(o) => self
                .editor
                .number(&self.at, number, i64::from(o.unwrap_or(OBJECT_INVALID))),
            Value::Float(v) => self.editor.floats(&self.at, number, &[*v]),
            Value::Floats(v) => self.editor.floats(&self.at, number, v),
            other => other
                .word()
                .is_some_and(|v| self.editor.number(&self.at, number, whole(v))),
        }
    }
}

/// A save's bytes with each creature's looping animation (SavegameObjectLoopingAnimation 16256) written over what
/// DAOLib's typed writer wrote, which carries no such field: the row the model holds for the creature (Paragon's
/// capture: its body's next row, `CCObject::SaveToStruct` 0x00697EE0 at 0x00697FB2 to 0x00697FF2), into its struct
/// where the struct's template has the field, as the exe's writer asks (`HasField` at 0x00697FB9). The structs are the
/// hero's (16002's 16208), the pool's (16003's 16204) and every area's creatures (16001's 16011), each matched by its
/// ObjectID; a struct the model holds no row for keeps what the file has.
pub fn write_looping_animations(bytes: &[u8], save: &paragon_assets::save::Save) -> Result<Vec<u8>, String> {
    use paragon_core::save::labels;
    let rows: std::collections::HashMap<u32, u32> = std::iter::once(&save.hero)
        .chain(&save.party.pool)
        .chain(save.areas.iter().flat_map(|a| &a.creatures))
        .filter_map(|c| Some((c.id, c.looping_animation?)))
        .collect();
    if rows.is_empty() {
        return Ok(bytes.to_vec());
    }
    let file = paragon_assets::Gff4::parse(bytes).map_err(|e| e.to_string())?;
    let root = file.root().ok_or("the save has no top struct")?;
    let mut editor = file.editor().map_err(|e| e.to_string())?;
    let hero = root
        .child(labels::PLAYERCHAR)
        .and_then(|p| p.child(labels::PLAYER_CHAR_CHAR));
    let pool = root
        .child(labels::PARTY_LIST)
        .map_or_default(|p| p.list(labels::PARTY_POOL_MEMBERS));
    let areas = root
        .list(labels::AREA_LIST)
        .into_iter()
        .flat_map(|a| a.list(labels::AREA_CREATURES));
    for at in hero.into_iter().chain(pool).chain(areas) {
        let Some(row) = at.int(labels::OBJECT_ID).and_then(|id| rows.get(&(id as u32))) else {
            continue;
        };
        if at.has(labels::OBJECT_LOOPING_ANIMATION) {
            editor.number(&at, labels::OBJECT_LOOPING_ANIMATION, i64::from(*row));
        }
    }
    Ok(editor.bytes())
}

/// A save's bytes with each placeable struct of every area written again by the placeable's class from the world
/// ([`paragon_core::world::objects::placeable::saved::save_to_struct`]), over what DAOLib's typed writer wrote: a
/// struct whose ObjectID is a placeable of the world made from the struct's template. Its lists (items, effects,
/// variables, commands) are the typed writer's, in the same struct, but for the item list's MaxItems, which the
/// location writes after the list from what it holds ([`ListsOfTheTypedWriter`]). Each other struct is left as it is.
pub fn write_placeables(bytes: &[u8], world: &paragon_core::world::World) -> Result<Vec<u8>, String> {
    use paragon_core::save::labels;
    use paragon_core::world::state::object::ObjectType;
    let file = paragon_assets::Gff4::parse(bytes).map_err(|e| e.to_string())?;
    let root = file.root().ok_or("the save has no top struct")?;
    let mut editor = file.editor().map_err(|e| e.to_string())?;
    for area in root.list(labels::AREA_LIST) {
        for at in area.list(labels::AREA_PLACEABLES) {
            let Some(id) = at.int(labels::OBJECT_ID).map(|v| v as u32) else {
                continue;
            };
            let template = at.string(labels::TEMPLATE_RES_REF).unwrap_or_default();
            if !world
                .get(id)
                .is_some_and(|o| o.kind == ObjectType::Placeable && o.resref.eq_ignore_ascii_case(&template))
            {
                continue;
            }
            paragon_core::world::objects::placeable::saved::save_to_struct(
                world,
                id,
                &mut SaveStruct {
                    at,
                    editor: &mut editor,
                },
                &mut ListsOfTheTypedWriter,
            );
        }
    }
    Ok(editor.bytes())
}

/// The lists of a struct DAOLib's typed writer wrote: each is in the struct already, and the item list's MaxItems is
/// set again from the world, since the typed writer writes it only into a struct it makes
/// (`ListItemLocation::SaveItemList` 0x007CA810 sets it on every save, [`paragon_core::world::World::save_max_slots`]).
struct ListsOfTheTypedWriter;

impl paragon_core::world::state::object::saved::SaveLists for ListsOfTheTypedWriter {
    fn effects(&mut self, _: &paragon_core::world::World, _: u32, _: &mut dyn Sink) {}
    fn variables(&mut self, _: &paragon_core::world::World, _: u32, _: &mut dyn Sink) {}
    fn commands(&mut self, _: &paragon_core::world::World, _: u32, _: &mut dyn Sink) {}
    fn items(&mut self, world: &paragon_core::world::World, id: u32, s: &mut dyn Sink) {
        world.save_max_slots(id, s); // 0x007CA840, after the list
    }
}
