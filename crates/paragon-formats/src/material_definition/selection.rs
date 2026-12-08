use super::{Block, Definition, Kind, Parameter, Pass, Semantic, Technique};

/// A semantic of a material as the engine builds it: the technique it draws with, and whether it is valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SemanticState<'a> {
    pub semantic: &'a Semantic,
    pub technique: Option<&'a Technique>,
    pub valid: bool,
}

fn pass_valid(pass: &Pass) -> bool {
    if !pass.effect.is_empty() {
        return true;
    }
    if pass.vertex_shader.is_empty() || pass.pixel_shader.is_empty() {
        return false;
    }
    for (i, parameter) in pass.parameters.iter().enumerate().filter(|(_, p)| !p.internal) {
        if !parameter.valid() {
            return false;
        }
        let stage = (parameter.kind_of() == Kind::Texture)
            .then(|| parameter.stage_number())
            .flatten();
        for other in pass.parameters[i + 1..].iter().filter(|p| !p.internal) {
            let same_stage = stage.is_some() && other.kind_of() == Kind::Texture && stage == other.stage_number();
            if parameter.name == other.name || same_stage {
                return false;
            }
        }
    }
    true
}

fn technique_valid(technique: &Technique) -> bool {
    !technique.passes.is_empty() && technique.passes.iter().all(pass_valid)
}

fn block_valid(block: &Block) -> bool {
    if let Some(technique) = &block.technique
        && (!block.children.is_empty() || !technique_valid(technique))
    {
        return false;
    }
    block.children.iter().all(block_valid)
}

fn flags_of(block: &Block) -> u32 {
    block.tests.iter().fold(0u32, |acc, t| acc | t.flags)
}

fn tests_pass(flags: u32, level: i32, shader_model_3: bool) -> bool {
    let mut pass = true;
    if flags & 3 != 0 {
        if flags & 2 != 0 && level != 0 {
            pass = !shader_model_3;
        }
        if flags & 1 != 0 {
            if level == 0 {
                return false;
            }
            pass = pass && shader_model_3;
        }
        if !pass {
            return false;
        }
    }
    if flags & 0x1C != 0 {
        let mut admits = 0u32;
        if level >= 3 {
            admits |= flags & 4;
        }
        if level >= 2 {
            admits |= flags & 8;
        }
        if level >= 1 {
            admits |= flags & 0x10;
        }
        if !(1..=3).contains(&level) {
            admits = 0;
        }
        pass = admits != 0;
    }
    pass
}

fn select<'a>(
    block: &'a Block,
    level: i32,
    shader_model_3: bool,
    loads: &impl Fn(&Technique) -> bool,
) -> Option<&'a Technique> {
    if !tests_pass(flags_of(block), level, shader_model_3) {
        return None;
    }
    if let Some(technique) = &block.technique {
        return loads(technique).then_some(technique);
    }
    for child in &block.children {
        if let Some(chosen) = select(child, level, shader_model_3, loads) {
            return Some(chosen);
        }
    }
    None
}

fn technique_of<'a>(
    semantic: &'a Semantic,
    detail_level: i32,
    shader_model_3: bool,
    loads: &impl Fn(&Technique) -> bool,
) -> Option<&'a Technique> {
    let logic = semantic.logic.as_ref()?;
    if semantic.name.is_empty() || !block_valid(logic) {
        return None;
    }
    select(logic, detail_level, shader_model_3, loads)
}

/// Returns the technique the engine draws a semantic with, or `None` where it draws nothing.
///
/// - `semantic`: the semantic's name; empty for the default.
/// - `detail_level`: graphics detail level (`0` lowest, `3` highest).
/// - `shader_model_3`: whether the device has shader model 3; otherwise taken as shader model 2.
/// - `loads`: answers whether a technique's passes load (pass `|_| true` to accept every technique).
pub fn select_technique<'a>(
    definition: &'a Definition,
    semantic: &str,
    detail_level: i32,
    shader_model_3: bool,
    loads: impl Fn(&Technique) -> bool,
) -> Option<&'a Technique> {
    let chosen = if semantic.is_empty() {
        definition.default_semantic()
    } else {
        definition.semantic_named(semantic)
    }?;
    technique_of(chosen, detail_level, shader_model_3, &loads)
}

/// Returns every semantic of a material, in file order, with its technique and whether it is valid, as
/// [`select_technique`] judges each.
pub fn semantics<'a>(
    definition: &'a Definition,
    detail_level: i32,
    shader_model_3: bool,
    loads: impl Fn(&Technique) -> bool,
) -> Vec<SemanticState<'a>> {
    definition
        .semantics
        .iter()
        .map(|semantic| {
            let technique = technique_of(semantic, detail_level, shader_model_3, &loads);
            SemanticState {
                semantic,
                technique,
                valid: technique.is_some(),
            }
        })
        .collect()
}

/// Returns whether the engine takes a material as valid: it has at least one valid semantic.
pub fn valid(
    definition: &Definition,
    detail_level: i32,
    shader_model_3: bool,
    loads: impl Fn(&Technique) -> bool,
) -> bool {
    // Visit every semantic in order so `loads` sees the same techniques as it does in `semantics`.
    definition.semantics.iter().fold(false, |valid, semantic| {
        valid | technique_of(semantic, detail_level, shader_model_3, &loads).is_some()
    })
}

/// Returns the parameters a material object takes its defaults from, one of each kind and name, in the order the
/// engine visits them: the semantics, the passes of each one's technique, and the parameters of each pass, each last
/// to first, a name of a kind taken at its first visit.
pub fn defaults<'a>(
    definition: &'a Definition,
    detail_level: i32,
    shader_model_3: bool,
    loads: impl Fn(&Technique) -> bool,
) -> Vec<&'a Parameter> {
    let mut taken: Vec<&'a Parameter> = Vec::new();
    for semantic in definition.semantics.iter().rev() {
        let Some(technique) = technique_of(semantic, detail_level, shader_model_3, &loads) else {
            continue;
        };
        for pass in technique.passes.iter().rev() {
            for p in pass.parameters.iter().rev() {
                let kind = p.kind_of();
                if kind != Kind::Unknown && !taken.iter().any(|t| t.kind_of() == kind && t.name == p.name) {
                    taken.push(p);
                }
            }
        }
    }
    taken
}
