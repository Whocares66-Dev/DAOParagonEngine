//! placeable_interactions (m2da_base 100): the interface's entries for placeable actions.

use super::table;

table! { placeable_interactions = 100 {
    /// The available action's cursor (0x0070CF69, 0x0070CFA6). The GUI keeps its standard cursor where absent.
    cursor_id: Text "CursorID" 0x4F6F860F via hash, absent by reader;
    /// The unavailable action's cursor (0x0070CF73). The GUI keeps its standard cursor where absent.
    disabled_cursor_id: Text "Disabledcursorid" 0xD930276D via hash, absent by reader;
} }
