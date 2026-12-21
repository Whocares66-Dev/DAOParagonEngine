//! Reusable JSON argument parsers for remote / MCP tools (`paragon/mod_tool`).

use serde_json::{Map, Value};

use crate::types::Vec3;

/// Target point or Paragon object ID parsed from a `lookAt`-style JSON argument.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LookTarget {
    Point(Vec3),
    Object(u32),
}

/// Parses a JSON argument string into a JSON object map (empty/whitespace input yields an empty map).
pub fn parse_args_object(args_json: &str, tool: &str) -> Result<Map<String, Value>, String> {
    if args_json.trim().is_empty() {
        return Ok(Map::new());
    }
    let val: Value = serde_json::from_str(args_json).map_err(|e| format!("{tool}: invalid JSON arguments: {e}"))?;
    match val {
        Value::Object(map) => Ok(map),
        _ => Err(format!("{tool}: arguments must be a JSON object.")),
    }
}

/// Parses a finite `f32` JSON number.
pub fn parse_finite_f32(val: &Value, tool: &str, field: &str) -> Result<f32, String> {
    let n = val
        .as_f64()
        .ok_or_else(|| format!("{tool}: `{field}` must be a finite number."))?;
    let f = n as f32;
    if !f.is_finite() {
        return Err(format!("{tool}: `{field}` must be a finite number."));
    }
    Ok(f)
}

/// Parses a 3D world vector in either `{x, y, z}` or `[x, y, z]` JSON form.
pub fn parse_vec3(val: &Value, tool: &str, field: &str) -> Result<Vec3, String> {
    match val {
        Value::Array(arr) if arr.len() == 3 => Ok(Vec3::new(
            parse_finite_f32(&arr[0], tool, field)?,
            parse_finite_f32(&arr[1], tool, field)?,
            parse_finite_f32(&arr[2], tool, field)?,
        )),
        Value::Object(map) => {
            let get = |axis: &str| {
                map.get(axis)
                    .ok_or_else(|| format!("{tool}: `{field}` object must have x, y, and z."))
            };
            Ok(Vec3::new(
                parse_finite_f32(get("x")?, tool, field)?,
                parse_finite_f32(get("y")?, tool, field)?,
                parse_finite_f32(get("z")?, tool, field)?,
            ))
        }
        _ => Err(format!("{tool}: `{field}` must be {{x, y, z}} or [x, y, z].")),
    }
}

/// Parses a Paragon object ID from an integer (`2009`), decimal string (`"2009"`), or hex string (`"0x7d9"`).
pub fn parse_object_id(val: &Value) -> Option<u32> {
    if let Some(n) = val.as_u64() {
        return u32::try_from(n).ok();
    }
    let s = val.as_str()?.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<u32>().ok()
    }
}

/// Parses a target that may be either a Paragon object ID (`"0x7d9"` / `2009`) or a 3D world point.
pub fn parse_look_target(val: &Value, tool: &str, field: &str) -> Result<LookTarget, String> {
    if let Some(id) = parse_object_id(val) {
        Ok(LookTarget::Object(id))
    } else {
        Ok(LookTarget::Point(parse_vec3(val, tool, field)?))
    }
}

/// Parses `{ <field>?: bool }` for toggle-style remote tools, rejecting unknown keys.
pub fn parse_bool_switch(args_json: &str, tool: &str, field: &str) -> Result<Option<bool>, String> {
    let map = parse_args_object(args_json, tool)?;
    for key in map.keys() {
        if key != field {
            return Err(format!(
                "{tool}: unknown argument `{key}`; the only argument is `{field}` (boolean)."
            ));
        }
    }
    match map.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("{tool}: `{field}` must be true, false, or omitted to flip.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_vec3_object_id_and_bool_switch() {
        assert_eq!(
            parse_vec3(&json!([1, 2.5, -3]), "t", "p"),
            Ok(Vec3::new(1.0, 2.5, -3.0))
        );
        assert_eq!(
            parse_vec3(&json!({"x": 4, "y": 5, "z": 6}), "t", "p"),
            Ok(Vec3::new(4.0, 5.0, 6.0))
        );
        assert_eq!(parse_object_id(&json!(2009)), Some(2009));
        assert_eq!(parse_object_id(&json!("0x7d9")), Some(0x7d9));
        assert_eq!(parse_object_id(&json!("2009")), Some(2009));
        assert_eq!(
            parse_look_target(&json!("0x10"), "t", "lookAt"),
            Ok(LookTarget::Object(16))
        );
        assert_eq!(parse_bool_switch("", "t", "on"), Ok(None));
        assert_eq!(parse_bool_switch(r#"{"on": true}"#, "t", "on"), Ok(Some(true)));
        assert!(parse_bool_switch(r#"{"bad": true}"#, "t", "on").is_err());
    }
}
