//! The mouse cursor's rules: which cursor a frame asks for (`SetCursorByName` 0x00415490, `SetCursor` 0x00523960), the
//! pointer hidden when still in a conversation, and a `.cur` file's picture. The app's input/cursor.rs keeps the window's
//! cursor and the files.

/// The interface's own cursor (`GUISystem` +0x104, "standard" from its constructor, 0x00524379).
pub const STANDARD: &str = "standard";

/// A `.cur` file's first image as RGBA, its size and its hotspot: the ICONDIR (type 2, a cursor), its first entry's
/// hotspot and offset, and there a BITMAPINFOHEADER of 1, 4, 8, 24 or 32 bits a pixel, the height counting the AND mask
/// below the colours, both bottom-up with rows padded to four bytes. A pixel the mask sets is transparent; a 32-bit
/// image's own alpha is taken where the mask leaves it. A PNG entry is not read.
pub fn read_cur(b: &[u8]) -> Option<(Vec<u8>, (u32, u32), (u16, u16))> {
    let u16_at = |o: usize| Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?));
    let u32_at = |o: usize| Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?));
    if u16_at(2)? != 2 || u16_at(4)? == 0 {
        return None;
    }
    let hotspot = (u16_at(10)?, u16_at(12)?);
    let at = u32_at(18)? as usize;
    let header = u32_at(at)? as usize;
    let width = u32_at(at + 4)?;
    let height = u32_at(at + 8)? / 2;
    let bits = u32::from(u16_at(at + 14)?);
    if u32_at(at + 16)? != 0 || width == 0 || height == 0 || width > 256 || height > 256 {
        return None;
    }
    let used = u32_at(at + 32)?;
    let colours = if bits <= 8 {
        if used == 0 { 1 << bits } else { used as usize }
    } else {
        0
    };
    let palette = at + header;
    let pixels = palette + colours * 4;
    let stride = (width * bits).div_ceil(32) as usize * 4;
    let mask_at = pixels + stride * height as usize;
    let mask_stride = width.div_ceil(32) as usize * 4;
    let (w, h) = (width as usize, height as usize);
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        // Bottom-up: the file's last row is the top.
        let row = pixels + (h - 1 - y) * stride;
        let mask_row = mask_at + (h - 1 - y) * mask_stride;
        for x in 0..w {
            let bgra = match bits {
                32 => b.get(row + x * 4..row + x * 4 + 4)?.try_into().ok()?,
                24 => {
                    let p = b.get(row + x * 3..row + x * 3 + 3)?;
                    [p[0], p[1], p[2], 255]
                }
                1 | 4 | 8 => {
                    let bit = x * bits as usize;
                    let byte = *b.get(row + bit / 8)?;
                    let shift = 8 - bits as usize - bit % 8;
                    let index = (usize::from(byte) >> shift) & ((1 << bits) - 1);
                    let p = b.get(palette + index * 4..palette + index * 4 + 3)?;
                    [p[0], p[1], p[2], 255]
                }
                _ => return None,
            };
            let masked = b.get(mask_row + x / 8).is_some_and(|m| m & (0x80 >> (x % 8)) != 0);
            let alpha = if masked {
                0
            } else if bits == 32 && bgra[3] != 0 {
                bgra[3]
            } else {
                255
            };
            let o = (y * w + x) * 4;
            rgba[o..o + 4].copy_from_slice(&[bgra[2], bgra[1], bgra[0], alpha]);
        }
    }
    Some((rgba, (width, height), hotspot))
}

/// `GUISystem::SetCursor` 0x00523960: the name the platform's set (slot 0x3C, 0x00415490) is given for `name`. The empty
/// name (0x00ADEF14, compared exactly) is the interface's own cursor, `interface` (`GUISystem` +0x104), passed as it is,
/// itself empty included; any other name is passed unchanged.
pub fn set_cursor<'a>(name: &'a str, interface: &'a str) -> &'a str {
    if name.is_empty() { interface } else { name }
}

/// The interface's default cursor (`GUISystem` +0x104), as `ScaleformManager::Update` (0x00516760) sets it each frame through
/// the GUI system's slot 0x114 (`DragonAgeGUISystem::SetDefaultCursorName` 0x0060BBC0):
/// - with the pointer over no movie and no movie holding a button (`MouseOverInterface` 0x00511420): "standard";
/// - else the cursor its capture movie (the one that took a press, +0xA0) last asked for through `SetCursor` (0x0051C420),
///   or, where there is none, that of the topmost movie under the pointer (the back of the manager's hit list, +0x80);
///   with neither, nothing is set and the last one stays (even while dragging);
/// - each name set goes through [`set_default_cursor_name`], which makes it "hand2" while the interface drags.
///
/// So a movie's own rollover cursor (the quickbar's "Hand", a text field's "ibeam") reaches the screen only where a mode asks
/// for the empty name: over the interface in explore and combat ([`early`]), and always in the modes of the base `GameMode`.
pub fn interface_default(
    under: bool,
    capture: Option<String>,
    topmost: Option<String>,
    dragging: bool,
    kept: String,
) -> String {
    let asked = if under || capture.is_some() {
        match capture.or(topmost) {
            Some(asked) => asked,
            None => return kept,
        }
    } else {
        STANDARD.to_owned()
    };
    set_default_cursor_name(asked, dragging)
}

/// The cursor a drag in the interface shows: the closed hand (the literal 0x00B02CB4 that 0x0060BBC0 pushes).
pub const DRAG_CURSOR: &str = "hand2";

/// `GUI::DragonAgeGUISystem::SetDefaultCursorName` (0x0060BBC0), the GUI system's slot 0x114: the name the interface's
/// default cursor (`GUISystem` +0x104, stored whole by `GUISystem::SetDefaultCursorName` 0x005239B0) becomes. While the
/// interface is dragging (`GUI.Dragging`, the attribute at +0x194, read by 0x00838210) it is [`DRAG_CURSOR`], whatever is
/// given; else the name given.
pub fn set_default_cursor_name(name: String, dragging: bool) -> String {
    if dragging { DRAG_CURSOR.to_owned() } else { name }
}

