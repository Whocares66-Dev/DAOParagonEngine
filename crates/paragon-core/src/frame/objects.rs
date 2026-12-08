//! Non-creature updates and the area list's step.

use super::Frame;
use crate::scripting::commands::Functions;
use crate::scripting::events::Dispatched;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::Objects;

/// The shared head of every object's StepCommands (0x0073D320): finish its previous command and record the
/// synchronous COMMAND_COMPLETE delivery before the host or the bodyless command step continues.
pub(super) fn end_finished_command(f: &mut Functions<'_>, id: u32, done: &mut Dispatched) {
    let tables = f.game.tables();
    crate::scripting::events::end_finished_command(f.game.world, tables, id);
    done.absorb(f.game.world.take_delivered_now()); // what the end's COMMAND_COMPLETE ran, for the pass's record
}

/// The update of an object of level 0 that is no creature, at its turn: a placeable's (`CCPlaceable::Update`
/// 0x0074DA40: its `ObjectTimer`, its room while it has none, its effects holder (+0x70, slot +0x10), then
/// `StepCommands`; its tail, the item location's dirty byte at 0x0074DA8E and the jump to its slot +4 at 0x0074DA9B,
/// runs nothing: the location is the `ItemRepository` that `InitFields` 0x0074EA90 alone puts at +0x678, whose vtable
/// 0x00B26558 holds `Stub::NoOp` 0x005BDCF0 there), a trigger's (`CCTrigger::Update` 0x00798DB0: its `ObjectTimer`,
/// then `StepCommands`), an item's a script gave a level (`CCItem::Update` 0x00752B40: its `ObjectTimer`, its effects
/// holder, then `StepCommands`) or an area of effect's ([`crate::game::combat::aoe::update_area_of_effect`], then
/// `StepCommands`). The step's head ends a finished command ([`crate::scripting::events::end_finished_command`]), then
/// the rest of the step with no body ([`crate::game::carry_out::step_object_commands`]).
pub fn object_update(f: &mut Functions<'_>, frame: &Frame, id: u32, done: &mut Dispatched) {
    match f.game.world.get(id).map(|o| o.kind) {
        Some(ObjectType::Placeable) => {
            // Its turn toward the angle `SetFacingAngle` was given (`UpdateTurn` 0x0074CE50, called by
            // `CCPlaceable::AIUpdate` 0x0074D8C0 at 0x0074DA28 with the frame's seconds; the exe's is the client
            // pass's, here the object's own turn; the rest of that update is `placeable_ai_update`, the app's client
            // pass).
            crate::world::objects::placeables::placeable_update_turn(
                f.game.world,
                f.game.tables,
                id,
                (f64::from(frame.frame_ms) * crate::ai::ai_slice::SECONDS_PER_MS) as f32,
            );
            crate::game::effects::age::age_effects(&mut f.game, id);
        }
        // Its effects holder (+0x70 slot +0x10, 0x007E4C43), the placeable's call, after the duration's countdown; an
        // area of effect whose duration is used up has destroyed itself and returned before it and the step.
        Some(ObjectType::AreaOfEffect) => {
            if !crate::game::combat::aoe::update_area_of_effect(&mut f.game, id, frame.frame_ms) {
                return;
            }
            crate::game::effects::age::age_effects(&mut f.game, id);
        }
        // An item's update (`CCItem::Update` 0x00752B40): its `ObjectTimer` (0x00752B54), its effects holder (+0x70
        // slot +0x10, `UpdateEffects` 0x007A1800, CALL at 0x00752B62), then `StepCommands` (0x00752B68).
        Some(ObjectType::Item) => crate::game::effects::age::age_effects(&mut f.game, id),
        // A trigger's update has no effects holder call (`CCTrigger::Update` 0x00798DB0: `ObjectTimer`,
        // `StepCommands`).
        _ => {}
    }
    end_finished_command(f, id, done);
    let update_ms = f.game.world.update_ms(id, frame.frame_ms);
    crate::game::carry_out::step_object_commands(f.game.world, f.game.tables(), id, update_ms);
}

/// What `CSAreaList::UpdateStep` (0x006FA700) does of the area step, called by `CCModule::UpdateAreaList` at the end of
/// the world update: the cursor (`CSAreaList` +0xC4) in the current list's entries, in their read order
/// ([`crate::world::World::current_list_entries`]), updates that entry's area (`GetAreaById` at 0x006FA75E, then
/// `CCArea::UpdateTimerAndEffects`: its effects holder's update; an entry whose area is not there, 0x006FA766 taken, is
/// passed over), the cursor moves on and the step answers true; a cursor out of range goes back to 0 and the step
/// answers false (where the module's own `ObjectTimer::Update` follows, which keeps only a clock). One entry a frame. A
/// new list's cursor starts at 0 (its constructor, 0x006FBEA7): [`crate::world::World::enter`] zeroes it as a list is made.
///
/// Left to other code: the head of the function (0x006FA703-0x006FA711), the list's scripts run on its first step
/// (`RunPRCScripts` 0x006FA480, +0xDC set after), is `vm::list_scripts::run_due`, which `vm::events::dispatch` calls
/// where that first step falls in an area's load (after PRELOADEXIT, before POSTLOADEXIT: the load machine's step 5,
/// 0x006C915E), since Paragon's load is those events and not the exe's machine. Left out: the negative cursor's exit
/// (0x006FA748), which no code makes (the cursor is only zeroed or incremented: 0x006FBEA7, 0x006FA76F, 0x006FA77D).
pub fn update_step(f: &mut Functions<'_>) -> bool {
    let world = &*f.game.world;
    let lists = world.module_lists();
    let cursor = lists.area_cursor;
    let Some(entry) = lists
        .current_list
        .as_deref()
        .and_then(|list| lists.list_order.0.iter().filter(|entry| entry.list == list).nth(cursor))
    else {
        f.game.world.module_lists_mut().area_cursor = 0; // 0x006FA77D
        return false;
    };
    // The database iterates by object ID, so the first matching area has the lowest ID.
    let ecs = world.ecs();
    let area = ecs.resource::<Objects>().iter().find_map(|(id, entity)| {
        ecs.get::<Object>(entity)
            .filter(|o| o.kind == ObjectType::Area && o.tag.eq_ignore_ascii_case(&entry.area))
            .map(|_| id)
    });
    if let Some(area) = area {
        crate::game::effects::age::age_area_effects(&mut f.game, area); // CALL 0x006FA76A
    }
    f.game.world.module_lists_mut().area_cursor = cursor + 1;
    true
}
