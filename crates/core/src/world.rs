//! The world as the scripts see it (dev/plan.md, workstream 4): the game's objects by id, each
//! with its type, tag, template, place, active state, script and local variables. Paragon builds
//! it from what it loads (the module, its areas and what they place) in a Bevy world, each object
//! an entity; the script functions read and change it.

use crate::conversation::globals::ConversationGlobals;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::random::Randoms;
use crate::scripting::events::Queued;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::plots::journal::Journal;
use crate::world::plots::manager::PlotManager;
use crate::world::state::death_effect::Dying;
use crate::world::state::effect_pictures::Pictures;
use crate::world::state::effects_holder::HolderEffects;
use crate::world::state::object::ObjectType;
use crate::world::state::script_variables::Locals;
use crate::world::state::timer::NEW_GAME_TIMER_MS;
use std::collections::HashMap;

pub mod area;
pub mod area_index;
pub mod area_list;
pub mod area_objects;
pub mod codex;
#[cfg(test)]
mod contract_tests;
pub mod creature;
pub mod destroy;
pub mod doors;
pub mod game;
pub mod interact;
pub mod level_files;
pub mod module;
pub mod module_resources;
pub mod objects;
pub mod placement;
pub mod plots;
pub(crate) mod pool;
pub mod properties;
pub mod rooms;
pub mod state;
pub mod transition;
pub mod worldmap;

/// script.ldf's `EVENT_TYPE_TRAINING_UNPAUSE` (0x42D), the event a training step waits for to let the player unpause.
pub const TRAINING_UNPAUSE: i32 = 1069;

/// The game's world as the rules see it: a view of the Bevy world that holds the game (#532, the objects' plan, step B2).
/// It is the Bevy world itself, made transparent so that a host holding the Bevy world reaches the same rules by a cast
/// ([`World::from_ecs_mut`]), never by a copy. Each object is an entity, found by its id through
/// [`Objects`](crate::world::state::object_table::Objects) ([`World::get`]); what the world keeps besides its objects is
/// one resource, [`WorldState`], which `World` dereferences to, so the rules read `world.now` and `world.areas` as before.
#[repr(transparent)]
pub struct World(bevy_ecs::world::World);

