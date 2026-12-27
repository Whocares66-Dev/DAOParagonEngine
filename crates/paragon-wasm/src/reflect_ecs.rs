//! Read-only reflection-driven ECS serialization and type schema introspection
//! backed by Bevy's [`bevy_ecs::reflect::AppTypeRegistry`].

use bevy_ecs::reflect::{ReflectComponent, ReflectResource};
use bevy_reflect::enums::VariantInfo;
use bevy_reflect::serde::TypedReflectSerializer;
use bevy_reflect::{Reflect, TypeInfo, TypeRegistration, TypeRegistry};
use serde_json::{Map, Value, json};

/// Resolves a full Rust type path (e.g. `"paragon_core::world::state::object::place::Place"`)
/// or unique short name (e.g. `"Place"`, `"State<GameMode>"`) in `registry`.
pub fn resolve_type_registration<'a>(registry: &'a TypeRegistry, type_path: &str) -> Option<&'a TypeRegistration> {
    registry
        .get_with_type_path(type_path)
        .or_else(|| registry.get_with_short_type_path(type_path))
}

/// Lists all registered reflected Bevy ECS components and resources in deterministic sorted order.
pub fn list_ecs_types(registry: &TypeRegistry) -> Vec<String> {
    let mut paths: Vec<String> = registry
        .iter()
        .filter(|reg| reg.data::<ReflectComponent>().is_some() || reg.data::<ReflectResource>().is_some())
        .map(|reg| reg.type_info().type_path().to_owned())
        .collect();
    paths.sort();
    paths
}

/// Serializes any reflected ECS value to JSON without an outer type-path wrapper.
pub fn serialize_reflect(value: &dyn Reflect, registry: &TypeRegistry) -> Result<String, String> {
    let serializer = TypedReflectSerializer::new(value, registry);
    serde_json::to_string(&serializer).map_err(|e| format!("failed to serialize reflected value: {e}"))
}

/// Produces a self-describing JSON schema for a registered reflected type.
pub fn describe_type_schema(reg: &TypeRegistration) -> String {
    let info = reg.type_info();
    let is_resource = reg.data::<ReflectResource>().is_some();
    let is_component = reg.data::<ReflectComponent>().is_some() && !is_resource;

    let mut root = Map::new();
    root.insert("type_path".to_owned(), json!(info.type_path()));
    root.insert("short_path".to_owned(), json!(info.type_path_table().short_path()));
    root.insert("is_component".to_owned(), json!(is_component));
    root.insert("is_resource".to_owned(), json!(is_resource));

    match info {
        TypeInfo::Struct(s) => {
            root.insert("kind".to_owned(), json!("struct"));
            let mut fields = Map::new();
            for field in s.iter() {
                fields.insert(field.name().to_owned(), json!(field.type_path()));
            }
            root.insert("fields".to_owned(), Value::Object(fields));
        }
        TypeInfo::TupleStruct(ts) => {
            root.insert("kind".to_owned(), json!("tuple_struct"));
            let fields: Vec<Value> = ts.iter().map(|f| json!(f.type_path())).collect();
            root.insert("fields".to_owned(), Value::Array(fields));
        }
        TypeInfo::Enum(e) => {
            root.insert("kind".to_owned(), json!("enum"));
            let mut variants = Map::new();
            for variant in e.iter() {
                let desc = match variant {
                    VariantInfo::Unit(_) => json!("unit"),
                    VariantInfo::Tuple(tv) => {
                        let types: Vec<Value> = tv.iter().map(|f| json!(f.type_path())).collect();
                        json!({ "tuple": types })
                    }
                    VariantInfo::Struct(sv) => {
                        let mut fields = Map::new();
                        for f in sv.iter() {
                            fields.insert(f.name().to_owned(), json!(f.type_path()));
                        }
                        json!({ "struct": fields })
                    }
                };
                variants.insert(variant.name().to_owned(), desc);
            }
            root.insert("variants".to_owned(), Value::Object(variants));
        }
        TypeInfo::Tuple(t) => {
            root.insert("kind".to_owned(), json!("tuple"));
            let fields: Vec<Value> = t.iter().map(|f| json!(f.type_path())).collect();
            root.insert("fields".to_owned(), Value::Array(fields));
        }
        TypeInfo::List(l) => {
            root.insert("kind".to_owned(), json!("list"));
            root.insert("item".to_owned(), json!(l.item_ty().path()));
        }
        TypeInfo::Array(a) => {
            root.insert("kind".to_owned(), json!("array"));
            root.insert("item".to_owned(), json!(a.item_ty().path()));
            root.insert("len".to_owned(), json!(a.capacity()));
        }
        TypeInfo::Map(m) => {
            root.insert("kind".to_owned(), json!("map"));
            root.insert("key".to_owned(), json!(m.key_ty().path()));
            root.insert("value".to_owned(), json!(m.value_ty().path()));
        }
        TypeInfo::Set(s) => {
            root.insert("kind".to_owned(), json!("set"));
            root.insert("value".to_owned(), json!(s.value_ty().path()));
        }
        TypeInfo::Opaque(_) => {
            root.insert("kind".to_owned(), json!("opaque"));
        }
    }

    Value::Object(root).to_string()
}
