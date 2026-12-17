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
    assert_eq!(hash("ID"), 0x66FB_C936);
    assert_eq!(hash("id"), 0x66FB_C936);
    assert_eq!(hash("Worksheet"), 0xABD5_A48D);
    assert_eq!(hash("TargetType"), 0x0F64_2429);
    assert_eq!(hash("USETYPE"), 0xACEF_C4C2);
    assert_eq!(hash(""), 0);
}

/// The table shall give its columns' hashes and field types in the file's order, and a column by its hash shall
/// be the first of that hash (G2DA::FindColumn, 0x004ED160).
#[test]
fn the_columns_are_their_hashes_in_order_and_a_hash_finds_the_first() {
    let t = sample();
    assert_eq!((t.column_count(), t.row_count()), (4, 3));
    let hashes: Vec<u32> = t.columns().iter().map(|c| c.hash).collect();
    // CRC-32 of the lowercase UTF-16LE names, independent of the fixture's hash generator.
    assert_eq!(hashes, [0x66FB_C936, 0xB49C_A166, 0x0A42_FA13, 0xA5B6_D472]);
    assert_eq!(t.columns()[2].field_type, Some(gff4::Type::F32 as u16));
    assert_eq!(t.find_column(hash("label")), Some(1));
    assert_eq!(t.find_column(hash("Missing")), None);
    let repeated = Table::parse(table_bytes(
        &["ID", "Label", "LABEL"],
        &[vec![V::I(1), V::S("first"), V::S("last")]],
    ))
    .unwrap();
    assert_eq!(repeated.string_by_id(1, 0xB49C_A166).as_deref(), Some("first"));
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

#[test]
fn a_terminated_string_stops_at_the_first_nul_and_a_counted_string_trims_only_the_end() {
    let mut bytes = table_bytes(&["ID", "Label"], &[vec![V::I(1), V::S("a\0b🦀\0")]]);
    let table = Table::parse(bytes.clone()).unwrap();
    assert_eq!(table.string(0, 1).as_deref(), Some("a"));
    assert_eq!(table.cell(0, 1), Some(Cell::Text("a\0b🦀".into())));

    let start = table.data + table.dword(table.rows[0], FIRST_CELL + 1).unwrap() as usize + 4;
    bytes[start + 2..start + 4].copy_from_slice(&0xD800u16.to_le_bytes());
    let table = Table::parse(bytes).unwrap();
    assert_eq!(table.string(0, 1).as_deref(), Some("a\u{FFFD}b🦀"));
    assert_eq!(table.cell(0, 1), Some(Cell::Text("a\u{FFFD}b🦀".into())));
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
