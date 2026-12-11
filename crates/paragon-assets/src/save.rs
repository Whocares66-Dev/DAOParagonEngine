//! Filesystem save-slot discovery (`Characters/<name>/Saves/<slot>/*.das`).
//!
//! The canonical save-file data model and `.das` reader/writer live in [`paragon_formats::save`].

mod paths;

pub use paths::*;
