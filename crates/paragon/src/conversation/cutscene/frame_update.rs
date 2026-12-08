//! The cutscene frame systems, from skip requests through playback and release.

mod drawing;
mod media;
mod settle;
mod skip;
#[cfg(test)]
mod tests;
mod timeline;

pub(crate) use settle::settle;
pub(super) use skip::skip;
pub(super) use timeline::update;