/// What the world keeps besides its entities, one resource of the Bevy world under [`World`] (reached through `World`'s
/// `Deref` and `DerefMut`). The concerns of its fields leave it one by one as their areas become the ECS's own (#532).
#[derive(Debug, bevy_ecs::resource::Resource)]
pub struct WorldState {
    pub(crate) module: u32,
    /// The game's time in seconds, which the host moves on.
    pub now: f64,
    /// The world timer (`EC::WorldTimer`, DAOLib dev/SAVES.md "the world timer"): its total in milliseconds when `now`
    /// was 0, so that (day, ms) = the total divided by a day of [`DAY_MS`](crate::world::state::timer::DAY_MS). A load sets it (`SetTime`, 0xA35A80: the
    /// offsets, the running total, which is the host's `now`, left alone). A new game's is the constructor's date.
    pub timer_offset_ms: f64,
    /// The world timer's frozen reading, (day, milliseconds), while it is frozen (`WorldTimer::Freeze` 0x00A35DE0 saves
    /// `WorldTime` at +0x38/+0x3C and sets the flag; `SetWorldTime` 0x00A35A80 keeps it up to date while frozen).
    timer_frozen: Option<(i32, i32)>,
    /// The frame clock's reading at which the play time read 0 (`CCPlayer` +0x84, the sample `ResetPlayTime` 0x0069D2B0 takes,
    /// less +0x88, the total a load brings): a load puts the play time to the seconds played the save kept.
    pub play_zero: f64,
    /// The frame clock's total seconds (`EclipseGame` +0xB4, `ITimer::GetTotalSeconds` 0x004CB250), as the host last gave it
    /// ([`World::set_frame_clock`]): never paused and never capped (`ITimer::Update` 0x004CB160). None where the host keeps
    /// no frame clock (a test, a tool), whose own clock, the one [`World::advance_clock`] follows, stands for it.
    frame_clock: Option<f64>,
    /// The player's area-map settings: `CCPlayer` +0x64 MapZoom (a float) and +0x74 LegendVisible (a bool), which the map's
    /// movie reads and sets (`Player.MapZoom`, `Player.LegendVisible`, Map.as) and a save keeps with the player (16295,
    /// 16296). A new party sets them to 1.0 and false (`CreateParty` 0x0069D200).
    pub map_zoom: f32,
    pub legend_visible: bool,
    /// What `now` was at the last perception update, for the stealth countdowns' milliseconds (perception.rs).
    pub perceive_clock: f64,
    /// What each area keeps of the objects in it, by the area's id (`CCArea`'s lists, teams and creature tree:
    /// [`crate::world::area_objects::Area`]).
    pub(crate) areas: std::collections::BTreeMap<u32, crate::world::area_objects::Area>,
    /// The module's tag index (`CCModule` +0x198): every tagged object, kept sorted by tag ([`crate::world::module::TagIndex`]).
    pub(crate) tag_index: crate::world::module::TagIndex,
    /// Each area's creatures as the same rebuild found them (`SceneCreatures`): a walker's sweep meets its area's.
    pub(crate) scene_creatures: crate::world::area::creature_tree::SceneCreatures,
    /// The frame's number, moved on by `tick`: the objects' steps (`CCObject::StepCommands` 0x0073D320, once an update)
    /// are told apart by it, so a command whose sub-actions are done ends at a later step than the one that finished
    /// them (`World::complete`, `Object::finished`).
    pub step: u64,
    /// The scripts' random streams (`Random`, `RandomFloat`; random.rs): process-wide in the exe, so the host hands them
    /// from each world to the next, seeded once at launch ([`Randoms::from_entropy`]).
    pub random: Randoms,
    /// The events waiting: the order queued, the object each is delivered to, the event, and its caller (`CAIEvent` +0xC, the third argument of `AIMaster::AddEventDeltaTime` 0x0064ACE0:
    /// the object that queued it, which is not always the event's creator, and which a save writes as field 0x40F9).
    /// The last is set for an event whose due time the exe keeps with milliseconds outside a day (`WorldTimer::AddTime`
    /// 0x00A35B90 for a delay that takes the time of day below 0; a save's record read so): the day of that pair, whose
    /// milliseconds are then the event's count less that day's. `CompareTimes` (0x00A35BE0) answers -2 with such a time
    /// on either side, so the queue's walks pass it by and the drain takes it as due (world/state/ai_master.rs,
    /// `insert_later`).
    queue: Vec<(u32, Queued, u32, Option<i32>)>,
    /// The world held: a script's cutscene (game mode 5) is playing. Its enter (0x00692980) calls 0x005D5540(1) at
    /// 0x00692B17, which pauses the world timer (app+0xD4) and sets app+0x100, then unpauses the animation manager and
    /// the renderer again (0x00692B29, 0x00692B5B); its leave (0x00692450) calls 0x005D5540(0) at 0x006925F5,
    /// unconditionally, after the end script (DAOLib dev/CUTSCENES.md, "What 0x005D5540 does and what a cut holds" and
    /// "The leave"; FRAME_EFFECTS.md). While held: `now` and the world timer stand ([`World::tick`]), the delayed events
    /// wait ([`World::next_due_to`]) and no creature is updated ([`World::update_held`]). A conversation (mode 4), a line's
    /// cut included, holds nothing (DAOLib dev/CUTSCENES.md, a line's cut in dialogue mode).
    held: bool,
    /// The game paused (`CClientExoApp::SetPaused` 0x005D6740, which calls SetWorldClocksStopped 0x005D5540 as the cut's
    /// enter does): no creature is updated, so no command begins ([`World::update_held`]). The host sets it from its clock
    /// ([`World::set_paused`]), and the frame drains no event (`events::frame_drains`).
    paused: bool,
    /// How far `now` is behind the host's clock: the seconds the world's clocks have been stopped so far ([`World::tick`]).
    held_for: f64,
    /// The next command sequence number to give (`CommandPool::New` 0x007468C0; the handler's word +0x48).
    next_command: u16,
    hero: u32,
    pub(crate) party: u32,
    /// Game mode 5's own state: the cut handed in, its finished byte, its subtitle
    /// ([`crate::conversation::cutscene::cutscene_mode::CutsceneMode`]).
    pub cutscene_mode: crate::conversation::cutscene::cutscene_mode::CutsceneMode,
    /// The loading mode's own state: the arrival point and the save its routine works on
    /// ([`crate::game_modes::game_mode_loading::GameModeLoading`]).
    pub(crate) loading_mode: crate::game_modes::game_mode_loading::GameModeLoading,
    /// Cutscenes the scripts asked to load (LoadCutscene), for the host to read (`Self::ask_cutscene`).
    pub cutscenes_asked: Vec<(String, Vec<(String, u32)>)>,
    /// The conversation lines spoken whose Visibility is 2, offered once in a game, by their text's
    /// string reference: the engine keeps them on the player (PlayLine's 0x007F1700 adds a line's
    /// text id to a list at +0x2F0 of the player object, IsLineAvailable's 0x007F0C80 refuses one
    /// in it). The host's conversations keep and read them (paragon's dialogue.rs). A vector as the engine's, each id once
    /// (`MarkLineSeenInGame` 0x007F1700 pushes one its `VectorIndexOf` does not find) and in the order spoken, which is
    /// the order a save writes them in (`CCParty::WriteToSave` 0x006343A0, the loop at 0x00634700).
    pub lines_spoken: Vec<u32>,
    /// The client app's conversation globals, which every conversation action and condition sets before its script and
    /// does not restore (the action 0x007EEDC0 at 0x007EEDF1 and 0x007EEE00; the condition 0x007F0420; DAOLib dev/PLOTS.md):
    /// what GetConversationEntryParameter (443, 0x0065DBD0) and DialogIsAmbient (344, 0x0065DC00) read.
    pub conversation_globals: ConversationGlobals,
    /// The hostiles dialogue mode deactivated (GameModeDialog +0x1B8), to be activated as it is left.
    dialog_deactivated: Vec<u32>,
    /// `ClientAIMaster`'s id list (app+0xC4): the objects set visible and not yet faded out, in the order each was put on it.
    visible_order: Vec<u32>,
    /// The clip events raised and not yet handed out (`Animation::AnimationManager`'s list; animation/clip_events.rs).
    pub clip_events: crate::animation::clip_events::ClipEvents,
    /// The objects a script placed or turned (SetPosition, SetLocation, SetFacing,
    /// SetOrientation, SetFacingPosition, SetFacingObject) since the host last took them, so it
    /// moves what shows them to the script's place and facing instead of reading its own back.
    pub placed: Vec<u32>,
    /// The objects a cut's suspension or release turned the shown-in-room flag on for ([`crate::world::creature::room_visibility::suspend_for_cutscene`]), since the
    /// host last took them: it wakes their update throttles (`CCCreature::SetShownInRoom` 0x006A0EA0 stores the wake-up value).
    pub shown_on: Vec<u32>,
    /// The creatures whose visible byte changed ([`crate::world::objects::scene::set_visible`], `CCCreature::SetVisible` 0x006AA890), in order,
    /// with what it changed to, since the host last took them: it stores their update throttles' wake-up value for a show and 0
    /// for a hide (+0xD00, [`crate::game::creature_throttle::UpdateThrottle`]).
    pub visible_changed: Vec<(u32, bool)>,
    /// The creatures whose location was set ([`crate::game::commands::script_commands::set_location`]: `CCCreature::SetLocation` 0x006B6BC0, which the
    /// script's SetLocation, CreateObject and JumpToLocation go through) since the host last took them: it places their
    /// selection ring again (0x006B6DE3).
    pub located: Vec<u32>,
    /// Where each creature's map icon is drawn (`CCCreature` +0xD10), which `UpdateMapIconPosition` (0x006A9480,
    /// [`crate::interface::panels::map::update_map_icon_position`](crate::gui::panels::map::update_map_icon_position)) moves toward its real place each time the map's batch is
    /// built, and `CCCreature::SetLocation` (0x006B6BC0, the `MOVAPS` at 0x006B6E43) sets to its place, so a creature
    /// placed is drawn there at once. None is a creature the map has not drawn yet.
    pub map_icons: HashMap<u32, Option<(f32, f32)>>,
    /// Objects listening to another's events: (target, listener, event type).
    listeners: Vec<(u32, u32, i32)>,
    /// The party's plot manager: every plot of the install's files and the party's stored flags of it (world/plots).
    pub plots: PlotManager,
    /// How deep plot scripts are asking one another (world/plots/flags.rs).
    pub(crate) plot_depth: u32,
    /// Groups set hostile to one another, either way round.
    hostile: HashMap<(i32, i32), bool>,
    /// The variables an object was made with, by id (the module's, from its campaign file; an area's, from its `.are`),
    /// before any script ran: a save leaves out the one still at its declared value (an original's keeps none of the
    /// declared ones that are untouched).
    pub declared_vars: HashMap<u32, Locals>,
    /// What the interface, the options and the game's meta functions keep (gui.rs): the
    /// game mode, the world map, map pins, level-up flags, achievements, ...
    pub interface: crate::gui::Interface,
    /// The frame effects: every effect alive, each area's list and the current one, the game's own (rendering/frame_effects.rs).
    pub frame_effects: crate::rendering::frame_effects::FrameEffects,
    /// The module's world map (`CCModule` +0x48C): its maps and pins, which are shown, and the journey (world/worldmap.rs).
    pub world_map: crate::world::worldmap::WorldMap,
    /// The game mode controller (`CClientExoApp`'s, made at 0x005DC030): the current mode, the base request and the
    /// queue of requests (game_modes/game_mode_controller.rs).
    pub game_mode_controller: crate::game_modes::game_mode_controller::GameModeController,
    /// The input's gate, the explore mode's input state and the aim (input.rs), which the mode switch moves.
    pub input: crate::input::InputState,
    /// The swings' animation table and each attacker's last pick from it (combat/attack/swing_row.rs).
    pub swing_rows: crate::game::combat::attack::swing_row::CombatAnimPicker,
    /// The area's script triggers and their outlines in x and y, as the host read them from its layout (the area's +0x1C0
    /// triggers, `CCTrigger::SetLocation` 0x0079B6B0; the containment 0x00799130): what a creature's regions are sought
    /// among (aoe.rs `regions_at`), each frame and inside `SetActive` (`RefreshTriggerMembership` 0x006B2F70).
    pub triggers: Vec<(u32, Vec<Vec2>)>,
    /// The areas' walk grids (`Pathfinding::World`'s `AreaGridMap`): read and written where each rule acts
    /// ([`crate::ai::pathfinding::area_grids`]).
    pub(crate) walk_grids: crate::ai::pathfinding::area_grids::AreaGrids,
    /// Each creature's path blocker (CCCreature::PathBlocker, 0x006A7E10): the placeable over the cell its last
    /// path search barred (answer 6), set by the host when RequestPath answers 6; COMMAND_COMPLETE with status -9
    /// (`PATH_ACTION_REQUIRED`) carries it as object 2 (0x00743DD0, DAOLib dev/COMBAT.md).
    pub path_blockers: HashMap<u32, u32>,
    /// Each creature's path's walk target (`MovementPath` +0x94): the object its last move update walked to, its
    /// sub-action's object 0, which `CSSubActionHandler::MoveUpdate` (0x007A9130) writes before each `RequestPath` where
    /// it is not invalid (0x007A92BB-0x007A92DA) and zeroes with the path's `Reset` (0x00A62890, at 0x00A628CB) as a walk
    /// or a repath settles its search. A stop does not clear it (`MovementPath::Clear` 0x00A62F30 resets the inner path
    /// alone), so it outlasts the walk. None is the exe's 0. `CCArea::IsSegmentClearOfCreatures` (0x0073D780) passes over
    /// that creature (0x0073DA4B).
    pub path_targets: HashMap<u32, u32>,
    /// The objects destroyed since the host last took them, so it removes what shows them.
    pub destroyed: Vec<u32>,
    /// The animations the scripts asked a creature to play over what it does (`PlayAdditiveAnimation`):
    /// the object, the anim_base row and bForce, for the host to play and clear.
    pub additive_animations: Vec<(u32, i32, bool)>,
    /// The creatures whose death hook ran (`SEffectsHolder_OnDeath` 0x006B3620, [`crate::game::effects::death::on_death`]): a death
    /// with no SimulateDeath held, or a SimulateDeath (0x415) applied with no death effect on top and no simulated death held.
    /// Its look-at neutral and movement stopped are the host's.
    pub death_notices: Vec<u32>,
    /// The holders whose effects the exe applies again (`SEffectsHolder::ApplyAllEffects` 0x007A17D0 with its argument 0, holder
    /// slot 0x14) or removes with their handlers run and kept (`SEffectsHolder::RemoveAllEffects` 0x007A1710, slot 0x18), in the
    /// order asked: an object shown (`CCObject::SetVisible` 0x0069A950, [`crate::world::objects::scene::set_visible`]), one activated or whose
    /// conversation was left (`CCObject::ResumeEffects` 0x006978F0, `crate::game::effects::resume_effects`), a creature's equipped items' on its show, hide and
    /// removal from an area (`CCCreature::SetEquippedItemsEffectsActive` 0x006A00D0) and a cutscene actor's hide and show
    /// (`CCCreature::SetEffectsActive` 0x006A0F10), and a placeable's shimmer at a conversation's or a cutscene's enter
    /// (`ClearType2EffectVisualsInArea` 0x007F2FF0). Drained by [`crate::game::effects::suspend::apply_requested_effects`], which needs the install's
    /// tables (an effect's sync rules, its clip's length) that the world does not hold.
    pub effects_requests: Vec<(u32, HolderEffects)>,
    /// The rows `CCObject::ReplayEffectAnimation` (0x006964D0) plays on an object at once, the top effect's animation (or its
    /// transition to a looping one): the host plays each (`vfunction45(row, 1.0, -1.0)`, then `SetNextAnimation`). Filled by
    /// [`crate::game::effects::suspend::apply_requested_effects`] for a [`HolderEffects::Resume`].
    pub effect_animation_replays: Vec<crate::game::effects::suspend::EffectAnimationReplay>,
    /// The rows a clip's own events play on a creature at once (`Play(row, 1.0, -1.0, 0)`): a deathblow's second clips,
    /// asked by [`crate::animation::clip_events`] at the marks 31 and 32, each after the creature's root motion is let go
    /// (the [`crate::animation::sync_align::SyncRequest::ResetRootMotion`] asked with it, which the host carries out before
    /// the play). The host takes them.
    pub clip_event_plays: Vec<crate::animation::clip_events::ClipEventPlay>,
    /// The creatures whose DEATH was raised and whose decay behaviour is not 2: their physics controller is destroyed
    /// (`CCCreature::DestroyPhysicsController`, in sub-action 51 after the event, 0x007AAC10), which the host takes as the
    /// removal of their collision body.
    pub physics_released: Vec<u32>,
    /// The plot actions control (objects.rs).
    pub plot_actions: crate::world::objects::plot_actions::PlotActions,
    /// The journal as a save keeps it (issue #20): no script command writes it yet, so it is what a load gave.
    pub journal: Journal,
    /// The Chanter's board ShowChantersGUI built, for the screen (chanters.rs); none until then and after it is cleared.
    pub chanter_board: Option<crate::game::chanters::ChanterBoard>,
    /// Who the player controls and who follows outside the party (party.rs).
    pub party_state: crate::game::party::PartyData,
    /// The party's tracking as `0x00631F30` last stored it (party +0x414..0x430; perception.rs).
    pub survival: crate::game::combat::perception::Survival,
    /// survival.gda's rows, kept by the first refresh that had the tables (perception.rs).
    pub survival_tables: Option<crate::game::combat::perception::SurvivalTables>,
    /// The creatures the party's tracking holds that its leader does not perceive (the set at party +0x418, which
    /// `0x006B8540` clears and fills, and `0x00631F30` clears without Survival; perception.rs).
    pub tracked: Vec<u32>,
    /// The effect events being run at once (effects.rs): the applied effect's validity, the
    /// effects being removed, how deep.
    pub(crate) effect_events: crate::game::effects::life::Running,
    /// The prototypes of a creature's properties (`s_defaultProperties`), the tables' once read
    /// ([`crate::world::properties::definitions`]).
    pub(crate) property_definitions: std::sync::Arc<crate::world::properties::definitions::Definitions>,
    /// Whether the definitions tables have been read (once).
    pub(crate) property_tables_read: bool,
    /// Whether table 0x10E's party-wide rows are in `party_properties` (read once a hero is set up).
    pub(crate) party_rows_loaded: bool,
    /// The party-wide properties (ids 2000 and up, `s_partyProperties`): one set for the whole game, by id less 2000.
    pub(crate) party_properties: Vec<Option<crate::world::properties::property::Property>>,
    /// Creatures a death effect took, for the host to play their death (effects.rs). `expire_effects` finishes each
    /// `effects::death::DEATH_DELAY` after it was taken; a host playing the death animation moves the time with `play_death`.
    pub dying: Vec<Dying>,
    /// The dying creatures whose ExecuteEffect began again after it was cleared, for the host to play the step's first tick
    /// once more (sub-action 51's start, 0x007AACD3..0x007AB30B: the death's row through SkipToStateLoop) and give its time
    /// with `play_death`.
    pub death_restarts: Vec<u32>,
    /// The corpses' decay globals and the corpses waiting to fade (decay.rs).
    pub decay: crate::game::combat::decay::Decays,
    /// Objects whose update the engine skips while a conversation plays: its owner and the
    /// player's character, or a staged cutscene's actors (CCCreature::Update returns at once for
    /// them in GM_DIALOG, 0x006BE500, lib-agent-2's reading): no commands, no effect ageing, no
    /// regeneration. The host fills it as a conversation starts and empties it as it ends.
    pub frozen: std::collections::HashSet<u32>,
    /// The AIMaster's time slice: which creatures the world pass updates this frame and the time each is given
    /// ([`crate::ai::ai_slice::begin_frame`]).
    pub slice: crate::ai::ai_slice::SliceState,
    /// The objects the cutscene player running has bound (`CutscenePlayer::IsObjectBound` 0x007D05B0): in dialogue mode the
    /// dialogue's own player's while no conversation is open (`GameModeDialog` +0x208, asked at 0x0068CC56; empty while one
    /// is, whose participant list, `frozen`, answers alone), in a cutscene the cutscene's (`GameModeCutscene::HasActor`).
    /// The host fills it; read through [`World::is_participant`] and [`World::object_in_dialog_or_cutscene`].
    pub scene_bound: std::collections::HashSet<u32>,
    /// The conversation being deleted (`Conversation` +0x94, set by `~Conversation` 0x007F0F50 as it begins, so while its end
    /// action runs and the participants are released; `HasParticipant` 0x007F0930 answers false then). The host sets it
    /// around the end.
    pub conversation_ending: bool,
    /// The dialogue mode's box that walkers are kept out of, and the walkers it has held (`GameModeDialog` +0x2D0..+0x2E4 and
    /// +0x2F0; [`crate::conversation::keep_out::KeepOut`]). Set as a line is shown (`ShowLine` 0x0068E250), zeroed by the mode's leave.
    pub keep_out: crate::conversation::keep_out::KeepOut,
    /// The walkers the last leave answered (the loop over +0x2F4 in `Leave` 0x006910D0): the host sets each one's wait to run out
    /// ([`crate::ai::in_way::Blocked::release`], through [`World::take_released_walkers`]).
    pub(crate) released_walkers: Vec<u32>,
    /// The dialogue and GUI modes' own bytes their enter and leave read and the controller's take asks
    /// ([`crate::game_modes::enter_leave::ModeStates`]).
    pub(crate) modes: crate::game_modes::enter_leave::ModeStates,
    /// The LodManager's pass runs at the next update, not at the end of its third of a second: the exe sets its timer
    /// (`_g_lodManager_bandPassTimer`, 0x00C33B44) to -1 in `CCObject::SetActive(1)` (0x00698DD5), `CCParty::Add`
    /// (0x00637786), `AddNonPartyFollower` (0x00634378) and `GameMode::Enter` (0x00694B99). The host's pass clears it.
    pub band_pass_due: bool,
    /// The module's shared character stage while it is switched to (`CCModule` +0x388 non-null and its byte +0x45C set, by
    /// 0x00707040, for character creation and the party picker): its area. `CCModule::CurrentArea` (0x005FE470) answers it first.
    pub stage_area: Option<u32>,
    /// Creatures whose movement controller is moving as its walker last answered (`MovementController::IsMoving`
    /// 0x00A630E0, [`crate::ai::movement::movement_controller::MovementController::is_moving`]: walking, running, stopping or
    /// turning in place, or gone idle with its movement tree not yet faded); the host keeps it as its walkers move
    /// (walk.rs). The snap's search is NearestFree for them. Kept here because the walker is a Bevy component that
    /// `Functions` cannot reach, and the creature's current command is not its state (follows, approaches, flee and jumps
    /// drive the walker too); written with `bypass_change_detection`, as `frozen` is kept by the host.
    pub moving: std::collections::HashSet<u32>,
    /// Creatures whose movement controller is off: its byte +0x75 (the creature's +0xAA5) clear. The constructor sets it
    /// (0x00A63322); `Conversation::BindLookAt` clears it (0x007F25BD, [`crate::conversation::participants::bind_effects`])
    /// and `Conversation::ReleaseLookAt` sets it again after its placing (0x007F2A9D, `scene_objects::release_look_at`). While
    /// it is clear `MovementController::IsMoving` (0x00A630E0) answers false whatever the state. Read through
    /// [`WorldState::movement_enabled`].
    pub movement_off: std::collections::HashSet<u32>,
    /// Each moving creature's movement direction in x and y (the controller's +0x80, `creature+0xAB0`, which `SnapToGround`
    /// 0x006B1790 negates for NearestFree's direction); the host keeps it with [`crate::world::WorldState::moving`].
    pub move_direction: std::collections::HashMap<u32, Vec2>,
    /// What each command's end asks of the host for a creature (`Commands::EndShared` 0x00746900: the movement stop, the
    /// the loaded projectiles to destroy); the host drains it.
    pub command_ends: Vec<crate::game::end_shared::CommandEnd>,
    /// Attackers whose deathblow ended (`Commands::DeathblowEnd` 0x00747360), waiting for their safe place
    /// (`Functions::deathblow_safe_places`).
    pub deathblow_ends: Vec<u32>,
    /// Creatures whose manual placement a command's end let go (`CCCreature::EndManualPlacement` 0x006BA870, slot +0x178, from
    /// `DeathblowEnd` 0x00747360 and `ExecuteEffectEnd` 0x00747250): each is snapped to the ground, a blow's attacker before its
    /// safe place is looked for (`Functions::deathblow_safe_places`).
    pub placement_snaps: Vec<u32>,
    /// Each creature's sync-align (creature +0x744, `SyncAlign`, made by the constructor 0x006B9ED0): the partner it is bound to and
    /// its record. A creature with none has none bound ([`World::sync_align`]).
    pub sync_aligns: std::collections::BTreeMap<u32, crate::animation::sync_align::SyncAlign>,
    /// What a sync-align's rate asked of the creature's animation base and root motion, for the host to carry out
    /// ([`crate::animation::sync_align::SyncRequest`]).
    pub sync_requests: Vec<crate::animation::sync_align::SyncRequest>,
    /// Creatures whose CREATURE_SPAWN_DEAD the engine reads next (`Functions::spawn_dead`): one placed (after its instance is
    /// read); the host runs them before the next dispatch, so before a placed creature's SPAWN. A creature a conversation or
    /// staged scene lets go has it read in its release (`scene_objects::release_look_at`).
    pub spawn_dead_pending: Vec<u32>,
    /// Creatures whose stuck projectiles go (`CProjectileManager::RemoveProjectilesStuckInTarget` 0x00679A00, which
    /// `CCCreature::SetAppearance` calls at 0x006C15AA when the appearance changes): the projectiles are the host's, which
    /// removes each one stuck in such a creature (`projectile_manager::stuck_in`) and takes the list, before it draws.
    pub unstuck: Vec<u32>,
    /// What changes of combat state asked of creatures' bodies, in the order asked, as (creature, change): the overlays
    /// and the trees `CCCreature::EnterCombat` (0x006ABA40) and `LeaveCombat` (0x006ABBF0) play and set inside the script's
    /// call ([`crate::game::combat::combat_state`]), which the host does at each creature's next turn.
    pub combat_body: Vec<(u32, crate::game::combat::combat_state::BodyChange)>,
    /// What each release made (`scene_objects::release_look_at`, run inside the call that lets the creature go) asks the creature's
    /// model to play, with its current row before the release where the caller knows it: for the host to play on the
    /// creature's entity, as `death_notices` hands its own over.
    pub release_shown: Vec<(u32, crate::conversation::scene_objects::ReleaseShown, Option<i32>)>,
    /// The creatures' updates called out of the pass's order (`CCCreature::Update` 0x006BE4B0 through the creature's slot
    /// 0x15C, as `Conversation::SendAmbientContinue` 0x007F26F0 calls it at 0x007F27B3), each with the time its `ObjectTimer`
    /// read at the call: the world pass runs them whole before its levels' walk ([`crate::world_update::take_owed`](crate::frame::take_owed)).
    pub(crate) owed_updates: Vec<crate::frame::Owed>,
    /// The barks asked to end (`CAmbientDialogManager::Clear` 0x006FF8E0) by the world's side: `ClearAmbientDialogs`, an
    /// object's destruction, a creature taken out of its area, a cut's first bind of a conversation's participant. The barks
    /// are [`crate::conversation::ambient::AmbientDialogs`]'s, which ends each one a request takes, in order, and takes the list.
    pub bark_clears: Vec<crate::conversation::ambient::BarkClear>,
    /// The objects destroyed whose visual effects the host removes (`VfxManager::RemoveEffectsOfObject` 0x0079EC20), each with
    /// the call's `stopGracefully`: true has each effect stopped, its cessation played (`~CCObject` 0x0069A140 at 0x0069A440);
    /// false has it destroyed at once, no cessation (`DestroyEffect` 0x0079DF10), which is a creature's (`~CCCreature`
    /// 0x006BAFE0 at 0x006BB37C, before its `~CCObject` finds none left). Taken by the host that draws them.
    pub vfx_removals: Vec<crate::world::state::effect_pictures::VfxRemoval>,

