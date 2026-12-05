//! Using the world's rules as plain data (issue #392), moved out of the app's world/interact.rs: whether an object can be used, the use
//! order a click or E gives, and a trigger's outline test. Positions are the game's x and y.

use crate::game::commands::CommandData;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::Object;
use crate::world::state::standing::Standing;

/// Whether a point is inside a trigger's outline (`CCTrigger::ContainsPoint` 0x00799130): the count of the outline's edges
/// above the point, a ray along +y at the point's x, is odd. A trigger's height is not looked at. Each edge runs from vertex i
/// to the next (the last to the first). The arithmetic is single precision, as the exe stores each intermediate (`FSTP float`).
pub fn contains_point(p: Vec2, outline: &[Vec2]) -> bool {
    let mut count = 0u32;
    let n = outline.len();
    for i in 0..n {
        let (cur, next) = (outline[i], outline[(i + 1) % n]);
        // A vertical edge is passed over (0x0079918E, FUCOMPP of the two x with JNP to 0x007992DD).
        if cur.x != next.x {
            // The edge's y at the point's x (0x007991A6 to 0x007991BA).
            let slope = (next.y - cur.y) / (next.x - cur.x);
            let y_at_px = cur.y - slope * (cur.x - p.x);
            // Only an edge the point lies below counts (0x007991D3: JP past it for py >= yint).
            if p.y < y_at_px {
                let dx = (next.x - cur.x).abs();
                let dy = (next.y - cur.y).abs();
                if dx >= dy {
                    // The x range, half open at the end the edge runs to (0x00799299, 0x007992A5, 0x007992BD, 0x007992CD).
                    if cur.x < next.x {
                        if cur.x <= p.x && next.x > p.x {
                            count += 1;
                        }
                    } else if next.x < cur.x && next.x < p.x && cur.x >= p.x {
                        count += 1;
                    }
                } else if cur.y < next.y {
                    // The y range of a steep edge running up (0x00799236, 0x00799240 to 0x007992A5).
                    if cur.y <= y_at_px && next.y > y_at_px {
                        count += 1;
                    }
                } else if next.y < cur.y && next.y < y_at_px && cur.y >= y_at_px {
                    // Running down (0x00799253, 0x00799264, 0x00799271).
                    count += 1;
                }
            }
        }
        // The extra count when the point is level with the next vertex's x (0x007992EA, 0x007992FA, 0x0079930A).
        if p.x == next.x && (p.y < next.y || p.y <= cur.y) {
            count += 1;
        }
    }
    count & 1 == 1
}

/// Whether a point is inside a polygon by the angles it subtends (`Geometry::PointInPolygon2D` 0x004EB100): the angles between
/// the vectors from the point to each pair of successive vertices (the last to the first) are summed, and the point is inside
/// when the sum reaches pi or is NaN (an unordered compare). The angles are unsigned (acos), so the sum is the angle round the point for a point inside a convex
/// polygon (2 pi) and twice the polygon's width as seen from outside it (below pi only for a point far enough away: one close outside is taken for inside). Under three vertices: outside. Its only caller is
/// `CCPlaceable::Covers` 0x0074DC40 (0x0074DF66); a trigger's outline is tested by the crossing rule, [`contains_point`].
pub fn point_in_polygon_2d(point: Vec2, polygon: &[Vec2]) -> bool {
    let n = polygon.len();
    if n < 3 {
        return false;
    }
    let sum: f32 = (0..n)
        .map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % n]);
            Vec3::new(a.x - point.x, a.y - point.y, 0.0).angle_between_radians(Vec3::new(
                b.x - point.x,
                b.y - point.y,
                0.0,
            ))
        })
        .sum();
    // FCOMP of the float |sum| with the double at 0x00AF14C8, then TEST AH, 0x5 / JNP (0x004EB218 to 0x004EB223): only a
    // sum below it is outside, so a NaN sum (unordered) is inside.
    f64::from(sum.abs()).partial_cmp(&POINT_IN_POLYGON_HALF_TURN) != Some(std::cmp::Ordering::Less)
}

/// The double holding pi's float (0x00AF14C8) that [`point_in_polygon_2d`] compares the summed angles with (0x004EB218).
const POINT_IN_POLYGON_HALF_TURN: f64 = 3.141_592_741_012_573_2;

/// Whether an object can be used or selected: SetObjectInteractive (676) off makes it neither, as
/// a placeable's state with no actions does (a door's Dead row), but leaves it drawn (lib-agent-2,
/// SetPlaceableState at 0x0074F9D0). The byte (+0x42C) is 1 as every object is made (`CCObject::CCObject` 0x00699670,
/// `MOV byte ptr [ESI + 0x42c], 0x1` at 0x006999AF) until something clears it; every reader of it reads it here.
pub fn interactive(standing: &Standing) -> bool {
    standing.interaction.interactive
}

/// `CCObject::CanGlow` (0x00695640, the slot 0x19C of a placeable through `CCPlaceable::CanGlow` 0x0074BCF0 and the first
/// test of `CCCreature::CanGlow` 0x006AD200): the shown-in-room byte (+0x23C) set, then the +0x70 holder's slot 0x6C
/// (`CCObject::IsActive` 0x00699FA0, [`Activity::is_active`](crate::world::state::activity::Activity::is_active)) true,
/// then the interactive byte (+0x42C, [`interactive`]) set. False for an id naming no object.
/// `shown_in_room` is +0x23C as its owner keeps it:
/// [`ModelState::shown_in_room`](crate::world::state::object::model_state::ModelState::shown_in_room), which a
/// creature's update makes from its room; a placeable's is made by `CCPlaceable::AIUpdate` (0x0074D8C0, through
/// `SetShownInRoom` 0x0074BDC0, [`crate::world::objects::placeables::placeable_ai_update`]) from its rooms' state, set
/// for a state in view or seen before. Its glow asks slot 0x1A4 (in view,
/// [`crate::world::rooms::placeable_room_in_view`]) besides, so only the pad's pending target (0x0070C7D0) can tell the
/// two apart.
pub fn can_glow(world: &World, id: u32, shown_in_room: bool) -> bool {
    shown_in_room && world.activity(id).is_some_and(|a| a.is_active()) && world.standing(id).is_some_and(interactive)
}

/// `CCCreature::CanGlow` (0x006AD200), a creature's slot 0x19C: [`can_glow`] (0x00695640) of its own shown-in-room byte
/// (+0x23C, [`ModelState::shown_in_room`](crate::world::state::object::model_state::ModelState::shown_in_room)) first,
/// false where that is. Then a dead one (slot 0x1D0, `CCCreature::IsDead` 0x006A3660, answering 1 at 0x006AD21A) glows
/// when it has a lootable body bag (the tail jump to `CCCreature::HasLootableBodyBag` 0x006AB100,
/// [`crate::game::items::loot::lootable_body_bag`]). A living one glows when it is the controlled creature
/// (`IsControlled` 0x006A7D30), its cached IsHostile byte is set (+0x4E8,
/// [`crate::interface::explore_actions::is_hostile`](crate::gui::explore_actions::is_hostile)), it is in the party
/// (+0x4F8, [`crate::game::party::membership::in_party`]), the game mode (`CClientExoApp::GetGameMode` 0x005D5E70) is
/// not combat (the CMP with 1 at 0x006AD27E), or its combat word (`[[+0xC60]]`, the state `combat_state`) is not 0: in
/// combat a creature out of the fight, not hostile and not of the party, does not. The two bytes are read a second time
/// at 0x006AD25F and 0x006AD26A, a set one there answering false; the first reads having found both clear, nothing
/// between them writes either, so that answer is never given.
pub fn creature_can_glow(world: &World, data: Option<&dyn Data>, creature: u32) -> bool {
    let (Some(o), Some(model)) = (world.get(creature), world.model_state(creature)) else {
        return false;
    };
    if !can_glow(world, creature, model.shown_in_room) {
        return false;
    }
    if world.creature_dead(creature) {
        return crate::game::items::loot::lootable_body_bag(world, data.unwrap_or(&crate::game::NoTables), creature)
            .is_some();
    }
    creature == crate::game::party::selection::controlled(world)
        || crate::gui::explore_actions::is_hostile(world, creature)
        || crate::game::party::membership::in_party(world, creature)
        || world.game_mode_controller.mode() != crate::gui::GameMode::Combat
        || o.creature_data().is_some_and(|c| !c.combat.state().is_out())
}

/// `GameModeExplore::UpdateHoverObject` (0x0070D170), from the explore (and combat) mode's update: the hover object after
/// it, [`set_mouse_over`]'s `hovered`, for `hover` the hover object before it (the attribute `SetHoverObject` 0x0070C040
/// keeps), `cursor` the object under the cursor (the mode's +0xCC) and `over_gui` the interface's slot 0x11C (the pointer
/// over it).
///
/// While a target is selected (`g_selectedTarget` 0x00C06794 not -1, `selected`) it returns at once (0x0070D17A) and
/// the hover stays as it was: the selected target as `SelectTarget` (0x0070D154) set it, or none once the mode's leave
/// (0x007115A8) has cleared it, the leave not clearing the selected target. Else `SetHoverObject` is handed, where the
/// cursor object is a creature (`GetCreatureById` 0x005D58C0) and the pointer is not over the interface: the creature
/// when its shown-in-room byte (+0x23C,
/// [`ModelState::shown_in_room`](crate::world::state::object::model_state::ModelState::shown_in_room)) is set, its
/// +0x70 holder's slot 0x6C (`CCObject::IsActive` 0x00699FA0,
/// [`Activity::is_active`](crate::world::state::activity::Activity::is_active)) answers true, and it is alive (slot
/// 0x1D0, `IsDead`) or has a lootable body bag (`HasLootableBodyBag` 0x006AB100,
/// [`crate::game::items::loot::lootable_body_bag`]); else none (0x0070D29A), the placeable test not reached. Its
/// interactive byte (+0x42C) is not asked. Where it is no creature, or the pointer is over the interface: a placeable
/// (`GetPlaceableById` 0x005D5B40) with the pointer not over the interface, +0x23C set, active, and its interactive
/// byte (+0x42C, [`interactive`]) set, as [`can_glow`]; else none.
///
/// The creature's two tests are asked a second time at 0x0070D209 to choose between its own id (+0x4, 0x0070D224) for a
/// corpse with a bag and the cursor id (0x0070D238): the creature was found by the cursor id, so both are the one id.
pub fn update_hover_object(
    world: &World,
    data: Option<&dyn Data>,
    selected: Option<u32>,
    hover: Option<u32>,
    cursor: Option<u32>,
    over_gui: bool,
) -> Option<u32> {
    if selected.is_some() {
        return hover;
    }
    let id = cursor?;
    let o = world.get(id)?;
    let shown_in_room = world.model_state(id)?.shown_in_room;
    if over_gui {
        return None;
    }
    match o.kind {
        crate::world::state::object::ObjectType::Creature => (shown_in_room
            && world.activity(id).is_some_and(|a| a.is_active())
            && (!world.creature_dead(id)
                || crate::game::items::loot::lootable_body_bag(world, data.unwrap_or(&crate::game::NoTables), id)
                    .is_some()))
        .then_some(id),
        crate::world::state::object::ObjectType::Placeable => can_glow(world, id, shown_in_room).then_some(id),
        _ => None,
    }
}

