//! A data table (`.gda`): one of the game's two-dimensional tables, a GFF4 file of columns and rows.
//!
//! Sources: the game's files (3,149 in the GOG install, 1,717 of type version V0.2, the data tables, and 1,432 of
//! V0.1, the conversations' tables in `designerdialogs.erf`; every one a GFF V4.0 of type `G2DA`); DAOLib's reading
//! (`GdaFile.cpp`, `GdaHash.h` at daa5266); and the exe's own table, `G2DA` (DAODecomp `src/Resources/G2DA.cpp`),
//! whose rules this follows where the two differ, each named where it is used.
//!
//! # The file
//!
//! The top struct has two lists of structs held in place:
//!
//! | label | what |
//! |---|---|
//! | 10002 | the columns: each a struct whose field 10001 is the column's name hashed ([`hash`]); in V0.1 field 10000 is the name's text as well; in V0.2 field 10999 is a byte naming the column's type ([`CellType`]) |
//! | 10003 | the rows: each a struct whose field 10005 + i is the cell of column i, of the column's type (an S32 for an int, an F32 for a float, a U8 for a bool, a string's data offset for a string or a resource); a table of no rows has a null list |
//!
//! The first column of every table of the install is `ID` (hash [`ID`]), and a row is found by it.
//!
//! # Reading as the exe reads
//!
//! The exe reads a cell by its field's place and nothing else: `GetIntByIndices` (0x004ED6F0) takes the field's
//! four bytes as an int whatever its type, `GetFloatByIndices` (0x004ED620) as a float, `GetBoolByIndices`
//! (0x004ED7C0) the first byte as a bool, `GetStringByIndices` (0x004ED4E0) the four bytes as a string's data offset.
//! A row whose template lacks the field gives the getter's default (0, 0.0, false, the empty string). [`Table::int`],
//! [`Table::float`], [`Table::bool`] and [`Table::string`] are those reads; [`Table::cell`] reads a cell by the type
//! its field has, as DAOLib reads every cell. Every read answers none where the row or the value lies outside the
//! bytes, where the exe would read past them.

use std::{fmt, sync::Arc};

use crate::bytes::{self, ReadError};
use crate::gff4::{self, Template};

/// The hash of the column `ID`, the one a row is found by.
pub const ID: u32 = 0x66FB_C936;
/// A column struct's field holding the column's hash.
const COLUMN_HASH: u32 = 10001;
/// The top struct's list of columns.
const COLUMN_LIST: u32 = 10002;
/// The top struct's list of rows.
const ROW_LIST: u32 = 10003;
/// A row's field of its first cell: column i's cell is field `FIRST_CELL + i`.
pub const FIRST_CELL: u32 = 10005;
/// A column struct's byte naming its type, in a table of type version [`TYPED`].
const COLUMN_TYPE: u32 = 10999;
/// The type version whose columns carry their type (`G2DA::GetCellTypeByIndices` 0x004ED970 asks for `"V0.2"`).
const TYPED: &str = "V0.2";
/// The reflected CRC-32 polynomial of the exe's `g_crc32Table`.
const CRC32_POLYNOMIAL: u32 = 0xEDB8_8320;
/// The GFF4 type numbers `GetCellTypeByIndices` maps to a cell type in a table of another version than [`TYPED`].
const FIELD_STRING: u16 = gff4::Type::String as u16;
const FIELD_INT: u16 = gff4::Type::S32 as u16;
const FIELD_FLOAT: u16 = gff4::Type::F32 as u16;
const FIELD_BOOL: u16 = gff4::Type::U8 as u16;

/// A column's name as the game keys it: the CRC-32 of the name with `A`-`Z` lowered, over its UTF-16LE units
/// (`ECString::ToLowerAscii` then `Crc32` 0x004CA9A0, as `GdaStore::FindTableByName` 0x004E0590 keys a table's
/// name; DAOLib's `GdaColumnHash` is the same over ASCII). A table holds the hash alone.
pub fn hash(name: &str) -> u32 {
    let mut crc = !0u32;
    for unit in name.encode_utf16() {
        let lowered = if (u16::from(b'A')..=u16::from(b'Z')).contains(&unit) {
            unit + u16::from(b'a' - b'A')
        } else {
            unit
        };
        for byte in lowered.to_le_bytes() {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (CRC32_POLYNOMIAL & 0u32.wrapping_sub(crc & 1));
            }
        }
    }
    !crc
}

/// A column's type as `G2DA::GetCellTypeByIndices` (0x004ED970) answers it: in a V0.2 table the column's own byte, in
/// another the cell field's GFF4 type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellType {
    /// 0: a string (a GFF4 String field).
    String,
    /// 1: an int (S32).
    Int,
    /// 2: a float (F32).
    Float,
    /// 3: a bool (U8).
    Bool,
    /// 4: a resource's name, held as a string (V0.2 alone).
    Resource,
    /// Another byte, which no table of the install has.
    Other(u8),
}

