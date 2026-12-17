//! The script functions of commands and locations, by their numbers in script.ldf.

use super::{COMMAND, CommandData, INTERACT, LOCATION, Location};
use crate::game::Game;
use crate::game::combat::aoe;
use crate::game::commands::interact::{FLAG_INITIATOR, FLAG_PLAY_EXIT, FLAG_SKIP};
use crate::game::commands::queue;
use crate::game::effects::life::Notify;
use crate::game::effects::suspend;
use crate::math::Vec3;
use crate::rendering::lod_band;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, Value};
use crate::world::World;
use crate::world::placement;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::movement_controller::{MovementPathSetUp, PathCleared};
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// Whether a name is a resource's as the exe's check 0x004C55F0 takes it (`GetEventResource`,
/// DAOLib dev/script_commands/events.md): 1 to 32 characters, each a letter, a digit or one of
/// `_ - ( ) .` and space, with a `.` at index 1 or later and at most 3 characters after the last.
pub(crate) fn resource_name(name: &str) -> bool {
    let n = name.chars().count();
    (1..=32).contains(&n)
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '(' | ')' | ' ' | '.'))
        && name.rfind('.').is_some_and(|dot| dot >= 1 && name.len() - dot - 1 <= 3)
}

/// The first event type RegisterEventListener ignores (`CMP EAX, 0x69; JGE` at 0x00658E05, a signed compare): the
/// engine's own types end below it, so the scripts' own events (1000 up) cannot be listened to.
pub(crate) const LISTENABLE_TYPES_END: i32 = 0x69;

/// The class SetLocation's mode as the script's command and the LOCATION event pass it (0x0065B446, 0x006A26AF).
pub(crate) const SET_LOCATION_MODE_MOVE: i32 = 0;
/// The class SetLocation's mode that takes the object out and puts it back in the same area (`CCObject::SetLocation`
/// 0x00696FB0 `CMP .., 0x1`; `AddObject`'s flag is `mode != 1`).
pub(crate) const SET_LOCATION_MODE_READD: i32 = 1;

/// The script's SetLocation (`ScriptCommand::SETLOCATION` 0x0065B3B0): an object moved to an area other than its own,
/// where the location's area is one (the CMP at 0x0065B419, `GetAreaById` at 0x0065B428), goes through its class's
/// SetLocation, vtable +0xF8, with mode 0 (the PUSH 0 at 0x0065B446, CALL EDX at 0x0065B45B: [`class_set_location`]).
/// Every object then has its position set by `CCObject::SetPosition` with force 0 (CALL 0x0065B47E,
/// [`crate::world::placement::set_position`]): nothing where it is at that place already, as the class's SetLocation
/// leaves it unless a snap moved it; else the place stored and its OnPositionChanged run (a creature's snap, its
/// regions, its linked areas of effect). Then its orientation vector (+0x130) where one is given, stored as it is
/// (`SetOrientation`, CALL 0x0065B4A3). A move within the area it is in, or to a location whose area is not one
/// (OBJECT_INVALID, a creature's id), is the position and the orientation alone.
/// The object is `GetObjectById`'s (0x005D5BE0 at 0x0065B403, [`World::object`](crate::world::World::object)): an id
/// not found, or the module's, an area's or the party's, changes nothing (`JZ` at 0x0065B40C).
pub fn set_location(game: &mut Game<'_>, object: u32, area: u32, position: Vec3, orientation: Option<Vec3>) {
    let Some(current) = game.world.object(object).and(game.world.place(object)).map(|o| o.area) else {
        return;
    };
    if current != area && game.world.get(area).is_some_and(|a| a.kind == ObjectType::Area) {
        class_set_location(game, object, area, position, SET_LOCATION_MODE_MOVE);
    }
    placement::set_position(game.world, game.tables, object, position, false);
    if let (Some(orientation), Some(o)) = (orientation, game.world.place_mut(object)) {
        o.orientation = orientation;
    }
    game.world.after_set_location(object);
}

/// A location as a script cell holds it.
pub(crate) fn location_value(l: Location) -> Value {
    Value::Engine(Engine::new(LOCATION, EngineData::Location(l)))
}

