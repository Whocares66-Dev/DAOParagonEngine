//! Core's record walkers answered from the install's files: a template's fields by name over paragon-formats' GFF3
//! reader, an area's instance by name over DAOLib's typed view of it, a save's struct by number over its GFF4 reader, and a save's
//! struct written through its GFF4 editor ([`paragon_core::world::state::record::Source`] and [`Sink`]). Each reads or sets
//! what the file has at a label and knows nothing of what the field is for; a record's declaration or a class's handle says
//! which label a field is and at what width. A save's placeable structs are kept with their records for the load
//! ([`keep_placeable_structs`]) and written again by the placeable's class over DAOLib's typed writer
//! ([`write_placeables`]); a save's creatures are given the fields their typed records lack ([`keep_creature_fields`],
//! [`keep_party_fields`]), and those fields written again over the typed writer's ([`write_looping_animations`]).

use daolib_sys::{Gff4Editor, Gff4Node};
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::state::object::TlkString;
use paragon_core::world::state::record::{Label, Sink, Source, Value, Width};
use paragon_formats::gff3;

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

/// An area's instance of an object (`.are`'s placeable or creature struct) by name, for the fields DAOLib's typed view of
/// it carries ([`daolib_sys::InstanceFields`]): the instance's read (`CCPlaceable::ReadFields` 0x00750370 with flag 2) asks
/// it as it asks a template. A field the view does not carry is none, as one the instance lacks.
pub struct InstanceFields<'a>(pub &'a daolib_sys::InstanceFields);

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
pub struct SaveFields<'a>(pub Gff4Node<'a>);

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
                let strref = self.0.strref(number)?;
                Some(Value::Tlk(TlkString {
                    strref: (strref != OBJECT_INVALID).then_some(strref as i32),
                    text: self.0.tlk_text(number).filter(|t| !t.is_empty()),
                }))
            }
            Width::F32 => self.0.float(number).map(Value::Float),
            Width::Vec3 | Width::Quat => {
                let floats = self.0.floats(number);
                (Some(floats.len()) == width.floats()).then_some(Value::Floats(floats))
            }
            _ => self.0.int(number).map(|v| Value::Int(width.narrow(v))),
        }
    }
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

/// Each placeable struct of the save's area kept with its record, matched by its ObjectID: the struct the placeable's load
/// reads its fields from ([`paragon_core::world::objects::placeable::saved::load_from_struct`]). The area is the save's
/// ARE1 of the same tag (its list 16010); a record no struct matches keeps none.
pub fn keep_placeable_structs(file: &std::sync::Arc<daolib_sys::Gff4>, area: &mut daolib_sys::save::SavedArea) {
    let Some(node) = saved_area(file, &area.tag) else {
        return;
    };
    let by_id = by_object_id(&node, paragon_core::save::labels::AREA_PLACEABLES);
    for p in &mut area.placeables {
        p.fields = by_id.get(&p.id).and_then(|n| n.owned(file));
    }
}

/// Each creature of the save's area given what its struct holds that DAOLib's typed record does not carry, matched by
/// its ObjectID in the area's list (16011): its looping animation (SavegameObjectLoopingAnimation 16256, which
/// `CCObject::LoadFromStruct` 0x00698ED0 reads as a dword where the struct has it, 0x00698F90 to 0x00698FC6). A record
/// no struct matches, or whose struct has no such field, keeps none.
pub fn keep_creature_fields(file: &std::sync::Arc<daolib_sys::Gff4>, area: &mut daolib_sys::save::SavedArea) {
    use paragon_core::save::labels;
    let Some(node) = saved_area(file, &area.tag) else {
        return;
    };
    let by_id = by_object_id(&node, labels::AREA_CREATURES);
    for c in &mut area.creatures {
        c.looping_animation = looping_animation(by_id.get(&c.id));
    }
}

/// The hero and each member of the party's pool given what their structs hold that DAOLib's typed records do not carry:
/// their looping animation, which their loads read as an area creature's is read (`CCObject::LoadFromStruct`
/// 0x00698ED0, reached through `CCCreature::Load` 0x006ABDC0 after the template: the hero's from
/// `CCPlayer::LoadFromSavegame` 0x0069DBB0 by `CreateHero` 0x0069D910, each pool member's from `CCParty::Load`
/// 0x00637D50). The hero's struct is the player's (16002) CRP1 (16208), the pool's the party's (16003) CRL1s (16204),
/// each member matched by its ObjectID; a record no struct matches, or whose struct has no such field, keeps none.
pub fn keep_party_fields(file: &daolib_sys::Gff4, save: &mut daolib_sys::save::Save) {
    use paragon_core::save::labels;
    let Some(root) = file.root() else {
        return;
    };
    let hero = root
        .child(labels::PLAYERCHAR)
        .and_then(|p| p.child(labels::PLAYER_CHAR_CHAR));
    save.hero.looping_animation = looping_animation(hero.as_ref());
    let Some(party) = root.child(labels::PARTY_LIST) else {
        return;
    };
    let by_id = by_object_id(&party, labels::PARTY_POOL_MEMBERS);
    for c in &mut save.party.pool {
        c.looping_animation = looping_animation(by_id.get(&c.id));
    }
}

