use paragon_formats::gff3;

/// An area's own VarTable by type.
#[derive(Clone, Debug, Default)]
pub struct AreaVars {
    pub ints: Vec<(String, i64)>,
    pub floats: Vec<(String, f32)>,
    /// (name, type, text): type 3 a string, 12 a resource.
    pub texts: Vec<(String, u8, String)>,
}

enum Value<'a> {
    Int(i32),
    Float(f32),
    Text(&'a [u8]),
}

impl AreaVars {
    /// A VarTable as core's `area::Variables` reads it: Name (a String or a ResRef), and Value as an Int,
    /// Float or String by its own field type. A text keeps its Type byte; an entry without a value is skipped.
    /// The first valid entry named AREA_ID gives the row of areadata.gda if it holds an int (core's Area::Int).
    pub(super) fn read(s: &gff3::Struct<'_>) -> (Self, Option<i32>) {
        let mut out = Self::default();
        let mut area_id = None;
        for entry in super::list_entries(s, "VarTable") {
            let value = entry
                .i32("Value")
                .map(Value::Int)
                .or_else(|| entry.f32("Value").map(Value::Float))
                .or_else(|| entry.string("Value").map(Value::Text));
            let Some(value) = value else {
                continue;
            };
            let name = entry.text("Name").unwrap_or_default();
            if area_id.is_none() && name == "AREA_ID" {
                area_id = Some(if let Value::Int(int) = value { Some(int) } else { None });
            }
            match value {
                Value::Int(int) => out.ints.push((name, i64::from(int))),
                Value::Float(float) => out.floats.push((name, float)),
                Value::Text(text) => {
                    let kind = entry.u8("Type").unwrap_or(0);
                    out.texts.push((name, kind, String::from_utf8_lossy(text).into_owned()));
                }
            }
        }
        (out, area_id.flatten())
    }
}