/// A command as a script cell holds it. A new one (a constructor's) is given its sequence
/// number here (`CommandPool::New` 0x007468C0); a copy of one (a getter's, a setter's) keeps
/// its own, as the exe's copies do, so `RemoveCommand` finds it. A null command (type 0, as a
/// getter gives for none) has none.
pub(crate) fn command_value(world: &mut World, mut c: CommandData) -> Value {
    if c.id == 0 && c.kind != 0 {
        c.id = world.next_command_id();
    }
    Value::Engine(Engine::new(COMMAND, EngineData::Command(c)))
}

/// A location popped; the null location as the default one (`Location::empty`).
pub(crate) fn pop_location(m: &mut Machine) -> Result<Location, String> {
    match m.pop()? {
        Value::Engine(Engine { kind: LOCATION, data }) => Ok(match data.as_deref() {
            Some(EngineData::Location(l)) => *l,
            _ => Location::empty(),
        }),
        v => Err(format!("a location wanted, {v:?} found")),
    }
}

/// A command popped; the null command as a type-0 one.
pub(crate) fn pop_command(m: &mut Machine) -> Result<CommandData, String> {
    match m.pop()? {
        Value::Engine(Engine { kind: COMMAND, data }) => {
            let Some(data) = data else {
                return Ok(CommandData::default());
            };
            Ok(match Arc::try_unwrap(data) {
                Ok(EngineData::Command(c)) => c,
                Err(data) => match data.as_ref() {
                    EngineData::Command(c) => c.clone(),
                    _ => CommandData::default(),
                },
                Ok(_) => CommandData::default(),
            })
        }
        v => Err(format!("a command wanted, {v:?} found")),
    }
}

/// `CCCreature::ForScript_InteractWithObject` (0x006A9390, commands.md): the id, pose, loops and exit are stored
/// whatever it is doing (0x006A939F-0x006A93B7), so a creature already interacting (its current command type 37:
/// 0x006A93C2) takes them with no new command; else an interaction is queued at its front (`QueueInteractCommand`
/// 0x006A3920: `QueueCommand(command, front 1, override -1)`, so commands.gda's add behaviour of row 37 applies first,
/// a hard clear in the shipped table, ending what the creature was doing): object 0 the other party, ints 0
/// to 2 the id, pose and loops, flag 2 whether it began it, flag 4 bPlayExit, flag 1
/// bSkipReposition. `ints` are the script's id, pose, loops, bPlayExit, bSkipReposition.
pub(crate) fn interact_with_object(game: &mut Game<'_>, creature: u32, other: u32, initiator: bool, ints: &[i32]) {
    let Some(o) = game.world.orders_mut(creature) else {
        return;
    };
    if let Some(c) = o.current.as_mut().filter(|c| c.kind == INTERACT) {
        let parameters = &ints[..3];
        c.ints.clear();
        c.ints.extend_from_slice(parameters);
        c.set_flag(FLAG_PLAY_EXIT, ints[3] != 0);
        return;
    }
    let mut command = CommandData {
        kind: INTERACT,
        ints: ints[..3].to_vec(),
        objects: vec![other],
        ..CommandData::default()
    };
    command.set_flag(FLAG_SKIP, ints[4] != 0);
    command.set_flag(FLAG_INITIATOR, initiator);
    command.set_flag(FLAG_PLAY_EXIT, ints[3] != 0);
    queue::queue_new_command(game, creature, command, -1, true); // QueueCommand 0x0073CD10
}

/// The arguments script.ldf declares for CommandDeathBlow (0x0066E860): the target and the death flag.
pub(crate) const DEATHBLOW_DECLARED_ARGUMENTS: u8 = 2;

/// AddCommand's bFront value that queues at the front: QueueCommand's `param_3 == 1` (0x0073CE93).
pub(crate) const ADD_COMMAND_FRONT: i32 = 1;