/// A creature struct's SavegameObjectLoopingAnimation (16256), read as `CCObject::LoadFromStruct` (0x00698ED0) reads
/// it: a raw dword where the struct's template has the field (`HasField` at 0x00698F90, `GetRawDword` at 0x00698FC6).
fn looping_animation(creature: Option<&Gff4Node<'_>>) -> Option<u32> {
    creature
        .and_then(|n| n.int(paragon_core::save::labels::OBJECT_LOOPING_ANIMATION))
        .map(|row| row as u32)
}

/// A save's bytes with each creature's looping animation (SavegameObjectLoopingAnimation 16256) written over what
/// DAOLib's typed writer wrote, which carries no such field: the row the model holds for the creature (Paragon's
/// capture: its body's next row, `CCObject::SaveToStruct` 0x00697EE0 at 0x00697FB2 to 0x00697FF2), into its struct
/// where the struct's template has the field, as the exe's writer asks (`HasField` at 0x00697FB9). The structs are the
/// hero's (16002's 16208), the pool's (16003's 16204) and every area's creatures (16001's 16011), each matched by its
/// ObjectID; a struct the model holds no row for keeps what the file has.
pub fn write_looping_animations(bytes: &[u8], save: &daolib_sys::save::Save) -> Result<Vec<u8>, String> {
    use paragon_core::save::labels;
    let rows: std::collections::HashMap<u32, u32> = std::iter::once(&save.hero)
        .chain(&save.party.pool)
        .chain(save.areas.iter().flat_map(|a| &a.creatures))
        .filter_map(|c| Some((c.id, c.looping_animation?)))
        .collect();
    if rows.is_empty() {
        return Ok(bytes.to_vec());
    }
    let file = daolib_sys::Gff4::parse(bytes).map_err(|e| e.to_string())?;
    let root = file.root().ok_or("the save has no top struct")?;
    let mut editor = file.editor().map_err(|e| e.to_string())?;
    let hero = root
        .child(labels::PLAYERCHAR)
        .and_then(|p| p.child(labels::PLAYER_CHAR_CHAR));
    let pool = root
        .child(labels::PARTY_LIST)
        .map(|p| p.list(labels::PARTY_POOL_MEMBERS))
        .unwrap_or_default();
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

/// The save's area struct of a tag: an ARE1 of the top struct's list 16001.
fn saved_area<'f>(file: &'f daolib_sys::Gff4, tag: &str) -> Option<Gff4Node<'f>> {
    use paragon_core::save::labels;
    file.root()
        .into_iter()
        .flat_map(|r| r.list(labels::AREA_LIST))
        .find(|a| a.string(labels::TAG).is_some_and(|t| t.eq_ignore_ascii_case(tag)))
}

/// The structs of one of an area's object lists, by their ObjectID.
fn by_object_id<'f>(area: &Gff4Node<'f>, list: u32) -> std::collections::HashMap<u32, Gff4Node<'f>> {
    area.list(list)
        .into_iter()
        .filter_map(|o| Some((o.int(paragon_core::save::labels::OBJECT_ID)? as u32, o)))
        .collect()
}

/// A save's bytes with each placeable struct of every area written again by the placeable's class from the world
/// ([`paragon_core::world::objects::placeable::saved::save_to_struct`]), over what DAOLib's typed writer wrote: a struct whose
/// ObjectID is a placeable of the world made from the struct's template. Its lists (items, effects, variables, commands)
/// are the typed writer's, in the same struct, but for the item list's MaxItems, which the location writes after the list
/// from what it holds ([`ListsOfTheTypedWriter`]). Each other struct is left as it is.
pub fn write_placeables(bytes: &[u8], world: &paragon_core::world::World) -> Result<Vec<u8>, String> {
    use paragon_core::save::labels;
    use paragon_core::world::state::object::ObjectType;
    let file = daolib_sys::Gff4::parse(bytes).map_err(|e| e.to_string())?;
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

/// The lists of a struct DAOLib's typed writer wrote: each is in the struct already, and the item list's MaxItems is set
/// again from the world, since the typed writer writes it only into a struct it makes (`ListItemLocation::SaveItemList`
/// 0x007CA810 sets it on every save, [`paragon_core::world::World::save_max_slots`]).
struct ListsOfTheTypedWriter;

impl paragon_core::world::state::object::saved::SaveLists for ListsOfTheTypedWriter {
    fn effects(&mut self, _: &paragon_core::world::World, _: u32, _: &mut dyn Sink) {}
    fn variables(&mut self, _: &paragon_core::world::World, _: u32, _: &mut dyn Sink) {}
    fn commands(&mut self, _: &paragon_core::world::World, _: u32, _: &mut dyn Sink) {}
    fn items(&mut self, world: &paragon_core::world::World, id: u32, s: &mut dyn Sink) {
        world.save_max_slots(id, s); // 0x007CA840, after the list
    }
}
