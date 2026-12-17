//! Player move clicks, steering and staggered orders to selected creatures.

use super::{
    Ground, LastMoveOrder, LastOrder, SLOTS, flip_sides, issue_move, slot_of, slot_offset, slot_offset_location,
};
use crate::game::Game;
use crate::game::commands::Location;
use crate::game::party::selection::{self, controlled};
use crate::gui::explore_actions;
use crate::gui::tutorials::send_training_event;
use crate::math::Vec3;

/// How long a click's same point is ignored, in the real clock's milliseconds, and how near is the same, metres squared
/// (0x00764020: 1000 ms, `0076404a CMP EAX,0x3e8`; 0.01 squared, the float at 0x00AF7498).
const REPEAT_WITHIN_MS: u32 = 1000;
const SAME_POINT: f32 = 0.01;
/// The microseconds of a millisecond, by which the real clock's reading is made `GetTickCount`'s unit.
const MICROSECONDS_PER_MS: i64 = 1000;
/// A point this near the controlled creature's own move's end gives no new order (0x00764020).
const SAME_DESTINATION: f32 = 0.1;
/// Each mover's start put off by this much more than the last's, milliseconds (0x006389F0).
const STAGGER_MS: i32 = 300;
/// The effects flags that leave a selected creature out of a group move (`00638a3a PUSH 0x81` for
/// `GetSelectionFiltered` at 0x00638A48): `EFFECT_FLAG_DISABLE_MOVEMENT` and `EFFECT_FLAG_DISABLE_INPUT`.
const IMMOBILE: i32 =
    crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED | crate::game::effects::FLAG_DISABLE_INPUT;

/// The move click (`HandleMessage_MoveCharacterToLocationMessage` 0x0070C9A0, read 2026-11-06), once the controlled
/// creature is alive (`0070ca4a CALL EDX (slot 0x1D0) / JNZ 0x0070cab5`) and the ground under the cursor walkable
/// (`0070ca50 CMP byte ptr [ESI+0xd4],AL / JZ 0x0070cab5`): `GameModeExplore::MoveTo` (`0070ca62 PUSH -0x1 / ... / CALL
/// 0x0070be80`): the steering's move ([`group_move`], `0070becd CALL 0x00764020`), then
/// `Orders::OrderReceived(creature, -1)` (`0070bed7 CALL 0x007f6370`, event 90, run at once); then, where the module
/// has its tutorial control (`0070ca8f CMP dword ptr [EAX+0x498],0x0 / JZ 0x0070cab5`),
/// `TutorialControl::SendEvent(0x431, 0)` (`0070caab PUSH 0x431 / CALL 0x00693290`), the training mode's "moved" step
/// (EVENT_TYPE_TRAINING_MOVE, 1073). Both whether or not the steering took the click.
///
/// `PlayerSteering::MoveToPoint` (0x00764020) asks `CCParty::MoveGroupTo` with run 1, a literal (`00764122 PUSH 0x1`):
/// a click runs the party whatever its run/walk toggle (+0x4A8), which only the steering's own input reads (`ReadInput`
/// 0x00763A00).
pub fn move_click(game: &mut Game<'_>, point: Vec3, ground: Option<Ground>) {
    let leader = controlled(game.world.party_state());
    if game.world.get(leader).is_none() || game.world.creature_dead(leader) {
        return;
    }
    group_move(game, point, true, ground); // CALL 0x006389F0 at 0x0076412C, run 1 pushed at 0x00764122
    explore_actions::order_received(game, leader, crate::scripting::value::OBJECT_INVALID);
    send_training_event(game, TRAINING_MOVE, 0);
}

/// The pre-move byte `s_movePressed` (0x00C35E77), which `HandleMessage_MoveCharacterToLocationMessage` (0x0070C9A0)
/// tests. It is set by `PreMoveCharacterToLocationMessage` (0x0070AAF0) on the act button's press, and cleared by the
/// release's handler (0x0070CA18) and by `GameModeExplore::UpdateInputContext` (0x00710120).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MovePressed(bool);

impl MovePressed {
    /// Part of `PreMoveCharacterToLocationMessage` (0x0070AAF0) (the flag's setter): `s_movePressed = 1`.
    pub fn press(&mut self) {
        self.0 = true;
    }

    /// Whether a press has armed the move.
    pub fn armed(self) -> bool {
        self.0
    }

    /// `s_movePressed = 0`, as `UpdateInputContext` (0x00710120) writes it.
    pub fn disarm(&mut self) {
        self.0 = false;
    }

