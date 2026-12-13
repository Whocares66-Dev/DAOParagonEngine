//! Area arrival and the area and module load events.

use crate::rendering::frame_effects::FrameEffects;
use crate::scripting::event_types::{area_load as area_load_events, module_load as module_load_events};
use crate::scripting::events::EventData;
use crate::world::World;
use crate::world::state::object::Object;
use crate::world::state::object_table::Objects;
use bevy_ecs::change_detection::Mut;

/// The hero joins the area made for the load, whose list becomes the current one the scripts' GetObjectByTag searches
/// (`World::by_tag`). The hero joins the area's lists here, as the area is made, so that what the load does next finds
/// it there; the arrival's ENTER is the party's placement's ([`arrive`]), after the area's objects are in.
pub fn enter_area(world: &mut World, area_object: u32) {
    let hero = world.hero();
    world.put_in_area(hero, area_object);
    world.enter(area_object);
}

/// The controlled creature placed in the area arrived in (`GameModeLoading::PlaceParty` 0x006C73C0, each member's
/// `SetLocation` reaching `CCArea::AddObject` 0x0068BF90): the area hears ENTER from it, queued with no delay unless
/// the area has ENTER switched off, and becomes the current area. It comes after the objects waiting for their models
/// have entered (their SPAWNs queued first, 0x0067F420) and before the area's load steps ([`area_load_steps`]), which
/// deliver it.
pub fn arrive(world: &mut World, area: u32) -> bool {
    let controlled = crate::game::party::selection::controlled(world.party_state());
    // Departure has already delivered EXIT. Transfer the controlled member while its old
    // area is still known, even when someone other than the hero leads the party.
    if !world
        .get(area)
        .is_some_and(|a| a.kind == crate::world::state::object::ObjectType::Area)
    {
        return false;
    }
    world.put_in_area(controlled, area);
    // Its placing focuses the area's scene on it (`CCCreature::SetLocation` 0x006B6BC0 -> `CCArea::SetFocusObject`
    // 0x0067F5C0): the area's frame effects become current, eased from the area left where its list still is.
    world.ecs_mut().resource_scope(|ecs, mut fx: Mut<FrameEffects>| {
        if let Some(entity) = ecs.resource::<Objects>().entity(area)
            && let Some(a) = ecs.get::<Object>(entity)
        {
            fx.select_for_focus(&a.tag);
        }
    });
    world.add_object(controlled, area, crate::world::area_objects::Entry::Arrival)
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
    let creator = world.get(controlled).map(|_| controlled);
    area_load_events::special(saved, creator)
}

/// script.ldf's `EVENT_TYPE_AREALOAD_PRELOADEXIT`: the area load's step 4, `LEA ECX, [ECX*0x4 + 0x26]` (0x006C90CA).
pub const AREALOAD_PRELOADEXIT: i32 = area_load_events::PRELOADEXIT;
/// script.ldf's `EVENT_TYPE_AREALOAD_POSTLOADEXIT`: the area load's step 8, `LEA ECX, [ECX*0x4 + 0x27]` (0x006C92D9).
pub const AREALOAD_POSTLOADEXIT: i32 = area_load_events::POSTLOADEXIT;
/// The saved flag's scale in the types of steps 4 and 8, the `*0x4` of 0x006C90CA and 0x006C92D9: 42
/// (`EVENT_TYPE_AREALOADSAVE_PRELOADEXIT`) and 43 (`EVENT_TYPE_AREALOADSAVE_POSTLOADEXIT`) after a saved game's load.
pub const SAVED_LOAD_STEP: i32 = area_load_events::SAVED_STEP;

