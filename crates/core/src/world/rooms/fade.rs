use crate::math::ease::sine_ease;
use crate::world::objects::placeable::Placeable;

/// The script object state keys of a placeable's RoomIDs (-1 for none).
pub const ROOM_1: &str = "placeable.rooms.room_1";
pub const ROOM_2: &str = "placeable.rooms.room_2";

/// A room's seen state for its area (`CRoom` +0x100, set by `CRoom::SetSeen` 0x005D2210 from `CCArea::RoomsSeen`
/// 0x006886F0): what the party has of it. A placeable keeps its rooms' state (`CCPlaceable` +0x6E4, its `Rooms::seen`)
/// as the number: 0 never seen, 1 in view, 2 seen before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RoomSeen {
    /// Never seen by the party: hidden, fading to black.
    #[default]
    NeverSeen,
    /// Seen from a room a party member stands in now: lit.
    InView,
    /// Seen before and out of view now: shown, dimmed.
    SeenBefore,
}

impl RoomSeen {
    /// The state as a placeable keeps it (+0x6E4).
    pub fn number(self) -> i32 {
        match self {
            Self::NeverSeen => 0,
            Self::InView => 1,
            Self::SeenBefore => 2,
        }
    }

    /// The state a placeable's number names; never seen for any other.
    pub fn of_number(n: i32) -> Self {
        match n {
            1 => Self::InView,
            2 => Self::SeenBefore,
            _ => Self::NeverSeen,
        }
    }
}

/// `CCPlaceable::IsRoomInView` (0x0074CA70), a placeable's slot 0x1A4: its rooms' state (+0x6E4) is [`RoomSeen::InView`].
/// A room seen before but out of view now is not.
pub fn is_room_in_view(state: RoomSeen) -> bool {
    state == RoomSeen::InView
}

/// A placeable's rooms' state (+0x6E4) as its last update stored it: [`RoomSeen::NeverSeen`] before its first.
pub fn room_seen_state(placeable: Option<&Placeable>) -> RoomSeen {
    placeable.map_or(RoomSeen::NeverSeen, |h| h.rooms.seen)
}

/// A placeable's slot 0x1A4 (`IsRoomInView` 0x0074CA70, [`is_room_in_view`]) of the state its update stored
/// ([`room_seen_state`]).
pub fn placeable_room_in_view(placeable: Option<&Placeable>) -> bool {
    is_room_in_view(room_seen_state(placeable))
}

/// A room's darkness once seen before (0xB58750) and the time it takes to fade (0xAFFFAC).
pub const DARK_SEEN_BEFORE: f32 = 0.7;
pub const FADE_SECONDS: f32 = 0.7;

/// A room's darkness fade, `Math::SineFade` (CRoom +0x328): from +0, to +4, `Advance` (0x005CC4D0) adds the time to
/// the elapsed (+0x14) up to the length (+8) and sets the level (+0xC) to `SineEase` (0x005CBC90) of t = elapsed over
/// length: from + (to - from) * (sin(pi t - pi/2) + 1) * 0.5, that is (1 - cos(pi t)) / 2 along the way.
#[derive(Clone, Copy)]
pub struct SineFade {
    pub from: f32,
    pub to: f32,
    pub elapsed: f32,
    /// The level now (+0xC).
    pub level: f32,
}

impl SineFade {
    /// A fade that has arrived at `level`.
    pub fn settled(level: f32) -> Self {
        Self {
            from: level,
            to: level,
            elapsed: FADE_SECONDS,
            level,
        }
    }

    /// `CRoom::StartDarknessFade` (0x005D2150), reached through `CRoom::SetSeen` (0x005D2210): the fade starts again
    /// toward `seen`'s darkness ([`dark_target`]) from the level it has reached (+0x334 into +0x328), its elapsed 0
    /// (+0x33C), even to the target it already had. Its length (+0x330) is [`FADE_SECONDS`], or 0 when `immediate` (the
    /// caller's flag, or the game mode loading, 9, at 0x005D21A4): then the level is the target at once and `Advance`
    /// never moves it (0x005D21DE), which an elapsed at the length stands for here. The room's darkness (+0x364) is the
    /// level.
    pub fn start_darkness_fade(&mut self, seen: RoomSeen, immediate: bool) {
        let to = dark_target(Some(seen));
        *self = Self {
            from: self.level,
            to,
            elapsed: if immediate { FADE_SECONDS } else { 0.0 },
            level: if immediate { to } else { self.level },
        };
    }

    /// Advance by `dt` seconds (0x005CC4D0, as `CRoom::UpdateDarkness` 0x005D2DF0 does each frame for a loaded room):
    /// nothing once the elapsed has reached the length.
    pub fn advance(&mut self, dt: f32) {
        if self.elapsed < FADE_SECONDS {
            self.elapsed = (self.elapsed + dt).min(FADE_SECONDS);
            self.level = sine_ease(self.from, self.to, self.elapsed / FADE_SECONDS);
        }
    }
}

/// The darkness at which a room is hidden: fully dark (`CRoom::ApplyDarknessLevel` 0x005D2800, the FLD1 at 0x005D2843).
pub const DARK_HIDDEN: f32 = 1.0;

/// Whether a room is drawn at `darkness`: `CRoom::UpdateDarkness` (0x005D2DF0), each frame for a loaded room, advances
/// the fade ([`SineFade::advance`]) and, when its level differs from the one last applied (+0x36C), gives it to
/// `CRoom::ApplyDarknessLevel` (0x005D2800), which keeps it as the room's darkness (+0x364) and calls `Show` (slot
/// +0x7C, 0x005D2360) with it not [`DARK_HIDDEN`]. So a room is hidden only once its darkness is exactly 1: a
/// never-seen room fading toward black stays drawn until the fade ends, and one fading out of black is drawn from its
/// first step. The room's fade switch (+0x2F4, 0 making the applied darkness 0 whatever the fade holds, 0x005D2DF0) is
/// set by the constructor (0x005D370B), cleared for every room as a cut suspends the area (`CCArea::SuspendForCutscene`
/// 0x0067C980, `CRoom::SetFadeEnabled(false)` 0x005D2100) and set again as the area resumes (`ResumeAfterCutscene`
/// 0x0067CAD0). It is not kept: the suspension also puts each room in view with its fade settled at 0
/// ([`super::RoomVisibility::suspend_rooms_for_cutscene`]), so a room's darkness is 0 through the cut either way, and the
/// fade's own level is what shows after it.
pub fn room_shown(darkness: f32) -> bool {
    darkness != DARK_HIDDEN
}

/// A room's darkness it fades toward by its state: black never seen, [`DARK_SEEN_BEFORE`] seen before, none in view.
pub fn dark_target(state: Option<RoomSeen>) -> f32 {
    match state {
        Some(RoomSeen::NeverSeen) => 1.0,
        Some(RoomSeen::SeenBefore) => DARK_SEEN_BEFORE,
        _ => 0.0,
    }
}