/// What the explore mode answers before it looks at an object (0x0070F600's first two branches).
#[derive(Debug, PartialEq, Eq)]
pub enum Early {
    Name(&'static str),
    Interface,
    /// The pick decides.
    Pick,
}

/// `panning` is the middle button's pan with the tactical camera: whether the grab is under way. `over` and `object` are the
/// pointer over the interface and the cursor object (+0xCC, a portrait's party member or the pick's creature) set.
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

/// The select button's held cursor (0x0070F7D3) and the act button's armed one on the ground (0x0070FFD9), the string at
/// 0x00B16978.
pub const STANDARD_PRESSED: &str = "standard_pressed";

/// The ground's cursor where it cannot be walked to (the string at 0x00B166E8, 0x0071009F).
pub const INVALID_MOVE: &str = "invalid_move";

/// `selecting` the select button held (input 0x4B `Pre_Selection`, 0x0070F7CA); `object` the cursor object (+0xCC) with
/// whether `GetObjectById` finds it (0x0070FE39); `walkable` the pick's record set (+0xD0) on ground it may walk to (+0xD4);
/// `move_pressed` the pre-move byte (0x00C35E77).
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

/// What a frame of 0x0070F600 does to the explore mode's cursor hover (`animation::look_at::CursorHover`, +0x9C and +0xB0).
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum HoverStep {
    /// Not reached: the pan's name returns first (0x0070F6E2), as do the select button's "standard_pressed" (0x0070F7EF)
    /// and an aimed ability's shapes (0x0070F800 not taken), and a cursor object `GetObjectById` does not find (0x0070FE39).
    Untouched,
    /// `ClearCursorLookTarget` (0x0070BF00): over the interface with no cursor object (0x0070F735) and on the ground
    /// (0x0070FFC7, 0x0071000F).
    Clear,
    /// The cursor object's countdown (0x0070FE3F to 0x0070FF82).
    Hover,
}

/// The hover's step from what the choice reads in its order: `panning` the pan's branch taken ([`early`]'s `panning` some),
/// `over` the pointer over the interface, `object` the cursor object (+0xCC) set, with whether `GetObjectById` finds it,
/// `selecting` the select button held (input 0x4B `Pre_Selection`) and `aiming` an ability aimed (`g_abilityTargeting`).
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
    /// `GameModeExplore`'s (0x0070F600, `GameModeCombat` inheriting it): chosen by what is under the pointer ([`early`]).
    Pick,
    /// `GameModeDialog`'s (0x0068CD50, a conversation's, a cutscene's and a movie's): the idle cursor ([`Idle`]).
    Idle,
    /// The base `GameMode::UpdateCursorShape` (0x00694800): the empty name (0x00ADEF14) to `GUISystem::SetCursor`
    /// (slot 0x110, 0x00523960), so the interface's own cursor ([`set_cursor`]), whatever is under the pointer and
    /// whatever the frame's time.
    Interface,
}

/// `GameMode::UpdateCursorShape` (0x00694800) and its overrides: the cursor `mode` asks for. The base's is every mode
/// that does not override it: the loading, GUI, character creation, party picker, fixed, fly-camera, dead and start-menu
/// modes.
pub fn update_cursor_shape(mode: crate::gui::GameMode) -> ModeCursor {
    use crate::gui::GameMode;
    match mode {
        GameMode::Explore | GameMode::Combat => ModeCursor::Pick,
        GameMode::Dialog | GameMode::Cutscene | GameMode::Movie => ModeCursor::Idle,
        _ => ModeCursor::Interface,
    }
}

/// `GameMode::UpdateIdleCursor` (0x00694880), the cursor of a conversation, a cutscene and a movie (their slot 0x70 is
/// `GameModeDialog`'s 0x0068CD50): "standard" on each frame the pointer is not where it was, "hidden_cursor" each frame
/// once it has not moved for over 3 s, set directly, not through the interface's default. Each mode's own (+0x74..+0x7C of its
/// GameMode), seeded by every enter (`GameMode::Enter` 0x00694AE0: +0x74 the 3.0 at 0x00B0EB34, 0x00694BE0; +0x78 and
/// +0x7C the pointer, `Input::AxisPair` of input 0x2B, 0x00694C02 and 0x00694C08): idle for the 3 s already and the
/// pointer where it is, so a still pointer is hidden on the mode's first frame (the still path, 0x0069490E, over 3.0).
#[derive(Default)]
pub struct Idle {
    at: Option<(i32, i32)>,
    still: f32,
    /// The enter it was seeded by (`Interface::mode_entries` then).
    entered: Option<u32>,
}

/// The seconds a still pointer is shown for (the float 3.0 at 0x00B0EB34): `UpdateIdleCursor` (0x00694880) hides it once
/// the idle time is over this (the compare at 0x00694920), and `GameMode::Enter` (0x00694AE0) seeds the idle time with it
/// (loaded at 0x00694BD6, stored at 0x00694BE0).
pub const IDLE_HIDE_TIME: f32 = 3.0;

impl Idle {
    /// The state `GameMode::Enter` (0x00694AE0) leaves, `at` the pointer then, `entered` the enter's count
    /// (`Interface::mode_entries`).
    pub fn enter(&mut self, entered: u32, at: (i32, i32)) {
        *self = Self {
            at: Some(at),
            still: IDLE_HIDE_TIME,
            entered: Some(entered),
        };
    }

    /// The mode's state for this frame: seeded again where a mode has been entered since it last was (`entered`,
    /// `Interface::mode_entries`), the pointer `at` then, as each enter does; then this frame's step.
    pub fn update(&mut self, entered: u32, at: (i32, i32), dt: f32) -> Option<&'static str> {
        if self.entered != Some(entered) {
            self.enter(entered, at);
        }
        self.step(at, dt)
    }

    pub fn step(&mut self, at: (i32, i32), dt: f32) -> Option<&'static str> {
        let moved = self.at != Some(at);
        self.at = Some(at);
        if moved {
            self.still = 0.0;
            return Some(STANDARD);
        }
        self.still += dt;
        (self.still > IDLE_HIDE_TIME).then_some("hidden_cursor")
    }
}

/// The time between two cursor picks, seconds: the float 1/15 (0x3D888889) at 0x00B16148, which `GameModeExplore::Update`
/// (0x00712F90) loads at 0x0071305C into the pick's countdown (+0x6E4) as it picks.
pub const PICK_INTERVAL_SECONDS: f32 = 1.0 / 15.0;