    /// The areas' creature pools (`CCArea` +0x1D0; pool.rs).
    pools: Vec<pool::AreaPool>,
    /// Whether an area's load has reached its step 5 (PRELOADEXIT delivered), where `CreatePoolCreatures` runs (0x006C9186).
    pub(crate) pools_due: bool,
    /// Each area's list by its resref and its tag, lowercase: the campaign's tree (the host's).
    area_lists: HashMap<String, String>,
    /// The campaign's areas in its tree's order, each by its tag with its list (the host's, from its .cif).
    pub list_order: crate::world::transition::ListOrder,
    /// The running campaign's .cif package list, as the .cif gives it (`IsPackageLoaded`).
    packages: Vec<String>,
    /// The area list the party is in: the list of the area last entered (`enter`); none where the
    /// lists are not known, and then `by_tag` searches every object.
    pub current_list: Option<String>,
    /// The add-in scripts the current area list runs once (list_scripts.rs: `CSAreaList` +0xCC/+0xDC).
    pub list_scripts: crate::scripting::list_scripts::ListScripts,
    /// The current area list's update cursor (`CSAreaList` +0xC4, 0x006FA700): the index of the area its next step updates.
    pub area_cursor: usize,
    /// The module's name, `CCModule::ForScript_GetName` 0x0051B370 (module +0x230): the start menu's LoadModule argument,
    /// "single player", which the host gives. The list scripts' runner tests it without case (0x006FBC3C, 0x004C0350).
    pub module_name: String,
    /// The engine's global inventory flags (0x00C371B4) as an add runs under them: 0x2 no INVENTORY_ADDED, 0x4 no
    /// "Items received" alert, 0x10 no capacity test, 0x400 events at once (DAOLib dev/ITEMS.md). Paragon reads 0x4
    /// alone from here (`Functions::add_item`); 0 outside an add.
    pub(crate) inventory_flags: u32,
    /// The objects a command ended on since the host last looked (the shared end, 0x00746900, which resumes the look-at:
    /// `CCCreature::ResumeLookAt` 0x006A0040, DAOLib dev/ANIMATION.md); the look-at's side drains it.
    pub commands_ended: Vec<u32>,
    /// The creatures whose movement path was cleared since the host last looked (`MovementPath::Clear` 0x00A62F30, which
    /// `CCCreature::RemoveFromArea` 0x006B6E60 runs on a creature's `Movement` at 0x006B6E93): the host drops the walker's path
    /// and its search, as the exe's zeroed record is, the controller's state left to the path's end.
    pub path_clears: Vec<u32>,
    /// The creatures whose movement controller was stopped hard since the host last looked (`MovementController::HardStop`
    /// 0x00A63AF0, which `GameModeLoading::PlaceParty` 0x006C73C0 runs on each creature of the party pool at 0x006C74C9): the
    /// host sets the creature's controller idle at once, with no stop clip.
    pub hard_stops: Vec<u32>,
    /// The creatures whose movement path was set up since the host last looked (`CCCreature::SetupMovementPath` 0x006A2A40,
    /// which `CCCreature::SetLocation` 0x006B6BC0 calls at 0x006B6D22), with the model level it read (the model holder's
    /// slot 0x64, 0x006A2AB5; none for the holder's -1): the host gives it to the creature's movement controller
    /// ([`crate::ai::movement::movement_controller::MovementController::model_lod`]), where it has one (`Movement` non-null, 0x006A2A4C).
    pub movement_path_setups: Vec<(u32, Option<i32>)>,
    /// The uses that ended other than in success since the host last looked (`Commands::UseAbilityEnd` 0x00746BA0, past its
    /// status test at 0x00746BE6): the creature and the ability (the command's int 0). The host takes the ability's conjure
    /// visual off the creature (`RemoveMatchingEffects` by the ability and its `ConjureVFX`, 0x00746C29), which the world
    /// cannot name without the ability's row; a use that ends in success keeps it to the end of its own time.
    pub failed_uses: Vec<(u32, i32)>,
    /// The same ends, for the idle countdown's restart (`EndShared` 0x00746900 -> `ResetTwitchCountdown` 0x006A59D0); the
    /// idle twitch drains it.
    pub twitch_resets: Vec<u32>,
    /// Each creature's idle twitch countdown, milliseconds (`CCCreature+0x7E0`): rolled at its first twitch pass and at
    /// every command's end, run down while it stands idle ([`crate::animation::idle_twitch::update`]).
    pub twitch_countdowns: std::collections::HashMap<u32, i32>,
    /// What each creature's look-at was told since its last update, by the creature (calls on [`World::look_at`]: disabled
    /// and enabled, a script's `SetLookAtEnabled`, resumed, its conversation slot written, its eye offset let go); heard by the
    /// look-at and let go once every look-at has heard it ([`crate::animation::looking::writes_heard`]).
    pub look_at_writes: std::collections::HashMap<u32, crate::animation::looking::LookAtWrites>,
    /// The creatures a pooled creature's reset has played the idle row on (`ResetPooledCreature`'s slot 0xB0 call
    /// `Play(1, 1.0, -1.0, 1)`, 0x006ABA30): the host plays row 1 on each at the blend code -1.0 and drains the list.
    pub idle_plays: Vec<u32>,
    /// The creatures a jump to a location has played the pause on (`CSSubActionHandler::JumpToLocation` 0x007A4100's slot
    /// 0xB0 call `Play(1, 1.0, -2.0, 1)` at 0x007A41F5): the host plays row 1 on each at the blend code -2.0, a fade over a
    /// fifth of its length, and drains the list.
    pub pause_plays: Vec<u32>,
    /// What the removals of sync effects left the host's animation of their holders to do, in order
    /// (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, [`crate::game::effects::sync_pair::Released`]): drained by the
    /// effects' poses, dropped for a holder with no figure.
    pub sync_effects_removed: Vec<crate::game::effects::sync_pair::Released>,
    /// The creatures made a statue (true) or a creature again (false) since the host last looked (`CCCreature::SetIsStatue`
    /// 0x0069F4A0): the host replays a new statue's next animation and freezes it, or thaws a creature again
    /// ([`crate::world::creature::setters::set_is_statue`]).
    pub statues: Vec<(u32, bool)>,
    /// The animation requests queued on objects (`CCObject` +0x168 and +0x178), by object.
    pub animation_requests: std::collections::HashMap<u32, crate::animation::play::Requests>,
    /// The script machine the world's own calls run events with ([`crate::scripting::delivery::ScriptHost`]); none in a
    /// world that has no scripts.
    pub(crate) script_host: Option<crate::scripting::delivery::InstalledScriptHost>,
    /// What the deliveries at once made through `script_host` ran and printed, until the host takes it
    /// ([`World::take_delivered_now`]).
    pub(crate) delivered_now: crate::scripting::events::Dispatched,
    /// The game's diagnostics noted in this world since the host last took them ([`crate::game::Game::note`],
    /// [`World::take_notes`]): what rules said for the developer, apart from what scripts printed.
    notes: Vec<String>,
    /// Every delivery at once as it was raised (the object, the event with its own script), for a test to read.
    #[cfg(test)]
    pub(crate) raised_now: Vec<(u32, Queued)>,
    /// Visual effects the engine places on an object itself, with no effect behind them (`VfxManager::Get` 0x0079E820 then
    /// `VfxManager::Place` 0x0079EDC0 on the object), played once. The host takes them.
    pub vfx_places: Vec<crate::game::effects::engine_adds::VfxPlace>,
    /// The creatures' calls on the sound manager's projects, in the order made: the sets `ForScript_SetSoundSet` (0x006BD0E0)
    /// assigns and loads (0x005BA220 at 0x006BD182), and those a creature lets go (`SoundManager::UnloadProject` 0x005B8630:
    /// the set `ForScript_SetSoundSet` replaces, 0x006BD14D, and a destroyed creature's, `~CCCreature` 0x006BB3E4). The
    /// order decides whether a project's count reaches its last holder. The host's audio takes them, and for a load reads
    /// the project's `Disable2DAProbabilities` and raises the creature's flag (+0x969, 0x006BD1EB) at once, before any bark.
    pub sound_set_steps: Vec<crate::audio::sound_set::ProjectStep>,
    /// Temporary camera shake effects applied (`ApplyCameraShake` 0x0079F300 through `CCObject::ApplyCameraShake` 0x00695FE0):
    /// the host starts the shake ([`crate::camera::CameraShake::apply_camera_shake`]).
    pub camera_shakes: Vec<crate::game::effects::CameraShakeApplied>,
    /// Creatures activated with an appear animation (`SetObjectActive` with nAnimation), each with the row for the host to
    /// play at once (it also holds the creature with a Wait, queued by the command). The host takes them.
    pub appear_clips: Vec<crate::animation::play::AppearClip>,
    /// What the host is told to do with the visuals of effects, in the order told
    /// ([`crate::game::effects::visuals::Orders`]). The host takes them.
    pub visuals: crate::game::effects::visuals::Orders,
    /// What the host's effect pictures follow as it happens ([`Pictures`]).
    pub pictures: Pictures,
    /// The point in the controlled creature's area layout (`[area +0x658] + 0x550`) that the band pass measures from
    /// (`LodManager::UpdateOrigin` 0x006170B0) and `IsObjectNearCameraFocus` (0x007C4AE0) measures a floaty's range from: the
    /// explore camera's focus, a conversation camera's or a cutscene's LOD position, whichever wrote it last. None: no layout
    /// (the exe's null at 0x007C4B2D). The host writes it.
    pub layout_origin: Option<Vec3>,
    /// The model level of detail each object with a model is drawn at, as `CCObject::GetModelLodLevel` (0x00695DE0) answers it (the
    /// dword at model +0x150, which the band the object was handed chooses): the host writes it from its figures. An object not
    /// here has no model, and the exe's answer is -1.
    pub model_levels: HashMap<u32, i32>,
    /// The marks a save and a load leave for the holders ([`crate::save::marks`]).
    pub save_marks: crate::save::marks::SaveMarks,
    /// A saved game's load, held from the reading of the save until its party is placed ([`crate::save::game_load`]).
    pub(crate) game_load: Option<crate::save::game_load::GameLoad>,
}

