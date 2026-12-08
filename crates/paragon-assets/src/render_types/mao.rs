use paragon_formats::mao as fmt_mao;

use super::float_text::{g9, joined};
use crate::{Error, Result, profile};

/// A texture in a material's slot.
#[derive(Clone, Debug)]
pub struct MaoTexture {
    pub slot: String,
    pub resource: String,
    /// RequiresID="true": a texture request, not a texture parameter (the builder's branch at 0x0050789C calls
    /// AddTextureRequest 0x00500DF0, which `paragon_core::rendering::material_instance::add_texture_request` is).
    pub requires_id: bool,
}

/// A material's parameter, as written.
#[derive(Clone, Debug)]
pub struct MaoParameter {
    pub kind: String,
    pub name: String,
    pub value: String,
}

/// A material object (`.mao`, XML): its definition, default semantic, textures and parameters.
pub struct Mao(fmt_mao::MaterialObject);

impl Mao {
    pub fn parse(text_bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Mao::parse");
        fmt_mao::read(text_bytes)
            .map(Self)
            .map_err(|e| Error(format!("not a material object: {e}")))
    }

    /// The material definition it uses: "Character.mat".
    pub fn material(&self) -> String {
        self.0.material.clone()
    }

    pub fn semantic(&self) -> String {
        self.0.default_semantic.clone()
    }

    pub fn textures(&self) -> Vec<MaoTexture> {
        self.0
            .textures
            .iter()
            .map(|t| MaoTexture {
                slot: t.slot.clone(),
                resource: t.resource.clone(),
                requires_id: t.requires_id,
            })
            .collect()
    }

    /// Each parameter: the element its value was written as, its name, and its value as the numbers in file order
    /// separated by spaces (`%.9g` each; a SoundType its whole number).
    pub fn parameters(&self) -> Vec<MaoParameter> {
        self.0
            .parameters
            .iter()
            .map(|p| MaoParameter {
                kind: p.value.element().to_owned(),
                name: p.name.clone(),
                value: match &p.value {
                    fmt_mao::Value::Float(v) => g9(*v),
                    fmt_mao::Value::Vector4(v) => joined(v.iter().copied()),
                    fmt_mao::Value::Vector4Array(groups) => joined(groups.iter().flatten().copied()),
                    fmt_mao::Value::Matrix4x4(m) => joined(m.iter().copied()),
                    fmt_mao::Value::SoundType(v) => v.to_string(),
                },
            })
            .collect()
    }
}
