//! The cutscene's actors bound to the area's creatures and released, and the area held and let go on.

mod bind;
mod drawings;
mod release;
#[cfg(test)]
mod tests;
mod visibility;

#[cfg(test)]
use bind::record_bind;
pub(super) use bind::{bind, take_drawing};
pub(crate) use drawings::{Drawings, on_entity};
pub(super) use release::release;
pub(super) use visibility::set_visible;
