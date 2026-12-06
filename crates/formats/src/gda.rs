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

use std::sync::Arc;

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

/// One table over its bytes, which it shares.
#[derive(Clone, Debug)]
pub struct Table {
    bytes: Arc<[u8]>,
    data: usize,
    typed: bool,
    templates: Vec<Template>,
    columns: Vec<Column>,
    column_places: Vec<Place>,
    rows: Vec<Place>,
}

/// The places of a list's structs. A null element is left out: every list of the install's tables holds its structs
/// in place, as `ListReader::GetStructElement` (0x004D5470) reads them, a template's size apart.
fn places(root: &gff4::Struct<'_>, label: u32) -> Vec<Place> {
    root.structs(label)
        .iter()
        .map(|s| Place {
            template: s.template_index(),
            at: s.offset(),
        })
        .collect()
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
                file.templates().to_vec(),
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
        let units = self
            .bytes
            .get(start..)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c));
        let mut text = Vec::new();
        for unit in units {
            if unit == 0 {
                return Some(
                    char::decode_utf16(text)
                        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                        .collect(),
                );
            }
            text.push(unit);
        }
        None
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
        let mut text = bytes::utf16_at(&self.bytes, at.checked_add(4)?, count, "GDA string").ok()?;
        while text.ends_with('\0') {
            text.pop();
        }
        Some(text)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A cell for the test tables: an int, a float, a bool or a string, each in the field type the game's tables use.
    #[derive(Clone, Debug)]
    pub(crate) enum V {
        I(i32),
        F(f32),
        B(u8),
        S(&'static str),
    }

    impl V {
        fn kind(&self) -> u16 {
            match self {
                Self::I(_) => gff4::Type::S32 as u16,
                Self::F(_) => gff4::Type::F32 as u16,
                Self::B(_) => gff4::Type::U8 as u16,
                Self::S(_) => gff4::Type::String as u16,
            }
        }

        fn type_byte(&self) -> u8 {
            match self {
                Self::S(_) => 0,
                Self::I(_) => 1,
                Self::F(_) => 2,
                Self::B(_) => 3,
            }
        }
    }

    /// A V0.2 table as the game lays one out: the header, three templates (top, column, row), the top struct, the
    /// column list, the row list (each field four bytes, a bool too, for simplicity), then the strings.
    pub(crate) fn table_bytes(columns: &[&str], rows: &[Vec<V>]) -> Vec<u8> {
        let n = columns.len();
        let kinds: Vec<u16> = (0..n)
            .map(|c| rows.first().map_or(gff4::Type::S32 as u16, |r| r[c].kind()))
            .collect();
        let row_size = 4 * n as u32;
        // Header 28, templates 3 * 16, fields: top 2, column 2, row n.
        let fields_at = 28 + 3 * 16;
        let data_at = fields_at + (4 + n) * 12;
        let mut out = Vec::new();
        out.extend_from_slice(b"GFF V4.0PC  G2DAV0.2");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&(data_at as u32).to_le_bytes());
        let put_template = |out: &mut Vec<u8>, label: &[u8; 4], count: usize, at: usize, size: u32| {
            out.extend_from_slice(label);
            out.extend_from_slice(&(count as u32).to_le_bytes());
            out.extend_from_slice(&(at as u32).to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
        };
        put_template(&mut out, b"gtop", 2, fields_at, 8);
        put_template(&mut out, b"colm", 2, fields_at + 24, 8);
        put_template(&mut out, b"rows", n, fields_at + 48, row_size);
        let field = |out: &mut Vec<u8>, label: u32, kind: u16, flags: u16, offset: u32| {
            out.extend_from_slice(&label.to_le_bytes());
            out.extend_from_slice(&(u32::from(kind) | (u32::from(flags) << 16)).to_le_bytes());
            out.extend_from_slice(&offset.to_le_bytes());
        };
        let list_of = gff4::LIST | gff4::STRUCT;
        field(&mut out, COLUMN_LIST, 1, list_of, 0);
        field(&mut out, ROW_LIST, 2, list_of, 4);
        field(&mut out, COLUMN_HASH, gff4::Type::U32 as u16, 0, 0);
        field(&mut out, COLUMN_TYPE, gff4::Type::U8 as u16, 0, 4);
        for (c, kind) in kinds.iter().enumerate() {
            field(&mut out, FIRST_CELL + c as u32, *kind, 0, 4 * c as u32);
        }
        assert_eq!(out.len(), data_at);
        // The data: the top struct, the columns, the rows, the strings.
        let mut data = Vec::new();
        let columns_at = 8u32;
        let rows_at = columns_at + 4 + 8 * n as u32;
        let strings_at = if rows.is_empty() {
            rows_at
        } else {
            rows_at + 4 + row_size * rows.len() as u32
        };
        data.extend_from_slice(&columns_at.to_le_bytes());
        data.extend_from_slice(&(if rows.is_empty() { gff4::NULL } else { rows_at }).to_le_bytes());
        data.extend_from_slice(&(n as u32).to_le_bytes());
        for (c, name) in columns.iter().enumerate() {
            data.extend_from_slice(&hash(name).to_le_bytes());
            let byte = rows.first().map_or(1, |r| r[c].type_byte());
            data.extend_from_slice(&[byte, 0xFF, 0xFF, 0xFF]);
        }
        let mut strings = Vec::new();
        if !rows.is_empty() {
            data.extend_from_slice(&(rows.len() as u32).to_le_bytes());
            for row in rows {
                for v in row {
                    match v {
                        V::I(i) => data.extend_from_slice(&i.to_le_bytes()),
                        V::F(f) => data.extend_from_slice(&f.to_le_bytes()),
                        V::B(b) => data.extend_from_slice(&[*b, 0xFF, 0xFF, 0xFF]),
                        V::S(s) => {
                            let at = strings_at + strings.len() as u32;
                            data.extend_from_slice(&at.to_le_bytes());
                            let units: Vec<u16> = s.encode_utf16().chain([0]).collect();
                            strings.extend_from_slice(&(units.len() as u32).to_le_bytes());
                            for u in units {
                                strings.extend_from_slice(&u.to_le_bytes());
                            }
                            strings.resize(strings.len().next_multiple_of(4), 0xFF);
                        }
                    }
                }
            }
        }
        assert_eq!(data.len(), strings_at as usize);
        data.extend_from_slice(&strings);
        out.extend_from_slice(&data);
        out
    }

    fn sample() -> Table {
        let rows = vec![
            vec![V::I(3), V::S("three"), V::F(0.5), V::B(1)],
            vec![V::I(1), V::S(""), V::F(-2.0), V::B(0)],
            vec![V::I(3), V::S("again"), V::F(9.0), V::B(7)],
        ];
        Table::parse(table_bytes(&["ID", "Label", "Scale", "Flag"], &rows)).unwrap()
    }

    /// A column's hash shall be the CRC-32 of its name with A-Z lowered, over its UTF-16LE units: the game's own
    /// hashes of ID, Worksheet, TargetType and UseType, in any case.
    #[test]
    fn a_columns_hash_is_the_crc32_of_its_lowered_utf16_name() {
        assert_eq!(hash("ID"), ID);
        assert_eq!(hash("id"), ID);
        assert_eq!(hash("Worksheet"), 0xABD5_A48D);
        assert_eq!(hash("TargetType"), 0x0F64_2429);
        assert_eq!(hash("USETYPE"), 0xACEF_C4C2);
        assert_eq!(hash(""), 0);
    }

    /// The table shall give its columns' hashes and field types in the file's order, and a column by its hash shall
    /// be the first of that hash.
    #[test]
    fn the_columns_are_their_hashes_in_order_and_a_hash_finds_the_first() {
        let t = sample();
        assert_eq!((t.column_count(), t.row_count()), (4, 3));
        let hashes: Vec<u32> = t.columns().iter().map(|c| c.hash).collect();
        assert_eq!(hashes, [ID, hash("Label"), hash("Scale"), hash("Flag")]);
        assert_eq!(t.columns()[2].field_type, Some(gff4::Type::F32 as u16));
        assert_eq!(t.find_column(hash("label")), Some(1));
        assert_eq!(t.find_column(hash("Missing")), None);
    }

    /// A row by its id shall be the first row in the file's order whose first cell is that id.
    #[test]
    fn a_row_by_id_is_the_first_of_that_id_in_the_files_order() {
        let t = sample();
        assert_eq!(t.find_row(3), Some(0));
        assert_eq!(t.find_row(1), Some(1));
        assert_eq!(t.find_row(2), None);
        assert_eq!(t.string_by_id(3, hash("Label")).as_deref(), Some("three"));
        assert_eq!(t.float_by_id(1, hash("Scale")), Some(-2.0));
        assert_eq!(t.int_by_id(1, hash("Nothing")), None);
    }

    /// The exe's getters shall read a cell's bytes whatever the field's type: an int's bits as a float, a float's
    /// bits as an int, a bool as its first byte not zero, a string by its offset; a null string offset is empty.
    #[test]
    fn the_exes_getters_read_a_cells_raw_bytes_whatever_its_type() {
        let t = sample();
        assert_eq!(t.int(0, 0), Some(3));
        assert_eq!(t.float(0, 0), Some(f32::from_bits(3)));
        assert_eq!(t.int(0, 2), Some(0.5f32.to_bits() as i32));
        assert_eq!(t.bool(2, 3), Some(true));
        assert_eq!(t.bool(1, 3), Some(false));
        // The bool field's word holds the byte and three 0xFF.
        assert_eq!(t.int(1, 3), Some(0xFFFF_FF00u32 as i32));
        assert_eq!(t.string(0, 1).as_deref(), Some("three"));
        assert_eq!(t.string(1, 1).as_deref(), Some(""));
    }

    /// A cell whose field the row's template lacks shall give each getter's default, and a row past the end nothing.
    #[test]
    fn a_missing_field_gives_the_default_and_a_row_past_the_end_nothing() {
        let t = sample();
        assert_eq!(
            (t.int(0, 9), t.float(0, 9), t.bool(0, 9)),
            (Some(0), Some(0.0), Some(false))
        );
        assert_eq!(t.string(0, 9).as_deref(), Some(""));
        assert_eq!((t.int(3, 0), t.string(3, 1), t.cell(3, 0)), (None, None, None));
        assert_eq!(t.cell(0, 9), None);
    }

    /// A cell read by its field's type shall be an int, a float or a text as the field holds it.
    #[test]
    fn a_cell_by_its_fields_type_is_an_int_a_float_or_a_text() {
        let t = sample();
        assert_eq!(t.cell(0, 0), Some(Cell::Int(3)));
        assert_eq!(t.cell(0, 1), Some(Cell::Text("three".into())));
        assert_eq!(t.cell(1, 1), Some(Cell::Text(String::new())));
        assert_eq!(t.cell(1, 2), Some(Cell::Float(-2.0)));
        assert_eq!(t.cell(2, 3), Some(Cell::Int(7)));
    }

    /// In a V0.2 table a cell's type shall be its column's byte, whatever the row; in another version the row's field
    /// type: a String, an S32, an F32 or a U8, and nothing for another.
    #[test]
    fn a_cells_type_is_its_columns_byte_in_v02_and_its_fields_type_otherwise() {
        let t = sample();
        let types: Vec<Option<CellType>> = (0..4).map(|c| t.cell_type(99, c)).collect();
        assert_eq!(
            types,
            [
                Some(CellType::Int),
                Some(CellType::String),
                Some(CellType::Float),
                Some(CellType::Bool)
            ]
        );
        assert_eq!(t.cell_type(0, 4), None);
        assert_eq!(CellType::of_byte(4), CellType::Resource);
        assert_eq!(CellType::of_byte(9), CellType::Other(9));
        let mut v01 = table_bytes(&["ID", "Label"], &[vec![V::I(1), V::S("x")]]);
        v01[16..20].copy_from_slice(b"V0.1");
        let t = Table::parse(v01).unwrap();
        assert_eq!(t.cell_type(0, 0), Some(CellType::Int));
        assert_eq!(t.cell_type(0, 1), Some(CellType::String));
        assert_eq!((t.cell_type(1, 0), t.cell_type(0, 2)), (None, None));
    }

    /// A table of no rows shall have its columns and no row, its row list being null.
    #[test]
    fn a_table_of_no_rows_has_its_columns_and_no_row() {
        let t = Table::parse(table_bytes(&["ID", "Label"], &[])).unwrap();
        assert_eq!((t.column_count(), t.row_count(), t.find_row(0)), (2, 0, None));
    }

    /// The reader shall refuse bytes that are no GFF4, a GFF V4.1 and bytes cut short of the header, and shall answer
    /// nothing, with no panic, for a string whose offset runs past the bytes.
    #[test]
    fn a_table_that_is_no_gff40_is_refused_and_a_string_past_the_end_is_nothing() {
        let good = table_bytes(&["ID", "Label"], &[vec![V::I(1), V::S("x")]]);
        assert!(Table::parse(good[..20].to_vec()).is_err());
        assert!(Table::parse(b"GFF V3.2UTC ".to_vec()).is_err());
        let mut v41 = good.clone();
        v41[4..8].copy_from_slice(b"V4.1");
        assert!(Table::parse(v41).is_err());
        // The string offset of row 0, column 1, made to point far past the end.
        let t = Table::parse(good.clone()).unwrap();
        let slot = t.slot(t.rows[0], FIRST_CELL + 1).unwrap();
        let mut far = good;
        far[slot..slot + 4].copy_from_slice(&0x7FFF_0000u32.to_le_bytes());
        let t = Table::parse(far).unwrap();
        assert_eq!((t.string(0, 1), t.cell(0, 1)), (None, None));
        assert_eq!(t.int(0, 1), Some(0x7FFF_0000));
    }
}
