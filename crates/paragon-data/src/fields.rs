//! Core's record walkers answered from the install's files: a template's fields by name over paragon-formats' GFF3
//! reader, an area's instance by name over DAOLib's typed view of it, and a save's struct by number over
//! paragon-formats' GFF4 reader ([`paragon_core::world::state::record::Source`]). Each reads what the file has at a
//! label and knows nothing of what the field is for; a record's declaration or a class's handle says which label a
//! field is and at what width. A save's placeable structs are kept with their records and shared GFF4 schema by the
//! save's read (paragon-data's [`crate::savegame`]) and read in O(1) for the load ([`with_saved_struct`]).

use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::state::object::TlkString;
use paragon_core::world::state::record::{Label, Source, Value, Width};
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
    let bytes = if resref.len() >= 4 && resref[resref.len() - 4..].eq_ignore_ascii_case(".uti") {
        install.read_with_campaign_fallback(resref)
    } else {
        install.read(resref)
    };
    let Ok(bytes) = bytes else {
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

/// A parsed `.das` file's raw bytes and shared GFF4 schema (`file.over(&[])`), stored once per opened save so any
/// [`paragon_formats::save::Source`] resolves in O(1) without cloning an `Arc` per placeable.
#[derive(Clone)]
pub struct SavedFile {
    pub bytes: std::sync::Arc<[u8]>,
    pub schema: gff4::File<'static>,
}

impl std::fmt::Debug for SavedFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SavedFile")
            .field("bytes_len", &self.bytes.len())
            .finish()
    }
}

impl SavedFile {
    /// Parses `bytes` once and retains the header/templates schema alongside the shared buffer.
    pub fn parse(bytes: std::sync::Arc<[u8]>) -> Result<Self, String> {
        let schema = gff4::File::parse(&bytes).map_err(|e| e.to_string())?.over(&[]);
        Ok(Self { bytes, schema })
    }

    /// Resolves `source` in O(1) against this file's shared schema and passes its [`SaveFields`] to `then`.
    pub fn with_struct<R>(
        &self,
        source: paragon_formats::save::Source,
        then: impl FnOnce(&SaveFields<'_>) -> R,
    ) -> Option<R> {
        if source.offset == 0 {
            return None;
        }
        let file = self.schema.over(&self.bytes);
        let at = file.struct_at(source.template, source.offset)?;
        Some(then(&SaveFields(at)))
    }
}

/// The struct a placeable's record was read from ([`paragon_formats::save::SavedPlaceable::source`]), its fields given
/// to `then` in O(1) via the shared GFF4 schema: none where the source is unset or the file names no such template.
pub fn with_saved_struct<R>(
    file: &SavedFile,
    source: paragon_formats::save::Source,
    then: impl FnOnce(&SaveFields<'_>) -> R,
) -> Option<R> {
    file.with_struct(source, then)
}