impl WorldState {
    /// The module's id: the object the world's module is.
    pub fn module(&self) -> u32 {
        self.module
    }

    /// The hero's id (the player's creature, tag "player").
    pub fn hero(&self) -> u32 {
        self.hero
    }

    /// The party's id.
    pub fn party(&self) -> u32 {
        self.party
    }
}

impl Default for WorldState {
    /// The state of a world before anything is made in it: no module, no hero, no party ([`World::install`] makes them).
    fn default() -> Self {
        Self {
            module: OBJECT_INVALID,
            now: 0.0,
            timer_offset_ms: NEW_GAME_TIMER_MS,
            play_zero: 0.0,
            frame_clock: None,
            map_zoom: 0.0,
            legend_visible: false,
            perceive_clock: 0.0,
            areas: Default::default(),
            tag_index: Default::default(),
            scene_creatures: Default::default(),
            step: 0,
            random: Randoms::default(),
            queue: Vec::new(),
            held: false,
            timer_frozen: None,
            paused: false,
            held_for: 0.0,
            // `CSCommandHandler::CSCommandHandler` (0x00746840) starts the word at 1 (0x0074689C), so the first command is 1.
            next_command: 1,
            hero: OBJECT_INVALID,
            party: OBJECT_INVALID,
            plots: PlotManager::default(),
            plot_depth: 0,
            listeners: Vec::new(),
            lines_spoken: Default::default(),
            conversation_globals: Default::default(),
            dialog_deactivated: Vec::new(),
            visible_order: Vec::new(),
            clip_events: Default::default(),
            placed: Vec::new(),
            shown_on: Vec::new(),
            visible_changed: Vec::new(),
            effects_requests: Vec::new(),
            effect_animation_replays: Vec::new(),
            clip_event_plays: Vec::new(),
            located: Vec::new(),
            map_icons: HashMap::new(),
            cutscene_mode: Default::default(),
            loading_mode: Default::default(),
            cutscenes_asked: Vec::new(),
            hostile: HashMap::new(),
            declared_vars: HashMap::new(),
            interface: Default::default(),
            frame_effects: Default::default(),
            world_map: Default::default(),
            game_mode_controller: Default::default(),
            input: Default::default(),
            swing_rows: Default::default(),
            triggers: Vec::new(),
            walk_grids: Default::default(),
            path_blockers: HashMap::new(),
            path_targets: HashMap::new(),
            destroyed: Vec::new(),
            additive_animations: Vec::new(),
            death_notices: Vec::new(),
            physics_released: Vec::new(),
            plot_actions: Default::default(),
            journal: Default::default(),
            chanter_board: None,
            party_state: Default::default(),
            survival: Default::default(),
            survival_tables: None,
            tracked: Vec::new(),
            effect_events: Default::default(),
            property_definitions: crate::world::properties::definitions::without_tables(),
            property_tables_read: false,
            party_rows_loaded: false,
            party_properties: crate::world::properties::definitions::party_list_without_tables(),
            dying: Vec::new(),
            death_restarts: Vec::new(),
            decay: crate::game::combat::decay::Decays::default(),
            frozen: Default::default(),
            slice: Default::default(),
            scene_bound: Default::default(),
            conversation_ending: false,
            keep_out: Default::default(),
            released_walkers: Vec::new(),
            modes: Default::default(),
            band_pass_due: false,
            stage_area: None,
            moving: Default::default(),
            movement_off: Default::default(),
            move_direction: Default::default(),
            command_ends: Vec::new(),
            deathblow_ends: Vec::new(),
            placement_snaps: Vec::new(),
            sync_aligns: std::collections::BTreeMap::new(),
            sync_requests: Vec::new(),
            spawn_dead_pending: Vec::new(),
            unstuck: Vec::new(),
            combat_body: Vec::new(),
            release_shown: Vec::new(),
            owed_updates: Vec::new(),
            bark_clears: Vec::new(),
            vfx_removals: Vec::new(),

            pools: Vec::new(),
            pools_due: false,
            area_lists: HashMap::new(),
            list_order: Default::default(),
            packages: Vec::new(),
            current_list: None,
            list_scripts: Default::default(),
            area_cursor: 0,
            module_name: String::new(),
            inventory_flags: 0,
            commands_ended: Vec::new(),
            path_clears: Vec::new(),
            hard_stops: Vec::new(),
            movement_path_setups: Vec::new(),
            failed_uses: Vec::new(),
            twitch_resets: Vec::new(),
            twitch_countdowns: std::collections::HashMap::new(),
            look_at_writes: std::collections::HashMap::new(),
            idle_plays: Vec::new(),
            pause_plays: Vec::new(),
            sync_effects_removed: Vec::new(),
            statues: Vec::new(),
            animation_requests: std::collections::HashMap::new(),
            script_host: None,
            delivered_now: crate::scripting::events::Dispatched::default(),
            notes: Vec::new(),
            #[cfg(test)]
            raised_now: Vec::new(),
            vfx_places: Vec::new(),
            sound_set_steps: Vec::new(),
            camera_shakes: Vec::new(),
            appear_clips: Vec::new(),
            visuals: crate::game::effects::visuals::Orders::default(),
            pictures: Pictures::default(),
            layout_origin: None,
            model_levels: HashMap::new(),
            save_marks: crate::save::marks::SaveMarks::default(),
            game_load: None,
        }
    }
}

