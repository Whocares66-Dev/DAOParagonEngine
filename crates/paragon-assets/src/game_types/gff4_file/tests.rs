use super::Gff4;
use paragon_formats::gff4::Type;
use paragon_formats::gff4_writer::{FieldSpec, Writer};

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
