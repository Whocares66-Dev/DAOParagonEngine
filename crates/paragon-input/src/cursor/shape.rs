use super::STANDARD;

/// What the explore mode answers before it looks at an object (0x0070F600's first two branches).
#[derive(Debug, PartialEq, Eq)]
pub enum Early {
    Name(&'static str),
    Interface,
    /// The pick decides.
    Pick,
}

/// `panning` is the middle button's pan with the tactical camera: whether the grab is under way. `over` and `object`
/// are the pointer over the interface and the cursor object (+0xCC, a portrait's party member or the pick's creature)
/// set.
pub fn early(panning: Option<bool>, over: bool, object: bool, aiming: bool) -> Early {
    if let Some(grabbing) = panning {
        return Early::Name(if grabbing { "panning" } else { "panning1" });
    }
    if over && !object {
        return if aiming {
            Early::Name("standard_targeting")
        } else {
            Early::Interface
        };
    }
    Early::Pick
}

/// The explore mode's choice past [`early`] with no ability aimed (0x0070F7B0-0x007100D6).
#[derive(Debug, PartialEq, Eq)]
pub enum Picked {
    Name(&'static str),
    /// The object's own cursor (`GetObjectCursorName` 0x0070CDA0, at 0x0070FFA6).
    Object(u32),
    /// No cursor set this frame.
    Nothing,
}

/// The select button's held cursor (0x0070F7D3) and the act button's armed one on the ground (0x0070FFD9), the string
/// at 0x00B16978.
pub const STANDARD_PRESSED: &str = "standard_pressed";

/// The ground's cursor where it cannot be walked to (the string at 0x00B166E8, 0x0071009F).
pub const INVALID_MOVE: &str = "invalid_move";

/// `selecting` the select button held (input 0x4B `Pre_Selection`, 0x0070F7CA); `object` the cursor object (+0xCC) with
/// whether `GetObjectById` finds it (0x0070FE39); `walkable` the pick's record set (+0xD0) on ground it may walk to
/// (+0xD4); `move_pressed` the pre-move byte (0x00C35E77).
pub fn explore_pick(selecting: bool, object: Option<(u32, bool)>, walkable: bool, move_pressed: bool) -> Picked {
    if selecting {
        return Picked::Name(STANDARD_PRESSED);
    }
    match object {
        Some((id, true)) => Picked::Object(id),
        Some((_, false)) => Picked::Nothing,
        None if !walkable => Picked::Name(INVALID_MOVE),
        None if move_pressed => Picked::Name(STANDARD_PRESSED),
        None => Picked::Name(STANDARD),
    }
}

/// What a frame of 0x0070F600 does to the explore mode's cursor hover (`animation::look_at::CursorHover`, +0x9C and
/// +0xB0).
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum HoverStep {
    /// Not reached: the pan's name returns first (0x0070F6E2), as do the select button's "standard_pressed"
    /// (0x0070F7EF) and an aimed ability's shapes (0x0070F800 not taken), and a cursor object `GetObjectById` does not
    /// find (0x0070FE39).
    Untouched,
    /// `ClearCursorLookTarget` (0x0070BF00): over the interface with no cursor object (0x0070F735) and on the ground
    /// (0x0070FFC7, 0x0071000F).
    Clear,
    /// The cursor object's countdown (0x0070FE3F to 0x0070FF82).
    Hover,
}

/// The hover's step from what the choice reads in its order: `panning` the pan's branch taken ([`early`]'s `panning`
/// some), `over` the pointer over the interface, `object` the cursor object (+0xCC) set, with whether `GetObjectById`
/// finds it, `selecting` the select button held (input 0x4B `Pre_Selection`) and `aiming` an ability aimed
/// (`g_abilityTargeting`).
pub fn cursor_hover_step(panning: bool, over: bool, object: Option<bool>, selecting: bool, aiming: bool) -> HoverStep {
    if panning {
        return HoverStep::Untouched;
    }
    if over && object.is_none() {
        return HoverStep::Clear;
    }
    if selecting || aiming {
        return HoverStep::Untouched;
    }
    match object {
        Some(true) => HoverStep::Hover,
        Some(false) => HoverStep::Untouched,
        None => HoverStep::Clear,
    }
}

/// Which cursor a mode's `UpdateCursorShape` (its slot 0x70) asks for each frame.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum ModeCursor {
    /// `GameModeExplore`'s (0x0070F600, `GameModeCombat` inheriting it): chosen by what is under the pointer
    /// ([`early`]).
    Pick,
    /// `GameModeDialog`'s (0x0068CD50, a conversation's, a cutscene's and a movie's): the idle cursor ([`Idle`](super::Idle)).
    Idle,
    /// The base `GameMode::UpdateCursorShape` (0x00694800): the empty name (0x00ADEF14) to `GUISystem::SetCursor`
    /// (slot 0x110, 0x00523960), so the interface's own cursor ([`set_cursor`](super::set_cursor)), whatever is under the pointer and
    /// whatever the frame's time.
    Interface,
}

/// `GameMode::UpdateCursorShape` (0x00694800) and its overrides: the cursor `mode` asks for. The base's is every mode
/// that does not override it: the loading, GUI, character creation, party picker, fixed, fly-camera, dead and
/// start-menu modes.
pub fn update_cursor_shape(mode: paragon_types::GameMode) -> ModeCursor {
    use paragon_types::GameMode;
    match mode {
        GameMode::Explore | GameMode::Combat => ModeCursor::Pick,
        GameMode::Dialog | GameMode::Cutscene | GameMode::Movie => ModeCursor::Idle,
        _ => ModeCursor::Interface,
    }
}

#[cfg(test)]
mod tests;