impl CellType {
    /// The type a V0.2 column's byte names.
    pub fn of_byte(byte: u8) -> Self {
        match byte {
            0 => Self::String,
            1 => Self::Int,
            2 => Self::Float,
            3 => Self::Bool,
            4 => Self::Resource,
            other => Self::Other(other),
        }
    }
}

/// A cell read by the type its field has (DAOLib's `GdaFile` reading): every whole-number type an int, F32 and F64 a
/// float, a string its text.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Int(i64),
    Float(f64),
    Text(String),
}

/// A column: its hash and the GFF4 type of its field in the rows' template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    pub hash: u32,
    /// The type number of field [`FIRST_CELL`] + i in the template the row list names; none where it has no such
    /// field.
    pub field_type: Option<u16>,
}

/// A struct's place: its template and where it is in the bytes.
#[derive(Clone, Copy, Debug)]
struct Place {
    template: usize,
    at: usize,
}

/// Keeps GFF4's shared templates after the file's borrow of the table bytes ends.
#[derive(Clone)]
struct Templates(gff4::File<'static>);

impl Templates {
    fn get(&self, index: usize) -> Option<&Template> {
        self.0.templates().get(index)
    }
}

impl fmt::Debug for Templates {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.templates().fmt(f)
    }
}

/// One table over its bytes, which it shares.
#[derive(Clone, Debug)]
pub struct Table {
    bytes: Arc<[u8]>,
    data: usize,
    typed: bool,
    templates: Templates,
    columns: Vec<Column>,
    column_places: Vec<Place>,
    rows: Vec<Place>,
}

/// The places of a list's structs. A null element is left out: every list of the install's tables holds its structs
/// in place, as `ListReader::GetStructElement` (0x004D5470) reads them, a template's size apart.
fn places(root: &gff4::Struct<'_>, label: u32) -> Vec<Place> {
    root.list(label).map_or_else(Vec::new, |list| {
        list.structs()
            .map(|s| Place {
                template: s.template_index(),
                at: s.offset(),
            })
            .collect()
    })
}

/// The field label of a column's cell; none for a column whose label would pass the 32 bits.
fn cell_label(column: usize) -> Option<u32> {
    FIRST_CELL.checked_add(u32::try_from(column).ok()?)
}

impl Table {
    /// The table in `bytes`. An error for bytes that are no GFF4 ([`gff4::File::parse`]), for a GFF V4.1 (the exe's
    /// `G2DA::Load` 0x004ED340 takes `"GFF "` and `"V4.0"` alone), and for a file with no top struct. The file's type
    /// is not asked (the exe does not ask it; DAOLib wants `G2DA`, which every table of the install is): a file of
    /// another type is a table of no columns and no rows.
    pub fn parse(bytes: impl Into<Arc<[u8]>>) -> Result<Self, ReadError> {
        let bytes: Arc<[u8]> = bytes.into();
        let (data, typed, templates, column_places, rows, row_template) = {
            let file = gff4::File::parse(&bytes[..])?;
            if file.version() != gff4::Version::V40 {
                return Err(ReadError {
                    at: 4,
                    what: "a table of GFF V4.1, which the game's table reader refuses",
                });
            }
            let root = file.root().ok_or(ReadError {
                at: file.data_offset(),
                what: "a table with no top struct",
            })?;
            // The rows' template is the row list field's declared element type in the top struct's template, which a
            // table of no rows (its list's offset null) declares as well as one with rows.
            let row_template = root
                .field(ROW_LIST)
                .filter(|f| f.is_list() && f.is_struct() && f.kind != gff4::GENERIC)
                .map(|f| usize::from(f.kind));
            (
                file.data_offset(),
                file.type_version() == TYPED,
                Templates(file.over(&[])),
                places(&root, COLUMN_LIST),
                places(&root, ROW_LIST),
                row_template,
            )
        };
        let mut table = Self {
            bytes,
            data,
            typed,
            templates,
            columns: Vec::new(),
            column_places,
            rows,
        };
        table.columns = table
            .column_places
            .iter()
            .enumerate()
            .map(|(i, &place)| {
                Column {
                    // `G2DA::FindColumn` (0x004ED160) reads the hash as a word, 0 where the struct lacks it.
                    hash: table.dword(place, COLUMN_HASH).unwrap_or(0),
                    field_type: row_template
                        .and_then(|t| table.templates.get(t)?.find(cell_label(i)?))
                        .map(|f| f.kind),
                }
            })
            .collect();
        Ok(table)
    }

    /// The columns in the file's order.
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// `G2DA::GetColumnCount` (0x004ECF70): the column list's length.
    pub fn column_count(&self) -> usize {
        self.columns.len()
    }

