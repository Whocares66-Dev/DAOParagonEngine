use paragon_core::rendering::material_instance::ParameterKind;

/// A morph node's material parameter as its file gives it: a texture's name, a parameter's vectors (one for a
/// Vector4 parameter), a float.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::world::level) enum MorphValue {
    Texture(String),
    Vectors(Vec<[f32; 4]>),
    Float(f32),
}

/// A morph node's material parameters, or a mesh node's instance's own, by kind and name in lower case.
pub(in crate::world::level) type MorphNodeParameters =
    paragon_core::rendering::material_instance::Parameters<MorphValue>;

/// The most vectors a morph node's vector parameter is a Vector4 parameter with, its first; one of more is a Vector4
/// array (`Morph::ReadNode`'s `CMP ..., 1` and `JBE` at 0x00588F19).
const MORPH_VECTOR4_MOST: usize = 1;

/// A morph node's material object by kind (`Morph::ReadNode` 0x00588A60): each float a float parameter, each vector
/// list with any vectors a Vector4 parameter or a Vector4 array by its count ([`MORPH_VECTOR4_MOST`]; one with none
/// sets nothing), each texture whose name is not empty a texture parameter (0x0058905E).
pub(in crate::world::level) fn morph_node_parameters(read: paragon_assets::MorphParameters) -> MorphNodeParameters {
    let mut node = MorphNodeParameters::new();
    for (mut name, value) in read.floats {
        name.make_ascii_lowercase();
        node.insert((ParameterKind::Float, name), MorphValue::Float(value));
    }
    for (mut name, vectors) in read.vectors.into_iter().filter(|(_, v)| !v.is_empty()) {
        let kind = if vectors.len() <= MORPH_VECTOR4_MOST {
            ParameterKind::Vector4
        } else {
            ParameterKind::Vector4Array
        };
        name.make_ascii_lowercase();
        node.insert((kind, name), MorphValue::Vectors(vectors));
    }
    for (mut name, texture) in read.textures.into_iter().filter(|(_, t)| !t.is_empty()) {
        name.make_ascii_lowercase();
        node.insert((ParameterKind::Texture, name), MorphValue::Texture(texture));
    }
    node
}
