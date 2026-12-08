//! CPU PhysX queries over static physics and placeable shapes decoded by `paragon_formats::collision`
//! (native/paragon_native.h, "Collision scene").

mod queries;
mod scene;
mod sys;
mod types;

#[cfg(test)]
mod tests;

pub use types::{ControllerMove, ControllerMoved, Hit, SweepHit, TreeActor, TreeObject};

use crate::Error;
use std::ffi::{CStr, c_char};

/// The native layer's last failure sentence.
fn last_error() -> Error {
    // SAFETY: a thread-local NUL-terminated string the native layer owns, or null.
    let p: *const c_char = unsafe { sys::dl_last_error() };
    if p.is_null() {
        return Error(String::new());
    }
    Error(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
}

/// A level's static shapes and placeables, with PhysX cooked meshes and analytic primitives; a ray meets a shape when
/// `bits0 & mask != 0`. The game's space, z up.
pub struct Collision(*mut sys::DlCollision);

// The scene is only written through &mut self; casts read it without shared state.
unsafe impl Send for Collision {}
unsafe impl Sync for Collision {}

impl Drop for Collision {
    fn drop(&mut self) {
        unsafe { sys::dl_collision_free(self.0) }
    }
}

impl Default for Collision {
    fn default() -> Self {
        Self::new()
    }
}

impl Collision {
    /// An empty scene: no ray meets anything.
    pub fn new() -> Self {
        Self(unsafe { sys::dl_collision_new() })
    }
}
