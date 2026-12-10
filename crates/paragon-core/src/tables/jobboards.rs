//! One row a chanter board.

use super::table;

table! { jobboards = 115 {
    /// The board builder requires a label.
    label: Text "Label" 0xB49CA166, absent by reader;
    /// The board builder requires a texture.
    texture: Text "Texture" 0xDD5E6F00, absent by reader;
    /// The board builder requires a header string reference.
    header_str_id: Int "HeaderStrID" 0x46E25C69, absent by reader;
} }