    /// The release's test of the byte in `HandleMessage_MoveCharacterToLocationMessage` (0x0070C9A0). Unarmed
    /// (`0070c9c7 CMP byte ptr [0x00c35e77],0 / JNZ`), the handler plays the interface's [`CLICK_SOUND`] at row
    /// [`CLICK_SOUND_INDEX`] and does nothing else: the answer is false. Armed, it clears the byte (`0070ca18`) and
    /// goes on to the move: the answer is true.
    pub fn release(&mut self) -> bool {
        std::mem::take(&mut self.0)
    }
}

/// The interface sound row an unarmed move release plays (`0070c9f6 PUSH 0x3` for the GUI system's slot 0x124 call at
/// 0x0070CA00).
pub const CLICK_SOUND_INDEX: i32 = 3;
/// The name played with it (the wide string at 0x00B05DAC, pushed at 0x0070C9D0).
pub const CLICK_SOUND: &str = "Click";

/// The armed release's ground test in `HandleMessage_MoveCharacterToLocationMessage` (0x0070C9A0). The move goes to the
/// pick's ground point only where `CanMoveTo` judged it walkable (the explore's +0xD4, `0070ca50 CMP byte ptr
/// [ESI+0xd4],AL / JZ`). With no ground picked (+0xD0 null, `0070ca5e TEST EAX,EAX / JZ`) the caller has no point to
/// pass. Where there is a point, [`move_click`] does the move.
pub fn move_destination<P>(at: P, walkable: bool) -> Option<P> {
    walkable.then_some(at)
}

/// The training mode's step a move click answers (`SendEvent(0x431, 0)` at the end of 0x0070C9A0).
const TRAINING_MOVE: i32 = 0x431;

