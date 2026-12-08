use super::Gff4;
use paragon_formats::gff4::{LIST, Type};
use paragon_formats::gff4_writer::{FieldSpec, Writer};

#[test]
fn editor_round_trips_utf16_and_float_bits() {
    const NAME: u32 = 1;
    const VECTOR: u32 = 2;
    const FLOATS: u32 = 3;
    let mut writer = Writer::new("TEST", "V1.0");
    let root = writer.root(
        "root",
        &[
            FieldSpec::scalar(NAME, Type::String),
            FieldSpec::scalar(VECTOR, Type::Vector4),
            FieldSpec::typed(FLOATS, Type::F32, LIST),
        ],
    );
    writer.string(root, NAME, "original");
    writer.floats(root, FLOATS, &[-0.0, 2.5]);
    let bytes = writer.save();
    let file = Gff4::parse(&bytes).unwrap();
    let root = file.root().unwrap();
    let mut editor = file.editor().unwrap();
    assert_eq!(editor.bytes(), bytes);
    assert!(editor.string(&root, NAME, "Forêt 🐉"));
    assert!(editor.floats(&root, VECTOR, &[-0.0, 0.5, 1.0, 3.0]));

    let edited = Gff4::parse(&editor.bytes()).unwrap();
    let edited_root = edited.root().unwrap();
    assert_eq!(edited_root.string(NAME).as_deref(), Some("Forêt 🐉"));
    assert_eq!(edited_root.float(VECTOR).unwrap().to_bits(), (-0.0f32).to_bits());
    assert_eq!(edited_root.floats(VECTOR), [-0.0, 0.5, 1.0, 3.0]);
    assert_eq!(edited_root.float_list(FLOATS), [-0.0, 2.5]);
    assert_eq!(root.string(NAME).as_deref(), Some("original"));
}

#[test]
fn first_float_requires_the_complete_vector() {
    const VECTOR: u32 = 1;
    let mut writer = Writer::new("TEST", "V1.0");
    let root = writer.root("root", &[FieldSpec::scalar(VECTOR, Type::Vector4)]);
    writer.vector4(root, VECTOR, [1.0, 2.0, 3.0, 4.0]);
    let mut bytes = writer.save();
    bytes.pop();
    let file = Gff4::parse(&bytes).unwrap();
    let root = file.root().unwrap();
    assert_eq!(root.float(VECTOR), None);
    assert!(root.floats(VECTOR).is_empty());
}
