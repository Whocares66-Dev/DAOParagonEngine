//! Area arrival and the area and module load events.

use crate::rendering::frame_effects::FrameEffects;
use crate::scripting::event_types::{area_load as area_load_events, module_load as module_load_events};
use crate::scripting::events::EventData;
use crate::world::World;
use crate::world::state::object::Object;
use crate::world::state::object_table::Objects;
use bevy_ecs::change_detection::Mut;

/// The area made for the load is entered: its list becomes the current one, which the scripts' GetObjectByTag searches
/// (`World::by_tag`), and a list other than the one before is a new one, whose scripts are to run ([`World::enter`]).
/// Nobody is put in the area by it: the party enters by its placement ([`crate::world::transition::place_party`]),
/// after the area's objects are in.
pub fn enter_area(world: &mut World, area_object: u32) {
    world.enter(area_object);
}

/// script.ldf's `EVENT_TYPE_AREALOAD_SPECIAL`: `CCArea::RaiseAreaLoadSpecialEvent`'s `ADD ECX, 0x28` (0x0067F24D), one
/// more after a saved game's load (AREALOADSAVE_SPECIAL).
pub const AREALOAD_SPECIAL: i32 = area_load_events::SPECIAL;

/// `CCArea::RaiseAreaLoadSpecialEvent` (0x0067F1C0), the area load's step 3: the event the area's script runs at once,
/// AREALOAD_SPECIAL (40), or AREALOADSAVE_SPECIAL (41) after a saved game's load (`SETNZ` on the saved flag and `ADD
/// ECX, 0x28` at 0x0067F246). Its creator is the player's controlled creature (`GetControlledCreature` 0x0069D2E0, its
/// id stored at +0x24 by 0x0067F25F), left OBJECT_INVALID (the event's constructor's -1) where no object answers the
/// controlled id (the `JZ` at 0x0067F255): not the hero where another member is controlled. Only the type (+0x20) and
/// the creator are written: the event's target field (+0x28) stays the constructor's -1 (0x0069BB06), the area being
/// the object the event is handed to, not a field of it. The exe hands it to the area's handler (`CCArea::EventHandler`
/// 0x0067F180, CALL at 0x0067F275), which runs the area's script asking no switched-off set: [`area_load_steps`] gives
/// it to the host to run so, inside the step. Its null-player test (0x0067F1EC) is never taken: that one caller passes
/// the client's player, which the load always has.
pub fn area_load_special_event(world: &World, saved: bool) -> EventData {
    let controlled = crate::game::party::selection::controlled(world.party_state());
    let creator = world
        .get(controlled)
        .map_or(crate::scripting::value::OBJECT_INVALID, |_| controlled);
    EventData::from_creator(AREALOAD_SPECIAL + i32::from(saved), creator)
}

/// script.ldf's `EVENT_TYPE_AREALOAD_PRELOADEXIT`: the area load's step 4, `LEA ECX, [ECX*0x4 + 0x26]` (0x006C90CA).
pub const AREALOAD_PRELOADEXIT: i32 = area_load_events::PRELOADEXIT;
/// script.ldf's `EVENT_TYPE_AREALOAD_POSTLOADEXIT`: the area load's step 8, `LEA ECX, [ECX*0x4 + 0x27]` (0x006C92D9).
pub const AREALOAD_POSTLOADEXIT: i32 = area_load_events::POSTLOADEXIT;
/// The saved flag's scale in the types of steps 4 and 8, the `*0x4` of 0x006C90CA and 0x006C92D9: 42
/// (`EVENT_TYPE_AREALOADSAVE_PRELOADEXIT`) and 43 (`EVENT_TYPE_AREALOADSAVE_POSTLOADEXIT`) after a saved game's load.
pub const SAVED_LOAD_STEP: i32 = area_load_events::SAVED_STEP;

/// The step `GameModeLoading::AreaLoadSteps` (0x006C8EF0) is at, the loading state's +0x74, where the steps wait for
/// the frame: [`area_load_steps`] runs steps 1 to 4's queueing at once, and the frame runs the rest in the exe's order
/// ([`area_load_drained`], [`area_load_finish`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AreaLoadStep {
    /// No area load's steps are under way.
    #[default]
    Idle,
    /// Step 4 has queued PRELOADEXIT; its `AIMaster::Update(0)` is the frame's next drain.
    RaisePreloadExit,
    /// Step 5: one world update, a drain, the area's pool creatures.
    UpdateObjects,
    /// Steps 6 and 7: the waits, for the rooms (in already here) and for the world map's movie.
    WaitForTravel,
}

