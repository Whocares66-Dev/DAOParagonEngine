use super::{FieldValue, Kind, Record, Value, store, value_of};

/// A field's label in a source: by name in a template (GFF3, `ReadFieldINT(.., "PickLock", ..)`), by number in a save
/// (GFF4, `GetRawDword(0x3F82, ..)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Label {
    Name(&'static str),
    Number(u32),
}

/// The width the exe's call reads or writes a field at: a whole number of 8, 16 or 32 bits, signed or not
/// (`GetUInt8`, `ReadFieldSHORT`, `SetInt32`, ...), a float (`GetFloat`, `ReadFieldFLOAT`), a vector of three floats
/// (`ReadVector3ById`, `SetVector3`), a quaternion (`GetQuaternion`, `SetQuaternion`), a text, or a talk-table string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    Vec3,
    Quat,
    Text,
    Tlk,
}

impl Width {
    /// A whole number as a read at this width gives it: its low bits, signed or not as the width is, as the record's
    /// int holds it (a `U32` keeps its bits).
    pub fn narrow(self, v: i64) -> i32 {
        match self {
            Self::U8 => i32::from(v as u8),
            Self::I16 => i32::from(v as i16),
            Self::U16 => i32::from(v as u16),
            _ => v as i32,
        }
    }

    /// How many floats a field of this width holds: one, three, four; none for a width that holds no floats.
    pub fn floats(self) -> Option<usize> {
        match self {
            Self::F32 => Some(1),
            Self::Vec3 => Some(3),
            Self::Quat => Some(4),
            _ => None,
        }
    }
}

/// A struct of fields by label: a template's (GFF3, by name) or a save's (GFF4, by number).
pub trait Source {
    /// The value at a label as a read at `width` gives it ([`Value::Int`] for a whole number, [`Value::Text`],
    /// [`Value::Tlk`]); none where the struct has no such field.
    fn get(&self, label: Label, width: Width) -> Option<Value>;
}

/// A save's struct being written.
pub trait Sink {
    /// The value set at the label, at the field's own width in the struct; false, with nothing set, where the struct's
    /// template has no such field (the exe's `HasField`).
    fn set(&mut self, label: Label, width: Width, value: &Value) -> bool;
}

/// A field read alone by the class's own code: its template label and its save label, each with its width, as the
/// field's line declares them, and the field's Rust type `T`, which a read gives and a write takes.
pub struct Handle<T> {
    pub template: Option<(&'static str, Width)>,
    pub save: Option<(u32, Width)>,
    kind: std::marker::PhantomData<fn() -> T>,
}

impl<T> Handle<T> {
    /// A field a save holds at `label` and a template has none of.
    pub const fn saved(label: u32, width: Width) -> Self {
        Self::new(None, Some((label, width)))
    }

    /// A field a template holds by `name` and a save has none of.
    pub const fn template(name: &'static str, width: Width) -> Self {
        Self::new(Some((name, width)), None)
    }

    /// A field both hold: the template by `name`, the save at `label`.
    pub const fn both(name: &'static str, template: Width, label: u32, save: Width) -> Self {
        Self::new(Some((name, template)), Some((label, save)))
    }

    /// A field's handle from its line's labels.
    pub const fn new(template: Option<(&'static str, Width)>, save: Option<(u32, Width)>) -> Self {
        Self {
            template,
            save,
            kind: std::marker::PhantomData,
        }
    }
}

impl<T: FieldValue> Handle<T> {
    /// The field's value in a save's struct (the exe's `Get*`, the caller's `unwrap_or` its default); none where the
    /// field has no save label or the struct lacks it.
    pub fn read_save(&self, s: &dyn Source) -> Option<T> {
        let (label, width) = self.save?;
        T::from_value(&s.get(Label::Number(label), width)?)
    }

    /// The field's value in a template (the exe's `ReadField*`); none where the field has no template label or the
    /// template lacks it.
    pub fn read_template(&self, s: &dyn Source) -> Option<T> {
        let (label, width) = self.template?;
        T::from_value(&s.get(Label::Name(label), width)?)
    }

    /// The field's value set into a save's struct at its save label; false where it has none or the struct lacks it.
    pub fn write_save(&self, s: &mut dyn Sink, value: &T) -> bool {
        self.save
            .is_some_and(|(label, width)| s.set(Label::Number(label), width, &value.to_value()))
    }
}

/// Which source a read walks.
#[derive(Clone, Copy)]
enum Side {
    Template,
    Save,
}

/// `r`'s fields read from a template: each with a template label asked of `s` at its width and stored where the
/// template has it; one it lacks is left as it stands, as the class's `ReadField*` with the current value as its
/// default leaves it. A setter's field is left to the class's code; a held record is read through its own declaration.
pub fn read_template<R: Record>(r: &mut R, s: &dyn Source) {
    read(r, s, Side::Template);
}

/// `r`'s fields read from a save's struct: each with a save label asked of `s` and stored where the struct has it, the
/// rest left as the template made them, as the class's `LoadFromStruct` leaves them (its `Get*` with the current value
/// as the default, and its `HasField` guards). A setter's field is left to the class's code.
pub fn read_save<R: Record>(r: &mut R, s: &dyn Source) {
    read(r, s, Side::Save);
}

fn read<R: Record>(r: &mut R, s: &dyn Source, side: Side) {
    for f in R::FIELDS {
        if let Kind::Record(n) = &f.kind {
            match side {
                Side::Template => (n.read_template)(r, s),
                Side::Save => (n.read_save)(r, s),
            }
            continue;
        }
        if f.setter {
            continue;
        }
        let asked = match side {
            Side::Template => f.template.map(|(name, width)| (Label::Name(name), width)),
            Side::Save => f.save.map(|(number, width)| (Label::Number(number), width)),
        };
        if let Some((label, width)) = asked
            && let Some(value) = s.get(label, width)
        {
            store(r, f, value);
        }
    }
}

/// `r`'s fields written into a save's struct: each with a save label, a setter's too, set at its width wherever the
/// struct's template has the label (the class's `SaveToStruct`, its `HasField` guards); a held record through its own
/// declaration.
pub fn write_save<R: Record>(r: &R, s: &mut dyn Sink) {
    for f in R::FIELDS {
        if let Kind::Record(n) = &f.kind {
            (n.write_save)(r, s);
        } else if let Some((label, width)) = f.save {
            s.set(Label::Number(label), width, &value_of(r, f));
        }
    }
}
