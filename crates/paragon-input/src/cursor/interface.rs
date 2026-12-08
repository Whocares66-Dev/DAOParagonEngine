/// The interface's own cursor (`GUISystem` +0x104, "standard" from its constructor, 0x00524379).
pub const STANDARD: &str = "standard";

/// `GUISystem::SetCursor` 0x00523960: the name the platform's set (slot 0x3C, 0x00415490) is given for `name`. The
/// empty name (0x00ADEF14, compared exactly) is the interface's own cursor, `interface` (`GUISystem` +0x104), passed as
/// it is, itself empty included; any other name is passed unchanged.
pub fn set_cursor<'a>(name: &'a str, interface: &'a str) -> &'a str {
    if name.is_empty() { interface } else { name }
}

/// The interface's default cursor (`GUISystem` +0x104), as `ScaleformManager::Update` (0x00516760) sets it each frame
/// through the GUI system's slot 0x114 (`DragonAgeGUISystem::SetDefaultCursorName` 0x0060BBC0):
/// - with the pointer over no movie and no movie holding a button (`MouseOverInterface` 0x00511420): "standard";
/// - else the cursor its capture movie (the one that took a press, +0xA0) last asked for through `SetCursor`
///   (0x0051C420), or, where there is none, that of the topmost movie under the pointer (the back of the manager's hit
///   list, +0x80); with neither, nothing is set and the last one stays (even while dragging);
/// - each name set goes through [`set_default_cursor_name`], which makes it "hand2" while the interface drags.
///
/// So a movie's own rollover cursor (the quickbar's "Hand", a text field's "ibeam") reaches the screen only where a
/// mode asks for the empty name: over the interface in explore and combat ([`early`](super::early)), and always in the modes of the
/// base `GameMode`.
pub fn interface_default(
    under: bool,
    capture: Option<String>,
    topmost: Option<String>,
    dragging: bool,
    mut kept: String,
) -> String {
    if under || capture.is_some() {
        return capture
            .or(topmost)
            .map_or(kept, |asked| set_default_cursor_name(asked, dragging));
    }
    kept.clear();
    kept.push_str(if dragging { DRAG_CURSOR } else { STANDARD });
    kept
}

/// The cursor a drag in the interface shows: the closed hand (the literal 0x00B02CB4 that 0x0060BBC0 pushes).
pub const DRAG_CURSOR: &str = "hand2";

/// `GUI::DragonAgeGUISystem::SetDefaultCursorName` (0x0060BBC0), the GUI system's slot 0x114: the name the interface's
/// default cursor (`GUISystem` +0x104, stored whole by `GUISystem::SetDefaultCursorName` 0x005239B0) becomes. While the
/// interface is dragging (`GUI.Dragging`, the attribute at +0x194, read by 0x00838210) it is [`DRAG_CURSOR`], whatever
/// is given; else the name given.
pub fn set_default_cursor_name(mut name: String, dragging: bool) -> String {
    if dragging {
        name.clear();
        name.push_str(DRAG_CURSOR);
    }
    name
}

#[cfg(test)]
mod tests;