impl Default for World {
    /// A world with its module and nothing else, in a Bevy world of its own (a test's, a tool's, a module made before it
    /// stands in for the one played: [`World::unload_module`]).
    fn default() -> Self {
        let mut ecs = bevy_ecs::world::World::new();
        Self::install(&mut ecs);
        Self(ecs)
    }
}

impl std::ops::Deref for World {
    type Target = WorldState;

    fn deref(&self) -> &WorldState {
        self.0.resource::<WorldState>()
    }
}

impl std::ops::DerefMut for World {
    fn deref_mut(&mut self) -> &mut WorldState {
        self.0.resource_mut::<WorldState>().into_inner()
    }
}

impl std::fmt::Debug for World {
    /// The objects in id order, then the state.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("World")
            .field("objects", &self.objects().collect::<Vec<_>>())
            .field("state", &**self)
            .finish()
    }
}

impl World {
    /// The rules' world in `ecs`, which [`World::install`] has made one.
    pub fn from_ecs(ecs: &bevy_ecs::world::World) -> &World {
        debug_assert!(
            ecs.contains_resource::<WorldState>(),
            "a Bevy world the rules' world was installed in"
        );
        // SAFETY: `World` is `#[repr(transparent)]` over `bevy_ecs::world::World`, its only field, so the two have one
        // layout and a reference to one is a valid reference to the other, with the same lifetime and the same borrow.
        unsafe { &*std::ptr::from_ref(ecs).cast::<World>() }
    }