/// The level `CCObject::UpdateGlow` (0x006965E0) hands the object's slot 0x1B8, which draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlowLevel {
    /// 0: not lit (black).
    None,
    /// 1: lit, the object's own colour.
    Lit,
    /// 2: a detected trap.
    Trapped,
}

/// What lights an object at level 1 in `UpdateGlow` (0x0069662B to 0x00696656).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlowMarks {
    /// The `HighlightObjects` key's byte (0x00C3525C).
    pub key: bool,
    /// The mouse-over byte (+0x42F).
    pub mouse_over: bool,
    /// The drag box's byte (+0x430).
    pub drag_select: bool,
    /// Inside an aimed ability's area (+0x42E).
    pub aimed_area: bool,
}

/// `CCObject::UpdateGlow` (0x006965E0): [`GlowLevel::None`] unless slot 0x19C (`can_glow`, the object's `CanGlow`) and
/// slot 0x1A4 (`in_view`: a placeable's rooms in view, +0x6E4 == 1, 0x0074CA70; a creature's true) answer true;
/// [`GlowLevel::Trapped`] when slot 0x24's object has its detected-trap word (+0x5EC) set (a placeable is its own,
/// 0x0079AF30; any other's is `Stub::ReturnZero` 0x004137B0, none); else [`GlowLevel::Lit`] with any of `marks`; else
/// none.
pub fn update_glow(o: &Object, can_glow: bool, in_view: bool, marks: GlowMarks) -> GlowLevel {
    if !can_glow || !in_view {
        return GlowLevel::None;
    }
    let trapped = o.placeable.as_ref().is_some_and(|p| p.trap_detected() != 0);
    if trapped {
        GlowLevel::Trapped
    } else if marks.key || marks.mouse_over || marks.drag_select || marks.aimed_area {
        GlowLevel::Lit
    } else {
        GlowLevel::None
    }
}

/// Whether `id`'s mouse-over byte (+0x42F) is set while `hovered` is the hover object (0x00C36048, which 0x0070C040 hands its
/// slot 0x1B4 with 1, the old one's with 0). `CCObject::SetMouseOver` (0x0069A110) sets the hovered object's own byte;
/// `CCCreature::SetMouseOver` (0x0069FFF0) sets a creature's and passes the same value on to its body bag (+0x790, read by
/// `GetPlaceableById` 0x005D5B40: a placeable still there) where the bag's body-bag flag (+0x600,
/// [`crate::world::objects::placeables::IS_BODY_BAG`]) is set (`CMP dword ptr [EAX + 0x600], 0x0` at 0x006A0019), whether
/// the creature is dead or not and whatever the bag holds.
pub fn set_mouse_over(world: &World, hovered: u32, id: u32) -> bool {
    if hovered == id {
        return true;
    }
    let is_creature = world
        .get(hovered)
        .is_some_and(|h| h.kind == crate::world::state::object::ObjectType::Creature);
    is_creature
        && crate::game::combat::body_bag::body_bag(world, hovered) == id
        && world.get(id).is_some_and(|b| {
            b.kind == crate::world::state::object::ObjectType::Placeable
                && b.placeable
                    .as_ref()
                    .map(|h| h.container.is_body_bag)
                    .as_ref()
                    .copied()
                    .unwrap_or(0)
                    != 0
        })
}

/// Whether `id`'s drag-select byte (+0x430) is set, `marked` being the list `UpdateDragSelect` (0x00712450) last handed
/// `GameModeExplore::SetDragSelectHighlight` (0x0070C900) with 1: it clears the old list (0) before it marks the rebuilt
/// one (0x007125AB-0x007125C5) and clears it at the release and while no drag is on (0x007125CF, 0x00712639), so the
/// caller hands an empty list then. Each id of the list that is a creature (`GetCreatureById`, 0x0070C940; any other id
/// is skipped, 0x0070C947) has its byte written (0x0070C94B); one outside the list is not touched.
pub fn set_drag_select_highlight(world: &World, marked: &[u32], id: u32) -> bool {
    marked.contains(&id)
        && world
            .get(id)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
}

/// `CCCreature` slot 0x1B8's colour for a hostile creature (`SetGlow::s_glowColorHostile`, 0x00C0220C).
pub const CREATURE_GLOW_HOSTILE: [f32; 3] = [130.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0];
/// `CCCreature` slot 0x1B8's colour for any other creature (`SetGlow::s_glowColorFriendly`, 0x00C02218).
pub const CREATURE_GLOW_FRIENDLY: [f32; 3] = [120.0 / 255.0, 100.0 / 255.0, 50.0 / 255.0];

/// `CCCreature::SetGlow` (0x006A1B80), the creature's slot 0x1B8: the colour its model is given for `level`. Level 0 gives
/// `Vector3::Zero` (0x004D4F10), black. Level 1 gives [`CREATURE_GLOW_HOSTILE`] when the byte at +0x4E8 is set
/// (`Stub::GetByte_0xC` at 0x006A1BA9, `hostile`), else [`CREATURE_GLOW_FRIENDLY`]. Any other level returns at 0x006A1BA1
/// with no colour set (`None`). A creature never gets level 2, because its slot 0x24 is `Stub::ReturnZero` ([`update_glow`]).
pub fn set_glow(level: GlowLevel, hostile: bool) -> Option<[f32; 3]> {
    match level {
        GlowLevel::None => Some([0.0; 3]),
        GlowLevel::Lit if hostile => Some(CREATURE_GLOW_HOSTILE),
        GlowLevel::Lit => Some(CREATURE_GLOW_FRIENDLY),
        GlowLevel::Trapped => None,
    }
}

/// `CCPlaceable` slot 0x1B8's colour at level 1 (`SetGlow::s_glowColorMode1`, 0x00C0CBCC).
pub const PLACEABLE_GLOW_LIT: [f32; 3] = [70.0 / 255.0, 70.0 / 255.0, 170.0 / 255.0];
/// `CCPlaceable` slot 0x1B8's colour at level 2, a detected trap (`SetGlow::s_glowColorMode2`, 0x00C0CBD8).
pub const PLACEABLE_GLOW_TRAPPED: [f32; 3] = [130.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0];

/// `CCPlaceable::SetGlow` (0x0074BD00), the placeable's slot 0x1B8: the colour its model (+0x70's slot 0x60,
/// `GetAnimation`; with none nothing is set, as a placeable with no meshes here) is given through its slot 0x24 for
/// `level`. Level 0 gives `Vector3::Zero` (0x004D4F10), black; 1 [`PLACEABLE_GLOW_LIT`]; 2 [`PLACEABLE_GLOW_TRAPPED`].
/// The tint's alpha argument is 0 each time (`PUSH 0x0`); the model keeps the object's own alpha.
pub fn placeable_set_glow(level: GlowLevel) -> [f32; 3] {
    match level {
        GlowLevel::None => [0.0; 3],
        GlowLevel::Lit => PLACEABLE_GLOW_LIT,
        GlowLevel::Trapped => PLACEABLE_GLOW_TRAPPED,
    }
}

/// A placeable used by `user`: `Orders::UseObject` (0x007F6550), as a click gives it. Nothing for no object (`007f6578 CMP
/// EBP,-0x1 / JZ 0x007f666e`; -1 alone). An action of 4, as a short (`007f6586 CMP BX,0x4 / JNZ
/// 0x007f659c`), is an attack, `Orders::Attack` (0x007F6410: [`crate::interface::explore_actions::attack_order`](crate::gui::explore_actions::attack_order), which makes its
/// own creature test). Any other, for a creature user (`GetCreatureById` 0x005D58C0, `007f65b0 CMP EDI,ESI / JZ 0x007f666e`): a
/// use-object command of the player's (`QueuePlayerCommand(0x1f, object 0, int 0 the action & 0xFFFF, front 0)`, `007f65f6 PUSH
/// 0x0 / PUSH ESI / PUSH 0x1f / CALL 0x0073d060`, so PLAYER_COMMAND_ADDED is raised, with row 31's add behaviour clearing what the
/// user was doing), carried out by its walk to the placeable and EVENT_TYPE_USE to its script; then EVENT_TYPE_PLACEABLE_ONCLICK
/// (78, `007f662b MOV dword ptr [EAX+0x20],0x4e`) run at once on the user's own script (`007f665f CALL 0x00698960`), its creator
/// the user (+0x24), its target the placeable (+0x28), int 0 the action (`007f6641 PUSH EBX / ... / CALL 0x00a5b710` on the
/// event, ECX the event at `007f6645`): player_core passes it on to its target (SignalEvent(GetEventTarget(ev), ev)). Last
/// `Orders::OrderReceived` (0x007F6370, `007f6666 CALL 0x007f6370`). The order's `action` (kept for GetPlaceableAction only by
/// the use itself, once sub-action 21 has checked it against the state's: `carry_out::use_object`) is the one the placeable's
/// state controller offers for its state (the app reads it from the install). The caller has checked [`interactive`].
pub fn use_order(f: &mut Functions<'_>, object: u32, user: u32, action: i32) {
    // Only -1 skips the order (`007f6578 CMP EBP,-0x1 / JZ 0x007f666e`; the message handler, 0x0070BC83, tests nothing before it):
    // OBJECT_INVALID is -1, so it is skipped.
    if object == u32::MAX {
        return;
    }
    let action = action & 0xFFFF;
    // 0x007F6550: `007f6586 CMP BX,0x4 / JNZ 0x007f659c`, before the user's creature test.
    if action == 4 {
        crate::gui::explore_actions::attack_order(f, user, object);
        return;
    }
    if !f
        .game
        .world
        .get(user)
        .is_some_and(|u| u.kind == crate::world::state::object::ObjectType::Creature)
    {
        return;
    }
    // Override -1: commands.gda's add behaviour of row 31, read through the game's tables (`queue_player_command`).
    crate::game::commands::queue::queue_player_command(
        &mut f.game,
        user,
        CommandData {
            kind: crate::game::commands::USE_OBJECT,
            ints: vec![action],
            objects: vec![object],
            ..CommandData::default()
        },
        false,
    );
    let mut click = EventData::new(PLACEABLE_ONCLICK);
    click.target = object;
    click.creator = user;
    click.data.set_ints(vec![action]);
    f.run_event_script(user, click);
    crate::gui::explore_actions::order_received(f, user, object);
}

