//! Reflection-driven ECS serialization, nested field patching, type schema introspection,
//! and mod read/write access policy backed by Bevy's [`bevy_ecs::reflect::AppTypeRegistry`].

use std::any::TypeId;
use std::collections::BTreeSet;

use bevy_ecs::component::Components;
use bevy_ecs::reflect::{ReflectComponent, ReflectResource};
use bevy_ecs::resource::Resource;
use bevy_reflect::enums::VariantInfo;
use bevy_reflect::serde::{TypedReflectDeserializer, TypedReflectSerializer};
use bevy_reflect::{GetPath, ParsedPath, PartialReflect, Reflect, TypeInfo, TypeRegistration, TypeRegistry};
use serde::de::DeserializeSeed;
use serde_json::{Map, Value, json};

/// Returns `true` for namespaced dynamic mod type names (e.g. `"photo_cam:state"`),
/// distinguishing them unambiguously from Rust type paths (which use `::`).
#[inline]
pub fn is_custom_mod_type(path: &str) -> bool {
    path.contains(':') && !path.contains("::")
}

/// Controls which reflected native Bevy components and resources WASM mods may mutate.
///
/// - **Reads**: Every reflected `Component` and `Resource` registered in `AppTypeRegistry` is readable.
/// - **Component writes**: Mutable reflected components are writable by default unless explicitly
///   denied (for example internal ownership components like `ModOwnedEntity` and `ModComponents`).
/// - **Resource writes**: Engine singleton resources are read-only by default unless explicitly
///   opted in via [`Self::allow_resource_write`]; namespaced dynamic `"mod:key"` resources are
///   always writable.
#[derive(Resource, Default, Debug, Clone)]
pub struct ModReflectPolicy {
    denied_components: BTreeSet<TypeId>,
    writable_resources: BTreeSet<TypeId>,
}

impl ModReflectPolicy {
    /// Marks a reflected component type as read-only for WASM mods.
    pub fn deny_component_write<C: 'static>(&mut self) -> &mut Self {
        self.denied_components.insert(TypeId::of::<C>());
        self
    }

    /// Explicitly marks a reflected engine resource type as writable for WASM mods.
    pub fn allow_resource_write<R: 'static>(&mut self) -> &mut Self {
        self.writable_resources.insert(TypeId::of::<R>());
        self
    }

    /// Whether a reflected component with `type_id` may be mutated by WASM mods.
    pub fn is_component_writable(&self, type_id: TypeId, components: &Components) -> bool {
        if self.denied_components.contains(&type_id) {
            return false;
        }
        // If registered in the world, honor Bevy's `ComponentMutability`.
        if let Some(comp_id) = components.get_valid_id(type_id)
            && let Some(info) = components.get_info(comp_id)
        {
            return info.mutable();
        }
        true
    }

    /// Whether a reflected native resource with `type_id` may be mutated by WASM mods.
    pub fn is_resource_writable(&self, type_id: TypeId) -> bool {
        self.writable_resources.contains(&type_id)
    }
}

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

/// Deserializes a JSON payload into a `Box<dyn PartialReflect>` matching `registration`.
pub fn deserialize_reflect(
    json_str: &str,
    registration: &TypeRegistration,
    registry: &TypeRegistry,
) -> Result<Box<dyn PartialReflect>, String> {
    let mut de = serde_json::Deserializer::from_str(json_str);
    let seed = TypedReflectDeserializer::new(registration, registry);
    seed.deserialize(&mut de)
        .map_err(|e| format!("failed to deserialize `{}`: {e}", registration.type_info().type_path()))
}

/// Applies a JSON value patch to a nested field path (e.g. `"position.z"`, `"map_note.enabled"`)
/// inside a mutable reflected ECS component or resource.
pub fn apply_field_patch(
    target: &mut dyn Reflect,
    field_path: &str,
    json_str: &str,
    registry: &TypeRegistry,
) -> Result<(), String> {
    let parsed = ParsedPath::parse(field_path).map_err(|e| format!("invalid field path {field_path:?}: {e}"))?;
    let field = target
        .reflect_path_mut(&parsed)
        .map_err(|e| format!("field path {field_path:?} not found: {e}"))?;
    let type_info = field
        .get_represented_type_info()
        .ok_or_else(|| format!("field {field_path:?} has no represented type info"))?;
    let registration = registry.get(type_info.type_id()).ok_or_else(|| {
        format!(
            "field type `{}` is not registered in AppTypeRegistry",
            type_info.type_path()
        )
    })?;
    let patch = deserialize_reflect(json_str, registration, registry)?;
    field
        .try_apply(patch.as_ref())
        .map_err(|e| format!("failed to apply patch at {field_path:?}: {e}"))
}

/// Patches a nested dot-separated field inside a JSON string (for dynamic `"mod:type"` components/resources).
pub fn patch_json_field(existing_json: &str, field_path: &str, patch_json: &str) -> Result<String, String> {
    let mut root: Value =
        serde_json::from_str(existing_json).map_err(|e| format!("existing dynamic payload is not valid JSON: {e}"))?;
    let replacement: Value =
        serde_json::from_str(patch_json).map_err(|e| format!("patch value is not valid JSON: {e}"))?;

    let segments: Vec<&str> = field_path.split('.').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        return serde_json::to_string(&replacement).map_err(|e| e.to_string());
    }

    let mut cur = &mut root;
    for (i, seg) in segments.iter().enumerate() {
        let is_last = i + 1 == segments.len();
        match cur {
            Value::Object(map) => {
                if is_last {
                    map.insert((*seg).to_owned(), replacement);
                    return serde_json::to_string(&root).map_err(|e| e.to_string());
                }
                cur = map
                    .get_mut(*seg)
                    .ok_or_else(|| format!("JSON field segment {seg:?} not found in {field_path:?}"))?;
            }
            Value::Array(arr) => {
                let idx: usize = seg
                    .parse()
                    .map_err(|_| format!("invalid array index {seg:?} in {field_path:?}"))?;
                let slot = arr
                    .get_mut(idx)
                    .ok_or_else(|| format!("array index {idx} out of bounds in {field_path:?}"))?;
                if is_last {
                    *slot = replacement;
                    return serde_json::to_string(&root).map_err(|e| e.to_string());
                }
                cur = slot;
            }
            _ => {
                return Err(format!(
                    "cannot traverse segment {seg:?} of {field_path:?} through non-container JSON value"
                ));
            }
        }
    }
    serde_json::to_string(&root).map_err(|e| e.to_string())
}

/// Produces a self-describing JSON schema for a registered reflected type.
pub fn describe_type_schema(reg: &TypeRegistration, policy: &ModReflectPolicy, components: &Components) -> String {
    let info = reg.type_info();
    let type_id = reg.type_id();
    let is_resource = reg.data::<ReflectResource>().is_some();
    let is_component = reg.data::<ReflectComponent>().is_some() && !is_resource;
    let writable = if is_resource {
        policy.is_resource_writable(type_id)
    } else if is_component {
        policy.is_component_writable(type_id, components)
    } else {
        false
    };

    let mut root = Map::new();
    root.insert("type_path".to_owned(), json!(info.type_path()));
    root.insert("short_path".to_owned(), json!(info.type_path_table().short_path()));
    root.insert("is_component".to_owned(), json!(is_component));
    root.insert("is_resource".to_owned(), json!(is_resource));
    root.insert("writable".to_owned(), json!(writable));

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