/// What the loading mode keeps of the area's load steps between frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AreaLoadSteps {
    pub step: AreaLoadStep,
    /// The loading state's byte +0x68 as the steps began: 1 after a saved game's load.
    saved: bool,
}

/// `GameModeLoading::AreaLoadSteps` (0x006C8EF0), the loading mode's routine of the kind 6 (`GameModeLoading::Update`
/// 0x006C9680, the CALL at 0x006C9705): the steps an area's load ends with, one a frame in the exe by the state's
/// +0x74 (step 6 falls into 7 and 7 into 8). Steps 3, 4 and 8 each ask for the controlled creature and its area
/// (`CCPlayer::GetControlledCreature` and `CCObject::Area` at 0x006C9008, slot +0xA0 at 0x006C9086 and 0x006C9294): the
/// area the load's events go to, and with nobody controlled or the creature in no area the step raises nothing. `saved`
/// is the loading state's byte +0x68, 1 after a saved game's load.
///
/// The host calls this once, when the load's routine is over ([`World::begin_area_load_steps`]): steps 1 to 3 run and
/// step 4's event is queued. The frame then carries the steps on in the loading mode, in its own order: its drain is
/// step 4's ([`area_load_drained`]), its objects' update and area step are step 5's world update, and
/// [`area_load_finish`] is step 5's rest and steps 6 to 8. So an area's script hears its SPECIAL first; then, from
/// step 4's drain, what the party's placement queued (the EXIT of the area left within the list, the arrival's ENTER,
/// the ENTER of each trigger a creature was placed in) and PRELOADEXIT; then every object is updated once, so a
/// command those handlers queued takes its first step; and only then POSTLOADEXIT is made.
/// - **Step 1** (0x006C8F5C): the world map's player pins are found again for the area entered
///   (`WorldMap::RefreshPlayerPins` 0x00700A90, CALL 0x006C8F74).
/// - **Step 2** (0x006C8FBA): with the world map the load's screen (`GameModeLoading` +0x14C == 0x10,
///   [`World::loading_screen_is_world_map`]) and a travel in progress (`WorldMap::IsTravelInProgress` 0x006FFB20),
///   `WorldMap::RaisePostTransitionEvent` (0x007008D0, [`World::world_map_post_transition`]): its script runs in the
///   call.
/// - **Step 3** (0x006C8FF4): the area's AREALOAD_SPECIAL ([`area_load_special_event`], CALL 0x006C9030), run at once.
/// - **Step 4** (0x006C9043): AREALOAD_PRELOADEXIT, 0x26, or 0x2A after a saved game's load (0x006C90B8..0x006C90D1),
///   its creator the controlled creature (its id stored at the event's +0x24, 0x006C90DC), queued to the creature's
///   area (`AIMaster::AddEventDeltaTime(0, 0, .., area, 10, event)` 0x0064ACE0 at 0x006C9110) and delivered in the step
///   (`AIMaster::Update` 0x0064AF00 at 0x006C9122) with everything else due, what the handlers queue with no delay
///   included. Only the type and the creator are written: the event's target field stays its constructor's -1, the
///   area being the object it is queued to.
/// - **Step 5** (0x006C9135): `AIMaster::UpdateObjects` (0x0064B010 at 0x006C915E: a drain, every active object's
///   update, the area list's step, which runs a new list's scripts, `crate::scripting::list_scripts`), another drain
///   (0x006C9170) and `CCArea::CreatePoolCreatures` for the controlled creature's area (0x006C9186).
/// - **Step 6** (0x006C9199): the LOD gate ([`World::set_loading_lod`]) and, the rooms in, the game unpaused.
/// - **Step 7** (0x006C91F2): with the world map the load's screen and its movie still travelling, the game paused and
///   the load held ([`crate::world::worldmap::WorldMap`]'s hold).
/// - **Step 8** (0x006C9250): AREALOAD_POSTLOADEXIT, 0x27, or 0x2B after a saved game's load (0x006C92C4..0x006C92D9),
///   made, queued and delivered as step 4's (0x006C9320, 0x006C9333); the load ended (the kind 1 through slot +0x38,
///   0x006C9357); and the current area's scene made active and its effects applied again
///   (0x006C9375..0x006C9385: `SetSceneActive`, `CCArea::ApplyEffectsAfterLoad` 0x0067AA80).
///
/// Left:
/// - The tests for no player and no AI master (0x006C900E, 0x006C904E, 0x006C925C): the load's routine before the steps
///   has made both.
/// - Step 3's test of the game's own cutscene (`EclipseGame` +0x158, the length of the name at +0x144, 0x006C8FF9),
///   step 5's same test (0x006C9149) and step 8's play of it (`GameModeCutsceneData::Create` 0x00692150 at 0x006C94B0,
///   staged by +0x160): nothing in Paragon holds that name, so it is empty here.
/// - Step 1's `RegisterAreaToken` (0x006C6FD0: the GUI's "Area" token and the journal's plot givers and destinations,
///   which the host's map builds as it draws, `panels::map::rebuild_plot_destinations`). Its request for the explore
///   mode (`SetGameMode(0, 1, 0)` 0x006414A0 at 0x006C8F91) and the camera's reset (0x006C8FA7) are
///   [`World::begin_area_load_steps`]'s.
/// - Step 6's count of the rooms still loading (`IAreaLayout::CountPendingRooms` 0x005C84D0, 0x006C91C5): the host has
///   the area's rooms in before it calls this, so the count is 0 and the step falls through.
/// - The steps' wait while a cutscene holds the world: the exe's drains in the steps do not ask the stopped byte;
///   here a held world's queue hands nothing on ([`World::next_due_event`]), so the steps wait with it.
/// - Step 8's rest, each the host's or with no port: the module's byte +0x49C (0x006C9347), the area's sounds and
///   music turned on (`SetSoundsAndMusicActive(true)`), the game's startup script run on the controlled creature
///   (`EclipseGame` +0x128, 0x006C93D6, with the shutdown where it fails), the rooms the party stands in marked seen
///   (`CCArea::RoomsSeen` 0x006886F0 at 0x006C947D), the online telemetry of the area's name (0x006C959D, 0x006C95CE)
///   and the two tick counts (+0x144, +0x150).
pub fn area_load_steps(world: &mut World, saved: bool, run_now: &mut dyn FnMut(&mut World, u32, EventData)) {
    world.refresh_player_pins(); // step 1, CALL 0x00700A90 at 0x006C8F74
    world.world_map_post_transition(); // step 2, CALL 0x007008D0 at 0x006C8FE1
    if let Some(area) = crate::game::party::selection::get_controlled_creature_area(world) {
        let special = area_load_special_event(world, saved);
        run_now(world, area, special); // step 3, CALL 0x0067F1C0 at 0x006C9030
    }
    queue_load_step_event(world, AREALOAD_PRELOADEXIT, saved); // step 4, CALL 0x0064ACE0 at 0x006C9110
    *world.area_load_steps_mut() = AreaLoadSteps {
        step: AreaLoadStep::RaisePreloadExit,
        saved,
    };
}