/// `GameModeLoading::AreaLoadSteps` (0x006C8EF0), the loading mode's routine of the kind 6 (`GameModeLoading::Update`
/// 0x006C9680, the CALL at 0x006C9705): the steps an area's load ends with, one a frame by the state's +0x74 (step 6
/// falls into 7 and 7 into 8). Steps 3, 4 and 8 each ask for the controlled creature and its area
/// (`CCPlayer::GetControlledCreature` and `CCObject::Area` at 0x006C9008, slot +0xA0 at 0x006C9086 and 0x006C9294): the
/// area the load's events go to, and with nobody controlled or the creature in no area the step raises nothing. `saved`
/// is the loading state's byte +0x68, 1 after a saved game's load. The host calls it once, when the load's routine is
/// over ([`World::begin_area_load_steps`]): step 3's event is run at once through `run_now` (the host runs it on the
/// area's script, as the area's handler does), steps 4 and 8 queue theirs due now, and the queue's drain stands for the
/// frames between them. Nothing is drained before step 4, so an area's script hears its SPECIAL first, then, from one
/// drain, the arrival's ENTER (queued by [`arrive`] before this) and PRELOADEXIT.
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
///   (`AIMaster::Update` 0x0064AF00 at 0x006C9122). Only the type and the creator are written: the event's target field
///   stays its constructor's -1, the area being the object it is queued to.
/// - **Step 5** (0x006C9135) is the drain's, as PRELOADEXIT is taken: the world update with a new list's scripts
///   (`vm::list_scripts`, 0x006C915E) and `CCArea::CreatePoolCreatures` (0x006C9186, `World::pools_due`).
/// - **Steps 6 and 7** (0x006C9199, 0x006C91F2) are the queue's hold of POSTLOADEXIT (`World::world_map_holds`), the
///   pause they ask for (`World::load_step_pause`) and the LOD gate ([`World::set_loading_lod`]).
/// - **Step 8** (0x006C9250): AREALOAD_POSTLOADEXIT, 0x27, or 0x2B after a saved game's load (0x006C92C4..0x006C92D9),
///   made and queued as step 4's (0x006C9320, 0x006C9333).
///
/// Left:
/// - The tests for no player and no AI master (0x006C900E, 0x006C904E, 0x006C925C): the load's routine before the steps
///   has made both.
/// - Step 3's test of the game's own cutscene (`EclipseGame` +0x158, the length of the name at +0x144, 0x006C8FF9),
///   step 5's same test (0x006C9149) and step 8's play of it (`GameModeCutsceneData::Create` 0x00692150 at 0x006C94B0,
///   staged by +0x160): nothing in Paragon holds that name, so it is empty here.
/// - Step 1's `RegisterAreaToken` (0x006C6FD0: the GUI's "Area" token and the journal's plot givers and destinations,
///   which the host's map builds as it draws, `panels::map::rebuild_plot_destinations`), its request for the explore
///   mode (`SetGameMode(0, 1, 0)` 0x006414A0 at 0x006C8F91) and step 8's kind 1 through slot +0x38 (0x006C9357), which
///   ends the loading state so the request is taken: the host leaves the mode itself once the steps' events have run.
///   The camera's reset (0x006C8FA7) is [`World::begin_area_load_steps`]'s answer.
/// - Step 6's count of the rooms still loading (`IAreaLayout::CountPendingRooms` 0x005C84D0, 0x006C91C5): the host has
///   the area's rooms in before it calls this, so the count is 0 and the step falls through.
/// - Step 8's rest, each the host's or with no port: the module's byte +0x49C (0x006C9347), the area's scene, sounds
///   and effects turned on (0x006C9375..0x006C9385), the game's startup script run on the controlled creature
///   (`EclipseGame` +0x128, 0x006C93D6, with the shutdown where it fails), the rooms the party stands in marked seen
///   (`CCArea::RoomsSeen` 0x006886F0 at 0x006C947D), the online telemetry of the area's name (0x006C959D, 0x006C95CE)
///   and the two tick counts (+0x144, +0x150).
pub fn area_load_steps(world: &mut World, saved: bool, run_now: &mut dyn FnMut(&mut World, u32, EventData)) {
    world.refresh_player_pins(); // step 1, CALL 0x00700A90 at 0x006C8F74
    world.world_map_post_transition(); // step 2, CALL 0x007008D0 at 0x006C8FE1
    // The controlled creature's area, asked at each of steps 3, 4 and 8; none of the three raises its event without it.
    if let Some(area) = crate::game::party::selection::get_controlled_creature_area(world) {
        let special = area_load_special_event(world, saved);
        run_now(world, area, special); // step 3, CALL 0x0067F1C0 at 0x006C9030
        let saved_step = SAVED_LOAD_STEP * i32::from(saved);
        for kind in [AREALOAD_PRELOADEXIT + saved_step, AREALOAD_POSTLOADEXIT + saved_step] {
            let e = area_load_events::load_step(kind, crate::game::party::selection::controlled(world.party_state()));
            // AddEventDeltaTime(0, 0, ...): a queued event, which the load's own drains deliver.
            world.add_event_now(area, e); // CALL 0x0064ACE0 at 0x006C9110 (step 4) and 0x006C9320 (step 8)
        }
    }
    // The steps end with the module's current area's scene made active (`CCModule::CurrentArea` 0x005FE470, then
    // `SetSceneActive(true)` 0x0067C3B0): its frame effects current and its colour curve in force.
    if let Some(current) = crate::game::party::selection::current_area(world) {
        world.ecs_mut().resource_scope(|ecs, mut fx: Mut<FrameEffects>| {
            if let Some(entity) = ecs.resource::<Objects>().entity(current)
                && let Some(a) = ecs.get::<Object>(entity)
            {
                fx.set_scene_active(&a.tag);
            }
        });
    }
}