/// Part of `CCCreature::RemoveFromArea` (0x006B6E60), up to the equipped items' effects, for
/// [`creature_remove_from_area`] and for a destroy, which takes the items' effects off in its own way: the creature's
/// barks ended (`CAmbientDialogManager::Clear(id, 0, 1)`, CALL 0x006B6E81), its movement path cleared
/// (`MovementPath::Clear`, CALL 0x006B6E93), the hard `ClearAllCommands(1, 0)` (CALL 0x006B6EB6) where it has an area
/// (slot 0xA0, 0x006B6EA6; the area's creature tree, rebuilt each frame by combat/perception.rs, is not kept), then its
/// areas of effect ([`crate::game::combat::aoe::leave_areas_of_effect`]), and its root motion reset (`ResetRootMotion`
/// 0x006A2150, CALL 0x006B6F52: the clip held let go). The physics controller's destruction (0x0069EDC0)
/// is the host's own (ledger). Whether a command was cleared.
pub(crate) fn remove_from_area(game: &mut Game<'_>, creature: u32) -> bool {
    // CALL 0x006B6E81; `Clear` is idempotent, so a request already waiting for the same creature (its destructor's) is
    // the same one.
    let clear = crate::conversation::ambient::BarkClear::of(creature, true);
    if !game.world.bark_clears().0.contains(&clear) {
        game.world.bark_clears_mut().0.push(clear);
    }
    game.world.tell(PathCleared { creature }); // CALL 0x006B6E93
    let in_area = game
        .world
        .place(creature)
        .is_some_and(|c| game.world.get(c.area).is_some_and(|a| a.kind == ObjectType::Area));
    let tables = game.tables;
    let cleared = in_area && game.world.clear_all_commands_hard(tables, creature); // CALL 0x006B6EB6
    aoe::leave_areas_of_effect(game, creature); // CALL 0x006B6ED2, the loop at 0x006B6EE0
    // CALL 0x006B6F52: GetAnimation (0x006A2159) non-null, then `RootMotion::Reset`, which is a no-op with no clip
    // held.
    if let Some(c) = game.world.creature_mut(creature) {
        c.root_motion.reset();
    }
    cleared
}

/// `CCCreature::RemoveFromArea` (0x006B6E60), the creature's slot 0xFC, as each caller runs it (`CCObject::SetLocation`
/// 0x00696F90 for a creature it takes out, `GameModeLoading::RemovePartyFromArea` 0x006C8720): its steps up to the
/// equipped items' effects ([`remove_from_area`]), those taken off (`SetEquippedItemsEffectsActive(false)`, CALL
/// 0x006B6F44), then `CCObject::RemoveFromArea` (0x00697060, [`World::remove_object`]): out of its area's team and
/// lists, the controlled creature's EXIT queued to the area, its effects' visuals stopped, and in no area from then
/// on. Whether a command was cleared.
pub(crate) fn creature_remove_from_area(game: &mut Game<'_>, creature: u32) -> bool {
    let cleared = remove_from_area(game, creature);
    suspend::set_equipped_items_effects_active(game, creature, false);
    game.world.remove_object(creature);
    cleared
}

/// The class's SetLocation, vtable slot +0xF8, as the exe's callers call it on any object: a creature's
/// ([`creature_set_location`]), a placeable's ([`placeable_set_location`]), a trigger's ([`trigger_set_location`]),
/// and `CCObject`'s own for every other class ([`object_set_location`]). `mode` is its third argument: 1 takes the
/// object out of its area and puts it back even where the area is the same ([`SET_LOCATION_MODE_READD`]); every other
/// caller passes 0 ([`SET_LOCATION_MODE_MOVE`]).
///
/// Every placement goes through it, as every placement in the exe calls the slot: the script's SetLocation
/// ([`set_location`], 0x0065B45B), the LOCATION event (0x006A26AF), the jumps, an area's waiting objects
/// ([`World::enter_waiting_objects`]), an object made from its template (`crate::world::objects::create`) and the
/// party's placement, a saved game's load included ([`crate::world::transition::place_party`]). An id naming no
/// object does nothing.
pub fn class_set_location(game: &mut Game<'_>, object: u32, area: u32, position: Vec3, mode: i32) {
    let Some(kind) = game
        .world
        .get(object)
        .filter(|_| game.world.place(object).is_some())
        .map(|o| o.kind)
    else {
        return;
    };
    match kind {
        ObjectType::Creature => creature_set_location(game, object, area, position, mode),
        ObjectType::Placeable => placeable_set_location(game, object, area, position, mode),
        ObjectType::Trigger => trigger_set_location(game, object, area, position, mode),
        _ => object_set_location(game, object, area, position, mode),
    }
}