/// Part of `GameModeLoading::AreaLoadSteps` (0x006C8EF0): the event of step 4 or 8, `kind` shifted for a saved game's
/// load, its creator the controlled creature, queued due now to that creature's area; nothing with nobody controlled
/// or the creature in no area.
fn queue_load_step_event(world: &mut World, kind: i32, saved: bool) {
    let Some(area) = crate::game::party::selection::get_controlled_creature_area(world) else {
        return;
    };
    let kind = kind + SAVED_LOAD_STEP * i32::from(saved);
    let e = EventData::from_creator(kind, crate::game::party::selection::controlled(world.party_state()));
    world.add_event_now(area, e);
}

/// Whether the area's load steps are the loading mode's routine and the world is not held: where the frame carries
/// them on.
fn area_load_steps_run(world: &World) -> bool {
    world.loading_routine() == Some(crate::game_modes::game_mode_loading::LoadRoutine::AreaLoadSteps)
        && !world.world_held()
}

/// Part of `GameModeLoading::AreaLoadSteps` (0x006C8EF0), called by the frame after its drain: where that drain was
/// step 4's (`AIMaster::Update(0)` at 0x006C9122), the steps go on to step 5 and the answer is true: the frame's
/// objects' update and area step, which the loading mode does not run otherwise, are step 5's `UpdateObjects`
/// (0x006C915E), and a new list's scripts are due at that area step.
pub(crate) fn area_load_drained(world: &mut World) -> bool {
    if !area_load_steps_run(world) || world.area_load_steps().step != AreaLoadStep::RaisePreloadExit {
        return false;
    }
    world.area_load_steps_mut().step = AreaLoadStep::UpdateObjects;
    world.module_lists_mut().list_scripts.preload_ran();
    true
}

