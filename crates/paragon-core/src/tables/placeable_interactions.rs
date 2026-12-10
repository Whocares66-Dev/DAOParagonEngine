//! placeable_interactions (m2da_base 100, Placeable Interactions): one row an action a placeable's state offers
//! (`CCPlaceable::RefreshActionLabels` 0x0074C760) and its interface cursors.

use super::table;

table! { placeable_interactions = 100 {
    /// The available action's cursor (0x0070CF69, 0x0070CFA6). The GUI keeps its standard cursor where absent.
    cursor_id: Text "CursorID" 0x4F6F860F via hash, absent by reader;
    /// The unavailable action's cursor (0x0070CF73). The GUI keeps its standard cursor where absent.
    disabled_cursor_id: Text "Disabledcursorid" 0xD930276D via hash, absent by reader;
    /// The talk table's string of the enabled action's label; 0 where absent, falling back to `Label`
    /// (`CCPlaceable::RefreshActionLabels` 0x0074C760).
    str_ref: Int "StrRef" 0x406341BE, absent 0;
    /// The talk table's string of the disabled action's label; 0 where absent, falling back to `DisabledLabel`
    /// (`CCPlaceable::RefreshActionLabels` 0x0074C760).
    disabled_str_ref: Int "DisabledStrRef" 0x7DFDDC63, absent 0;
    /// The enabled action's fallback label where `StrRef` is 0; empty where absent (`CCPlaceable::RefreshActionLabels`
    /// 0x0074C760).
    label: Text "Label" 0xB49CA166, absent "";
    /// The disabled action's fallback label where `DisabledStrRef` is 0; empty where absent
    /// (`CCPlaceable::RefreshActionLabels` 0x0074C760).
    disabled_label: Text "DisabledLabel" 0xD528BDC9, absent "";
} }