    /// The row list's length.
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// The first column of a hash (`G2DA::FindColumn` 0x004ED160).
    pub fn find_column(&self, hash: u32) -> Option<usize> {
        self.columns.iter().position(|c| c.hash == hash)
    }

    /// The first row, in the file's order, whose first cell read as an int is `id` (`G2DA::FindRow` 0x004ED250).
    pub fn find_row(&self, id: i32) -> Option<usize> {
        (0..self.rows.len()).find(|&row| self.int_at_label(row, FIRST_CELL) == Some(id))
    }

    /// How many fields a row's template has (the bound `M2DA`'s getters put on a column).
    pub fn field_count(&self, row: usize) -> Option<usize> {
        let place = self.rows.get(row)?;
        Some(self.templates.get(place.template)?.fields.len())
    }

    /// Where a struct's field of a label is; none where its template lacks the field.
    fn slot(&self, place: Place, label: u32) -> Option<usize> {
        let field = self.templates.get(place.template)?.find(label)?;
        place.at.checked_add(field.offset as usize)
    }

    /// A struct's field read as a word (`Gff4::StructReader::ReadDword`): 0 where the struct lacks it; none where the
    /// word lies outside the bytes.
    fn dword(&self, place: Place, label: u32) -> Option<u32> {
        match self.slot(place, label) {
            Some(at) => bytes::u32_at(&self.bytes, at, "GDA cell").ok(),
            None => Some(0),
        }
    }

    /// The text at a data offset as `Gff4::ReadStringAt` (0x004EBCA0) reads it: the empty string for [`gff4::NULL`],
    /// else the UTF-16 units after the count, up to the first NUL. None where they run out of the bytes first.
    fn text_at(&self, offset: u32) -> Option<String> {
        if offset == gff4::NULL {
            return Some(String::new());
        }
        let start = self.data.checked_add(offset as usize)?.checked_add(4)?;
        let units = self.bytes.get(start..)?.as_chunks::<2>().0;
        let count = units.iter().position(|unit| *unit == [0, 0])?;
        bytes::utf16_at(&self.bytes, start, count, "GDA string").ok()
    }

    pub(crate) fn int_at_label(&self, row: usize, label: u32) -> Option<i32> {
        self.dword(*self.rows.get(row)?, label).map(|word| word as i32)
    }

    pub(crate) fn float_at_label(&self, row: usize, label: u32) -> Option<f32> {
        self.dword(*self.rows.get(row)?, label).map(f32::from_bits)
    }

    pub(crate) fn bool_at_label(&self, row: usize, label: u32) -> Option<bool> {
        match self.slot(*self.rows.get(row)?, label) {
            Some(at) => bytes::u8_at(&self.bytes, at, "GDA cell").ok().map(|b| b != 0),
            None => Some(false),
        }
    }

    pub(crate) fn string_at_label(&self, row: usize, label: u32) -> Option<String> {
        match self.slot(*self.rows.get(row)?, label) {
            Some(at) => self.text_at(bytes::u32_at(&self.bytes, at, "GDA cell").ok()?),
            None => Some(String::new()),
        }
    }

    /// A cell's four bytes as an int (`G2DA::GetIntByIndices` 0x004ED6F0), whatever the field's type; 0 where the
    /// row's template lacks the field. None for a row past the end.
    pub fn int(&self, row: usize, column: usize) -> Option<i32> {
        self.int_at_label(row, cell_label(column)?)
    }

    /// A cell's four bytes as a float (`G2DA::GetFloatByIndices` 0x004ED620), whatever the field's type; 0.0 where
    /// the row's template lacks the field.
    pub fn float(&self, row: usize, column: usize) -> Option<f32> {
        self.float_at_label(row, cell_label(column)?)
    }

    /// A cell's first byte as a bool, true for any byte not 0 (`G2DA::GetBoolByIndices` 0x004ED7C0); false where the
    /// row's template lacks the field.
    pub fn bool(&self, row: usize, column: usize) -> Option<bool> {
        self.bool_at_label(row, cell_label(column)?)
    }

    /// A cell's four bytes as a string's data offset (`G2DA::GetStringByIndices` 0x004ED4E0), whatever the field's
    /// type; the empty string for a null offset and where the row's template lacks the field.
    pub fn string(&self, row: usize, column: usize) -> Option<String> {
        self.string_at_label(row, cell_label(column)?)
    }

    /// [`Table::int`] of the row of an id and the column of a hash (`G2DA::GetIntByRowId` 0x004ED0A0).
    pub fn int_by_id(&self, id: i32, column: u32) -> Option<i32> {
        self.int(self.find_row(id)?, self.find_column(column)?)
    }