/// Part of `GameModeLoading::AreaLoadSteps` (0x006C8EF0), called by the frame after its area step: step 5's rest (its
/// second drain, 0x006C9170, and the pool creatures, 0x006C9186), then steps 6 to 8, each falling into the next unless
/// step 7 holds the load for the world map's movie, where a later frame's call goes on from it.
pub(crate) fn area_load_finish(game: &mut crate::game::Game<'_>, done: &mut crate::scripting::events::Dispatched) {
    if !area_load_steps_run(game.world) {
        return;
    }
    let AreaLoadSteps { step, saved } = *game.world.area_load_steps();
    if step == AreaLoadStep::UpdateObjects {
        crate::frame::drain(game, done); // CALL 0x0064AF00 at 0x006C9170
        if let Some(area) = crate::game::party::selection::get_controlled_creature_area(game.world) {
            crate::world::objects::create::create_pool_creatures(game, area); // CALL 0x006C9186
        }
        game.world.area_load_steps_mut().step = AreaLoadStep::WaitForTravel;
    } else if step != AreaLoadStep::WaitForTravel {
        return;
    }
    // Step 6: the LOD gate, and the game unpaused once the rooms are in (0x006C91E5).
    game.world.set_loading_lod();
    game.world.set_paused(false, false);
    // Step 7: the load held, the game paused, while the map is the load's screen and its movie travels (0x006C922E).
    if game.world.world_map().holds_load() {
        game.world.set_paused(true, false);
        return;
    }
    // Step 8.
    queue_load_step_event(game.world, AREALOAD_POSTLOADEXIT, saved); // CALL 0x0064ACE0 at 0x006C9320
    crate::frame::drain(game, done); // CALL 0x0064AF00 at 0x006C9333
    *game.world.area_load_steps_mut() = AreaLoadSteps::default();
    // The kind 1 through slot +0x38 (0x006C9357) finishes the load: the controller's next update takes what was queued
    // meanwhile, else the explore the steps' first step asked for.
    game.world.set_load_kind(crate::gui::mode_effects::LOAD_KIND_NO_ARRIVAL);
    if let Some(current) = crate::game::party::selection::current_area(game.world) {
        // `SetSceneActive(true)` (0x0067C3B0): the area's frame effects current and its colour curve in force.
        game.world.ecs_mut().resource_scope(|ecs, mut fx: Mut<FrameEffects>| {
            if let Some(entity) = ecs.resource::<Objects>().entity(current)
                && let Some(a) = ecs.get::<Object>(entity)
            {
                fx.set_scene_active(&a.tag);
            }
        });
        // `CCArea::ApplyEffectsAfterLoad` (0x0067AA80, CALL at 0x006C9385): the area's own effects applied again with
        // the events off (`ApplyAllEffects(0)`), the other half of the light loading's reset (`reset_world_for_load`:
        // `RemoveAllEffects` on the area left keeps the effects listed, stops their visuals and destroys their areas of
        // effect), so an effect put at a place in the area has its visual and its area of effect made again, with no
        // ENTER, when the party comes back. Its last call, the area's slot 0x64, is not named by the decompile.
        crate::game::effects::suspend::apply_all_effects(game, current, crate::game::effects::life::Notify::Quiet);
    }
}