    /// [`World::from_ecs`], to change it.
    pub fn from_ecs_mut(ecs: &mut bevy_ecs::world::World) -> &mut World {
        debug_assert!(
            ecs.contains_resource::<WorldState>(),
            "a Bevy world the rules' world was installed in"
        );
        // SAFETY: as in `from_ecs`: one layout, so the exclusive borrow of the Bevy world is the exclusive borrow of this.
        unsafe { &mut *std::ptr::from_mut(ecs).cast::<World>() }
    }

    /// Makes the rules' world in `ecs`: its object table and state, then its module, the party and the hero, as a new world
    /// has them.
    pub fn install(ecs: &mut bevy_ecs::world::World) -> &mut World {
        ecs.insert_resource(crate::world::state::object_table::Objects::default());
        ecs.insert_resource(WorldState::default());
        let world = Self::from_ecs_mut(ecs);
        world.module = world.add(ObjectType::Module, "", "", OBJECT_INVALID, Vec3::ZERO);
        // The hero (the player's creature, tag "player") and the party, which exist from the
        // start; the hero is placed where the player is.
        world.create_party();
        world.create_hero();
        // The hero's making ends in its `RestoreState` (0x006A8AC0), whose `SetFollowerState(hero, 1)` joins it to the
        // empty party, which makes it the leader and the selection (`CCParty::Add` 0x006376A3). A save's load starts again
        // from an empty party (`membership::empty_for_load`).
        let hero = world.hero;
        crate::game::party::membership::set_follower_state(world, hero, crate::game::party::membership::ACTIVE);
        world
    }