/// EVENT_TYPE_PLACEABLE_ONCLICK (`Orders::UseObject` 0x007F6550 makes the event 0x4E).
const PLACEABLE_ONCLICK: i32 = 78;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A living creature shown in its room, active and interactive, in combat mode: not controlled, not hostile, not in
    /// the party, its combat word 0, so `CCCreature::CanGlow` (0x006AD200) answers false for it until one of them changes.
    fn glow_world() -> (World, u32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.set_dead_for_test(c, false);
        w.model_state_mut(c).unwrap().shown_in_room = true;
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Combat);
        (w, c)
    }

    /// A body bag's state controller: every state offers Action0 (`CCPlaceable::GetAction` 0x0074C720 non-zero).
    fn bag_tables() -> crate::test_support::Placeables {
        use crate::test_support::ANY;
        crate::test_support::Placeables::default().state(ANY, ANY, [3, 0, 0, 0, 0, 0, 0])
    }

    /// Every reason a living creature glows at once: controlled, hostile (+0x4E8), in the party (+0x4F8), the combat
    /// word set, outside combat mode.
    fn every_reason(w: &mut World, c: u32) {
        crate::game::party::selection::set_selection(w, c, false);
        crate::game::party::membership::set_follower_state(w, c, crate::game::party::membership::ACTIVE);
        let o = w.get_mut(c).unwrap();
        crate::test_support::creature_data_mut(o).hostility.is_hostile = true;
        crate::test_support::creature_data_mut(o)
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Explore);
    }

    /// 0x006AD203-0x006AD20D: `CCObject::CanGlow` (0x00695640) false answers false at once, whatever else holds: not shown
    /// in its room (+0x23C), not active, or not interactive (+0x42C).
    #[test]
    fn creature_can_glow_0x006ad200_needs_the_object_can_glow() {
        let (mut w, c) = glow_world();
        every_reason(&mut w, c);
        assert!(creature_can_glow(&w, None, c));
        w.model_state_mut(c).unwrap().shown_in_room = false;
        assert!(!creature_can_glow(&w, None, c), "not shown in its room");
        w.model_state_mut(c).unwrap().shown_in_room = true;
        w.activity_mut(c).unwrap().active = false;
        assert!(!creature_can_glow(&w, None, c), "not active");
        w.activity_mut(c).unwrap().active = true;
        w.standing_mut(c).unwrap().interaction.interactive = false;
        assert!(!creature_can_glow(&w, None, c), "not interactive");
    }

    /// 0x006AD21A-0x006AD222: a dead creature (slot 0x1D0 answering 1) answers `HasLootableBodyBag` (0x006AB100) alone:
    /// controlled, hostile, in the party, its combat word set and outside combat, it does not glow with no bag to loot, and
    /// glows with one.
    #[test]
    fn creature_can_glow_0x006ad200_a_corpse_glows_by_its_lootable_body_bag_alone() {
        let (mut w, c) = glow_world();
        every_reason(&mut w, c);
        w.set_dead_for_test(c, true);
        assert!(!creature_can_glow(&w, Some(&bag_tables()), c), "no bag");
        let bag = w.add(ObjectType::Placeable, "bag", "bag", w.module(), Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
        w.holdings_mut(bag).unwrap().inventory.push(item);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .corpse
            .body_bag = Some(bag);
        assert!(creature_can_glow(&w, Some(&bag_tables()), c), "a bag holding an item");
        // The state tables give the bag's action: with none, the bag offers no use and the corpse does not glow.
        assert!(!creature_can_glow(&w, None, c), "no state controller");
        w.holdings_mut(bag).unwrap().inventory.clear();
        assert!(!creature_can_glow(&w, Some(&bag_tables()), c), "an empty bag");
    }

    /// A world for `UpdateHoverObject` (0x0070D170): a living creature and a placeable, each shown in its room (+0x23C),
    /// active and interactive (+0x42C), outside combat.
    fn hover_world() -> (World, u32, u32) {
        let (mut w, c) = glow_world();
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Explore);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        for id in [c, p] {
            w.activity_mut(id).unwrap().active = true;
            w.model_state_mut(id).unwrap().shown_in_room = true;
            w.standing_mut(id).unwrap().interaction.interactive = true;
        }
        (w, c, p)
    }

    /// 0x0070D170-0x0070D17A: while `g_selectedTarget` (0x00C06794) is not -1 it returns at once with no `SetHoverObject`:
    /// the hover stays what it was (the selected target as `SelectTarget` 0x0070D154 set it, another object, or none after
    /// the mode's leave 0x007115A8 cleared it), whatever is under the cursor or the pointer over the interface.
    #[test]
    fn update_hover_object_0x0070d170_returns_at_once_while_a_target_is_selected() {
        let (w, c, p) = hover_world();
        assert_eq!(
            update_hover_object(&w, None, Some(c), Some(c), Some(p), false),
            Some(c),
            "the selected target stays lit, not the placeable under the cursor"
        );
        assert_eq!(
            update_hover_object(&w, None, Some(c), Some(c), None, true),
            Some(c),
            "nothing under the cursor does not clear it"
        );
        assert_eq!(
            update_hover_object(&w, None, Some(c), None, Some(p), false),
            None,
            "a hover the leave cleared is not given back to the selected target"
        );
        assert_eq!(
            update_hover_object(&w, None, Some(c), Some(p), Some(c), false),
            Some(p),
            "the hover as it was, not the selected target"
        );
    }

    /// 0x0070D24A-0x0070D24C: no creature and no placeable by the cursor id (none, or one gone) gives `SetHoverObject(-1)`,
    /// whatever the hover was.
    #[test]
    fn update_hover_object_0x0070d170_no_cursor_object_hovers_none() {
        let (w, c, _) = hover_world();
        assert_eq!(update_hover_object(&w, None, None, None, None, false), None);
        assert_eq!(update_hover_object(&w, None, None, Some(c), None, false), None);
        assert_eq!(update_hover_object(&w, None, None, Some(c), Some(9999), false), None);
    }

    /// 0x0070D238, 0x0070D288, 0x0070D29A: with no target selected the earlier hover has no say: the cursor object
    /// replaces it, and a cursor object failing its tests clears it.
    #[test]
    fn update_hover_object_0x0070d170_the_earlier_hover_has_no_say_with_no_target_selected() {
        let (mut w, c, p) = hover_world();
        assert_eq!(update_hover_object(&w, None, None, Some(p), Some(c), false), Some(c));
        assert_eq!(update_hover_object(&w, None, None, Some(c), Some(p), false), Some(p));
        w.standing_mut(p).unwrap().interaction.interactive = false;
        assert_eq!(update_hover_object(&w, None, None, Some(c), Some(p), false), None);
        assert_eq!(update_hover_object(&w, None, None, Some(c), Some(c), true), None);
    }

    /// 0x0070D1CB-0x0070D241: a living creature, shown (+0x23C) and active (slot 0x6C), the pointer not over the interface,
    /// is the hover.
    #[test]
    fn update_hover_object_0x0070d170_a_shown_active_living_creature_is_the_hover() {
        let (w, c, _) = hover_world();
        assert_eq!(update_hover_object(&w, None, None, None, Some(c), false), Some(c));
    }

    /// 0x0070D1EA-0x0070D22F: a dead creature (slot 0x1D0) is the hover, its own id, with a lootable body bag
    /// (`HasLootableBodyBag` 0x006AB100); without one the hover is none (0x0070D203).
    #[test]
    fn update_hover_object_0x0070d170_a_corpse_is_the_hover_by_its_lootable_body_bag() {
        let (mut w, c, _) = hover_world();
        w.set_dead_for_test(c, true);
        assert_eq!(
            update_hover_object(&w, Some(&bag_tables()), None, None, Some(c), false),
            None,
            "no bag"
        );
        let bag = w.add(ObjectType::Placeable, "bag", "bag", w.module(), Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
        w.holdings_mut(bag).unwrap().inventory.push(item);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .corpse
            .body_bag = Some(bag);
        assert_eq!(
            update_hover_object(&w, Some(&bag_tables()), None, None, Some(c), false),
            Some(c),
            "the corpse, not its bag"
        );
        assert_eq!(
            update_hover_object(&w, None, None, None, Some(c), false),
            None,
            "no state controller: no action"
        );
        w.holdings_mut(bag).unwrap().inventory.clear();
        assert_eq!(
            update_hover_object(&w, Some(&bag_tables()), None, None, Some(c), false),
            None,
            "an empty bag"
        );
    }

    /// 0x0070D1D1, 0x0070D1E4: a creature not shown in its room (+0x23C) or not active gives none.
    #[test]
    fn update_hover_object_0x0070d170_a_hidden_or_inactive_creature_hovers_none() {
        let (mut w, c, _) = hover_world();
        w.model_state_mut(c).unwrap().shown_in_room = false;
        assert_eq!(
            update_hover_object(&w, None, None, None, Some(c), false),
            None,
            "not shown"
        );
        w.model_state_mut(c).unwrap().shown_in_room = true;
        w.activity_mut(c).unwrap().active = false;
        assert_eq!(
            update_hover_object(&w, None, None, None, Some(c), false),
            None,
            "not active"
        );
        w.activity_mut(c).unwrap().active = true;
        w.activity_mut(c).unwrap().deactivating = true;
        assert_eq!(
            update_hover_object(&w, None, None, None, Some(c), false),
            None,
            "a deactivation pending"
        );
    }

    /// The creature path (0x0070D1CB-0x0070D241) reads no +0x42C: a creature made not interactive is still the hover.
    #[test]
    fn update_hover_object_0x0070d170_a_creatures_interactive_byte_is_not_asked() {
        let (mut w, c, _) = hover_world();
        w.standing_mut(c).unwrap().interaction.interactive = false;
        assert_eq!(update_hover_object(&w, None, None, None, Some(c), false), Some(c));
    }

    /// 0x0070D1C9, 0x0070D266: with the pointer over the interface (its slot 0x11C) neither a creature nor a placeable is
    /// the hover.
    #[test]
    fn update_hover_object_0x0070d170_over_the_interface_hovers_none() {
        let (w, c, p) = hover_world();
        assert_eq!(update_hover_object(&w, None, None, None, Some(c), true), None);
        assert_eq!(update_hover_object(&w, None, None, None, Some(p), true), None);
    }

    /// 0x0070D268-0x0070D291: a placeable shown (+0x23C), active and interactive (+0x42C) is the hover.
    #[test]
    fn update_hover_object_0x0070d170_a_shown_active_interactive_placeable_is_the_hover() {
        let (w, _, p) = hover_world();
        assert_eq!(update_hover_object(&w, None, None, None, Some(p), false), Some(p));
    }

    /// 0x0070D26E, 0x0070D27D, 0x0070D286: a placeable not shown, not active or not interactive gives none.
    #[test]
    fn update_hover_object_0x0070d170_a_placeable_failing_a_test_hovers_none() {
        let (mut w, _, p) = hover_world();
        w.model_state_mut(p).unwrap().shown_in_room = false;
        assert_eq!(
            update_hover_object(&w, None, None, None, Some(p), false),
            None,
            "not shown"
        );
        w.model_state_mut(p).unwrap().shown_in_room = true;
        w.activity_mut(p).unwrap().active = false;
        assert_eq!(
            update_hover_object(&w, None, None, None, Some(p), false),
            None,
            "not active"
        );
        w.activity_mut(p).unwrap().active = true;
        w.standing_mut(p).unwrap().interaction.interactive = false;
        assert_eq!(
            update_hover_object(&w, None, None, None, Some(p), false),
            None,
            "not interactive"
        );
    }

    /// 0x0070D24C: an object neither a creature nor a placeable (an item, a trigger) gives none.
    #[test]
    fn update_hover_object_0x0070d170_any_other_kind_hovers_none() {
        let (mut w, _, _) = hover_world();
        for kind in [ObjectType::Item, ObjectType::Trigger] {
            let id = w.add(kind, "x", "x", w.module(), Vec3::ZERO);
            w.activity_mut(id).unwrap().active = true;
            w.model_state_mut(id).unwrap().shown_in_room = true;
            assert_eq!(
                update_hover_object(&w, None, None, None, Some(id), false),
                None,
                "{kind:?}"
            );
        }
    }

    /// 0x006AD227-0x006AD233: the controlled creature (`IsControlled` 0x006A7D30) glows in combat mode with nothing else.
    #[test]
    fn creature_can_glow_0x006ad200_the_controlled_creature_glows_in_combat() {
        let (mut w, c) = glow_world();
        assert!(!creature_can_glow(&w, None, c));
        crate::game::party::selection::set_selection(&mut w, c, false);
        assert_eq!(crate::game::party::selection::controlled(&w), c);
        assert!(creature_can_glow(&w, None, c));
    }

    /// 0x006AD235-0x006AD24A: the cached IsHostile byte (+0x4E8) set glows it in combat mode with its combat word 0.
    #[test]
    fn creature_can_glow_0x006ad200_a_hostile_creature_glows_in_combat() {
        let (mut w, c) = glow_world();
        assert!(!creature_can_glow(&w, None, c));
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .hostility
            .is_hostile = true;
        assert!(creature_can_glow(&w, None, c));
    }

    /// 0x006AD24C-0x006AD25B: in the party (+0x4F8, `CCParty::IsInParty`) glows it in combat mode with its combat word 0.
    #[test]
    fn creature_can_glow_0x006ad200_a_party_member_glows_in_combat() {
        let (mut w, c) = glow_world();
        assert!(!creature_can_glow(&w, None, c));
        crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
        assert!(creature_can_glow(&w, None, c));
    }

    /// 0x006AD273-0x006AD281: any game mode but combat (`GetGameMode` 0x005D5E70 not 1) glows a living creature that passes
    /// `CCObject::CanGlow`, its -1 with no mode too.
    #[test]
    fn creature_can_glow_0x006ad200_any_mode_but_combat_glows() {
        let (mut w, c) = glow_world();
        assert!(!creature_can_glow(&w, None, c));
        for mode in [
            crate::gui::GameMode::Invalid,
            crate::gui::GameMode::Explore,
            crate::gui::GameMode::Dead,
            crate::gui::GameMode::Gui,
            crate::gui::GameMode::Dialog,
            crate::gui::GameMode::Cutscene,
        ] {
            w.game_mode_controller.set_mode_for_test(mode);
            assert!(creature_can_glow(&w, None, c), "{mode:?}");
        }
    }

    /// 0x006AD283-0x006AD294: in combat mode, a creature neither controlled, hostile nor in the party glows exactly when its
    /// combat word (`[[+0xC60]]`) is not 0: any value, not only 1.
    #[test]
    fn creature_can_glow_0x006ad200_in_combat_the_combat_word_decides() {
        let (mut w, c) = glow_world();
        assert!(!creature_can_glow(&w, None, c));
        for (word, glows) in [(0, false), (1, true), (2, true), (-1, true)] {
            crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
                .combat
                .set_state(crate::game::combat::combat_data::CombatState::from_script(word));
            assert_eq!(creature_can_glow(&w, None, c), glows, "{word}");
        }
    }

    /// `CCTrigger::ContainsPoint` 0x00799130: with no vertices the loop is skipped (JLE at 0x00799146) and a count of 0 is
    /// even.
    #[test]
    fn contains_point_0x00799130_an_empty_outline_holds_nothing() {
        assert!(!contains_point(Vec2::new(0.0, 0.0), &[]));
        assert!(!contains_point(Vec2::new(1.0, 1.0), &[]));
    }

    /// 0x00799130: the edges above the point along +y are counted, and an odd count holds it.
    #[test]
    fn contains_point_0x00799130_a_square_holds_its_inside_only() {
        assert!(contains_point(Vec2::new(2.0, 2.0), &SQUARE));
        assert!(contains_point(Vec2::new(0.5, 3.5), &SQUARE));
        assert!(!contains_point(Vec2::new(5.0, 2.0), &SQUARE));
        assert!(!contains_point(Vec2::new(-1.0, 2.0), &SQUARE));
        assert!(!contains_point(Vec2::new(2.0, -1.0), &SQUARE));
        assert!(!contains_point(Vec2::new(2.0, 5.0), &SQUARE));
    }

    /// 0x00799130 is even-odd: under a notch two edges lie above the point (out), under an arm one does (in).
    #[test]
    fn contains_point_0x00799130_a_concave_outline_leaves_its_notch_out() {
        let notch = [
            Vec2::new(0.0, 0.0),
            Vec2::new(6.0, 0.0),
            Vec2::new(6.0, 6.0),
            Vec2::new(4.0, 6.0),
            Vec2::new(4.0, 2.0),
            Vec2::new(2.0, 2.0),
            Vec2::new(2.0, 6.0),
            Vec2::new(0.0, 6.0),
        ];
        assert!(contains_point(Vec2::new(1.0, 5.0), &notch));
        assert!(contains_point(Vec2::new(5.0, 5.0), &notch));
        assert!(contains_point(Vec2::new(3.0, 1.0), &notch));
        assert!(!contains_point(Vec2::new(3.0, 5.0), &notch));
    }

    /// 0x00799130: an edge counts only for a point strictly below it (FCOMP / JP at 0x007991D3). On the square's top edge
    /// no edge is above the point (out); on its bottom edge the top one still is (in).
    #[test]
    fn contains_point_0x00799130_a_point_on_an_edge_is_not_below_it() {
        assert!(!contains_point(Vec2::new(2.0, 4.0), &SQUARE));
        assert!(contains_point(Vec2::new(2.0, 0.0), &SQUARE));
    }

    /// 0x00799130: a vertical edge (equal x, JNP at 0x0079918E) adds no count of its own. Below the square's corners only
    /// the vertex counts (0x007992DD to 0x0079930C) and the top edge's closed end come to three: held. The vertical side
    /// above the point would make it four.
    #[test]
    fn contains_point_0x00799130_a_vertical_edge_counts_nothing() {
        assert!(contains_point(Vec2::new(4.0, -1.0), &SQUARE));
        assert!(contains_point(Vec2::new(0.0, -1.0), &SQUARE));
    }

    /// 0x00799130: a flat edge's x range is closed at its start and open at its end, whichever way it runs (+x at
    /// 0x00799292 and 0x0079929E, -x at 0x007992C6 and 0x007992D2). Under a roof's apex only one of the two roof edges
    /// counts; the apex's vertex count adds the second, so the point is out, the roof running either way round.
    #[test]
    fn contains_point_0x00799130_a_flat_edge_is_half_open_in_x() {
        let roof = [
            Vec2::new(0.0, 0.0),
            Vec2::new(8.0, 0.0),
            Vec2::new(8.0, 4.0),
            Vec2::new(4.0, 5.0),
            Vec2::new(0.0, 4.0),
        ];
        assert!(!contains_point(Vec2::new(4.0, 2.0), &roof));
        assert!(contains_point(Vec2::new(2.0, 2.0), &roof));
        assert!(contains_point(Vec2::new(6.0, 2.0), &roof));
        let reversed = [
            Vec2::new(0.0, 4.0),
            Vec2::new(4.0, 5.0),
            Vec2::new(8.0, 4.0),
            Vec2::new(8.0, 0.0),
            Vec2::new(0.0, 0.0),
        ];
        assert!(!contains_point(Vec2::new(4.0, 2.0), &reversed));
        assert!(contains_point(Vec2::new(2.0, 2.0), &reversed));
        assert!(contains_point(Vec2::new(6.0, 2.0), &reversed));
    }

    /// 0x00799130: a steep edge (|dy| > |dx|) is bounded by its y at the point's x instead of x: running up it counts for
    /// cur.y <= y < next.y (0x0079922F, 0x0079929E), running down for next.y < y <= cur.y (0x0079925D, 0x0079926A). Under a
    /// steep roof's apex only the falling edge counts, plus the apex's vertex count: out. Beside it, one edge: in.
    #[test]
    fn contains_point_0x00799130_a_steep_edge_is_half_open_in_y() {
        let spire = [
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(2.0, 4.0),
            Vec2::new(1.0, 8.0),
            Vec2::new(0.0, 4.0),
        ];
        assert!(!contains_point(Vec2::new(1.0, 2.0), &spire));
        assert!(contains_point(Vec2::new(0.5, 2.0), &spire));
        assert!(contains_point(Vec2::new(1.5, 2.0), &spire));
        assert!(!contains_point(Vec2::new(1.0, 9.0), &spire));
    }

    /// 0x00799130: when the point's x is the next vertex's, one more is counted if p.y < next.y or p.y <= cur.y
    /// (0x007992DD to 0x0079930C). On the square's left side the two corners add two and no edge counts. On its right
    /// side the corner and the top edge's closed end add two. Both are out.
    #[test]
    fn contains_point_0x00799130_a_point_level_with_a_vertex_counts_it() {
        assert!(!contains_point(Vec2::new(0.0, 2.0), &SQUARE));
        assert!(!contains_point(Vec2::new(4.0, 2.0), &SQUARE));
        assert!(!contains_point(Vec2::new(0.0, 4.0), &SQUARE));
        assert!(!contains_point(Vec2::new(4.0, 4.0), &SQUARE));
    }

    /// 0x00799130: the last vertex runs back to the first (index 0 at count - 1, 0x0079916D to 0x00799174). In this
    /// triangle only the closing edge lies above the point. A point inside is held whichever way the vertices run.
    #[test]
    fn contains_point_0x00799130_the_outline_closes_on_its_first_vertex() {
        let triangle = [Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(2.0, 4.0)];
        assert!(contains_point(Vec2::new(1.0, 1.0), &triangle));
        let reversed = [Vec2::new(2.0, 4.0), Vec2::new(4.0, 0.0), Vec2::new(0.0, 0.0)];
        assert!(contains_point(Vec2::new(1.0, 1.0), &reversed));
        let clockwise = [SQUARE[3], SQUARE[2], SQUARE[1], SQUARE[0]];
        assert!(contains_point(Vec2::new(2.0, 2.0), &clockwise));
        assert!(!contains_point(Vec2::new(5.0, 2.0), &clockwise));
    }

    const SQUARE: [Vec2; 4] = [
        Vec2::new(0.0, 0.0),
        Vec2::new(4.0, 0.0),
        Vec2::new(4.0, 4.0),
        Vec2::new(0.0, 4.0),
    ];

    /// `Geometry::PointInPolygon2D` 0x004EB100: under three vertices (CMP ECX, 3 at 0x004EB10F) no point is inside, not even
    /// one that two vertices go round, nor a NaN point that would be inside a polygon of three.
    #[test]
    fn a_polygon_under_three_vertices_holds_nothing() {
        assert!(!point_in_polygon_2d(Vec2::new(2.0, 2.0), &[]));
        assert!(!point_in_polygon_2d(Vec2::new(0.0, 0.0), &SQUARE[..1]));
        assert!(!point_in_polygon_2d(Vec2::new(2.0, 0.0), &SQUARE[..2]));
        assert!(!point_in_polygon_2d(Vec2::new(2.0, 2.0), &SQUARE[..2]));
        assert!(!point_in_polygon_2d(Vec2::new(f32::NAN, 0.0), &SQUARE[..2]));
    }

    /// 0x004EB100: a point inside a convex polygon sees the angles go once round it (2 pi), which is at least pi: inside,
    /// whichever way the vertices run (the angles are unsigned).
    #[test]
    fn a_point_inside_a_convex_polygon_is_inside() {
        assert!(point_in_polygon_2d(Vec2::new(2.0, 2.0), &SQUARE));
        assert!(point_in_polygon_2d(Vec2::new(0.5, 3.5), &SQUARE));
        let mut reversed = SQUARE;
        reversed.reverse();
        assert!(point_in_polygon_2d(Vec2::new(2.0, 2.0), &reversed));
        let triangle = [Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(0.0, 6.0)];
        assert!(point_in_polygon_2d(Vec2::new(1.0, 1.0), &triangle));
    }

    /// 0x004EB100: from a point far enough out the polygon spans under a quarter turn, the angles sum to twice that, under
    /// pi: outside.
    #[test]
    fn a_point_far_outside_is_outside() {
        assert!(!point_in_polygon_2d(Vec2::new(50.0, 2.0), &SQUARE));
        assert!(!point_in_polygon_2d(Vec2::new(-30.0, -30.0), &SQUARE));
        assert!(!point_in_polygon_2d(Vec2::new(2.0, -100.0), &SQUARE));
    }

    /// 0x004EB100: the angles are unsigned (acos), not a winding, so a point close outside that sees the polygon span over a
    /// quarter turn sums over pi going there and back: the exe takes it for inside.
    #[test]
    fn a_point_close_outside_is_taken_for_inside() {
        // From (5, 2) the square spans about 127 degrees.
        assert!(point_in_polygon_2d(Vec2::new(5.0, 2.0), &SQUARE));
        assert!(point_in_polygon_2d(Vec2::new(2.0, -1.0), &SQUARE));
    }

    /// 0x004EB100: the closing edge, last vertex to first ((i+1) mod n at 0x004EB19D), is summed. From the origin this
    /// triangle runs 0, 45 and about 101 degrees: the two open edges sum to about 101 degrees, under pi, and only the
    /// closing edge's 101 degrees bring it over.
    #[test]
    fn the_closing_edge_from_the_last_vertex_to_the_first_counts() {
        let triangle = [Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(-0.2, 1.0)];
        assert!(point_in_polygon_2d(Vec2::new(0.0, 0.0), &triangle));
        // Where the vertices start does not matter: the same edges are summed.
        let rotated = [Vec2::new(1.0, 1.0), Vec2::new(-0.2, 1.0), Vec2::new(1.0, 0.0)];
        assert!(point_in_polygon_2d(Vec2::new(0.0, 0.0), &rotated));
    }

    /// 0x004EB100: a NaN sum (a point with a NaN or infinite coordinate, whose vectors normalise to NaN) compares unordered
    /// with pi, and TEST AH, 0x5 / JNP at 0x004EB220 takes that for inside.
    #[test]
    fn a_nan_sum_is_inside() {
        assert!(point_in_polygon_2d(Vec2::new(f32::NAN, 2.0), &SQUARE));
        assert!(point_in_polygon_2d(Vec2::new(2.0, f32::NAN), &SQUARE));
        assert!(point_in_polygon_2d(Vec2::new(f32::INFINITY, 2.0), &SQUARE));
        assert!(point_in_polygon_2d(Vec2::new(2.0, f32::NEG_INFINITY), &SQUARE));
    }

    /// 0x004EB100: a sum of exactly pi's float is inside (only a sum below the double at 0x00AF14C8 is outside). The point is
    /// on the first vertex: its vector is too short and normalises to (1, 0) (`Vector3::Normalized`), so the angles are 0,
    /// pi/2's float and pi/2's float again, whose sum is exactly pi's float.
    #[test]
    fn a_sum_of_exactly_pi_is_inside() {
        assert_eq!(POINT_IN_POLYGON_HALF_TURN, f64::from(std::f32::consts::PI));
        assert_eq!(std::f32::consts::FRAC_PI_2 * 2.0, std::f32::consts::PI);
        assert!(point_in_polygon_2d(
            Vec2::new(0.0, 0.0),
            &[Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)]
        ));
    }

    #[test]
    fn an_object_is_interactive_unless_the_script_turned_it_off() {
        let mut world = World::default();
        let id = world.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        assert!(interactive(world.standing(id).unwrap()));
        world.standing_mut(id).unwrap().interaction.interactive = false;
        assert!(!interactive(world.standing(id).unwrap()));
    }

    /// A creature that is shown in its room, active and interactive, as `CCObject::CanGlow` (0x00695640) asks it.
    fn glowing_creature(world: &mut World) -> u32 {
        let id = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        let a = world.activity_mut(id).unwrap();
        a.active = true;
        a.deactivating = false;
        world.model_state_mut(id).unwrap().shown_in_room = true;
        world.standing_mut(id).unwrap().interaction.interactive = true;
        id
    }

    /// 0x00695643, 0x00695655, 0x0069565B: +0x23C, `IsActive` and +0x42C all hold, so `MOV AL, 1` (0x00695664).
    #[test]
    fn ccobject_can_glow_0x00695640_is_true_when_shown_active_and_interactive() {
        let mut world = World::default();
        let id = glowing_creature(&mut world);
        let o = world.model_state(id).unwrap();
        assert!(can_glow(&world, id, o.shown_in_room));
    }

    /// `CMP [ESI+0x23C], 0 / JZ 0x00695668` (0x00695643): not shown in its room, no glow.
    #[test]
    fn ccobject_can_glow_0x00695640_is_false_when_not_shown_in_room() {
        let mut world = World::default();
        let id = glowing_creature(&mut world);
        world.model_state_mut(id).unwrap().shown_in_room = false;
        let o = world.model_state(id).unwrap();
        assert!(!can_glow(&world, id, o.shown_in_room));
    }

    /// Slot 0x6C is `IsActive` (0x00699FA0: +0x2C5 set and +0x421 clear), `TEST AL, AL / JZ` (0x00695657): an object
    /// switched off, or one whose deactivation is pending, does not glow.
    #[test]
    fn ccobject_can_glow_0x00695640_is_false_when_not_active_or_deactivating() {
        let mut world = World::default();
        let off = glowing_creature(&mut world);
        world.activity_mut(off).unwrap().active = false;
        let pending = glowing_creature(&mut world);
        world.activity_mut(pending).unwrap().deactivating = true;
        for id in [off, pending] {
            assert!(!can_glow(&world, id, true), "object {id}");
        }
    }

    /// `CMP [ESI+0x42C], 0 / JZ` (0x0069565B): an object not interactive does not glow; one with no flag written reads as
    /// interactive.
    #[test]
    fn ccobject_can_glow_0x00695640_needs_the_interactive_byte() {
        let mut world = World::default();
        let id = glowing_creature(&mut world);
        world.standing_mut(id).unwrap().interaction.interactive = false;
        assert!(!can_glow(&world, id, true));
        world.standing_mut(id).unwrap().interaction.interactive = true;
        assert!(can_glow(&world, id, true));
    }

    /// `CCPlaceable::CanGlow` (0x0074BCF0) calls `CCObject::CanGlow` (0x00695640) and answers its byte as a bool: shown,
    /// active and interactive, the placeable glows.
    #[test]
    fn ccplaceable_can_glow_0x0074bcf0_is_true_when_shown_active_and_interactive() {
        let mut world = World::default();
        let id = glowing_placeable(&mut world);
        assert!(can_glow(&world, id, true));
    }

    /// 0x0074BCF0 through 0x00695643: a placeable not shown in its rooms does not glow, active and interactive though.
    #[test]
    fn ccplaceable_can_glow_0x0074bcf0_is_false_when_not_shown_in_room() {
        let mut world = World::default();
        let id = glowing_placeable(&mut world);
        assert!(!can_glow(&world, id, false));
    }

    /// 0x0074BCF0 through 0x0069565B: a placeable whose interactive byte (+0x42C) is clear does not glow.
    #[test]
    fn ccplaceable_can_glow_0x0074bcf0_is_false_when_not_interactive() {
        let mut world = World::default();
        let id = glowing_placeable(&mut world);
        world.standing_mut(id).unwrap().interaction.interactive = false;
        assert!(!can_glow(&world, id, true));
    }

    /// 0x0074BCF0 through 0x00695657 (`IsActive` 0x00699FA0): a placeable switched off, or deactivating, does not glow.
    #[test]
    fn ccplaceable_can_glow_0x0074bcf0_is_false_when_not_active() {
        let mut world = World::default();
        let off = glowing_placeable(&mut world);
        world.activity_mut(off).unwrap().active = false;
        let pending = glowing_placeable(&mut world);
        world.activity_mut(pending).unwrap().deactivating = true;
        for id in [off, pending] {
            assert!(!can_glow(&world, id, true), "placeable {id}");
        }
    }

    /// Every mark set, for the tests that check the level-0 exits come first.
    const ALL_MARKS: GlowMarks = GlowMarks {
        key: true,
        mouse_over: true,
        drag_select: true,
        aimed_area: true,
    };

    /// A creature with a body bag recorded (+0x790), the bag's body-bag flag (+0x600) as given.
    fn creature_with_bag(world: &mut World, flag: i32) -> (u32, u32) {
        let c = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        let bag = world.add(ObjectType::Placeable, "bag", "bag", 0, Vec3::ZERO);
        crate::test_support::creature_data_mut(world.get_mut(c).unwrap())
            .corpse
            .body_bag = Some(bag);
        crate::world::objects::placeables::set_is_body_bag(world, bag, flag);
        (c, bag)
    }

    fn marks(mouse_over: bool) -> GlowMarks {
        GlowMarks {
            mouse_over,
            ..GlowMarks::default()
        }
    }

    /// `CCCreature::SetMouseOver` (0x0069FFF0): +0x42F written (0x0069FFF8) and `UpdateGlow` run (0x0069FFFE), so a
    /// creature able to glow with no other mark is lit at 1 while hovered and at 0 once the hover moves away.
    #[test]
    fn ccreature_set_mouse_over_0x0069fff0_lights_the_creature_while_hovered() {
        let mut world = World::default();
        let (c, _) = creature_with_bag(&mut world, 1);
        let other = world.add(ObjectType::Creature, "o", "o", 0, Vec3::ZERO);
        let o = world.get(c).unwrap();
        assert!(set_mouse_over(&world, c, c));
        assert_eq!(
            update_glow(o, true, true, marks(set_mouse_over(&world, c, c))),
            GlowLevel::Lit
        );
        assert!(!set_mouse_over(&world, other, c));
        assert_eq!(
            update_glow(o, true, true, marks(set_mouse_over(&world, other, c))),
            GlowLevel::None
        );
    }

    /// The bag (+0x790, `GetPlaceableById` at 0x006A0010) with +0x600 set (0x006A0019) is handed the same value through its
    /// slot 0x1B4 (0x006A002D): marked while its creature is hovered, unmarked once not.
    #[test]
    fn ccreature_set_mouse_over_0x0069fff0_passes_it_to_the_body_bag() {
        let mut world = World::default();
        let (c, bag) = creature_with_bag(&mut world, 1);
        let other = world.add(ObjectType::Creature, "o", "o", 0, Vec3::ZERO);
        assert!(set_mouse_over(&world, c, bag));
        let b = world.get(bag).unwrap();
        assert_eq!(
            update_glow(b, true, true, marks(set_mouse_over(&world, c, bag))),
            GlowLevel::Lit
        );
        assert!(!set_mouse_over(&world, other, bag));
        assert_eq!(
            update_glow(b, true, true, marks(set_mouse_over(&world, other, bag))),
            GlowLevel::None
        );
    }

    /// Nothing between 0x006A0003 and 0x006A002D asks whether the creature is dead or what the bag holds: a live creature's
    /// bag and a dead one's empty bag are both marked.
    #[test]
    fn ccreature_set_mouse_over_0x0069fff0_passes_it_alive_or_dead_whatever_the_bag_holds() {
        let mut world = World::default();
        let (c, bag) = creature_with_bag(&mut world, 1);
        world.set_dead_for_test(c, false);
        assert!(world.holdings(bag).unwrap().inventory.is_empty());
        assert!(set_mouse_over(&world, c, bag));
        world.set_dead_for_test(c, true);
        assert!(set_mouse_over(&world, c, bag));
    }

    /// `CMP dword ptr [EAX + 0x600], 0x0 / JZ 0x006A002F` (0x006A0019): a bag whose body-bag flag is clear is not marked.
    #[test]
    fn ccreature_set_mouse_over_0x0069fff0_skips_a_bag_whose_flag_is_clear() {
        let mut world = World::default();
        let (c, bag) = creature_with_bag(&mut world, 0);
        assert!(!set_mouse_over(&world, c, bag));
        // Any non-zero flag passes the CMP with 0.
        crate::world::objects::placeables::set_is_body_bag(&mut world, bag, 7);
        assert!(set_mouse_over(&world, c, bag));
    }

    /// `GetPlaceableById` (0x005D5B40) answering null (`TEST EAX, EAX / JZ` at 0x006A0015): no bag recorded, a recorded
    /// bag since destroyed, or an id naming an object that is not a placeable is handed nothing.
    #[test]
    fn ccreature_set_mouse_over_0x0069fff0_skips_a_bag_that_is_no_placeable() {
        let mut world = World::default();
        let (c, bag) = creature_with_bag(&mut world, 1);
        let lone = world.add(ObjectType::Creature, "l", "l", 0, Vec3::ZERO);
        let stray = world.add(ObjectType::Placeable, "s", "s", 0, Vec3::ZERO);
        crate::world::objects::placeables::set_is_body_bag(&mut world, stray, 1);
        assert!(!set_mouse_over(&world, lone, stray));
        // A creature recorded as the bag: not a placeable.
        let not_bag = world.add(ObjectType::Creature, "n", "n", 0, Vec3::ZERO);
        if let Some(h) = world.get_mut(not_bag).unwrap().placeable.as_mut() {
            h.container.is_body_bag = 1;
        }
        crate::test_support::creature_data_mut(world.get_mut(lone).unwrap())
            .corpse
            .body_bag = Some(not_bag);
        assert!(!set_mouse_over(&world, lone, not_bag));
        // The bag destroyed: the recorded id names nothing.
        let _ = world.destroy(bag);
        assert!(!set_mouse_over(&world, c, bag));
    }

    /// The id comes from the hovered creature's own +0x790 (0x006A0003): another creature's bag, or another placeable with
    /// the flag, is not marked.
    #[test]
    fn ccreature_set_mouse_over_0x0069fff0_marks_only_its_own_bag() {
        let mut world = World::default();
        let (c, bag) = creature_with_bag(&mut world, 1);
        let (_, other_bag) = creature_with_bag(&mut world, 1);
        let flagged = world.add(ObjectType::Placeable, "f", "f", 0, Vec3::ZERO);
        crate::world::objects::placeables::set_is_body_bag(&mut world, flagged, 1);
        assert!(set_mouse_over(&world, c, bag));
        assert!(!set_mouse_over(&world, c, other_bag));
        assert!(!set_mouse_over(&world, c, flagged));
    }

    /// `GameModeExplore::SetHoverObject` (0x0070C040), the id the same as the hover (`CMP EBX, EAX / JZ` at 0x0070C04F):
    /// nothing is called and nothing stored, so what is marked stays as it was.
    #[test]
    fn game_mode_explore_set_hover_object_0x0070c040_same_id_changes_nothing() {
        let mut world = World::default();
        let (c, bag) = creature_with_bag(&mut world, 1);
        let other = world.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        let before: Vec<bool> = [c, bag, other]
            .iter()
            .map(|&id| set_mouse_over(&world, c, id))
            .collect();
        let after: Vec<bool> = [c, bag, other]
            .iter()
            .map(|&id| set_mouse_over(&world, c, id))
            .collect();
        assert_eq!(before, after);
        assert_eq!(after, vec![true, true, false]);
    }

    /// 0x0070C07D: the old hover's slot 0x1B4 with 0. Once the hover moves on, the old object (and a creature's flagged
    /// bag, 0x0069FFF0) is no longer marked and its glow falls to 0.
    #[test]
    fn game_mode_explore_set_hover_object_0x0070c040_unmarks_the_old_hover() {
        let mut world = World::default();
        let (old, bag) = creature_with_bag(&mut world, 1);
        let new = world.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        assert!(set_mouse_over(&world, old, old) && set_mouse_over(&world, old, bag));
        assert!(!set_mouse_over(&world, new, old));
        assert!(!set_mouse_over(&world, new, bag));
        let o = world.get(old).unwrap();
        assert_eq!(
            update_glow(o, true, true, marks(set_mouse_over(&world, new, old))),
            GlowLevel::None
        );
    }

    /// 0x0070C08F: the new hover's slot 0x1B4 with 1. The new object (and a creature's flagged bag) is marked and lit at 1.
    #[test]
    fn game_mode_explore_set_hover_object_0x0070c040_marks_the_new_hover() {
        let mut world = World::default();
        let old = world.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        let (new, bag) = creature_with_bag(&mut world, 1);
        assert!(!set_mouse_over(&world, old, new) && !set_mouse_over(&world, old, bag));
        assert!(set_mouse_over(&world, new, new));
        assert!(set_mouse_over(&world, new, bag));
        let n = world.get(new).unwrap();
        assert_eq!(
            update_glow(n, true, true, marks(set_mouse_over(&world, new, new))),
            GlowLevel::Lit
        );
    }

    /// `GetObjectById` (0x005D5BE0) answering null (`TEST ESI/EDI` at 0x0070C06F and 0x0070C083): a hover of -1 (`Leave`'s
    /// `SetHoverObject(-1)`) or of an object since destroyed marks no object.
    #[test]
    fn game_mode_explore_set_hover_object_0x0070c040_a_hover_with_no_object_marks_nothing() {
        let mut world = World::default();
        let (c, bag) = creature_with_bag(&mut world, 1);
        let p = world.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        for id in [c, bag, p] {
            assert!(
                !set_mouse_over(&world, crate::scripting::value::OBJECT_INVALID, id),
                "object {id}"
            );
        }
        let gone = world.add(ObjectType::Creature, "g", "g", 0, Vec3::ZERO);
        let _ = world.destroy(gone);
        for id in [c, bag, p] {
            assert!(!set_mouse_over(&world, gone, id), "object {id}");
        }
    }

    /// 0x0070C0A3: the id given is stored as the hover (attribute 0x00C36048) after the old one's clear and the new one's
    /// mark, so the marks afterwards are the given hover's alone, whatever the hover was before.
    #[test]
    fn game_mode_explore_set_hover_object_0x0070c040_marks_follow_the_stored_hover_alone() {
        let mut world = World::default();
        let (c, bag) = creature_with_bag(&mut world, 1);
        let p = world.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        let q = world.add(ObjectType::Placeable, "q", "q", 0, Vec3::ZERO);
        let all = [c, bag, p, q];
        let marked = |hover: u32| -> Vec<bool> { all.iter().map(|&id| set_mouse_over(&world, hover, id)).collect() };
        for hover in all {
            let expected: Vec<bool> = all.iter().map(|&id| id == hover || (hover == c && id == bag)).collect();
            assert_eq!(marked(hover), expected, "hover {hover}");
        }
    }

    fn placeable(world: &mut World, trapped: bool) -> u32 {
        let id = world.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        if trapped {
            world
                .get_mut(id)
                .unwrap()
                .placeable
                .as_mut()
                .unwrap()
                .load_trap_detected(1);
        }
        id
    }

    /// `TEST AL, AL / JZ 0x00696675` after slot 0x19C (0x006965ED): an object that cannot glow is at 0, trap and marks
    /// whatever.
    #[test]
    fn ccobject_update_glow_0x006965e0_is_none_when_it_cannot_glow() {
        let mut world = World::default();
        let p = placeable(&mut world, true);
        assert_eq!(
            update_glow(world.get(p).unwrap(), false, true, ALL_MARKS),
            GlowLevel::None
        );
    }

    /// `JZ 0x00696675` after slot 0x1A4 (0x00696603): a placeable out of view is at 0 even with the key held.
    #[test]
    fn ccobject_update_glow_0x006965e0_is_none_when_slot_0x1a4_is_false() {
        let mut world = World::default();
        let p = placeable(&mut world, true);
        assert_eq!(
            update_glow(world.get(p).unwrap(), true, false, ALL_MARKS),
            GlowLevel::None
        );
    }

    /// 0x00696612 to 0x00696627: a placeable's detected trap (+0x5EC) gives 2, lit or not.
    #[test]
    fn ccobject_update_glow_0x006965e0_a_detected_trap_is_level_2_lit_or_not() {
        let mut world = World::default();
        let p = placeable(&mut world, true);
        let o = world.get(p).unwrap();
        assert_eq!(update_glow(o, true, true, GlowMarks::default()), GlowLevel::Trapped);
        assert_eq!(update_glow(o, true, true, ALL_MARKS), GlowLevel::Trapped);
    }

    /// The key's byte 0x00C3525C alone gives 1 (0x0069662B, PUSH 1 at 0x0069663C).
    #[test]
    fn ccobject_update_glow_0x006965e0_the_key_lights_it() {
        let mut world = World::default();
        let p = placeable(&mut world, false);
        let marks = GlowMarks {
            key: true,
            ..GlowMarks::default()
        };
        assert_eq!(update_glow(world.get(p).unwrap(), true, true, marks), GlowLevel::Lit);
    }

    /// The mouse-over byte +0x42F alone gives 1 (0x00696644).
    #[test]
    fn ccobject_update_glow_0x006965e0_the_mouse_over_lights_it() {
        let mut world = World::default();
        let p = placeable(&mut world, false);
        let marks = GlowMarks {
            mouse_over: true,
            ..GlowMarks::default()
        };
        assert_eq!(update_glow(world.get(p).unwrap(), true, true, marks), GlowLevel::Lit);
    }

    /// The drag box's byte +0x430 alone gives 1 (0x0069664D).
    #[test]
    fn ccobject_update_glow_0x006965e0_the_drag_box_lights_it() {
        let mut world = World::default();
        let p = placeable(&mut world, false);
        let marks = GlowMarks {
            drag_select: true,
            ..GlowMarks::default()
        };
        assert_eq!(update_glow(world.get(p).unwrap(), true, true, marks), GlowLevel::Lit);
    }

    /// 0x0070C94B: each creature of the list gets the flag in its +0x430: marked with 1 (the list handed), cleared with 0
    /// (the caller hands none).
    #[test]
    fn set_drag_select_highlight_0x0070c900_writes_the_flag_into_each_listed_creature() {
        let (w, c) = glow_world();
        assert!(set_drag_select_highlight(&w, &[c], c));
        assert!(!set_drag_select_highlight(&w, &[], c));
    }

    /// 0x0070C951: the creature marked is lit at level 1 by +0x430 alone (0x0069664D), where slots 0x19C and 0x1A4 let it
    /// glow; where they do not, the mark lights nothing.
    #[test]
    fn set_drag_select_highlight_0x0070c900_a_marked_creature_glows_at_level_1() {
        let (w, c) = glow_world();
        let marks = GlowMarks {
            drag_select: set_drag_select_highlight(&w, &[c], c),
            ..GlowMarks::default()
        };
        let o = w.get(c).unwrap();
        assert_eq!(update_glow(o, true, true, marks), GlowLevel::Lit);
        assert_eq!(update_glow(o, false, true, marks), GlowLevel::None);
    }

    /// With the flag 0 the drag no longer lights the creature: level 0 with no other mark, still 1 by the key, the
    /// mouse-over or an aimed area.
    #[test]
    fn set_drag_select_highlight_0x0070c900_a_cleared_creature_is_lit_only_by_another_mark() {
        let (w, c) = glow_world();
        let o = w.get(c).unwrap();
        let cleared = GlowMarks {
            drag_select: set_drag_select_highlight(&w, &[], c),
            ..GlowMarks::default()
        };
        assert_eq!(update_glow(o, true, true, cleared), GlowLevel::None);
        for other in [
            GlowMarks { key: true, ..cleared },
            GlowMarks {
                mouse_over: true,
                ..cleared
            },
            GlowMarks {
                aimed_area: true,
                ..cleared
            },
        ] {
            assert_eq!(update_glow(o, true, true, other), GlowLevel::Lit);
        }
    }

    /// Only the listed creatures are written: the caller's clear of the old list and mark of the rebuilt one
    /// (0x007125AB-0x007125C5) leaves exactly the new list marked, one that left the box cleared.
    #[test]
    fn set_drag_select_highlight_0x0070c900_marks_only_the_listed_creatures() {
        let (mut w, a) = glow_world();
        let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
        assert!(set_drag_select_highlight(&w, &[a], a));
        assert!(!set_drag_select_highlight(&w, &[a], b));
        assert!(!set_drag_select_highlight(&w, &[b], a));
        assert!(set_drag_select_highlight(&w, &[b], b));
    }

    /// 0x0070C947: an id that is no creature (`GetCreatureById` null: nothing there, or another kind) is skipped, and the
    /// walk goes on to the rest of the list.
    #[test]
    fn set_drag_select_highlight_0x0070c900_skips_an_id_with_no_creature() {
        let (mut w, c) = glow_world();
        let p = placeable(&mut w, false);
        let list = [0x7fff_0000, p, c];
        assert!(!set_drag_select_highlight(&w, &list, 0x7fff_0000));
        assert!(!set_drag_select_highlight(&w, &list, p));
        assert!(set_drag_select_highlight(&w, &list, c));
    }

    /// The aimed area's byte +0x42E alone gives 1 (0x00696656, PUSH 1 at 0x00696669).
    #[test]
    fn ccobject_update_glow_0x006965e0_an_aimed_area_lights_it() {
        let mut world = World::default();
        let p = placeable(&mut world, false);
        let marks = GlowMarks {
            aimed_area: true,
            ..GlowMarks::default()
        };
        assert_eq!(update_glow(world.get(p).unwrap(), true, true, marks), GlowLevel::Lit);
    }

    /// Able to glow and in view, no trap, no mark: 0 (PUSH 0 at 0x0069666F).
    #[test]
    fn ccobject_update_glow_0x006965e0_is_none_with_no_mark() {
        let mut world = World::default();
        let p = placeable(&mut world, false);
        assert_eq!(
            update_glow(world.get(p).unwrap(), true, true, GlowMarks::default()),
            GlowLevel::None
        );
    }

    /// `CCObject::SetMouseOver` (0x0069A110) with 1: +0x42F set and `UpdateGlow` run, a placeable able to glow and in view
    /// with no other mark is lit at 1.
    #[test]
    fn ccobject_set_mouse_over_0x0069a110_on_lights_it() {
        let mut world = World::default();
        let p = placeable(&mut world, false);
        let o = world.get(p).unwrap();
        assert_eq!(update_glow(o, true, true, GlowMarks::default()), GlowLevel::None);
        let on = GlowMarks {
            mouse_over: true,
            ..GlowMarks::default()
        };
        assert_eq!(update_glow(o, true, true, on), GlowLevel::Lit);
    }

    /// With 0, +0x42F cleared and `UpdateGlow` run (PUSH 0 at 0x0069666F): the placeable goes back to 0.
    #[test]
    fn ccobject_set_mouse_over_0x0069a110_off_puts_it_out() {
        let mut world = World::default();
        let p = placeable(&mut world, false);
        let o = world.get(p).unwrap();
        let on = GlowMarks {
            mouse_over: true,
            ..GlowMarks::default()
        };
        assert_eq!(update_glow(o, true, true, on), GlowLevel::Lit);
        let off = GlowMarks {
            mouse_over: false,
            ..on
        };
        assert_eq!(update_glow(o, true, true, off), GlowLevel::None);
    }

    /// The mouse-over off leaves lit what the key, the drag box or an aimed area lights (`UpdateGlow` reads every mark).
    #[test]
    fn ccobject_set_mouse_over_0x0069a110_off_keeps_the_other_marks() {
        let mut world = World::default();
        let p = placeable(&mut world, false);
        let o = world.get(p).unwrap();
        let none = GlowMarks::default();
        for other in [
            GlowMarks { key: true, ..none },
            GlowMarks {
                drag_select: true,
                ..none
            },
            GlowMarks {
                aimed_area: true,
                ..none
            },
        ] {
            assert_eq!(update_glow(o, true, true, other), GlowLevel::Lit, "{other:?}");
        }
    }

    /// The mouse-over neither way changes a detected trap's 2, nor lights an object that cannot glow or is out of view:
    /// `UpdateGlow` asks 0x19C, 0x1A4 and the trap before +0x42F.
    #[test]
    fn ccobject_set_mouse_over_0x0069a110_does_not_pass_the_earlier_tests() {
        let mut world = World::default();
        let trapped = placeable(&mut world, true);
        let plain = placeable(&mut world, false);
        for mouse_over in [false, true] {
            let marks = GlowMarks {
                mouse_over,
                ..GlowMarks::default()
            };
            assert_eq!(
                update_glow(world.get(trapped).unwrap(), true, true, marks),
                GlowLevel::Trapped
            );
            assert_eq!(
                update_glow(world.get(plain).unwrap(), false, true, marks),
                GlowLevel::None
            );
            assert_eq!(
                update_glow(world.get(plain).unwrap(), true, false, marks),
                GlowLevel::None
            );
        }
    }

    /// A creature's slot 0x24 is `Stub::ReturnZero` (0x004137B0, `TEST EAX, EAX / JZ` at 0x0069660E): a trap state on it
    /// gives no 2, and the key lights it at 1.
    #[test]
    fn ccobject_update_glow_0x006965e0_a_creature_has_no_trap_level() {
        let mut world = World::default();
        let c = glowing_creature(&mut world);
        let o = world.get(c).unwrap();
        assert_eq!(update_glow(o, true, true, GlowMarks::default()), GlowLevel::None);
        let marks = GlowMarks {
            key: true,
            ..GlowMarks::default()
        };
        assert_eq!(update_glow(o, true, true, marks), GlowLevel::Lit);
    }

    #[test]
    fn a_use_order_clears_the_users_commands_and_gives_a_use_object_with_the_action() {
        let mut world = World::default();
        let user = world.add(ObjectType::Creature, "u", "u", 0, Vec3::ZERO);
        let door = world.add(ObjectType::Placeable, "d", "d", 0, Vec3::new(1.0, 0.0, 0.0));
        world.add_command(
            user,
            CommandData {
                kind: crate::game::commands::USE_OBJECT,
                ..CommandData::default()
            },
        );
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&crate::game::commands::queue::CommandsGda);
        use_order(&mut f, door, user, 3);
        let commands = &world.orders(user).unwrap().commands;
        assert_eq!(commands.len(), 1);
        let command = commands.back().unwrap();
        assert_eq!(command.kind, crate::game::commands::USE_OBJECT);
        assert_eq!(command.ints, vec![3]);
        assert_eq!(command.objects, vec![door]);
        // The player's order raises PLAYER_COMMAND_ADDED and the use goes on to ORDER_RECEIVED after its click (0x007F6370).
        assert!(command.player_issued);
    }

    /// `Orders::UseObject` 0x007F6550 gives nothing to a missing object or a user that is no creature.
    #[test]
    fn a_use_order_needs_an_object_and_a_creature_user() {
        let mut world = World::default();
        let user = world.add(ObjectType::Creature, "u", "u", 0, Vec3::ZERO);
        let door = world.add(ObjectType::Placeable, "d", "d", 0, Vec3::new(1.0, 0.0, 0.0));
        use_order(
            &mut crate::scripting::delivery::functions(&mut world),
            u32::MAX,
            user,
            3,
        );
        use_order(&mut crate::scripting::delivery::functions(&mut world), door, door, 3);
        assert!(world.orders(user).unwrap().commands.is_empty());
        assert!(world.orders(door).unwrap().commands.is_empty());
    }

    /// `Orders::UseObject` 0x007F6550 (0x007F6578 `CMP EBP,-0x1`): only -1 is no object, which OBJECT_INVALID is; any other id is
    /// queued.
    #[test]
    fn use_order_0x007f6550_skips_only_minus_one() {
        let mut world = World::default();
        let user = world.add(ObjectType::Creature, "u", "u", 0, Vec3::ZERO);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&crate::game::commands::queue::CommandsGda);
        use_order(&mut f, crate::scripting::value::OBJECT_INVALID, user, 0);
        assert!(f.game.world.orders(user).unwrap().commands.is_empty());
        /// Fixture: an object id other than -1 (any is ordered, a high one as much as another).
        const ANY_OTHER: u32 = 0x7F00_0000;
        use_order(&mut f, ANY_OTHER, user, 0);
        let commands = &world.orders(user).unwrap().commands;
        assert_eq!(commands.back().map(|c| c.objects.clone()), Some(vec![ANY_OTHER]));
    }

    /// Level 0 (0x006A1BD3) gives `Vector3::Zero` (0x004D4F10), black, hostile or not.
    #[test]
    fn cccreature_set_glow_0x006a1b80_level_0_is_black() {
        assert_eq!(set_glow(GlowLevel::None, false), Some([0.0; 3]));
        assert_eq!(set_glow(GlowLevel::None, true), Some([0.0; 3]));
    }

    /// Level 1 with the +0x4E8 byte set (`JZ` at 0x006A1BB9 not taken) pushes 0x00C0220C: (130, 40, 40)/255.
    #[test]
    fn cccreature_set_glow_0x006a1b80_hostile_is_red() {
        assert_eq!(set_glow(GlowLevel::Lit, true), Some(CREATURE_GLOW_HOSTILE));
        assert_eq!(CREATURE_GLOW_HOSTILE, [130.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0]);
    }

    /// Level 1 with the +0x4E8 byte clear (0x006A1BC7) pushes 0x00C02218: (120, 100, 50)/255.
    #[test]
    fn cccreature_set_glow_0x006a1b80_other_is_gold() {
        assert_eq!(set_glow(GlowLevel::Lit, false), Some(CREATURE_GLOW_FRIENDLY));
        assert_eq!(CREATURE_GLOW_FRIENDLY, [120.0 / 255.0, 100.0 / 255.0, 50.0 / 255.0]);
    }

    /// Every mark that lights a creature in `UpdateGlow` (0x006965E0) hands SetGlow the same level 1, so only the
    /// creature's hostility picks the colour.
    #[test]
    fn cccreature_set_glow_0x006a1b80_any_mark_gives_the_same_colour() {
        let mut world = World::default();
        let c = glowing_creature(&mut world);
        let o = world.get(c).unwrap();
        let each = [
            GlowMarks {
                key: true,
                ..GlowMarks::default()
            },
            GlowMarks {
                mouse_over: true,
                ..GlowMarks::default()
            },
            GlowMarks {
                drag_select: true,
                ..GlowMarks::default()
            },
            GlowMarks {
                aimed_area: true,
                ..GlowMarks::default()
            },
        ];
        for marks in each {
            let level = update_glow(o, true, true, marks);
            assert_eq!(set_glow(level, true), Some(CREATURE_GLOW_HOSTILE));
            assert_eq!(set_glow(level, false), Some(CREATURE_GLOW_FRIENDLY));
        }
    }

    /// A creature's trap state never reaches SetGlow as level 2 (its slot 0x24 is `Stub::ReturnZero`), so a lit
    /// creature still gets its own colour and not the placeable's trapped one.
    #[test]
    fn cccreature_set_glow_0x006a1b80_a_trapped_creature_keeps_its_colour() {
        let mut world = World::default();
        let c = glowing_creature(&mut world);
        let marks = GlowMarks {
            key: true,
            ..GlowMarks::default()
        };
        let level = update_glow(world.get(c).unwrap(), true, true, marks);
        assert_eq!(set_glow(level, false), Some(CREATURE_GLOW_FRIENDLY));
    }

    /// Any level other than 0 or 1 returns at 0x006A1BA1 and sets no colour.
    #[test]
    fn cccreature_set_glow_0x006a1b80_level_2_sets_nothing() {
        assert_eq!(set_glow(GlowLevel::Trapped, true), None);
        assert_eq!(set_glow(GlowLevel::Trapped, false), None);
    }

    /// Level 0 (0x0074BD4D) gives `Vector3::Zero` (0x004D4F10): black.
    #[test]
    fn ccplaceable_set_glow_0x0074bd00_level_0_is_black() {
        assert_eq!(placeable_set_glow(GlowLevel::None), [0.0; 3]);
    }

    /// Level 1 (0x0074BD39) pushes 0x00C0CBCC: (70, 70, 170)/255.
    #[test]
    fn ccplaceable_set_glow_0x0074bd00_level_1_is_blue() {
        assert_eq!(placeable_set_glow(GlowLevel::Lit), PLACEABLE_GLOW_LIT);
        assert_eq!(PLACEABLE_GLOW_LIT, [70.0 / 255.0, 70.0 / 255.0, 170.0 / 255.0]);
    }

    /// Level 2 (0x0074BD25) pushes 0x00C0CBD8: (130, 40, 40)/255.
    #[test]
    fn ccplaceable_set_glow_0x0074bd00_level_2_is_red() {
        assert_eq!(placeable_set_glow(GlowLevel::Trapped), PLACEABLE_GLOW_TRAPPED);
        assert_eq!(PLACEABLE_GLOW_TRAPPED, [130.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0]);
    }

    /// `UpdateGlow` (0x006965E0) hands a placeable only 0, 1 or 2; each gets a colour, none is left unset, and the three
    /// differ.
    #[test]
    fn ccplaceable_set_glow_0x0074bd00_every_level_update_glow_gives_is_drawn() {
        let each = [GlowLevel::None, GlowLevel::Lit, GlowLevel::Trapped].map(placeable_set_glow);
        assert_ne!(each[0], each[1]);
        assert_ne!(each[1], each[2]);
        assert_ne!(each[0], each[2]);
    }

    fn glowing_placeable(world: &mut World) -> u32 {
        let id = world.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        let a = world.activity_mut(id).unwrap();
        a.active = true;
        a.deactivating = false;
        world.model_state_mut(id).unwrap().shown_in_room = true;
        world.standing_mut(id).unwrap().interaction.interactive = true;
        id
    }

    /// A placeable with a detected trap (+0x5EC) gets level 2 from `UpdateGlow` whatever its marks, and so the trap's red,
    /// not the lit blue, even with the key held.
    #[test]
    fn ccplaceable_set_glow_0x0074bd00_a_detected_trap_glows_red_over_the_key() {
        let mut world = World::default();
        let p = glowing_placeable(&mut world);
        world
            .get_mut(p)
            .unwrap()
            .placeable
            .as_mut()
            .unwrap()
            .load_trap_detected(1);
        let key = GlowMarks {
            key: true,
            ..GlowMarks::default()
        };
        let o = world.get(p).unwrap();
        assert_eq!(
            placeable_set_glow(update_glow(o, true, true, key)),
            PLACEABLE_GLOW_TRAPPED
        );
        assert_eq!(
            placeable_set_glow(update_glow(o, true, true, GlowMarks::default())),
            PLACEABLE_GLOW_TRAPPED
        );
    }

    /// `CCPlaceable::SetRoomSeenState` 0x0074BDE0 stores the state given (0x0074BDEE): the placeable is in view (slot 0x1A4,
    /// `IsRoomInView` 0x0074CA70) exactly while the latest state is in view, whatever the states before it.
    #[test]
    fn ccplaceable_set_room_seen_state_0x0074bde0_the_latest_state_rules_in_view() {
        use crate::world::rooms::{RoomSeen::InView, RoomSeen::NeverSeen, RoomSeen::SeenBefore, is_room_in_view};
        let mut world = World::default();
        let p = placeable(&mut world, false);
        let o = world.get(p).unwrap();
        for (state, lit) in [(NeverSeen, false), (InView, true), (SeenBefore, false), (InView, true)] {
            assert_eq!(is_room_in_view(state), lit, "state {state:?}");
            let level = update_glow(o, true, is_room_in_view(state), ALL_MARKS);
            assert_eq!(level == GlowLevel::Lit, lit, "state {state:?}");
        }
    }

    /// 0x0074BDF4: a change of the rooms' state works the glow out again. A placeable whose rooms leave view goes to level
    /// 0 with every mark set and a detected trap; back in view it is lit by its marks (or 2 by its trap) again.
    #[test]
    fn ccplaceable_set_room_seen_state_0x0074bde0_a_change_works_the_glow_out_again() {
        use crate::world::rooms::{RoomSeen::InView, RoomSeen::SeenBefore, is_room_in_view};
        let mut world = World::default();
        let plain = placeable(&mut world, false);
        let trapped = placeable(&mut world, true);
        let (plain, trapped) = (world.get(plain).unwrap(), world.get(trapped).unwrap());
        assert_eq!(
            update_glow(plain, true, is_room_in_view(InView), ALL_MARKS),
            GlowLevel::Lit
        );
        assert_eq!(
            update_glow(plain, true, is_room_in_view(SeenBefore), ALL_MARKS),
            GlowLevel::None
        );
        assert_eq!(
            update_glow(trapped, true, is_room_in_view(SeenBefore), ALL_MARKS),
            GlowLevel::None
        );
        assert_eq!(
            update_glow(plain, true, is_room_in_view(InView), ALL_MARKS),
            GlowLevel::Lit
        );
        assert_eq!(
            update_glow(trapped, true, is_room_in_view(InView), ALL_MARKS),
            GlowLevel::Trapped
        );
    }

    /// A placeable out of view (slot 0x1A4 false) gets level 0 from `UpdateGlow` and so black, trapped or lit.
    #[test]
    fn ccplaceable_set_glow_0x0074bd00_out_of_view_is_black() {
        let mut world = World::default();
        let p = glowing_placeable(&mut world);
        world
            .get_mut(p)
            .unwrap()
            .placeable
            .as_mut()
            .unwrap()
            .load_trap_detected(1);
        let key = GlowMarks {
            key: true,
            ..GlowMarks::default()
        };
        let o = world.get(p).unwrap();
        assert_eq!(placeable_set_glow(update_glow(o, true, false, key)), [0.0; 3]);
    }
}