/// Whether `area` names an area: the exe's `area != 0` of a `CCArea` pointer.
fn is_area(world: &World, area: u32) -> bool {
    world.get(area).is_some_and(|a| a.kind == ObjectType::Area)
}

/// `CCObject::SetLocation` (0x00696F90), which every class's SetLocation runs: the object is taken out of its area by
/// its class's slot 0xFC where it has none, the area is another, or `mode` is 1; then, with an area given: its place
/// set, forced (`SetPosition(position, 1)`); for one taken out, its area id, `CCArea::AddObject` (its flag `mode !=
/// 1`, [`World::add_object`]) and, active and visible, its entry into the area's scene; `CCArea::AddObjectToTeam`;
/// `UpdateAILevel`; and its effects applied again with the events off (`ApplyAllEffects(0)`,
/// [`suspend::apply_all_effects`]). That last walk is what gives a loaded or arriving holder back what its effects
/// did and a save does not keep: the visuals, the movement rate, the upkeep reserved and the fade
/// (`crate::game::effects::totals`).
fn object_set_location(game: &mut Game<'_>, object: u32, area: u32, position: Vec3, mode: i32) {
    let Some((kind, current)) = game
        .world
        .get(object)
        .zip(game.world.place(object))
        .map(|(o, place)| (o.kind, place.area))
    else {
        return;
    };
    let to_area = is_area(game.world, area);
    // The object is taken out of its area (slot 0xFC, CALL at 0x00696FB4) where it has none, it is another, or the
    // mode is 1 (0x00696FB0).
    let in_area = is_area(game.world, current);
    let removed = !in_area || current != area || mode == SET_LOCATION_MODE_READD;
    if removed {
        // `CCObject::RemoveFromArea` (0x00697060) ends each class's slot 0xFC: out of its area, the controlled
        // creature's EXIT queued to it. So `AddObject` below puts it back at the end of the list, even into the same
        // area (mode 1), and with no area given it stays in none.
        if kind == ObjectType::Creature {
            if in_area && current != area {
                game.world.remove_pooled_object(current, object);
            }
            creature_remove_from_area(game, object); // slot 0xFC, 0x006B6E60
        } else {
            game.world.remove_object(object);
        }
    }
    // With no area given nothing more is done (0x00696FC3 `JZ` to the return).
    if !to_area {
        return;
    }
    // `SetPosition(position, 1)` (CALL 0x00696FD4), forced, so its OnPositionChanged (slot 0x7C, 0x006955A7) runs even
    // for the place the object holds. An object left in its area takes all of it
    // ([`crate::world::placement::set_position`]: a creature's snap and regions, the linked areas of effect). One taken
    // out is in no area by now, and for a creature `CCCreature::RemoveFromArea` (0x006B6E60) has destroyed its physics
    // controller and taken its areas of effect out of their area: no snap (0x006B5F06), no scan of theirs
    // (0x007E5977), no regions (0x006B2FA6), and their place is `carry_attached`'s in the creature's own SetLocation.
    // Another kind holds no linked area of effect (`MoveLinkedObjects` 0x006969F0, CALL at 0x00697AE3, walks a list
    // only a creature's `AttachToObject` 0x007E64D0 fills).
    if !removed {
        placement::set_position(game.world, game.tables, object, position, true);
    } else if let Some(o) = game.world.place_mut(object) {
        o.position = position;
    }
    // Then for an object taken out its area and `CCArea::AddObject` (0x0068BF90, CALL at 0x00697001; its flag `mode !=
    // 1`, the controlled creature's ENTER; the area made current for it either way).
    if removed {
        let entry = if mode == SET_LOCATION_MODE_READD {
            crate::world::area_objects::Entry::ReAdd
        } else {
            crate::world::area_objects::Entry::Arrival
        };
        game.world.add_object(object, area, entry);
        // An object active (slot 0x6C) and visible (+0x1AC) is put in the area's scene at once (slot 0x104 with the
        // area's scene, +0x62C, CALL at 0x0069702F): a creature joins the scene's creatures now, not at the frame's
        // rebuild.
        let shown = kind == ObjectType::Creature
            && game.world.activity(object).is_some_and(|a| a.active)
            && game.world.model_state(object).is_some_and(|m| m.scene.shown());
        if shown {
            game.world.scene_creatures_mut().join(area, object);
        }
    }
    // `CCArea::AddObjectToTeam` (CALL at 0x0069703B), whether or not the object was taken out.
    game.world.add_to_team(object);
    // UpdateAILevel (slot 0x154, 0x00697042).
    game.world.after_set_location(object);
    // The object's effects applied again with the events off, the holder's slot 0x14 with 0 (`ApplyAllEffects`; CALL
    // EAX at 0x00697057), whenever the area is given, taken out or not.
    suspend::apply_all_effects(game, object, Notify::Quiet);
}

