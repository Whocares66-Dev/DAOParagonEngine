//! A material definition (`.mat.xml`): its semantics, each a tree of logic blocks that picks a technique by shader
//! model and detail, the passes of each technique with their shaders and render state, and the parameters of each pass
//! with their defaults.
//!
//! Sources: DAOLib's reading (`src/dao/core/MaterialDefinition.h`, `MaterialDefinition.cpp`), and the GOG executable
//! (`MaterialBuilderXML2`, `0x0050D090` for element start and `0x0050C7E0` for element end; `MaterialLogicBlock`,
//! `0x00507280` to `0x00507437`; `MaterialSemantic`, `0x004F6AB0` to `0x004F6CD0`).

mod parameter;
mod parser;
mod selection;

pub use parameter::{Kind, Matrix, Parameter, Vector4};
pub use parser::{read, read_str};
pub use selection::{SemanticState, defaults, select_technique, semantics, valid};

/// A render pass of a technique.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pass {
    pub name: String,
    pub vertex_shader: String,
    pub pixel_shader: String,
    /// The render state's file, e.g. `"Skin.sta"`.
    pub state: String,
    /// The parameters the pass has: its own and the sets' it refers to, as they stand after the last is made. Plain
    /// parameters come first, then internal ones.
    pub parameters: Vec<Parameter>,
    /// The parameter sets it refers to, by name.
    pub sets: Vec<String>,
    /// The vertex data it requires: `"POSITION"`, `"TEXCOORD0"`.
    pub streams: Vec<String>,
    /// The frame effects whose parameters it takes: `"da_distortion"`.
    pub effects: Vec<String>,
    /// A pass with an `Effect` runs that frame-buffer effect's stages and has no shaders, state, parameters or streams.
    pub effect: String,
    /// The `Stage` ids it lists.
    pub stages: Vec<String>,
}

/// A rendering technique consisting of one or more passes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Technique {
    pub name: String,
    pub passes: Vec<Pass>,
}

/// When a logic block is taken: a shader model, and a detail where one is named.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Test {
    pub shader_model: i32,
    /// `"HIGH"`, `"LOW"`, `"MEDIUM"`; empty for any.
    pub detail: String,
    /// The engine's flags word: `1` shader model 3, `2` shader model 2, `4` HIGH, `8` MEDIUM, `0x10` LOW.
    pub flags: u32,
}

/// A logic block: tests that hold for it and the blocks inside it, or the technique it draws with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    pub note: String,
    pub tests: Vec<Test>,
    /// The first technique; a block with one has no blocks inside it.
    pub technique: Option<Technique>,
    pub children: Vec<Self>,
}

/// A semantic of a material definition.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Semantic {
    pub name: String,
    /// `"Character,Transparent"`; empty where none.
    pub render_class: String,
    /// The first `Logic` of the semantic, the root of its tree.
    pub logic: Option<Block>,
}

/// A reusable set of parameters referenced by passes via `ParameterSetRef`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParameterSet {
    pub name: String,
    pub parameters: Vec<Parameter>,
}

/// A material definition as its file says it, names as written, everything in file order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Definition {
    pub name: String,
    pub sets: Vec<ParameterSet>,
    pub semantics: Vec<Semantic>,
}

impl Definition {
    /// Returns the semantic of a name, matched ignoring case, or `None`, as the engine finds it: of two with exactly
    /// the same name the first counts, and of two differing in case the later.
    pub fn semantic_named(&self, wanted: &str) -> Option<&Semantic> {
        for at in (0..self.semantics.len()).rev() {
            if !dropped(&self.semantics, at) && self.semantics[at].name.eq_ignore_ascii_case(wanted) {
                return Some(&self.semantics[at]);
            }
        }
        None
    }

    /// Returns the semantic the engine takes where none is named: the one named exactly `"Default"`, else the first.
    pub fn default_semantic(&self) -> Option<&Semantic> {
        let mut first = None;
        for at in 0..self.semantics.len() {
            if dropped(&self.semantics, at) {
                continue;
            }
            if self.semantics[at].name == "Default" {
                return Some(&self.semantics[at]);
            }
            if first.is_none() {
                first = Some(&self.semantics[at]);
            }
        }
        first
    }

    /// Returns the parameter set of a name, matched ignoring case, the first of that name; or `None`.
    pub fn set_named(&self, wanted: &str) -> Option<&ParameterSet> {
        self.sets.iter().find(|s| s.name.eq_ignore_ascii_case(wanted))
    }

    /// Returns a parameter of a pass by name (case-sensitive), or `None`; the pass's own and its sets' are in it.
    pub fn parameter_in<'a>(pass: &'a Pass, wanted: &str) -> Option<&'a Parameter> {
        pass.parameters.iter().find(|p| p.name == wanted)
    }
}

fn dropped(semantics: &[Semantic], at: usize) -> bool {
    let own = &semantics[at].name;
    semantics[..at].iter().any(|earlier| earlier.name == *own)
}

#[cfg(test)]
mod tests;
