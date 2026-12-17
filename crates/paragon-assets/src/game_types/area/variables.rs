use paragon_formats::{area, template::Variable};

/// An area's own VarTable by type.
#[derive(Clone, Debug, Default)]
pub struct AreaVars {
    pub ints: Vec<(String, i64)>,
    pub floats: Vec<(String, f32)>,
    /// (name, type, text): type 3 a string, 12 a resource.
    pub texts: Vec<(String, u8, String)>,
}

impl AreaVars {
    /// Group already decoded setters for core. Object and structured locals are not represented by AreaVars.
    pub(super) fn read(entries: Vec<area::Variable>) -> Self {
        let mut out = Self::default();
        for area::Variable { name, kind, value } in entries {
            match value {
                Variable::Int(int) => out.ints.push((name, i64::from(int))),
                Variable::Float(float) => out.floats.push((name, float)),
                Variable::String(text) | Variable::Resource(text) => out.texts.push((name, kind, text)),
                Variable::Object | Variable::Other(_) => {}
            }
        }
        out
    }
}
