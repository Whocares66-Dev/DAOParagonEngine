mod lookups;
mod melee_ring;
mod names;
mod perception;
mod plots;
mod teams;
mod visual_effects;

use crate::scripting::value::Value;
use std::sync::Arc;

fn text(s: &str) -> Value {
    Value::String(Arc::from(s))
}