    /// [`Table::float`] by a row's id and a column's hash (`G2DA::GetFloatByRowId` 0x004ED050).
    pub fn float_by_id(&self, id: i32, column: u32) -> Option<f32> {
        self.float(self.find_row(id)?, self.find_column(column)?)
    }

    /// [`Table::bool`] by a row's id and a column's hash (`G2DA::GetBoolByRowId` 0x004ED0F0).
    pub fn bool_by_id(&self, id: i32, column: u32) -> Option<bool> {
        self.bool(self.find_row(id)?, self.find_column(column)?)
    }

    /// [`Table::string`] by a row's id and a column's hash (`G2DA::GetStringByRowId` 0x004ED000).
    pub fn string_by_id(&self, id: i32, column: u32) -> Option<String> {
        self.string(self.find_row(id)?, self.find_column(column)?)
    }

    /// A cell's type (`G2DA::GetCellTypeByIndices` 0x004ED970). In a V0.2 table the column's own byte, whatever the
    /// row (a column struct without the byte gives 0, a string). In another, the type of the row's field, with no
    /// flags: a String, an S32, an F32 or a U8; none for another type, a field the row lacks, or a row past the end.
    pub fn cell_type(&self, row: usize, column: usize) -> Option<CellType> {
        if self.typed {
            let place = *self.column_places.get(column)?;
            let byte = match self.slot(place, COLUMN_TYPE) {
                Some(at) => bytes::u8_at(&self.bytes, at, "GDA column type").ok()?,
                None => 0,
            };
            return Some(CellType::of_byte(byte));
        }
        let place = *self.rows.get(row)?;
        let field = self.templates.get(place.template)?.find(cell_label(column)?)?;
        if field.flags != 0 {
            return None;
        }
        match field.kind {
            FIELD_STRING => Some(CellType::String),
            FIELD_INT => Some(CellType::Int),
            FIELD_FLOAT => Some(CellType::Float),
            FIELD_BOOL => Some(CellType::Bool),
            _ => None,
        }
    }

    /// A cell by the type its field has: none where the row's template lacks the field, where the field is a list, a
    /// struct or a reference, or of a type that is no number or string, and where the value lies outside the bytes.
    /// A U64 past the signed range wraps (no table of the install has a U64). A string is its count of units, its
    /// trailing NULs dropped, as [`gff4`] reads one (the install's strings end at their first NUL either way).
    pub fn cell(&self, row: usize, column: usize) -> Option<Cell> {
        let place = *self.rows.get(row)?;
        let field = self.templates.get(place.template)?.find(cell_label(column)?)?;
        if field.flags != 0 {
            return None;
        }
        let at = place.at.checked_add(field.offset as usize)?;
        let b = &self.bytes[..];
        let what = "GDA cell";
        Some(match gff4::Type::of(field.kind)? {
            gff4::Type::U8 => Cell::Int(bytes::u8_at(b, at, what).ok()?.into()),
            gff4::Type::S8 => Cell::Int((bytes::u8_at(b, at, what).ok()? as i8).into()),
            gff4::Type::U16 => Cell::Int(bytes::u16_at(b, at, what).ok()?.into()),
            gff4::Type::S16 => Cell::Int(bytes::i16_at(b, at, what).ok()?.into()),
            gff4::Type::U32 => Cell::Int(bytes::u32_at(b, at, what).ok()?.into()),
            gff4::Type::S32 => Cell::Int(bytes::i32_at(b, at, what).ok()?.into()),
            gff4::Type::U64 => Cell::Int(bytes::u64_at(b, at, what).ok()? as i64),
            gff4::Type::S64 => Cell::Int(bytes::i64_at(b, at, what).ok()?),
            gff4::Type::F32 => Cell::Float(bytes::f32_at(b, at, what).ok()?.into()),
            gff4::Type::F64 => Cell::Float(bytes::f64_at(b, at, what).ok()?),
            gff4::Type::String => Cell::Text(self.counted_text(bytes::u32_at(b, at, what).ok()?)?),
            _ => return None,
        })
    }

    /// The text at a data offset by its count: the empty string for [`gff4::NULL`], else the count's units, trailing
    /// NULs dropped.
    fn counted_text(&self, offset: u32) -> Option<String> {
        if offset == gff4::NULL {
            return Some(String::new());
        }
        let at = self.data.checked_add(offset as usize)?;
        let count = bytes::u32_at(&self.bytes, at, "GDA string").ok()? as usize;
        let start = at.checked_add(4)?;
        let raw = bytes::slice(&self.bytes, start, count.checked_mul(2)?, "GDA string").ok()?;
        let units = raw.as_chunks::<2>().0;
        let count = units.iter().rposition(|unit| *unit != [0, 0]).map_or(0, |i| i + 1);
        bytes::utf16_at(&self.bytes, start, count, "GDA string").ok()
    }
}

#[cfg(test)]
pub(crate) mod tests;