/// A player's move order (the steering's 0x00764020, then the group move 0x006389F0, DAOLib dev/PARTY.md, "Orders to
/// the selected"): the same point again within a second, or one within 0.1 m of the controlled creature's walk's goal,
/// does nothing. The movers are the selected creatures whose effects disable neither their movement nor their input;
/// with none, nothing more. Else the controlled creature to `point`, and each other mover to its walking slot about it
/// (`slot_of` from the controlled creature; the party's sides), turned the way from the controlled creature to it; all
/// player's orders (flag 6), run as `run` says: 1 from the steering, its one caller in the exe (`00764122 PUSH 0x1`),
/// not the party's run/walk toggle (+0x4A8). Each other mover's start is put off min(slot + 1, movers) x 300 ms, each
/// 300 ms more where the controlled creature is farther from the point than the last mover, a fifth of that while the
/// controlled creature's combat state is 1. A point behind the controlled creature swaps the sides.
///
/// Left: a mover whose slot is outside the walking table (negative, or past 10) is given no order. The exe reads
/// `s_walkFormation + slot * 0x10` unbounded there (0x00760667-0x00760671: the arrival table for 11 to 21, other data
/// beyond), but the game selects only party members behind a controlled party member (`Party::Select` 0x00639E50, the
/// drag's list 0x007121E0, 0x006377E0 for a controlled creature leaving), whose slots are their party indices less one.
pub fn group_move(game: &mut Game<'_>, point: Vec3, run: bool, ground: Option<Ground>) {
    let leader = controlled(game.world.party_state());
    let (Some(_), Some(l_place)) = (game.world.get(leader), game.world.place(leader)) else {
        return;
    };
    let (area, from, orientation) = (l_place.area, l_place.position, l_place.orientation);
    // The real clock, not the world's (`GetTickCount`, 0x00764040): a second passes while the game is paused. The count
    // is 32 bits and the difference is taken unsigned (`SUB / CMP EAX,0x3e8 / JNC`), so it wraps as the exe's does.
    let now = game.world.slice().now_us().div_euclid(MICROSECONDS_PER_MS) as u32;
    // The repeat, against the steered creature's own last order (the steering is each creature's, so another creature's
    // click is no repeat of this one's): strictly under 0.01 squared on the ground (z taken as 0, `00764061 FLDZ / FMUL
    // ST0`), within the second (`0076404a CMP EAX,0x3e8 / JNC 0x00764080`); `0076406f FCOMP [0x00af7498] / TEST AH,0x5
    // / JNP 0x0076413b` leaves before the keep, so neither the point nor the tick is kept then. A creature never
    // ordered has the constructor's tick 0 and the origin (0x00763650), which a machine up over a second never repeats:
    // none here.
    if let Some(LastMoveOrder(last)) = game.world.part::<LastMoveOrder>(leader)
        && now.wrapping_sub(last.tick) < REPEAT_WITHIN_MS
        && {
            let (dx, dy) = (last.point.x - point.x, last.point.y - point.y);
            dx * dx + dy * dy < SAME_POINT
        }
    {
        return;
    }
    // Kept whether or not the group move follows (0x00764131).
    let order = LastOrder { tick: now, point };
    if let Some(last) = game.world.part_mut::<LastMoveOrder>(leader) {
        last.0 = order;
    } else {
        game.world.insert_part(leader, LastMoveOrder(order));
    }
    // The walk's own goal (the path object B's +0x30, `[[creature+0xA40]+0x30]`, which every stop zeroes, 0x00A62F30;
    // DAOLib dev/PATHFINDING.md): a click strictly within 0.1 m of it, in three dimensions (`007640af FLD [EAX+0x30]`
    // .. `00764108 FCOMP double ptr [0x00ae7d70] / TEST AH,0x1 / JNZ 0x00764131`), orders nothing. Not the creature's
    // own place: a click where an idle creature stands is a move all the same. B's goal is the host's mover's path end
    // (`PartyData::motion`, kept while the creature walks a path, as `MovementPath::SetGoal` 0x00A629C0 writes +0x30 at
    // `00a629d2 MOVAPS [ECX+0x30],XMM0`); a creature standing has none, B+0x30 zeroed by `MovementPath::Clear`
    // (`00a62f30 FLDZ / ... / FST float ptr [ESI+0x30]`), so the click is measured from the origin.
    let goal = game
        .world
        .party_state()
        .motion
        .get(&leader)
        .map_or(Vec3::ZERO, |m| m.destination);
    if goal.distance(point) < SAME_DESTINATION {
        return;
    }
    // The movers: the selection in its order less each creature whose effects disable its movement or its input
    // (`GetSelectionFiltered(0x81)` at 0x00638A48). With none left nobody is ordered, the controlled creature neither
    // (0x00638A53, 0x00638A62); with any left the controlled creature is ordered all the same, left out or not
    // (0x00638A86), and the count and the last creature below are the filtered list's.
    let movers = selection::selection_filtered(game.world, game.tables, IMMOBILE);
    if movers.is_empty() {
        return;
    }
    // The way from the controlled creature to the point in 3-D, its orientation vector (+0x130) where the point is
    // exactly where it stands (0x00638A9F-0x00638AC0), else made a unit vector by `Vector3::Normalized` (0x00451A30 at
    // 0x00638AD5), which answers (1, 0, 0) for a way a millimetre long or under; the sides swap only for a way strictly
    // behind it (0x00638B0D `TEST AH, 0x41`), so a click on its own spot swaps nothing. The slots are turned by the
    // way's bearing alone (`SlotOffsetLocation` 0x00A38A40, `Vector3::ToAngle`).
    let way = point - from;
    let way = if way == Vec3::ZERO {
        orientation
    } else {
        way.normalized()
    };
    if orientation.dot(way) < 0.0 {
        flip_sides(game.world);
    }
    let at = |position| Location {
        area,
        position,
        facing: 0.0,
        orientation: None,
    };
    issue_move(game, leader, at(point), run, true, 0);
    let swapped = game.world.party_state().follow.swapped;
    let count = movers.len() as i32;
    // Every mover's start is put off 300 ms more when the controlled creature is farther from the point on the ground
    // than the movers' last creature is (0x00638B4B-0x00638BDE: strictly, the squared distances, z counted as 0), else
    // none's. Each difference is single precision (`SUBPS`), its squares summed on the x87 stack and the sum stored as
    // a float (0x00638B80, 0x00638BC1) before the compare, as `distance_2d` takes its sum.
    let ground_off = |at: Vec3| {
        let (dx, dy) = (f64::from(at.x - point.x), f64::from(at.y - point.y));
        (dx * dx + dy * dy) as f32
    };
    let leader_off = ground_off(from);
    let last_off = movers
        .last()
        .and_then(|&m| game.world.place(m))
        .map_or(0.0, |o| ground_off(o.position));
    let extra = if leader_off > last_off { STAGGER_MS } else { 0 };
    let fighting = game
        .world
        .creature(leader)
        .is_some_and(|l| l.combat.state().is_in_combat());
    for member in movers {
        if member == leader {
            continue;
        }
        let Some(slot) = slot_of(game.world, member, leader).filter(|s| *s < SLOTS) else {
            continue;
        };
        let spot = slot_offset_location(slot_offset(slot, false, swapped), point, way);
        let spot = ground
            .and_then(|g| g(game.world.area_grids().get(area), spot, point))
            .unwrap_or(spot);
        let mut delay = (slot as i32 + 1).min(count) * STAGGER_MS + extra;
        if fighting {
            delay /= 5;
        }
        issue_move(game, member, at(spot), run, true, delay);
    }
}