    /// This world made the rules' world of `ecs`, whole: its objects moved in under their ids (with its id pools) and its
    /// state put in, randoms and all, in place of the rules' world `ecs` held, whose objects are despawned with their
    /// entities; `ecs`'s own entities and resources stay. A host's start takes the campaign's world it made beside so (the
    /// exe's first module is made in place, no `UnloadModule`: [`World::unload_module`] is the change of module), and a
    /// test the world it made.
    pub fn move_into(mut self, ecs: &mut bevy_ecs::world::World) -> &mut World {
        if !ecs.contains_resource::<crate::world::state::object_table::Objects>() {
            ecs.insert_resource(crate::world::state::object_table::Objects::default());
        }
        if !ecs.contains_resource::<WorldState>() {
            ecs.insert_resource(WorldState::default());
        }
        let world = Self::from_ecs_mut(ecs);
        world.replace_objects(&mut self);
        **world = std::mem::take(&mut *self);
        world
    }

    /// The Bevy world the rules' world is.
    pub fn ecs(&self) -> &bevy_ecs::world::World {
        &self.0
    }

    /// [`World::ecs`], to change it.
    pub fn ecs_mut(&mut self) -> &mut bevy_ecs::world::World {
        &mut self.0
    }

    /// This world with its state changed by `set`: what a struct literal over a default world was when the state was the
    /// world's own fields (`World { now: 5.0, ..World::default() }` is `World::default().with(|s| s.now = 5.0)`).
    pub fn with(mut self, set: impl FnOnce(&mut WorldState)) -> World {
        let state: &mut WorldState = &mut self;
        set(state);
        self
    }

    /// The diagnostics noted since the last call, in order, for the host's log.
    pub fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    /// A diagnostic noted ([`crate::game::Game::note`]).
    pub(crate) fn add_note(&mut self, line: String) {
        self.notes.push(line);
    }

    /// `Random`'s next number below `below`, from the world's generator, which goes on from one script run to the next.
    pub fn random_below(&mut self, below: i32) -> i32 {
        self.random.below(below)
    }