/// The pointer's position while it has none in the world (`AxisPair(CursorPosition)` -1 on both: the cursor held or out of the
/// client area, `OnWindowMessage` 0x00414970), compared at 0x00713094 and 0x0071309A.
pub const NO_POINTER: (i32, i32) = (-1, -1);

/// `GameModeExplore::CastCursorRay` (0x0070B590), its first test: whether the ray is cast from `AxisPair(CursorPosition)`'s
/// pixel. Each coordinate is compared with -1 and one at or below it casts nothing (0x0070B5CF..0x0070B5E0, `JLE`), so the
/// window's first row and column (0) are cast and [`NO_POINTER`] is not.
pub fn cast_cursor_ray((x, y): (i32, i32)) -> bool {
    x > NO_POINTER.0 && y > NO_POINTER.1
}

/// The explore mode's countdown to its next cursor pick (`GameModeExplore` +0x6E4).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PickCountdown(f32);

impl PickCountdown {
    /// `GameModeExplore::Update` (0x00712F90, 0x0071302D to 0x007130A6): the frame `dt` is taken off the countdown; where it
    /// is then below 0, or an ability is being aimed (`g_abilityTargeting`, 0x00713053), the cursor is picked (`UpdateCursor`
    /// 0x0070F270 and `UpdateHighlightedObject` 0x0070D6E0) and the countdown set to [`PICK_INTERVAL_SECONDS`]. After it, with
    /// the pointer at [`NO_POINTER`], the countdown is -1 (the float at 0x00AE2E00, 0x007130A6), so the next frame picks.
    /// Answers whether this frame picks.
    pub fn explore_update(&mut self, dt: f32, aiming: bool, pointer: (i32, i32)) -> bool {
        self.0 -= dt;
        let pick = self.0 < 0.0 || aiming;
        if pick {
            self.0 = PICK_INTERVAL_SECONDS;
        }
        if pointer == NO_POINTER {
            self.0 = -1.0;
        }
        pick
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GUISystem::SetCursor` 0x00523960 hands a name that is not empty to the platform's set as it was given (0x005239A6):
    /// its case and its spaces kept, whatever the interface's own cursor is.
    #[test]
    fn set_cursor_0x00523960_passes_a_name_unchanged() {
        assert_eq!(set_cursor("Hand2", "ibeam"), "Hand2");
        assert_eq!(set_cursor("pickup_pressed", STANDARD), "pickup_pressed");
        assert_eq!(set_cursor(" ", "ibeam"), " ");
        assert_eq!(set_cursor("standard", "Hand"), "standard");
    }

    /// `GUISystem::SetCursor` 0x00523960: the empty name (0x00ADEF14) is replaced by the interface's own cursor, +0x104
    /// (0x00523988), whatever that holds.
    #[test]
    fn set_cursor_0x00523960_gives_the_empty_name_the_interfaces_cursor() {
        assert_eq!(set_cursor("", "Hand"), "Hand");
        assert_eq!(set_cursor("", "ibeam"), "ibeam");
        assert_eq!(set_cursor("", STANDARD), STANDARD);
    }

    /// `GUISystem::SetCursor` 0x00523960 passes the interface's cursor as it is: when a movie's `SetCursor` (0x0051C420) left
    /// it empty, the platform is given the empty name, not "standard".
    #[test]
    fn set_cursor_0x00523960_passes_an_empty_interface_cursor_as_empty() {
        assert_eq!(set_cursor("", ""), "");
        // The interface's default as `ScaleformManager::Update` makes it from a topmost movie that asked for the empty name.
        let interface = interface_default(true, None, Some(s("")), false, s(STANDARD));
        assert_eq!(set_cursor("", &interface), "");
    }

    /// While dragging, the interface's default is "hand2" (`interface_default`), and the empty name is given it through
    /// `GUISystem::SetCursor` 0x00523960; a name asked for is not.
    #[test]
    fn set_cursor_0x00523960_takes_the_dragging_hand_only_for_the_empty_name() {
        let interface = interface_default(true, None, Some(s("ibeam")), true, s(STANDARD));
        assert_eq!(set_cursor("", &interface), "hand2");
        assert_eq!(set_cursor("invalid_move", &interface), "invalid_move");
    }

    /// A movie's own rollover cursor (the quickbar's hand) is what the pointer shows over it: the explore mode asks for the
    /// interface's default there (0x0070F600), and `ScaleformManager::Update` (0x00516760) makes that default the topmost
    /// movie's cursor, the capture movie's while a button is held, and "standard" where no movie is under the pointer.
    #[test]
    fn a_movies_rollover_cursor_shows_over_the_interface_and_nowhere_else() {
        assert_eq!(early(None, true, false, false), Early::Interface);
        let hand = || Some(s("Hand"));
        assert_eq!(interface_default(true, None, hand(), false, s("standard")), "Hand");
        // The pointer left every movie: the movie's last request is no longer shown.
        assert_eq!(interface_default(false, None, None, false, s("Hand")), "standard");
        // A press taken by a movie keeps that movie's cursor wherever the pointer goes, and over the topmost one.
        assert_eq!(
            interface_default(true, Some(s("panning_h")), hand(), false, s("standard")),
            "panning_h"
        );
        assert_eq!(
            interface_default(false, Some(s("panning_h")), None, false, s("standard")),
            "panning_h"
        );
        // Under the pointer, with no movie of a hit list to ask: the last default stays.
        assert_eq!(interface_default(true, None, None, false, s("ibeam")), "ibeam");
    }

    /// `DragonAgeGUISystem::SetDefaultCursorName` 0x0060BBC0: while `GUI.Dragging` (+0x194) is set, the name stored is
    /// "hand2" whatever is given: a movie's own cursor, "standard" and the empty name alike.
    #[test]
    fn set_default_cursor_name_0x0060bbc0_stores_the_closed_hand_while_dragging() {
        for name in ["Hand", STANDARD, "", "ibeam"] {
            assert_eq!(set_default_cursor_name(s(name), true), DRAG_CURSOR);
        }
        assert_eq!(DRAG_CURSOR, "hand2");
    }

    /// `DragonAgeGUISystem::SetDefaultCursorName` 0x0060BBC0: with no drag the name given goes to
    /// `GUISystem::SetDefaultCursorName` 0x005239B0 as it is, the empty name included.
    #[test]
    fn set_default_cursor_name_0x0060bbc0_passes_the_name_whole_without_a_drag() {
        for name in ["Hand", STANDARD, "", " Hand2 ", "hand2"] {
            assert_eq!(set_default_cursor_name(s(name), false), name);
        }
    }

    /// `ScaleformManager::Update` 0x00516760 calls slot 0x114 (0x0060BBC0) for "standard", the capture's and the topmost
    /// movie's cursor; each comes out the closed hand while dragging.
    #[test]
    fn set_default_cursor_name_0x0060bbc0_turns_every_set_default_to_the_closed_hand() {
        assert_eq!(interface_default(false, None, None, true, s("Hand")), DRAG_CURSOR);
        assert_eq!(
            interface_default(true, None, Some(s("Hand")), true, s(STANDARD)),
            DRAG_CURSOR
        );
        assert_eq!(
            interface_default(true, Some(s("panning_h")), None, true, s(STANDARD)),
            DRAG_CURSOR
        );
    }

    /// `ScaleformManager::Update` 0x00516760: over the interface with no capture movie and no movie under the pointer,
    /// slot 0x114 (0x0060BBC0) is not called, so the last cursor stays even while dragging.
    #[test]
    fn set_default_cursor_name_0x0060bbc0_is_not_reached_with_no_movie_to_ask() {
        assert_eq!(interface_default(true, None, None, true, s("ibeam")), "ibeam");
        assert_eq!(interface_default(true, None, None, true, s(STANDARD)), STANDARD);
    }

    /// `ScaleformManager::Update` 0x00516760: with no movie under the pointer and no capture (`MouseOverInterface`
    /// 0x00511420 false, the jump at 0x0051684B), the default is set to "standard" (0x00AE0DB8, slot 0x114 at 0x005168E2),
    /// whatever was kept and whatever a front movie asked for.
    #[test]
    fn update_0x00516760_off_the_interface_sets_standard() {
        for kept in ["Hand", "ibeam", "", STANDARD] {
            assert_eq!(interface_default(false, None, None, false, s(kept)), STANDARD);
            assert_eq!(
                interface_default(false, None, Some(s("Hand")), false, s(kept)),
                STANDARD
            );
        }
    }

    /// 0x0051687A..0x00516898: a capture movie (+0xA0) gives its cursor over the front movie's, and with the pointer over no
    /// movie, since the capture alone makes `MouseOverInterface` true (0x00511438).
    #[test]
    fn update_0x00516760_the_capture_movies_cursor_wins() {
        assert_eq!(
            interface_default(true, Some(s("panning_h")), Some(s("Hand")), false, s(STANDARD)),
            "panning_h"
        );
        assert_eq!(
            interface_default(false, Some(s("panning_h")), None, false, s(STANDARD)),
            "panning_h"
        );
        assert_eq!(
            interface_default(true, Some(s("")), Some(s("Hand")), false, s(STANDARD)),
            ""
        );
    }

    /// 0x0051686D..0x005168AF: over the interface with no capture, the default is the front movie's cursor (the hit list's
    /// back), its empty name included.
    #[test]
    fn update_0x00516760_without_a_capture_takes_the_front_movies_cursor() {
        assert_eq!(
            interface_default(true, None, Some(s("ibeam")), false, s(STANDARD)),
            "ibeam"
        );
        assert_eq!(
            interface_default(true, None, Some(s(STANDARD)), false, s("Hand")),
            STANDARD
        );
        assert_eq!(interface_default(true, None, Some(s("")), false, s("Hand")), "");
    }

    /// `TEST EDX, EDX / JZ` at 0x0051689C: over the interface with no capture and an empty hit list nothing is set; the kept
    /// default stays as it is, an empty one too.
    #[test]
    fn update_0x00516760_with_no_movie_to_ask_keeps_the_last_default() {
        for kept in ["Hand", "", STANDARD] {
            assert_eq!(interface_default(true, None, None, false, s(kept)), kept);
        }
    }

    /// Each of the update's three sets goes through slot 0x114 (`SetDefaultCursorName` 0x0060BBC0): while dragging every
    /// one is [`DRAG_CURSOR`], "standard" included; with no drag each is the name as asked.
    #[test]
    fn update_0x00516760_every_set_goes_through_set_default_cursor_name() {
        let sets = [
            (false, None, None),
            (true, Some(s("panning_h")), Some(s("Hand"))),
            (true, None, Some(s("Hand"))),
        ];
        let plain = [STANDARD, "panning_h", "Hand"];
        for ((under, capture, front), name) in sets.into_iter().zip(plain) {
            assert_eq!(
                interface_default(under, capture.clone(), front.clone(), true, s("kept")),
                DRAG_CURSOR
            );
            assert_eq!(interface_default(under, capture, front, false, s("kept")), name);
        }
    }

    /// What outranks the interface's cursor in the explore mode: the middle button's pan, then an ability being aimed; and
    /// a cursor object (a party member under a portrait) sends the choice to the object's own cursor, not the movie's.
    #[test]
    fn the_pan_the_aim_and_a_portrait_outrank_the_interface_cursor() {
        assert_eq!(early(Some(true), true, false, true), Early::Name("panning"));
        assert_eq!(early(Some(false), false, false, false), Early::Name("panning1"));
        assert_eq!(early(None, true, false, true), Early::Name("standard_targeting"));
        assert_eq!(early(None, true, true, false), Early::Pick);
        assert_eq!(early(None, false, false, false), Early::Pick);
    }

    /// 0x0070F640-0x0070F707: the pan's name ("panning" while the grab is under way, else "panning1") comes before
    /// everything else, and the function then returns without reaching the hover.
    #[test]
    fn update_cursor_shape_0x0070f600_pans_first_and_leaves_the_hover() {
        for (over, object, aiming) in [(false, false, false), (true, false, true), (false, true, false)] {
            assert_eq!(early(Some(true), over, object, aiming), Early::Name("panning"));
            assert_eq!(early(Some(false), over, object, aiming), Early::Name("panning1"));
        }
        for object in [None, Some(true), Some(false)] {
            assert_eq!(cursor_hover_step(true, true, object, true, true), HoverStep::Untouched);
            assert_eq!(
                cursor_hover_step(true, false, object, false, false),
                HoverStep::Untouched
            );
        }
    }

    /// 0x0070F709-0x0070F7AE: over the interface with no cursor object, the look target is cleared, and the cursor is
    /// "standard_targeting" while aiming, else the empty name (the interface's own).
    #[test]
    fn update_cursor_shape_0x0070f600_over_the_interface_clears_the_look_and_asks_the_interface() {
        assert_eq!(early(None, true, false, false), Early::Interface);
        assert_eq!(early(None, true, false, true), Early::Name("standard_targeting"));
        for (selecting, aiming) in [(false, false), (true, true), (true, false), (false, true)] {
            assert_eq!(
                cursor_hover_step(false, true, None, selecting, aiming),
                HoverStep::Clear
            );
        }
    }

    /// 0x0070F72F: a cursor object over the interface (a portrait's party member) sends the choice on, to the object's
    /// own cursor and its hover.
    #[test]
    fn update_cursor_shape_0x0070f600_a_portrait_object_is_not_the_interfaces() {
        assert_eq!(early(None, true, true, false), Early::Pick);
        assert_eq!(early(None, true, true, true), Early::Pick);
        assert_eq!(
            cursor_hover_step(false, true, Some(true), false, false),
            HoverStep::Hover
        );
        assert_eq!(explore_pick(false, Some((4, true)), false, false), Picked::Object(4));
    }

    /// 0x0070F7B0-0x0070F7EF: the select button held is "standard_pressed" whatever is under the cursor, and the hover is
    /// not reached.
    #[test]
    fn update_cursor_shape_0x0070f600_select_held_is_standard_pressed() {
        for object in [None, Some((4, true)), Some((4, false))] {
            for walkable in [false, true] {
                assert_eq!(
                    explore_pick(true, object, walkable, false),
                    Picked::Name(STANDARD_PRESSED)
                );
            }
        }
        for object in [None, Some(true)] {
            assert_eq!(
                cursor_hover_step(false, false, object, true, false),
                HoverStep::Untouched
            );
        }
    }

    /// 0x0070F7F4-0x0070FE1C: while an ability is aimed the hover is neither stepped nor cleared, over an object or the
    /// ground.
    #[test]
    fn update_cursor_shape_0x0070f600_aiming_leaves_the_hover() {
        for object in [None, Some(true), Some(false)] {
            assert_eq!(
                cursor_hover_step(false, false, object, false, true),
                HoverStep::Untouched
            );
        }
    }

    /// 0x0070F651, 0x0070F7CA and the 0x4A reads: the buttons are numbered inputs asked through the groups' gate
    /// (`Input::IsDown` 0x00892340). The pan's is let through by the explore mode itself; the select's by the cursor's
    /// groups but by none of the aim's, so an aim never shows "standard_pressed"; the aim's "_pressed" over a valid
    /// target alone.
    #[test]
    fn update_cursor_shape_0x0070f600_reads_its_buttons_through_the_groups() {
        use crate::input::modes::{InputModes, Slot};
        use crate::input::tables::{Group, NumberedInput};
        let allowed = |cursor: Group, input: NumberedInput| {
            let mut modes = InputModes::default();
            modes.activate(Slot::GameMode, Group::GameModeExplore);
            modes.activate(Slot::Cursor, cursor);
            modes.allows_input(input)
        };
        for cursor in [
            Group::CursorOverNull,
            Group::CursorOverStaticGeometry,
            Group::CursorOverHostileNPC,
        ] {
            assert!(allowed(cursor, NumberedInput::CameraPanMode), "{cursor:?}");
            assert!(allowed(cursor, NumberedInput::PreSelection), "{cursor:?}");
            assert!(!allowed(cursor, NumberedInput::PrePerformAbility), "{cursor:?}");
        }
        for cursor in [
            Group::TargetingModeOverValidTarget,
            Group::TargetingModeOverInvalidTarget,
            Group::TargetingModeOverGUI,
        ] {
            assert!(allowed(cursor, NumberedInput::CameraPanMode), "{cursor:?}");
            assert!(!allowed(cursor, NumberedInput::PreSelection), "{cursor:?}");
        }
        assert!(allowed(
            Group::TargetingModeOverValidTarget,
            NumberedInput::PrePerformAbility
        ));
        assert!(!allowed(
            Group::TargetingModeOverInvalidTarget,
            NumberedInput::PrePerformAbility
        ));
        assert!(!allowed(Group::TargetingModeOverGUI, NumberedInput::PrePerformAbility));
    }

    /// 0x0070FE30-0x0070FE39: a cursor object `GetObjectById` does not find sets no cursor and leaves the hover.
    #[test]
    fn update_cursor_shape_0x0070f600_a_missing_object_sets_nothing() {
        assert_eq!(explore_pick(false, Some((4, false)), true, true), Picked::Nothing);
        assert_eq!(
            cursor_hover_step(false, false, Some(false), false, false),
            HoverStep::Untouched
        );
    }

    /// 0x0070FE3F-0x0070FFAE: an object found steps the hover and takes the object's own cursor (`GetObjectCursorName`).
    #[test]
    fn update_cursor_shape_0x0070f600_an_object_takes_its_own_cursor_and_hovers() {
        assert_eq!(explore_pick(false, Some((9, true)), false, true), Picked::Object(9));
        assert_eq!(
            cursor_hover_step(false, false, Some(true), false, false),
            HoverStep::Hover
        );
    }

    /// 0x0070FFB3-0x00710008: walkable ground clears the look target and is "standard", or "standard_pressed" while the
    /// pre-move byte is armed.
    #[test]
    fn update_cursor_shape_0x0070f600_walkable_ground_is_standard() {
        assert_eq!(explore_pick(false, None, true, false), Picked::Name(STANDARD));
        assert_eq!(explore_pick(false, None, true, true), Picked::Name(STANDARD_PRESSED));
        assert_eq!(cursor_hover_step(false, false, None, false, false), HoverStep::Clear);
    }

    /// 0x0071000D-0x007100D6: any other ground, or nothing picked, clears the look target and is "invalid_move", the
    /// pre-move byte making no difference.
    #[test]
    fn update_cursor_shape_0x0070f600_other_ground_is_invalid_move() {
        assert_eq!(explore_pick(false, None, false, false), Picked::Name(INVALID_MOVE));
        assert_eq!(explore_pick(false, None, false, true), Picked::Name(INVALID_MOVE));
        assert_eq!(cursor_hover_step(false, false, None, false, false), HoverStep::Clear);
    }

    /// A conversation hides the cursor when it has not moved for three seconds, and shows it on the next move
    /// (`GameMode::UpdateIdleCursor` 0x00694880).
    #[test]
    fn a_still_pointer_in_a_conversation_is_hidden_after_three_seconds() {
        let mut idle = Idle::default();
        assert_eq!(idle.step((5, 5), 0.1), Some("standard"));
        assert_eq!(idle.step((5, 5), 1.0), None);
        assert_eq!(idle.step((5, 5), 1.0), None);
        assert_eq!(idle.step((5, 5), 1.5), Some("hidden_cursor"));
        assert_eq!(idle.step((6, 5), 0.1), Some("standard"));
        assert_eq!(idle.step((6, 5), 0.1), None);
        // A mode entered with the pointer still hides it on its first frame (0x0069490E).
        idle.enter(1, (6, 5));
        assert_eq!(idle.step((6, 5), 1.0), Some("hidden_cursor"));
    }

    /// `GameMode::Enter` (0x00694AE0) seeds the idle time with `IDLE_HIDE_TIME` (0x00694BE0) and the pointer's place
    /// (0x00694C02): a pointer still since the enter is hidden on the mode's first frame, however short.
    #[test]
    fn game_mode_enter_0x00694ae0_hides_a_still_pointer_on_the_first_frame() {
        let mut idle = Idle::default();
        assert_eq!(idle.update(1, (7, 3), 0.01), Some("hidden_cursor"));
        assert_eq!(idle.update(1, (7, 3), 0.01), Some("hidden_cursor"));
    }

    /// After the seed, a moved pointer shows "standard" and the idle time starts again from 0 (`UpdateIdleCursor`
    /// 0x00694880, 0x006948D6), so it is hidden only past another `IDLE_HIDE_TIME` seconds still.
    #[test]
    fn game_mode_enter_0x00694ae0_a_moved_pointer_restarts_the_idle_time() {
        let mut idle = Idle::default();
        assert_eq!(idle.update(1, (7, 3), 0.1), Some("hidden_cursor"));
        assert_eq!(idle.update(1, (8, 3), 0.1), Some(STANDARD));
        // Still for the hide time exactly is not over it (the compare at 0x00694920 hides above it only).
        assert_eq!(idle.update(1, (8, 3), IDLE_HIDE_TIME), None);
        assert_eq!(idle.update(1, (8, 3), 0.5), Some("hidden_cursor"));
    }

    /// Each enter seeds again (0x00694BE0), the same mode entered again included: a new enter's count reseeds the idle
    /// time and the pointer's place, and the same count keeps the state.
    #[test]
    fn game_mode_enter_0x00694ae0_each_enter_reseeds_the_idle_cursor() {
        let mut idle = Idle::default();
        assert_eq!(idle.update(1, (7, 3), 0.1), Some("hidden_cursor"));
        assert_eq!(idle.update(1, (8, 3), 0.1), Some(STANDARD));
        // Not reseeded: still for 0.1 s only.
        assert_eq!(idle.update(1, (8, 3), 0.1), None);
        // A new enter with the pointer where it is: hidden at once, and not "standard" for the place it had.
        assert_eq!(idle.update(2, (8, 3), 0.1), Some("hidden_cursor"));
        // A new enter with the pointer elsewhere seeds that place: still there, hidden.
        assert_eq!(idle.update(3, (1, 1), 0.1), Some("hidden_cursor"));
    }

    /// `GameModeDialog::UpdateCursorShape` (0x0068CD50), a conversation's, a cutscene's and a movie's cursor, is the idle
    /// cursor (0x00694880): "standard" on a frame the pointer moved, nothing while it is still up to the hide time,
    /// "hidden_cursor" once it is still past it.
    #[test]
    fn update_cursor_shape_0x0068cd50_is_the_idle_cursor() {
        let mut idle = Idle::default();
        assert_eq!(idle.update(1, (2, 2), 0.1), Some("hidden_cursor"));
        assert_eq!(idle.update(1, (3, 2), 0.1), Some(STANDARD));
        assert_eq!(idle.update(1, (3, 2), 1.0), None);
        assert_eq!(idle.update(1, (3, 2), 2.5), Some("hidden_cursor"));
        assert_eq!(idle.update(1, (3, 3), 0.1), Some(STANDARD));
    }

    /// `GameMode::UpdateIdleCursor` 0x00694880: a pointer moved in either coordinate alone (0x006948C7, 0x006948D0) sets
    /// "standard" and the idle time back to 0 (0x006948E1), even when the idle time was already past the hide time.
    #[test]
    fn update_idle_cursor_0x00694880_a_move_in_either_axis_shows_standard_and_restarts() {
        let mut idle = Idle::default();
        idle.enter(1, (4, 4));
        assert_eq!(idle.step((5, 4), 10.0), Some(STANDARD));
        assert_eq!(idle.step((5, 5), 10.0), Some(STANDARD));
        // The idle time restarted from 0: a still pointer is not hidden until it is over the hide time again.
        assert_eq!(idle.step((5, 5), 2.0), None);
    }

    /// `GameMode::UpdateIdleCursor` 0x00694880: a still pointer adds dt to the idle time and is hidden only once the sum
    /// is strictly over `IDLE_HIDE_TIME` (0x00694920, TEST AH,0x41 at 0x00694928).
    #[test]
    fn update_idle_cursor_0x00694880_hides_only_over_the_hide_time() {
        let mut idle = Idle::default();
        assert_eq!(idle.step((1, 1), 0.0), Some(STANDARD));
        assert_eq!(idle.step((1, 1), 1.0), None);
        assert_eq!(idle.step((1, 1), 2.0), None);
        assert_eq!(idle.step((1, 1), 0.25), Some("hidden_cursor"));
    }

    /// `GameMode::UpdateIdleCursor` 0x00694880: still at or under the hide time, nothing is set that frame (the jump to
    /// 0x0069496B), a frame of no time included.
    #[test]
    fn update_idle_cursor_0x00694880_sets_nothing_while_still_under_the_hide_time() {
        let mut idle = Idle::default();
        assert_eq!(idle.step((2, 3), 0.5), Some(STANDARD));
        assert_eq!(idle.step((2, 3), 0.0), None);
        assert_eq!(idle.step((2, 3), IDLE_HIDE_TIME), None);
    }

    /// `GameMode::UpdateIdleCursor` 0x00694880: once over the hide time, every still frame sets "hidden_cursor" again; the
    /// still path never resets the idle time.
    #[test]
    fn update_idle_cursor_0x00694880_keeps_hiding_every_still_frame() {
        let mut idle = Idle::default();
        idle.enter(1, (9, 9));
        // The enter seeds the idle time with exactly the hide time (0x00694BE0): one frame takes it over.
        assert_eq!(idle.step((9, 9), 0.1), Some("hidden_cursor"));
        for _ in 0..5 {
            assert_eq!(idle.step((9, 9), 0.0), Some("hidden_cursor"));
        }
    }

    /// `GameMode::UpdateIdleCursor` 0x00694880: the pointer is stored on both paths (0x00694973, 0x00694976), so the next
    /// frame compares with this one's, not with where it was when last shown or hidden.
    #[test]
    fn update_idle_cursor_0x00694880_stores_the_pointer_every_frame() {
        let mut idle = Idle::default();
        assert_eq!(idle.step((0, 0), 0.1), Some(STANDARD));
        assert_eq!(idle.step((1, 0), 0.1), Some(STANDARD));
        // Compared with (1, 0), not (0, 0): still.
        assert_eq!(idle.step((1, 0), 0.1), None);
        // Back to (0, 0) is a move again.
        assert_eq!(idle.step((0, 0), 0.1), Some(STANDARD));
        // Stored on the still path too: still past the hide time, then hidden, then the same spot stays still.
        assert_eq!(idle.step((0, 0), IDLE_HIDE_TIME + 1.0), Some("hidden_cursor"));
        assert_eq!(idle.step((0, 0), 0.0), Some("hidden_cursor"));
    }

    /// `GameModeDialog::UpdateCursorShape` (0x0068CD50) hands its dt to the idle cursor unchanged (0x0068CD55): the still
    /// time grows by exactly each frame's dt, so still frames summing to the hide time show nothing and one more hides.
    #[test]
    fn update_cursor_shape_0x0068cd50_passes_dt_unchanged() {
        let mut idle = Idle::default();
        idle.update(1, (0, 0), 0.0);
        assert_eq!(idle.update(1, (1, 0), 0.25), Some(STANDARD));
        assert_eq!(idle.update(1, (1, 0), 1.0), None);
        assert_eq!(idle.update(1, (1, 0), 2.0), None);
        assert_eq!(idle.update(1, (1, 0), 0.5), Some("hidden_cursor"));
    }

    /// `GameMode::UpdateCursorShape` (0x00694800) is the cursor of every mode that does not override it: the dead, GUI,
    /// fly-camera, fixed, start-menu, loading, character creation and party picker modes ask for the empty name, so
    /// `GUISystem::SetCursor` (0x00523960) shows the interface's own cursor.
    #[test]
    fn update_cursor_shape_0x00694800_asks_the_base_modes_for_the_interface_cursor() {
        use crate::gui::GameMode;
        for mode in [
            GameMode::Dead,
            GameMode::Gui,
            GameMode::FlyCam,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Loading,
            GameMode::CharGen,
            GameMode::PartyPicker,
        ] {
            assert_eq!(update_cursor_shape(mode), ModeCursor::Interface, "{mode:?}");
        }
        assert_eq!(set_cursor("", STANDARD), STANDARD);
        assert_eq!(set_cursor("", "ibeam"), "ibeam");
    }

    /// The modes that override slot 0x70 do not take the base's empty name: explore and combat pick by what is under the
    /// pointer (0x0070F600), a conversation, a cutscene and a movie have the idle cursor (0x0068CD50).
    #[test]
    fn update_cursor_shape_0x00694800_is_overridden_by_explore_combat_and_the_idle_modes() {
        use crate::gui::GameMode;
        assert_eq!(update_cursor_shape(GameMode::Explore), ModeCursor::Pick);
        assert_eq!(update_cursor_shape(GameMode::Combat), ModeCursor::Pick);
        for mode in [GameMode::Dialog, GameMode::Cutscene, GameMode::Movie] {
            assert_eq!(update_cursor_shape(mode), ModeCursor::Idle, "{mode:?}");
        }
    }

    /// `GameMode::UpdateCursorShape` (0x00694800) reads nothing but the mode: its answer takes no pointer, button or dt
    /// (the float argument is popped unread, 0x00694873), so a base mode asks for the empty name on every frame alike,
    /// and the name reaching the platform is only ever the interface's own cursor of that frame.
    #[test]
    fn update_cursor_shape_0x00694800_asks_the_same_every_frame() {
        use crate::gui::GameMode;
        let first = update_cursor_shape(GameMode::Gui);
        for _ in 0..3 {
            assert_eq!(update_cursor_shape(GameMode::Gui), first);
        }
        for interface in [STANDARD, "hand", "hand2"] {
            assert_eq!(set_cursor("", interface), interface);
        }
    }

    /// A 2 x 2 8-bit cursor file: palette black and white, the top-left pixel masked, hotspot (1, 0).
    fn two_by_two_cur() -> Vec<u8> {
        let mut b = vec![0u8, 0, 2, 0, 1, 0];
        // The entry: 2 x 2, 0 colours, hotspot 1, 0, size, offset 22.
        b.extend([2, 2, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 22, 0, 0, 0]);
        // BITMAPINFOHEADER: 40, 2 wide, 4 high (two of colour), 1 plane, 8 bits, no compression, 2 colours used.
        let mut header = vec![0u8; 40];
        header[0] = 40;
        header[4] = 2;
        header[8] = 4;
        header[12] = 1;
        header[14] = 8;
        header[32] = 2;
        b.extend(header);
        b.extend([0, 0, 0, 0, 255, 255, 255, 0]);
        // The colours, bottom row first (white, black), then the top (black, white); rows padded to 4 bytes.
        b.extend([1, 0, 0, 0, 0, 1, 0, 0]);
        // The mask, bottom row first (none), then the top (the first pixel).
        b.extend([0, 0, 0, 0, 0x80, 0, 0, 0]);
        b
    }

    /// A 2 x 2 8-bit cursor: palette black and white, the top-left pixel masked, hotspot (1, 0).
    #[test]
    fn an_eight_bit_cursor_reads_its_mask_hotspot_and_rows_bottom_up() {
        let (rgba, size, hotspot) = read_cur(&two_by_two_cur()).unwrap();
        assert_eq!(size, (2, 2));
        assert_eq!(hotspot, (1, 0));
        assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);
        assert_eq!(&rgba[4..8], &[255, 255, 255, 255]);
        assert_eq!(&rgba[8..12], &[255, 255, 255, 255]);
        assert_eq!(&rgba[12..16], &[0, 0, 0, 255]);
    }

    fn s(v: &str) -> String {
        v.to_owned()
    }

    /// `GameModeExplore::Update` (0x00712F90, 0x0071302D to 0x00713071): the frame's dt is taken off the countdown; below 0 the
    /// cursor is picked and the countdown is set to 1/15 s (0x00B16148); while it is 0 or more nothing is picked.
    #[test]
    fn game_mode_explore_update_0x00712f90_picks_once_the_countdown_runs_below_zero() {
        let mut countdown = PickCountdown::default();
        let pointer = (10, 20);
        // From 0, any frame takes it below 0: the first frame picks.
        assert!(countdown.explore_update(0.01, false, pointer));
        // Now at the interval: frames adding up to less than it pick nothing.
        assert!(!countdown.explore_update(PICK_INTERVAL_SECONDS / 2.0, false, pointer));
        assert!(!countdown.explore_update(PICK_INTERVAL_SECONDS / 4.0, false, pointer));
        // Left at exactly 0: not below it (`TEST AH, 0x5` / `JNP`, 0x0071304C), no pick.
        let mut at_zero = PickCountdown::default();
        assert!(!at_zero.explore_update(0.0, false, pointer));
        // The rest of the interval and a little more: below 0, a pick, and the countdown back at the interval.
        assert!(countdown.explore_update(PICK_INTERVAL_SECONDS / 2.0, false, pointer));
        assert!(!countdown.explore_update(PICK_INTERVAL_SECONDS * 0.9, false, pointer));
        assert!(countdown.explore_update(PICK_INTERVAL_SECONDS * 0.2, false, pointer));
    }

    /// 0x0071304E to 0x0071305A: while an ability is aimed (`g_abilityTargeting` not 0) the cursor is picked every frame, the
    /// countdown being set back to the interval each time, so the frame after the aim ends does not pick.
    #[test]
    fn game_mode_explore_update_0x00712f90_picks_every_frame_while_an_ability_is_aimed() {
        let mut countdown = PickCountdown::default();
        let pointer = (10, 20);
        assert!(countdown.explore_update(0.01, false, pointer));
        for _ in 0..5 {
            assert!(countdown.explore_update(0.001, true, pointer));
        }
        assert!(
            !countdown.explore_update(0.001, false, pointer),
            "set back to 1/15 s by the last aimed pick"
        );
    }

    /// 0x00713094 to 0x007130A6: with the cursor position (input 0x2B) at -1 on both axes, the countdown is set to -1 after the
    /// pick's test, so the next frame picks whatever its dt; at -1 on only one axis it is not.
    #[test]
    fn game_mode_explore_update_0x00712f90_a_pointer_at_minus_one_picks_the_next_frame() {
        let mut countdown = PickCountdown::default();
        assert!(countdown.explore_update(0.01, false, (10, 20)));
        // This frame's test came first: within the interval, no pick now.
        assert!(!countdown.explore_update(0.0, false, NO_POINTER));
        // The next frame picks even with no time gone.
        assert!(countdown.explore_update(0.0, false, (10, 20)));
        assert!(!countdown.explore_update(0.0, false, (10, 20)));
        // One axis at -1 only: the countdown stands.
        assert!(!countdown.explore_update(0.0, false, (-1, 20)));
        assert!(!countdown.explore_update(0.0, false, (10, -1)));
        assert!(!countdown.explore_update(0.0, false, (10, 20)));
    }

    /// `CastCursorRay` 0x0070B590 (0x0070B5CF..0x0070B5E0): a coordinate at or below -1 casts nothing, either axis alone.
    #[test]
    fn cast_cursor_ray_0x0070b590_a_negative_coordinate_casts_nothing() {
        assert!(!cast_cursor_ray(NO_POINTER));
        assert!(!cast_cursor_ray((-1, 20)));
        assert!(!cast_cursor_ray((10, -1)));
        assert!(!cast_cursor_ray((-5, 20)));
        assert!(!cast_cursor_ray((10, i32::MIN)));
    }

    /// `CastCursorRay` 0x0070B590: the test is `<= -1`, not `<= 0`, so the window's first row and column are cast.
    #[test]
    fn cast_cursor_ray_0x0070b590_casts_from_the_first_row_and_column() {
        assert!(cast_cursor_ray((0, 0)));
        assert!(cast_cursor_ray((0, 20)));
        assert!(cast_cursor_ray((10, 0)));
        assert!(cast_cursor_ray((1919, 1079)));
    }

    /// 0x00713045 to 0x0071304C: the compare with 0 is unordered for a NaN countdown and the parity jump takes it to the
    /// targeting test: no pick unless an ability is aimed.
    #[test]
    fn game_mode_explore_update_0x00712f90_a_nan_countdown_does_not_pick() {
        let mut countdown = PickCountdown::default();
        assert!(!countdown.explore_update(f32::NAN, false, (10, 20)));
        assert!(
            countdown.explore_update(0.0, true, (10, 20)),
            "the aim still picks, and sets the interval"
        );
        assert!(!countdown.explore_update(0.0, false, (10, 20)));
    }
}
