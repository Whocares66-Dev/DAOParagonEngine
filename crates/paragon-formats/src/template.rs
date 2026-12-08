//! The toolset's templates: a creature (`.utc`), an item (`.uti`), a placeable (`.utp`), a store (`.utm`) and a trigger
//! (`.utt`), read through typed views of their fields, and any field of any of them by its label through the generic
//! access ([`crate::gff3::Struct`], which every view hands out).
//!
//! Sources: the game's files; DAOLib's reading (`src/dao/core/TemplateView.h` and the views generated from the
//! install's templates, `src/dao/core/generated/Gff3Schema.h`, at daa5266; Paragon's use of them through the shim's
//! `dl_template_*`); and the exe's own readers, which say what a field means and what it takes where the template
//! lacks it: `CCObject::ReadFields` (0x0069AAD0), `CCCreature::ReadFields` (0x006C06F0), `CAppearance::ReadFromGff3`,
//! `CCCreatureStats::LoadFromTemplate` (0x0071F520) and `LoadTemplateAbilityList` (0x0071ECD0), `CCItem::ReadFields`
//! (0x007572D0), `ReadEntryFields` (0x00753710) and `LoadFromListEntry` (0x00753800), `CCPlaceable::ReadFields`
//! (0x00750370), `Store::ReadFields` (0x007EBDD0), `CCTrigger::ReadFields` (0x007993C0) and
//! `ScriptVariableTable::ReadFromGff3` (0x00704240); the field reads themselves are `CResGFF::ReadField*`
//! (DAODecomp `src/Resources/CResGFF.cpp`).
//!
//! # The files
//!
//! Every template of the install is GFF version 3.2 ([`crate::gff3`]), none GFF4: of the readable archives' copies
//! 7,304 `.utc`, 3,015 `.uti`, 5,201 `.utp`, 2,087 `.utt` and 127 `.utm`, each typed by its first four letters
//! (`"UTC "`). The install has no other kind of template (`.utw`, `.uts`, `.ute`, `.utd` are the earlier games' and
//! absent); its areas (`.are`) and characters (`.bic`) are GFF3 too, and are not templates.
//!
//! # Reading
//!
//! The exe reads a template's field by its label and only as the type it asks for (`CResGFF::ReadFieldBYTE` 0x00A36E90
//! wants a Byte, `ReadFieldINT` 0x00A37050 an Int, `ReadFieldCExoString` 0x00A371F0 a String, `ReadFieldCResRef`
//! 0x00A37130 a ResRef, each finding the first field of the label, `FindFieldIndex` 0x00A36AD0): a field of another
//! type is as good as absent, and it then takes its default. So does a view here: each field is read as the type the
//! exe reads it as (the install's templates all have it so), and is `None` where the template lacks it or holds it as
//! another type. The doc of each field says what the exe takes then: most often the value the object already has,
//! which for an object made from a template alone is its class's own (`keeps the object's`).
//!
//! Text is the file's 8-bit bytes made a `String` (a byte that is not UTF-8 replaced): the templates' names and tags
//! are ASCII. A localised string is given whole ([`gff3::LocString`]); the exe keeps its string id and its first
//! string alone (`ReadFieldCExoLocString` 0x00A37300).

use crate::bytes::ReadError;
use crate::gff3;

/// The kinds of template the install has, by the file's type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// `.utc`, `"UTC "`.
    Creature,
    /// `.uti`, `"UTI "`.
    Item,
    /// `.utp`, `"UTP "`.
    Placeable,
    /// `.utm`, `"UTM "`.
    Store,
    /// `.utt`, `"UTT "`.
    Trigger,
}

impl Kind {
    /// The kind a GFF3's type names (`"UTC"`, its trailing space dropped); none for another type.
    pub fn of(file_type: &str) -> Option<Self> {
        Some(match file_type {
            "UTC" => Self::Creature,
            "UTI" => Self::Item,
            "UTP" => Self::Placeable,
            "UTM" => Self::Store,
            "UTT" => Self::Trigger,
            _ => return None,
        })
    }

    /// The files' extension, without its dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Creature => "utc",
            Self::Item => "uti",
            Self::Placeable => "utp",
            Self::Store => "utm",
            Self::Trigger => "utt",
        }
    }
}