    /// `ScriptBackend::ForScript_LogStoryEvent` (0x00643BF0): an element appended to the save record's story-so-far list
    /// (0x00643C2F) with the id, the play time's whole seconds (`ForScript_GetPlayTime` at 0x00643C92), the UTC time
    /// (`_time64` at 0x00643C77) and the text, as given; no dedup.
    /// Not ported, as play cannot reach them: the exits for a save record with no story-so-far struct (`JZ` at 0x00643C02),
    /// no list in it (0x00643C20) or no element after the append (0x00643C54), since the list here is a `Vec` that is
    /// always there; and the play time left 0 with no client app or player (0x00643C86, 0x00643C90), which both callers
    /// (`LOGSTORYEVENT` 0x00666DA0, the screenshot handler 0x00642050) run only in a loaded game.
    pub fn for_script_log_story_event(&mut self, id: i32, text: &str) {
        let logged_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let event = crate::gui::StoryEvent {
            id: id as u32,
            play_time: self.play_time() as u32,
            logged_at,
            text: text.to_owned(),
        };
        self.interface.story_events.push(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::GameMode;

    /// Fixture: the time the world made beside has reached, and its random streams' seeds.
    const MADE_AT: f64 = 12.5;
    const SEEDS: [u32; 4] = [11, 22, 33, 44];

    /// A host's own resource and entity, beside the rules' world.
    #[derive(bevy_ecs::resource::Resource)]
    struct HostOwn;
    #[derive(bevy_ecs::component::Component)]
    struct Drawing;

    /// When a world made beside (the campaign's at a host's start, a test's) is moved into the host's Bevy world, the
    /// rules' world there shall be the one made: its objects under their ids, its state and its random streams whole, and
    /// none of the objects the host's world held; the host's own entities and resources stay.
    #[test]
    fn the_world_moved_into_the_app_is_the_one_made() {
        let mut made = World::default();
        let thing = made.add(ObjectType::Placeable, "made_thing", "made", made.module(), Vec3::ZERO);
        made.now = MADE_AT;
        made.random.seed(SEEDS);
        let (hero, module, randoms) = (made.hero(), made.module(), made.random);
        let mut ecs = bevy_ecs::world::World::new();
        let installed = World::install(&mut ecs);
        let area = installed.module();
        installed.add(ObjectType::Placeable, "old_thing", "old", area, Vec3::ZERO);
        ecs.insert_resource(HostOwn);
        let drawing = ecs.spawn(Drawing).id();
        let ids = made.ids();
        let world = made.move_into(&mut ecs);
        assert_eq!(world.ids(), ids, "the objects made, under their ids");
        assert_eq!(world.by_tag("made_thing", 0), Some(thing));
        assert!(
            world.tagged("old_thing").is_empty(),
            "none of the objects the host's world held"
        );
        assert_eq!((world.hero(), world.module(), world.now), (hero, module, MADE_AT));
        assert_eq!(world.random, randoms, "the random streams whole");
        assert!(ecs.contains_resource::<HostOwn>(), "the host's resource stays");
        assert!(ecs.get::<Drawing>(drawing).is_some(), "the host's entity stays");
    }

    /// A world moved into a Bevy world with no rules' world yet installs it there.
    #[test]
    fn a_world_moved_into_a_bare_bevy_world_is_its_rules_world() {
        let made = World::default();
        let ids = made.ids();
        let mut ecs = bevy_ecs::world::World::new();
        made.move_into(&mut ecs);
        assert_eq!(World::from_ecs(&ecs).ids(), ids);
    }

    /// `ReturnToStartMenu` (0x005DD310): with bShowCredits and a module, the module's name is what its credits are looked
    /// for under (`ForScript_GetName` at 0x005DD452); without credits (`JZ` at 0x005DD3FD) or without a module (`JZ` at
    /// 0x005DD449) none.
    #[test]
    fn return_to_start_menu_0x005dd310_keeps_the_modules_name_for_credits_alone() {
        let mut w = World::default().with(|s| s.module_name = "My Campaign".into());
        w.return_to_start_menu(true);
        assert_eq!(w.interface.pregame_credits_module.as_deref(), Some("My Campaign"));
        w.return_to_start_menu(false);
        assert_eq!(w.interface.pregame_credits_module, None);
        w.module = OBJECT_INVALID;
        w.return_to_start_menu(true);
        assert_eq!(w.interface.pregame_credits_module, None);
    }

    fn unix_now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    /// `ForScript_LogStoryEvent` (0x00643BF0) appends at the end (0x00643C2F, element count-1 read at 0x00643C4A): the
    /// events already there are kept, in order.
    #[test]
    fn for_script_log_story_event_0x00643bf0_appends_after_the_events_there() {
        let mut w = World::default();
        w.for_script_log_story_event(3, "");
        w.for_script_log_story_event(9, "");
        w.for_script_log_story_event(5, "");
        let ids: Vec<u32> = w.interface.story_events.iter().map(|e| e.id).collect();
        assert_eq!(ids, [3, 9, 5]);
    }

    /// Field 0x424B is the id as given (SetUInt32 at 0x00643CA8).
    #[test]
    fn for_script_log_story_event_0x00643bf0_keeps_the_id_as_given() {
        let mut w = World::default();
        w.for_script_log_story_event(12345, "");
        assert_eq!(w.interface.story_events[0].id, 12345);
    }

    /// Field 0x424C is GetPlayTime's answer at the log (0x0069D340, called at 0x00643C92): whole seconds, truncated.
    #[test]
    fn for_script_log_story_event_0x00643bf0_takes_the_play_time_whole_seconds() {
        let mut w = World::default();
        w.tick(10.9);
        w.for_script_log_story_event(1, "");
        w.tick(42.2);
        w.for_script_log_story_event(2, "");
        let times: Vec<u32> = w.interface.story_events.iter().map(|e| e.play_time).collect();
        assert_eq!(times, [10, 42], "truncated, not rounded, and read at each log");
    }

    /// The play time logged is the one GetPlayTime gives after a reset (`ResetPlayTime` 0x0069D2B0), not the world's clock.
    #[test]
    fn for_script_log_story_event_0x00643bf0_play_time_counts_from_the_reset() {
        let mut w = World::default();
        w.tick(30.0);
        w.reset_play_time();
        w.tick(37.0);
        w.for_script_log_story_event(1, "");
        assert_eq!(w.interface.story_events[0].play_time, 7);
    }

    /// Field 0x424D is the UTC time of the log in seconds since 1970 (`_time64` at 0x00643C77, SetUInt64 at 0x00643CDC).
    #[test]
    fn for_script_log_story_event_0x00643bf0_stamps_the_utc_time_of_the_log() {
        let mut w = World::default();
        let before = unix_now();
        w.for_script_log_story_event(1, "");
        let after = unix_now();
        let at = w.interface.story_events[0].logged_at;
        assert!((before..=after).contains(&at), "{before} <= {at} <= {after}");
    }

    /// Field 0x424E is the string as given (SetStringById at 0x00643CEF).
    #[test]
    fn for_script_log_story_event_0x00643bf0_keeps_the_string_as_given() {
        let mut w = World::default();
        w.for_script_log_story_event(1, "shot_0001");
        assert_eq!(w.interface.story_events[0].text, "shot_0001");
    }

    /// No search before the append: the same id logged twice is two elements.
    #[test]
    fn for_script_log_story_event_0x00643bf0_keeps_a_repeated_id() {
        let mut w = World::default();
        w.for_script_log_story_event(4, "");
        w.for_script_log_story_event(4, "");
        assert_eq!(w.interface.story_events.len(), 2);
    }

    /// `GameModeLoading::Enter` (0x006C5950) runs `GameMode::Enter` (0x00694AE0, the CALL at 0x006C595A): entering the loading
    /// mode asks the band pass and is a switch to a mode the host seeds the mode's idle cursor on, and a forced re-entry
    /// does both again and clears the interruptible byte (+0x148, 0x006C5966) and the LOD gate (+0x14B, 0x006C5953) again.
    #[test]
    fn game_mode_loading_enter_0x006c5950_runs_the_base_enter_each_time() {
        /// The switches into the loading mode since the last ask, as the module's event 60 tells them (0x00641F72).
        fn loading_entered(w: &mut World) -> usize {
            let mut entered = 0;
            while let Some((_, q)) = w.next_given_to() {
                let into = q.event.data.ints().first().copied();
                if q.event.kind == crate::game_modes::game_mode_controller::GAMEMODE_CHANGE
                    && into == Some(GameMode::Loading as i32)
                {
                    entered += 1;
                }
            }
            entered
        }
        let mut w = World::default().with(|s| s.band_pass_due = false);
        loading_entered(&mut w);
        w.switch_mode_at_once(GameMode::Loading, true);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Loading);
        assert!(w.band_pass_due, "the base enter asks the band pass");
        assert_eq!(
            loading_entered(&mut w),
            1,
            "a switch into a mode: the host seeds its idle cursor"
        );

        w.band_pass_due = false;
        w.interface.loading.interruptible = true;
        w.set_loading_lod();
        w.switch_mode_at_once(GameMode::Loading, true);
        assert!(w.band_pass_due, "a forced re-entry enters again");
        assert_eq!(loading_entered(&mut w), 1, "a forced re-entry is a switch again");
        assert!(!w.interface.loading.interruptible);
        assert!(!w.interface.loading_lod);
    }

    /// `GameMode::Enter` (0x00694AE0) sets the band pass timer to -1 (0x00694B99) on every enter, a forced enter of the
    /// mode already current included.
    #[test]
    fn game_mode_enter_0x00694ae0_asks_the_band_pass_on_every_enter() {
        let mut w = World::default().with(|s| s.band_pass_due = false);
        w.switch_mode_at_once(GameMode::Combat, true);
        assert!(w.band_pass_due);
        w.band_pass_due = false;
        w.switch_mode_at_once(GameMode::Combat, true);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Combat);
        assert!(w.band_pass_due, "the same mode forced again is entered again");
        // A switch to no mode enters none (0x00641E50), so asks none.
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.set_game_mode(GameMode::Invalid, false);
        w.band_pass_due = false;
        w.leave_dialogue();
        assert_eq!(w.game_mode_controller.mode(), GameMode::Invalid);
        assert!(!w.band_pass_due);
    }
}

/// `GameModeExplore::Enter` (0x0070E820), which `GameModeCombat::Enter` (0x0076E5B0) runs too, as the mode switch makes it.
#[cfg(test)]
mod explore_enter_tests {
    use super::*;
    use crate::gui::GameMode;

    /// `GameMode::Enter` (0x00694AE0, called first at 0x0070E849) asks for the band pass.
    #[test]
    fn game_mode_explore_enter_0x0070e820_runs_game_mode_enter_which_asks_the_band_pass() {
        let mut w = World::default().with(|s| s.band_pass_due = false);
        w.switch_mode_at_once(GameMode::Combat, false);
        assert!(w.band_pass_due);
    }
}
