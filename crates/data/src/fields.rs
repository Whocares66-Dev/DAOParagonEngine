//! Core's record walkers answered from the install's files: a template's fields by name over DAOLib's GFF3 reader, a
//! save's struct by number over its GFF4 reader, and a save's struct written through its GFF4 editor
//! ([`paragon_core::world::state::record::Source`] and [`Sink`]). Each reads or sets what the file has at a label and
//! knows nothing of what the field is for; a record's declaration says which label a field is and at what width.

use daolib_sys::{Gff3, Gff4Editor, Gff4Node};
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::state::object::TlkString;
use paragon_core::world::state::record::{Label, Sink, Source, Value, Width};

/// A template's fields by name (`.utp`, `.utc`, ...), as `CResGFF::ReadField*` reads them.
pub struct TemplateFields<'a>(pub &'a Gff3);

impl Source for TemplateFields<'_> {
    fn get(&self, label: Label, width: Width) -> Option<Value> {
        let Label::Name(name) = label else {
            return None;
        };
        match width {
            Width::Text => self.0.text(name).map(Value::Text),
            Width::Tlk => self.0.strref(name).map(|strref| {
                Value::Tlk(TlkString {
                    strref: (strref != OBJECT_INVALID).then_some(strref as i32),
                    text: None,
                })
            }),
            _ => self.0.int(name).map(|v| Value::Int(width.narrow(v))),
        }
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
            Width::I16 | Width::I32 | Width::Text | Width::Tlk => i64::from(v),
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
            other => other
                .word()
                .is_some_and(|v| self.editor.number(&self.at, number, whole(v))),
        }
    }
}