/// script.ldf's `EVENT_TYPE_MODULE_LOAD`: `CCModule::Load` builds it with 0x14 (0x006055FE's block).
pub const MODULE_LOAD: i32 = module_load_events::LOAD;
/// script.ldf's `EVENT_TYPE_MODULE_START`: `CCModule::Load` builds it with 0x13 (0x006056F8's block).
pub const MODULE_START: i32 = module_load_events::START;
/// script.ldf's `EVENT_TYPE_MODULE_GETCHARSTAGE`: `CCModule::Load` builds it with 0x3F (0x0060576A's block).
pub const MODULE_GETCHARSTAGE: i32 = module_load_events::GETCHARSTAGE;

/// `CCModule::Load` (0x00605430) raises MODULE_LOAD (20) and, for
/// a new game (`ReadFromSave` false), MODULE_START (19), each queued to the module (`AddEventDeltaTime`) only where the
/// module's switched-off set holds no entry for it (the `equal_range` count on +0x178 at 0x006055FE and 0x006056F8 must
/// be 0; `EnablevEvent`'s set, the module object's `disabled_events`). Then MODULE_GETCHARSTAGE (63), not queued but
/// run at once on the module's script (`RunEventScripts` 0x005FEB00, called at 0x0060576E), the module its creator and
/// target. The callback restores any saved module state and runs the event before the stage defaults are applied.
///
/// MODULE_LOAD and MODULE_START carry their type alone: `CCModule::Load` writes no creator and no target into them
/// (both stay the -1 `CScriptEvent`'s constructor gives), the module being the queue entry's caller and target
/// (`AddEventDeltaTime(0, 0, module, module, 10, event)`), and the module's handler runs its script with the event as
/// it came (`CCModule::EventHandler` 0x005FF850). GetEventCreator and GetEventTarget answer OBJECT_INVALID in them;
/// only MODULE_GETCHARSTAGE has the two set (0x0060576A's block).
pub fn send_module_events<R>(
    world: &mut World,
    from_save: bool,
    run_stage: impl FnOnce(&mut World, u32, EventData) -> R,
) -> R {
    let module = world.module();
    let kinds: &[i32] = if from_save {
        &[MODULE_LOAD]
    } else {
        &[MODULE_LOAD, MODULE_START]
    };
    for &kind in kinds {
        if crate::scripting::events::gated(world, module, kind) {
            continue;
        }
        // AddEventDeltaTime(0, 0, module, module, 10, event): CALL 0x0064ACE0 at 0x00605653 (20) and 0x0060574D (19).
        world.add_event_now_by(module, module, EventData::new(kind));
    }
    let result = run_stage(world, module, EventData::for_self(MODULE_GETCHARSTAGE, module));
    // 0x006057DF checks the area alone. An empty area resets both names, even if the table was given.
    let ui = world.interface_mut();
    if ui.party_picker_area.is_empty() {
        ui.party_picker_area = DEFAULT_CHAR_STAGE_NAME.into();
        ui.party_picker_table = DEFAULT_PARTY_PICKER_NAME.into();
    }
    result
}

/// The shared character stage's default area name, `Load::s_defaultCharStageName` (0x00C35E00).
pub const DEFAULT_CHAR_STAGE_NAME: &str = "char_stage";
/// The party picker's default table name, `g_partyPickerName` (0x00C35E1C).
pub const DEFAULT_PARTY_PICKER_NAME: &str = "partypicker";

/// The module's active shared character stage name (`CCModule::Load` 0x00605430): `party_picker_area` when set by
/// `MODULE_GETCHARSTAGE` / `SetPartyPickerStage`, else [`DEFAULT_CHAR_STAGE_NAME`].
pub fn shared_stage_name(party_picker_area: &str) -> &str {
    if party_picker_area.is_empty() {
        DEFAULT_CHAR_STAGE_NAME
    } else {
        party_picker_area
    }
}

/// Whether `tag` names the module's shared character stage ([`shared_stage_name`]), matched ASCII case-insensitively.
pub fn is_shared_stage(tag: &str, party_picker_area: &str) -> bool {
    tag.eq_ignore_ascii_case(shared_stage_name(party_picker_area))
}

/// Whether the module's own load events are due as an area is shown: once, with the first area, and not while the start
/// menu holds the module unloaded (the engine's pregame mode: New Game's `LoadModule` sends them).
pub fn module_events_due(sent: bool, held: bool) -> bool {
    !sent && !held
}