/// A template file: its GFF3 and its kind. The views take its top struct.
#[derive(Clone, Debug)]
pub struct Template<'a> {
    file: gff3::File<'a>,
}

impl<'a> Template<'a> {
    /// The template in `bytes`. An error for bytes that are no GFF3 (the exe's template reader is GFF3's).
    pub fn parse(bytes: &'a [u8]) -> Result<Self, ReadError> {
        gff3::File::parse(bytes).map(|file| Self { file })
    }

    /// The kind its type names; none for a GFF3 of another type, whose top struct the views still read.
    pub fn kind(&self) -> Option<Kind> {
        Kind::of(self.file.file_type())
    }

    pub fn file(&self) -> &gff3::File<'a> {
        &self.file
    }

    /// The top struct, every field by its label.
    pub fn root(&self) -> gff3::Struct<'a> {
        self.file.root()
    }

    pub fn creature(&self) -> Creature<'a> {
        Creature::of(self.root())
    }

    pub fn item(&self) -> Item<'a> {
        Item::of(self.root())
    }

    pub fn placeable(&self) -> Placeable<'a> {
        Placeable::of(self.root())
    }

    pub fn store(&self) -> Store<'a> {
        Store::of(self.root())
    }

    pub fn trigger(&self) -> Trigger<'a> {
        Trigger::of(self.root())
    }
}

fn byte(s: &gff3::Struct<'_>, label: &str) -> Option<u8> {
    s.u8(label)
}

fn short(s: &gff3::Struct<'_>, label: &str) -> Option<i16> {
    s.i16(label)
}

fn int(s: &gff3::Struct<'_>, label: &str) -> Option<i32> {
    s.i32(label)
}

fn dword(s: &gff3::Struct<'_>, label: &str) -> Option<u32> {
    s.u32(label)
}

fn float(s: &gff3::Struct<'_>, label: &str) -> Option<f32> {
    s.f32(label)
}

/// A String field's text (`ReadFieldCExoString`).
fn text(s: &gff3::Struct<'_>, label: &str) -> Option<String> {
    s.string(label).map(|b| String::from_utf8_lossy(b).into_owned())
}

/// A ResRef field's text (`ReadFieldCResRef`).
fn resref(s: &gff3::Struct<'_>, label: &str) -> Option<String> {
    s.resref(label).map(|b| String::from_utf8_lossy(b).into_owned())
}

fn loc<'a>(s: &gff3::Struct<'a>, label: &str) -> Option<gff3::LocString<'a>> {
    s.loc(label)
}

fn list_entries<'a>(s: &gff3::Struct<'a>, label: &str) -> impl Iterator<Item = gff3::Struct<'a>> {
    (0..s.list_len(label)).filter_map(move |index| s.list_item(label, index))
}

/// A view's field accessors: each `name: read("Label") -> Type`, its doc saying what the exe takes where it is none.
macro_rules! fields {
    ($view:ident<$lt:lifetime> { $( $(#[$doc:meta])* $name:ident: $read:ident($label:literal) -> $ty:ty; )* }) => {
        impl<$lt> $view<$lt> {
            $( $(#[$doc])* pub fn $name(&self) -> Option<$ty> { $read(&self.0, $label) } )*
        }
    };
}

/// A view: a struct of a template read by its fields' labels, and the struct itself for any other field.
macro_rules! view {
    ($(#[$doc:meta])* $view:ident) => {
        $(#[$doc])*
        #[derive(Clone, Debug)]
        pub struct $view<'a>(gff3::Struct<'a>);

        impl<'a> $view<'a> {
            /// A struct read as this view.
            pub fn of(s: gff3::Struct<'a>) -> Self {
                Self(s)
            }

            /// The struct, every field by its label.
            pub fn fields(&self) -> &gff3::Struct<'a> {
                &self.0
            }
        }
    };
}

mod creature;
mod item;
mod store;
mod variables;
mod world_objects;

pub use creature::{AbilityList, AppearanceData, Creature, PartEntry};
pub use item::{InventoryEntry, Item, PropertyEntry};
pub use store::{Store, StorePanel};
pub use variables::{VarEntry, Variable};
pub use world_objects::{Placeable, Trigger};

#[cfg(test)]
mod tests;
