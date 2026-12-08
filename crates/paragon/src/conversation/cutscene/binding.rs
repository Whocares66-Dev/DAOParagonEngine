//! The cutscene's actors bound to the area's creatures and released, and the area held and let go on.

mod bind;
mod drawings;
mod release;
#[cfg(test)]
mod tests;
mod visibility;

pub(super) use bind::bind;
#[cfg(test)]
use bind::record_bind;
pub(crate) use drawings::{Drawings, on_entity};
pub(super) use release::release;
pub(super) use visibility::set_visible;
