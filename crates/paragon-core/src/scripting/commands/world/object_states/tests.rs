mod behavior;
mod creature;
mod standing;

use crate::scripting::commands::world::locations::tests::{BENEATH, over};
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::world::World;

/// A getter's answer for `o`, run by the hero above [`BENEATH`]: one int pushed, the stack below kept.
fn answer(w: &mut World, getter: u16, o: u32) -> i32 {
    match over(w, getter, 1, &[O(o)]).as_deref() {
        Some(&[I(BENEATH), I(v)]) => v,
        other => panic!("getter {getter} of {o}: {other:?}"),
    }
}