/// `CCPlaceable::SetLocation` (0x00750B10): with an area given, its SPAWN on the first entry ([`World::add_to_area`],
/// the flag +0x6D0) and, where its state table blocks sight in some state, its registration as the door between its
/// two rooms ([`World::register_placeable_door`]); then `CCObject::SetLocation` ([`object_set_location`]), whose
/// `AddObject` stamps an active placeable's walk patch on the grid of the area entered
/// ([`World::add_object`]).
///
/// Left: the area's static-object list (`AddToStaticObjectList` 0x006823F0), which [`World::add_object`]'s lists
/// hold; the walk patch stamped again for a placeable not taken out (`ApplyWalkPatch(state, 0)` after the base call:
/// the patch such a placeable holds is the one its state stamped); `UpdateRoom`, the host's.
fn placeable_set_location(game: &mut Game<'_>, object: u32, area: u32, position: Vec3, mode: i32) {
    if is_area(game.world, area) {
        game.world.add_to_area(object);
        game.world.register_placeable_door(area, object, game.tables);
    }
    object_set_location(game, object, area, position, mode);
}

/// `CCTrigger::SetLocation` (0x0079B6B0): with an area given, its SPAWN on the first entry ([`World::add_to_area`],
/// the flag +0x500) and `CCObject::SetLocation` ([`object_set_location`]); with none, nothing at all (the whole body
/// is inside the test of the area).
///
/// Left: the area's list of triggers and areas of effect (+0x1C0's `push_back`), which [`World::add_object`]'s lists
/// hold, and the audio volume's own override (`CCTriggerAudioVolume::SetLocation` 0x0079B7D0: its sounds added to the
/// area), the audio host's.
fn trigger_set_location(game: &mut Game<'_>, object: u32, area: u32, position: Vec3, mode: i32) {
    if !is_area(game.world, area) {
        return;
    }
    game.world.add_to_area(object);
    object_set_location(game, object, area, position, mode);
}