/// script.ldf's `EVENT_TYPE_MODULE_LOAD`: `CCModule::Load` builds it with 0x14 (0x006055FE's block).
pub const MODULE_LOAD: i32 = module_load_events::LOAD;
/// script.ldf's `EVENT_TYPE_MODULE_START`: `CCModule::Load` builds it with 0x13 (0x006056F8's block).
pub const MODULE_START: i32 = module_load_events::START;
/// script.ldf's `EVENT_TYPE_MODULE_GETCHARSTAGE`: `CCModule::Load` builds it with 0x3F (0x0060576A's block).
pub const MODULE_GETCHARSTAGE: i32 = module_load_events::GETCHARSTAGE;

/// The module's load, as `CCModule::Load` (0x00605430) raises it (DAOLib dev/LOAD_EVENTS.md): MODULE_LOAD (20) and, for
/// a new game (`ReadFromSave` false), MODULE_START (19), each queued to the module (`AddEventDeltaTime`) only where the
/// module's switched-off set holds no entry for it (the `equal_range` count on +0x178 at 0x006055FE and 0x006056F8 must
/// be 0; `EnablevEvent`'s set, the module object's `disabled_events`). Then MODULE_GETCHARSTAGE (63), not queued but
/// run at once on the module's script (`RunEventScripts` 0x005FEB00, called at 0x0060576E), the module its creator and
/// target: the event is answered for the caller to run at once, after the two are queued.
///
/// MODULE_LOAD and MODULE_START carry their type alone: `CCModule::Load` writes no creator and no target into them
/// (both stay the -1 `CScriptEvent`'s constructor gives), the module being the queue entry's caller and target
/// (`AddEventDeltaTime(0, 0, module, module, 10, event)`), and the module's handler runs its script with the event as
/// it came (`CCModule::EventHandler` 0x005FF850). GetEventCreator and GetEventTarget answer OBJECT_INVALID in them;
/// only MODULE_GETCHARSTAGE has the two set (0x0060576A's block).
pub fn send_module_events(world: &mut World, from_save: bool) -> EventData {
    let module = world.module();
    let kinds: &[i32] = if from_save {
        &[MODULE_LOAD]
    } else {
        &[MODULE_LOAD, MODULE_START]
    };
    let off = |world: &World, kind: i32| {
        world
            .script_state(module)
            .is_some_and(|m| m.disabled_events.contains(&kind))
    };
    for &kind in kinds {
        if off(world, kind) {
            continue;
        }
        let e = module_load_events::queued(kind);
        // AddEventDeltaTime(0, 0, module, module, 10, event): CALL 0x0064ACE0 at 0x00605653 (20) and 0x0060574D (19).
        world.add_event_now_by(module, module, e);
    }
    module_load_events::get_char_stage(module)
}

/// The shared character stage's default area name, `Load::s_defaultCharStageName` (0x00C35E00).
pub const DEFAULT_CHAR_STAGE_NAME: &str = "char_stage";
/// The party picker's default table name, `g_partyPickerName` (0x00C35E1C).
pub const DEFAULT_PARTY_PICKER_NAME: &str = "partypicker";

/// `CCModule::Load` (0x00605430) after its MODULE_GETCHARSTAGE has run (0x006057DF): where the module's stage area name
/// (+0x350, whose length +0x364 is tested) is still empty, as no SetPartyPickerStage gave it one, the area and the
/// party picker's table (+0x36C) both take their defaults (0x006057F3, 0x00605803). A table given with an empty area is
/// overwritten too; an area given keeps its table as it is. The stage (`SharedCharacterStage` 0x007072E0, module
/// +0x388) is then built on the area's name: that building is the host's, which stands its stage on `char_stage`.
pub fn default_char_stage_names(world: &mut World) {
    let ui = world.interface_mut();
    if ui.party_picker_area.is_empty() {
        ui.party_picker_area = DEFAULT_CHAR_STAGE_NAME.into();
        ui.party_picker_table = DEFAULT_PARTY_PICKER_NAME.into();
    }
}

/// Whether the module's own load events are due as an area is shown: once, with the first area, and not while the start
/// menu holds the module unloaded (the engine's pregame mode: New Game's `LoadModule` sends them).
pub fn module_events_due(sent: bool, held: bool) -> bool {
    !sent && !held
}