/// `CCCreature::SetLocation` (0x006B6BC0), in the exe's order:
/// 1. SPAWN on the first entry, where the area is given and is not the one it is in (0x006B6BE0, 0x006B6C0D; the event
///    queued at 0x006B6C13, the flag +0xC54 set either way: [`World::add_to_area`]).
/// 2. `CCObject::SetLocation` (CALL 0x006B6C9C, [`object_set_location`]).
/// 3. Each area of effect it owns given the same location, and `ReattachAreasOfEffect` (0x006B3070 at 0x006B6D39),
///    which also finds the triggers and areas of effect the place is in and queues ENTER to each newly holding it
///    ([`aoe::carry_attached`]).
/// 4. `SetupMovementPath` (0x006A2A40, CALL 0x006B6D22), told to the host ([`MovementPathSetUp`]).
/// 5. The controlled creature's room made its area's focus object (`CCArea::SetFocusObject(RoomAt(+0x120))`,
///    0x006B6D6F and 0x006B6D77), which selects the area's frame effects (0x0067F5C0).
/// 6. `CreatePhysicsController(-1, -1)` ([`World::create_physics_controller`], with its forced snap outside the
///    loading mode) and `OnPositionChanged(position, 1)`, where it is in an area and has an appearance.
/// 7. `SetSelectionVfx(row, 1)` (0x006B6DE3, told as [`crate::world::creature::selection_ring::Located`]),
///    `SetEquippedItemsEffectsActive(true)` (CALL 0x006B6DEC), `CCArea::AddPooledObject` where it has a pool
///    reference (0x006B6E26), and its map icon put at its place (0x006B6E43).
///
/// Steps 3 to 7 run whatever step 2 did, with no area given too.
///
/// Left: the scene's own focus object of `CCArea::SetFocusObject` (0x0067F5C0, `scene->SetFocusObject(room)`): the
/// host takes the controlled creature's room as the scene's focus each frame. The area's physics scene (+0x62C,
/// `GetPhysicsScene` 0x006B6D9A) is taken as there for any area, as [`crate::world::placement::has_controller`] takes
/// it. The map icon's fourth lane (+0xD1C, 0x006B6E43): only x and y are read.
fn creature_set_location(game: &mut Game<'_>, object: u32, area: u32, position: Vec3, mode: i32) {
    let to_area = is_area(game.world, area);
    // Step 1.
    if to_area && game.world.place(object).is_some_and(|o| o.area != area) {
        game.world.add_to_area(object);
    }
    // Step 2.
    object_set_location(game, object, area, position, mode);
    // Step 3: the loop over +0xB9C from 0x006B6CA3, slot 0xF8 of each, and `ReattachAreasOfEffect`.
    aoe::carry_attached(game, object);
    // Step 4: the movement controller takes the model's level now (0x006A2AB5), the holder's +0x150: none (-1) until
    // a band was handed to it.
    let level = lod_band::band(game.world, object);
    game.world.tell(MovementPathSetUp {
        creature: object,
        model_level: level,
    });
    // Step 5.
    if object == crate::game::party::selection::controlled(game.world.party_state())
        && let Some(tag) = game
            .world
            .area(object)
            .and_then(|a| game.world.get(a))
            .map(|a| a.tag.clone())
    {
        game.world.frame_effects_mut().select_for_focus(&tag);
    }
    // Step 6: the physics controller made again (CALL 0x006B6DC4) where the creature is in an area (slot 0xA0,
    // 0x006B6D88) and has an appearance (the row id at +0x7B0's +0x58, 0x006B6DA9). Then `OnPositionChanged(position,
    // 1)` (slot 0x7C, CALL 0x006B6DD6): the snap again for the flag (0x006B5F61) and `CCObject::OnPositionChanged`'s
    // linked objects; the flag leaves the trigger membership as it is (0x006B60FF). A snap that moves the creature does
    // so through its own `SetPosition(spot, 0)` (CALL 0x006B18FD), whose OnPositionChanged has the flag 0: the linked
    // objects and the trigger membership follow it there (0x006B610A).
    let has_appearance = game.world.model_state(object).is_some_and(|o| o.appearance != 0);
    if game.world.area(object).is_some() && has_appearance {
        game.world.create_physics_controller(game.tables, object);
        let loading = game.world.game_mode_controller().mode() == crate::gui::GameMode::Loading;
        let built = game.world.place(object).map_or(position, |o| o.position);
        let snaps = placement::on_position_changed(game.world, game.tables, object, position, built, true);
        if snaps && !loading {
            let landed = placement::snap_placement(game.world, game.tables, object, built);
            if landed != built {
                if let Some(o) = game.world.place_mut(object) {
                    o.position = landed;
                }
                game.world.after_set_location(object); // kept for the host to move what shows it
                aoe::position_set(game.world, object, built);
            }
        }
        aoe::move_linked_objects(game.world, object);
    }
    // Step 7.
    game.world
        .tell_on(object, |entity| crate::world::creature::selection_ring::Located {
            entity,
        });
    suspend::set_equipped_items_effects_active(game, object, true);
    if to_area {
        game.world.add_pooled_object(area, object);
    }
    if let Some(at) = game.world.place(object).map(|o| (o.position.x, o.position.y))
        && let Some(icon) = game.world.map_icon_mut(object)
    {
        icon.0 = Some(at);
    }
}
