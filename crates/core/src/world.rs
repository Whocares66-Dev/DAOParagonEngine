//! The world as the scripts see it (dev/plan.md, workstream 4): the game's objects by id, each
//! with its type, tag, template, place, active state, script and local variables. Paragon builds
//! it from what it loads (the module, its areas and what they place) in a Bevy world, each object
//! an entity; the script functions read and change it.

use crate::math::Vec3;
use crate::random::Randoms;
use crate::scripting::events::Queued;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::object::ObjectType;
use crate::world::state::timer::WorldClock;
use std::collections::HashMap;

pub mod area;
pub mod area_index;
pub mod area_list;
pub mod area_objects;
pub mod campaign;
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
pub mod told;
pub mod transition;
pub mod worldmap;

/// script.ldf's `EVENT_TYPE_TRAINING_UNPAUSE` (0x42D), the event a training step waits for to let the player unpause.
pub const TRAINING_UNPAUSE: i32 = 1069;

/// The game's world as the rules see it: a view of the Bevy world that holds the game (#532, the objects' plan, step
/// B2). It is the Bevy world itself, made transparent so that a host holding the Bevy world reaches the same rules by a
/// cast ([`World::from_ecs_mut`]), never by a copy. Each object is an entity, found by its id through
/// [`Objects`](crate::world::state::object_table::Objects) ([`World::get`]); what the world keeps besides its objects
/// is one resource, [`WorldState`], which `World` dereferences to, so the rules read `world.areas` as before, and its
/// clock another, [`WorldClock`] ([`World::clock`]); each concern that has left the state is a resource of its own,
/// reached through its accessors (the interface, [`World::interface`]; the mode controller,
/// [`World::game_mode_controller`]; ...).
#[repr(transparent)]
pub struct World(bevy_ecs::world::World);

/// What the world keeps besides its entities, one resource of the Bevy world under [`World`] (reached through `World`'s
/// `Deref` and `DerefMut`). The concerns of its fields leave it one by one as their areas become the ECS's own (#532).
#[derive(Debug, bevy_ecs::resource::Resource)]
pub struct WorldState {
    pub(crate) module: u32,
    /// What each area keeps of the objects in it, by the area's id (`CCArea`'s lists, teams and creature tree:
    /// [`crate::world::area_objects::Area`]).
    pub(crate) areas: std::collections::BTreeMap<u32, crate::world::area_objects::Area>,
    /// The events waiting: the order queued, the object each is delivered to, the event, and its caller (`CAIEvent`
    /// +0xC, the third argument of `AIMaster::AddEventDeltaTime` 0x0064ACE0: the object that queued it, which is not
    /// always the event's creator, and which a save writes as field 0x40F9). The last is set for an event whose due
    /// time the exe keeps with milliseconds outside a day (`WorldTimer::AddTime` 0x00A35B90 for a delay that takes the
    /// time of day below 0; a save's record read so): the day of that pair, whose milliseconds are then the event's
    /// count less that day's. `CompareTimes` (0x00A35BE0) answers -2 with such a time on either side, so the queue's
    /// walks pass it by and the drain takes it as due (world/state/ai_master.rs, `insert_later`).
    queue: Vec<(u32, Queued, u32, Option<i32>)>,
    /// The next command sequence number to give (`CommandPool::New` 0x007468C0; the handler's word +0x48).
    next_command: u16,
    hero: u32,
    pub(crate) party: u32,
    /// The hostiles dialogue mode deactivated (GameModeDialog +0x1B8), to be activated as it is left.
    dialog_deactivated: Vec<u32>,
    /// `ClientAIMaster`'s id list (app+0xC4): the objects set visible and not yet faded out, in the order each was put
    /// on it.
    visible_order: Vec<u32>,
    /// The clip events raised and not yet handed out (`Animation::AnimationManager`'s list; animation/clip_events.rs).
    pub clip_events: crate::animation::clip_events::ClipEvents,
    /// Objects listening to another's events: (target, listener, event type).
    listeners: Vec<(u32, u32, i32)>,
    /// How deep plot scripts are asking one another (world/plots/flags.rs).
    pub(crate) plot_depth: u32,
    /// The prototypes of a creature's properties (`s_defaultProperties`), the tables' once read
    /// ([`crate::world::properties::definitions`]).
    pub(crate) property_definitions: std::sync::Arc<crate::world::properties::definitions::Definitions>,
    /// Whether the definitions tables have been read (once).
    pub(crate) property_tables_read: bool,
    /// Whether table 0x10E's party-wide rows are in `party_properties` (read once a hero is set up).
    pub(crate) party_rows_loaded: bool,
    /// The party-wide properties (ids 2000 and up, `s_partyProperties`): one set for the whole game, by id less 2000.
    pub(crate) party_properties: Vec<Option<crate::world::properties::property::Property>>,
    /// The walkers the last leave answered (the loop over +0x2F4 in `Leave` 0x006910D0): the host sets each one's wait
    /// to run out ([`crate::ai::in_way::Blocked::release`], through [`World::take_released_walkers`]).
    pub(crate) released_walkers: Vec<u32>,
    /// What a sync-align's rate asked of the creature's animation base and root motion, for the host to carry out
    /// ([`crate::animation::sync_align::SyncRequest`]).
    pub sync_requests: Vec<crate::animation::sync_align::SyncRequest>,
    /// What changes of combat state asked of creatures' bodies, in the order asked, as (creature, change): the overlays
    /// and the trees `CCCreature::EnterCombat` (0x006ABA40) and `LeaveCombat` (0x006ABBF0) play and set inside the
    /// script's call ([`crate::game::combat::combat_state`]), which the host does at each creature's next turn.
    pub combat_body: Vec<(u32, crate::game::combat::combat_state::BodyChange)>,
    /// The creatures' updates called out of the pass's order (`CCCreature::Update` 0x006BE4B0 through the creature's
    /// slot 0x15C, as `Conversation::SendAmbientContinue` 0x007F26F0 calls it at 0x007F27B3), each with the time its
    /// `ObjectTimer` read at the call: the world pass runs them whole before its levels' walk
    /// ([`crate::world_update::take_owed`](crate::frame::take_owed)).
    pub(crate) owed_updates: Vec<crate::frame::Owed>,
    /// The barks asked to end (`CAmbientDialogManager::Clear` 0x006FF8E0) by the world's side: `ClearAmbientDialogs`,
    /// an object's destruction, a creature taken out of its area, a cut's first bind of a conversation's participant.
    /// The barks are [`crate::conversation::ambient::AmbientDialogs`]'s, which ends each one a request takes, in order,
    /// and takes the list. The exe ends them inside each call (`Clear` runs `EndEntry` 0x006FF020 for each bark it
    /// takes: the conversation deleted, its end action run); here the manager is the app's (its `Barks` resource) and
    /// an end runs a conversation's walk (a [`crate::conversation::walk::Talk`]: the install's scripts and conversation
    /// files), which the asking callers, `World::destroy` first among them, do not hold, so the list is an order the
    /// barks carry out at their own frame (`clear_asked`, before their update). The manager's rules are core's already;
    /// what a `Game` lacks to end the barks inside the call is the manager itself and the conversation files
    /// ([`crate::conversation::Files`]): the list goes when a `Game` holds both (#350 family 1).
    pub bark_clears: Vec<crate::conversation::ambient::BarkClear>,

    /// The areas' creature pools (`CCArea` +0x1D0; pool.rs).
    pools: Vec<pool::AreaPool>,
    /// Whether an area's load has reached its step 5 (PRELOADEXIT delivered), where `CreatePoolCreatures` runs
    /// (0x006C9186).
    pub(crate) pools_due: bool,
    /// Each area's list by its resref and its tag, lowercase: the campaign's tree (the host's).
    area_lists: HashMap<String, String>,
    /// The running campaign's .cif package list, as the .cif gives it (`IsPackageLoaded`).
    packages: Vec<String>,
    /// The engine's global inventory flags (0x00C371B4) as an add runs under them: 0x2 no INVENTORY_ADDED, 0x4 no
    /// "Items received" alert, 0x10 no capacity test, 0x400 events at once (DAOLib dev/ITEMS.md). Paragon reads 0x4
    /// alone from here (`Functions::add_item`); 0 outside an add.
    pub(crate) inventory_flags: u32,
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
    /// The state of a world before anything is made in it: no module, no hero, no party ([`World::install`] makes
    /// them).
    fn default() -> Self {
        Self {
            module: OBJECT_INVALID,
            areas: Default::default(),
            queue: Vec::new(),
            // `CSCommandHandler::CSCommandHandler` (0x00746840) starts the word at 1 (0x0074689C), so the first command
            // is 1.
            next_command: 1,
            hero: OBJECT_INVALID,
            party: OBJECT_INVALID,
            plot_depth: 0,
            listeners: Vec::new(),
            dialog_deactivated: Vec::new(),
            visible_order: Vec::new(),
            clip_events: Default::default(),
            property_definitions: crate::world::properties::definitions::without_tables(),
            property_tables_read: false,
            party_rows_loaded: false,
            party_properties: crate::world::properties::definitions::party_list_without_tables(),
            released_walkers: Vec::new(),
            sync_requests: Vec::new(),
            combat_body: Vec::new(),
            owed_updates: Vec::new(),
            bark_clears: Vec::new(),

            pools: Vec::new(),
            pools_due: false,
            area_lists: HashMap::new(),
            packages: Vec::new(),
            inventory_flags: 0,
            script_host: None,
            delivered_now: crate::scripting::events::Dispatched::default(),
            notes: Vec::new(),
            #[cfg(test)]
            raised_now: Vec::new(),
            game_load: None,
        }
    }
}

impl Default for World {
    /// A world with its module and nothing else, in a Bevy world of its own (a test's, a tool's, a module made before
    /// it stands in for the one played: [`World::unload_module`]).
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
    /// The objects in id order with the effects each holds, its place, its activity, its orders, its script state, its
    /// model state, its holdings, its standing, its abilities, properties, sub-action progress and loaded shots, and
    /// its kind part, its movement records, a walked trigger's outline, its animation and scene records and the
    /// variables it was declared with; then the state, the plots, the party, the conversation's state, the deaths, the
    /// party's tracking, the clock, and the concerns of the interface, the world map, the modes and the input.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let effects: Vec<_> = self.ids().into_iter().map(|id| (id, self.effects(id))).collect();
        let places: Vec<_> = self.ids().into_iter().map(|id| (id, self.place(id))).collect();
        let activity: Vec<_> = self.ids().into_iter().map(|id| (id, self.activity(id))).collect();
        let orders: Vec<_> = self.ids().into_iter().map(|id| (id, self.orders(id))).collect();
        let script_states: Vec<_> = self.ids().into_iter().map(|id| (id, self.script_state(id))).collect();
        let model_states: Vec<_> = self.ids().into_iter().map(|id| (id, self.model_state(id))).collect();
        let holdings: Vec<_> = self.ids().into_iter().map(|id| (id, self.holdings(id))).collect();
        let standings: Vec<_> = self.ids().into_iter().map(|id| (id, self.standing(id))).collect();
        let animation_scene: Vec<_> = self
            .ids()
            .into_iter()
            .map(|id| (id, self.animation_scene_debug(id)))
            .collect();
        let declared_vars: Vec<_> = self.ids().into_iter().map(|id| (id, self.declared_vars(id))).collect();
        let kind_parts: Vec<_> = self
            .ids()
            .into_iter()
            .map(|id| (id, self.kind_parts_debug(id)))
            .collect();
        let movement: Vec<_> = self
            .ids()
            .into_iter()
            .map(|id| {
                let (moving, enabled) = (self.moving(id), self.movement_enabled(id));
                (
                    id,
                    moving,
                    enabled,
                    self.move_direction(id),
                    self.path_target(id),
                    self.path_blocker(id),
                    self.is_placed(id),
                    self.command_ends(id),
                )
            })
            .collect();
        let trigger_outlines: Vec<_> = self
            .ids()
            .into_iter()
            .filter_map(|id| Some((id, self.trigger_outline(id)?)))
            .collect();
        let held: Vec<_> = self
            .ids()
            .into_iter()
            .map(|id| {
                (
                    id,
                    self.abilities(id),
                    self.properties(id),
                    self.progress(id),
                    self.loaded_shots(id),
                )
            })
            .collect();
        f.debug_struct("World")
            .field("objects", &self.objects().collect::<Vec<_>>())
            .field("effects", &effects)
            .field("places", &places)
            .field("activity", &activity)
            .field("orders", &orders)
            .field("script_states", &script_states)
            .field("model_states", &model_states)
            .field("holdings", &holdings)
            .field("standings", &standings)
            .field("declared_vars", &declared_vars)
            .field("held", &held)
            .field("kind_parts", &kind_parts)
            .field("movement", &movement)
            .field("trigger_outlines", &trigger_outlines)
            .field("animation_scene", &animation_scene)
            .field("area_grids", self.area_grids())
            .field("group_hostility", self.group_hostility())
            .field("loading_mode", self.loading_mode())
            .field("mode_states", self.mode_states())
            .field("scene_creatures", self.scene_creatures())
            .field("tag_index", self.tag_index())
            .field("effect_events", self.effect_events())
            .field("state", &**self)
            .field("plots", self.plots())
            .field("party_state", self.party_state())
            .field("conversation_state", self.conversation_state())
            .field("deaths", self.deaths())
            .field("tracking", self.tracking())
            .field("clock", self.clock())
            .field("interface", self.interface())
            .field("world_map", self.world_map())
            .field("game_mode_controller", self.game_mode_controller())
            .field("input", self.input())
            .field("frame_effects", self.frame_effects())
            .field("save_marks", self.save_marks())
            .field("module_lists", self.module_lists())
            .field("slice", self.slice())
            .field("swing_rows", self.swing_rows())
            .field("chanter_board", self.chanter_board())
            .field("random", self.random())
            .field("layout_origin", &self.layout_origin())
            .field("cutscenes_asked", &self.cutscenes_asked())
            .finish()
    }
}

/// What a concern that has left [`WorldState`] for a resource of its own does as a world is installed (`None`: its
/// default put in) or moved into a Bevy world (`Some(made)`: the made world's taken, [`World::take_resource`]).
type Concern = fn(&mut bevy_ecs::world::World, Option<&mut World>);

fn concern<R>(ecs: &mut bevy_ecs::world::World, made: Option<&mut World>)
where
    R: bevy_ecs::resource::Resource<Mutability = bevy_ecs::component::Mutable> + Default,
{
    match made {
        None => ecs.insert_resource(R::default()),
        Some(made) => {
            World::from_ecs_mut(ecs).take_resource::<R>(made);
        }
    }
}

/// Every concern that has left [`WorldState`] for a resource of its own, which [`World::install`] makes and
/// [`World::move_into`] carries.
const CONCERNS: [Concern; 26] = [
    concern::<crate::gui::Interface>,
    concern::<crate::world::worldmap::WorldMap>,
    concern::<crate::game_modes::game_mode_controller::GameModeController>,
    concern::<crate::input::InputState>,
    concern::<crate::rendering::frame_effects::FrameEffects>,
    concern::<crate::save::marks::SaveMarks>,
    concern::<crate::world::area_list::ModuleLists>,
    concern::<crate::ai::ai_slice::SliceState>,
    concern::<crate::game::combat::attack::swing_row::CombatAnimPicker>,
    concern::<crate::game::combat::attack::combat_anim_table::DeathblowAnimTable>,
    concern::<crate::game::chanters::ChanterBoardKept>,
    concern::<crate::world::plots::Plots>,
    concern::<crate::game::party::PartyData>,
    concern::<crate::conversation::state::ConversationState>,
    concern::<crate::world::state::death_effect::Deaths>,
    concern::<crate::game::combat::perception::Tracking>,
    concern::<crate::ai::pathfinding::area_grids::AreaGrids>,
    concern::<crate::world::creature::group_hostility::GroupHostility>,
    concern::<crate::game_modes::game_mode_loading::GameModeLoading>,
    concern::<crate::game_modes::enter_leave::ModeStates>,
    concern::<crate::world::area::creature_tree::SceneCreatures>,
    concern::<crate::world::module::TagIndex>,
    concern::<crate::game::effects::Running>,
    concern::<Randoms>,
    concern::<crate::game::performing::LayoutOrigin>,
    concern::<crate::game_modes::game_mode_controller::CutscenesAsked>,
];

impl World {
    /// The rules' world in `ecs`, which [`World::install`] has made one.
    pub fn from_ecs(ecs: &bevy_ecs::world::World) -> &Self {
        debug_assert!(
            ecs.contains_resource::<WorldState>(),
            "a Bevy world the rules' world was installed in"
        );
        // SAFETY: `World` is `#[repr(transparent)]` over `bevy_ecs::world::World`, its only field, so the two have one
        // layout and a reference to one is a valid reference to the other, with the same lifetime and the same borrow.
        unsafe { &*std::ptr::from_ref(ecs).cast::<Self>() }
    }

    /// [`World::from_ecs`], to change it.
    pub fn from_ecs_mut(ecs: &mut bevy_ecs::world::World) -> &mut Self {
        debug_assert!(
            ecs.contains_resource::<WorldState>(),
            "a Bevy world the rules' world was installed in"
        );
        // SAFETY: as in `from_ecs`: one layout, so the exclusive borrow of the Bevy world is the exclusive borrow of
        // this.
        unsafe { &mut *std::ptr::from_mut(ecs).cast::<Self>() }
    }

    /// Makes the rules' world in `ecs`: its object table, state and clock, then its module, the party and the hero, as
    /// a new world has them.
    pub fn install(ecs: &mut bevy_ecs::world::World) -> &mut Self {
        ecs.insert_resource(crate::world::state::object_table::Objects::default());
        ecs.insert_resource(WorldState::default());
        ecs.insert_resource(WorldClock::default());
        for concern in CONCERNS {
            concern(ecs, None);
        }
        told::register(ecs);
        let world = Self::from_ecs_mut(ecs);
        world.module = world.add(ObjectType::Module, "", "", OBJECT_INVALID, Vec3::ZERO);
        // The hero (the player's creature, tag "player") and the party, which exist from the
        // start; the hero is placed where the player is.
        world.create_party();
        world.create_hero();
        // The hero's making ends in its `RestoreState` (0x006A8AC0), whose `SetFollowerState(hero, 1)` joins it to the
        // empty party, which makes it the leader and the selection (`CCParty::Add` 0x006376A3). A save's load starts
        // again from an empty party (`membership::empty_for_load`).
        let hero = world.hero;
        crate::game::party::membership::set_follower_state(world, hero, crate::game::party::membership::ACTIVE);
        world
    }

    /// This world made the rules' world of `ecs`, whole: its objects moved in under their ids (with its id pools), its
    /// state and clock put in, randoms and all, and what it told the host and the host has not taken ([`told`]), in
    /// place of the rules' world `ecs` held, whose objects are despawned with their entities; `ecs`'s own entities and
    /// resources stay. A host's start takes the campaign's world it made beside so (the exe's first module is made in
    /// place, no `UnloadModule`: [`World::unload_module`] is the change of module), and a test the world it made.
    pub fn move_into(mut self, ecs: &mut bevy_ecs::world::World) -> &mut Self {
        if !ecs.contains_resource::<crate::world::state::object_table::Objects>() {
            ecs.insert_resource(crate::world::state::object_table::Objects::default());
        }
        if !ecs.contains_resource::<WorldState>() {
            ecs.insert_resource(WorldState::default());
        }
        if !ecs.contains_resource::<WorldClock>() {
            ecs.insert_resource(WorldClock::default());
        }
        told::register(ecs);
        let world = Self::from_ecs_mut(ecs);
        world.replace_objects(&mut self);
        told::replace(&mut world.0, &mut self.0);
        **world = std::mem::take(&mut *self);
        *world.clock_mut() = std::mem::take(self.clock_mut());
        for concern in CONCERNS {
            concern(&mut world.0, Some(&mut self));
        }
        world
    }

    /// `made`'s resource `R` in place of this world's (put in where this world has none yet), `made` left with `R`'s
    /// default; the one this world held is handed back. What a world moved in or a module unloaded does with each
    /// concern that has left [`WorldState`] for a resource of its own.
    pub(crate) fn take_resource<R>(&mut self, made: &mut Self) -> R
    where
        R: bevy_ecs::resource::Resource<Mutability = bevy_ecs::component::Mutable> + Default,
    {
        let from = made
            .0
            .get_resource_mut::<R>()
            .map_or_default(|mut r| std::mem::take(&mut *r));
        std::mem::replace(self.0.get_resource_or_init::<R>().into_inner(), from)
    }

    /// The Bevy world the rules' world is.
    pub fn ecs(&self) -> &bevy_ecs::world::World {
        &self.0
    }

    /// [`World::ecs`], to change it.
    pub fn ecs_mut(&mut self) -> &mut bevy_ecs::world::World {
        &mut self.0
    }

    /// This world with its state changed by `set`: what a struct literal over a default world was when the state was
    /// the world's own fields (`World { pools_due: true, ..World::default() }` is `World::default().with(|s|
    /// s.pools_due = true)`).
    pub fn with(mut self, set: impl FnOnce(&mut WorldState)) -> Self {
        let state: &mut WorldState = &mut self;
        set(state);
        self
    }

    /// This world with its clock changed by `set`, as [`World::with`] changes its state
    /// (`World::default().with_clock(|c| c.now = 5.0)`).
    pub fn with_clock(mut self, set: impl FnOnce(&mut WorldClock)) -> Self {
        set(self.clock_mut());
        self
    }

    /// The world's clock ([`WorldClock`]): the world timer, the frame clock's total, the game's pause, a cut's hold and
    /// the stop of the clocks, a resource of the Bevy world beside the state.
    pub fn clock(&self) -> &WorldClock {
        self.0.resource::<WorldClock>()
    }

    /// [`World::clock`], to change it.
    pub fn clock_mut(&mut self) -> &mut WorldClock {
        self.0.resource_mut::<WorldClock>().into_inner()
    }

    /// The world's areas’ walk grids and pathfinding state, stored as an independent Bevy resource.
    pub fn area_grids(&self) -> &crate::ai::pathfinding::area_grids::AreaGrids {
        self.0.resource::<crate::ai::pathfinding::area_grids::AreaGrids>()
    }

    /// [`World::area_grids`], to change it.
    pub fn area_grids_mut(&mut self) -> &mut crate::ai::pathfinding::area_grids::AreaGrids {
        self.0
            .resource_mut::<crate::ai::pathfinding::area_grids::AreaGrids>()
            .into_inner()
    }

    /// The world's group hostility table, stored as an independent Bevy resource.
    pub fn group_hostility(&self) -> &crate::world::creature::group_hostility::GroupHostility {
        self.0
            .resource::<crate::world::creature::group_hostility::GroupHostility>()
    }

    /// [`World::group_hostility`], to change it.
    pub fn group_hostility_mut(&mut self) -> &mut crate::world::creature::group_hostility::GroupHostility {
        self.0
            .resource_mut::<crate::world::creature::group_hostility::GroupHostility>()
            .into_inner()
    }

    /// The world's loading mode’s arrival point and save worker, stored as an independent Bevy resource.
    pub fn loading_mode(&self) -> &crate::game_modes::game_mode_loading::GameModeLoading {
        self.0
            .resource::<crate::game_modes::game_mode_loading::GameModeLoading>()
    }

    /// [`World::loading_mode`], to change it.
    pub fn loading_mode_mut(&mut self) -> &mut crate::game_modes::game_mode_loading::GameModeLoading {
        self.0
            .resource_mut::<crate::game_modes::game_mode_loading::GameModeLoading>()
            .into_inner()
    }

    /// The world's dialogue and GUI mode state, stored as an independent Bevy resource.
    pub fn mode_states(&self) -> &crate::game_modes::enter_leave::ModeStates {
        self.0.resource::<crate::game_modes::enter_leave::ModeStates>()
    }

    /// [`World::mode_states`], to change it.
    pub fn mode_states_mut(&mut self) -> &mut crate::game_modes::enter_leave::ModeStates {
        self.0
            .resource_mut::<crate::game_modes::enter_leave::ModeStates>()
            .into_inner()
    }

    /// The world's scene creatures by area, stored as an independent Bevy resource.
    pub fn scene_creatures(&self) -> &crate::world::area::creature_tree::SceneCreatures {
        self.0.resource::<crate::world::area::creature_tree::SceneCreatures>()
    }

    /// [`World::scene_creatures`], to change it.
    pub fn scene_creatures_mut(&mut self) -> &mut crate::world::area::creature_tree::SceneCreatures {
        self.0
            .resource_mut::<crate::world::area::creature_tree::SceneCreatures>()
            .into_inner()
    }

    /// The world's module tag index, stored as an independent Bevy resource.
    pub fn tag_index(&self) -> &crate::world::module::TagIndex {
        self.0.resource::<crate::world::module::TagIndex>()
    }

    /// [`World::tag_index`], to change it.
    pub fn tag_index_mut(&mut self) -> &mut crate::world::module::TagIndex {
        self.0.resource_mut::<crate::world::module::TagIndex>().into_inner()
    }

    /// The world's nested effect event state and effect id counter, stored as an independent Bevy resource.
    pub fn effect_events(&self) -> &crate::game::effects::Running {
        self.0.resource::<crate::game::effects::Running>()
    }

    /// [`World::effect_events`], to change it.
    pub fn effect_events_mut(&mut self) -> &mut crate::game::effects::Running {
        self.0.resource_mut::<crate::game::effects::Running>().into_inner()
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
        self.random_mut().below(below)
    }

    /// The scripts' and the engine's random streams ([`Randoms`]): process-wide in the exe, so a host hands them from
    /// each world to the next, seeded once at launch ([`Randoms::from_entropy`]); a resource of the Bevy world beside
    /// the state, which a system that draws takes alone (`ResMut<Randoms>`).
    pub fn random(&self) -> &Randoms {
        self.0.resource::<Randoms>()
    }

    /// [`World::random`], to draw from.
    pub fn random_mut(&mut self) -> &mut Randoms {
        self.0.resource_mut::<Randoms>().into_inner()
    }

    /// `ScriptBackend::ForScript_LogStoryEvent` (0x00643BF0): an element appended to the save record's story-so-far
    /// list (0x00643C2F) with the id, the play time's whole seconds (`ForScript_GetPlayTime` at 0x00643C92), the UTC
    /// time (`_time64` at 0x00643C77) and the screenshot's string, as given; no dedup. Not ported, as play cannot reach
    /// them: the exits for a save record with no story-so-far struct (`JZ` at 0x00643C02), no list in it (0x00643C20)
    /// or no element after the append (0x00643C54), since the list here is a `Vec` that is always there; and the play
    /// time left 0 with no client app or player (0x00643C86, 0x00643C90), which both callers (`LOGSTORYEVENT`
    /// 0x00666DA0, the screenshot handler 0x00642050) run only in a loaded game.
    pub fn for_script_log_story_event(&mut self, id: i32, screenshot: &str) {
        let event = crate::save::story_so_far::StoryEvent {
            id: id as u32,
            play_time: self.play_time() as u32,
            logged_at: crate::save::story_so_far::utc_now(),
            screenshot: screenshot.to_owned(),
        };
        self.interface_mut().story_so_far.events.push(event);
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
    /// rules' world there shall be the one made: its objects under their ids, its state and its random streams whole,
    /// and none of the objects the host's world held; the host's own entities and resources stay.
    #[test]
    fn the_world_moved_into_the_app_is_the_one_made() {
        let mut made = World::default();
        let thing = made.add(ObjectType::Placeable, "made_thing", "made", made.module(), Vec3::ZERO);
        made.clock_mut().now = MADE_AT;
        made.random_mut().seed(SEEDS);
        let (hero, module, randoms) = (made.hero(), made.module(), *made.random());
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
        assert_eq!(
            (world.hero(), world.module(), world.clock().now),
            (hero, module, MADE_AT)
        );
        assert_eq!(*world.random(), randoms, "the random streams whole");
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

    /// Fixture: what the world made beside keeps in its interface, its module's lists and its Chanter's board.
    const MADE_ZOOM: f32 = 0.5;
    const MADE_MODULE: &str = "made module";
    const MADE_BOARD: i32 = 7;

    /// When a world made beside is moved into the host's Bevy world, each concern that is a resource of its own (the
    /// interface, the mode controller, the module's lists, the Chanter's board, ...) shall be the made world's, not the
    /// one the host's world held.
    #[test]
    fn the_concerns_moved_into_the_app_are_the_made_worlds() {
        let mut made = World::default();
        made.interface_mut().map_zoom = MADE_ZOOM;
        made.game_mode_controller_mut().set_mode_for_test(GameMode::Combat);
        made.module_lists_mut().module_name = MADE_MODULE.to_owned();
        *made.chanter_board_mut() = Some(crate::game::chanters::ChanterBoard {
            id: MADE_BOARD,
            ..Default::default()
        });
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs)
            .game_mode_controller_mut()
            .set_mode_for_test(GameMode::Explore);
        let world = made.move_into(&mut ecs);
        assert_eq!(world.interface().map_zoom, MADE_ZOOM);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
        assert_eq!(world.module_lists().module_name, MADE_MODULE);
        assert_eq!(world.chanter_board().as_ref().map(|b| b.id), Some(MADE_BOARD));
    }

    /// All extracted concerns are installed before object creation and can be borrowed independently
    /// by Bevy systems, without borrowing WorldState.
    #[test]
    fn extracted_concerns_are_installed_as_independent_resources() {
        use crate::ai::pathfinding::area_grids::AreaGrids;
        use crate::game::effects::Running;
        use crate::game_modes::enter_leave::ModeStates;
        use crate::game_modes::game_mode_loading::GameModeLoading;
        use crate::world::area::creature_tree::SceneCreatures;
        use crate::world::creature::group_hostility::GroupHostility;
        use crate::world::module::TagIndex;

        fn borrow_concerns(
            grids: bevy_ecs::system::Res<AreaGrids>,
            hostility: bevy_ecs::system::Res<GroupHostility>,
            _loading: bevy_ecs::system::Res<GameModeLoading>,
            modes: bevy_ecs::system::Res<ModeStates>,
            scenes: bevy_ecs::system::Res<SceneCreatures>,
            _tags: bevy_ecs::system::Res<TagIndex>,
            mut effects: bevy_ecs::system::ResMut<Running>,
        ) {
            assert_eq!(grids.revision(), 0);
            assert!(hostility.hostile(0, 1));
            assert!(!modes.dialog.finished);
            assert!(scenes.of(123).is_empty());
            effects.last_id = 42;
        }

        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        // With WorldState removed, a system can still use every extracted resource.
        ecs.remove_resource::<WorldState>();
        let mut schedule = bevy_ecs::schedule::Schedule::default();
        schedule.add_systems(borrow_concerns);
        schedule.run(&mut ecs);
        assert_eq!(ecs.resource::<Running>().last_id, 42);
    }

    fn seed_extracted_concerns(world: &mut World, marker: u32) {
        use crate::game_modes::game_mode_loading::{ArrivalPoint, LoadingRequest};

        for _ in 0..marker {
            world.area_grids_mut().changed();
        }
        world.restore_hostility(&[(marker as i32, vec![0])]);
        assert!(world.accept_loading(LoadingRequest::AreaTransition(ArrivalPoint {
            area: format!("area_{marker}"),
            waypoint: format!("waypoint_{marker}"),
            caller: marker,
        })));
        world.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
        world.mode_states_mut().dialog.owner = Some(marker);
        world.mode_states_mut().gui.finished = true;
        world.scene_creatures_mut().join(123, marker);
        let module = world.module();
        world.retag(module, &format!("module_{marker}"));
        world.effect_events_mut().valid = Some(false);
        world.effect_events_mut().last_id = marker as i32;
    }

    fn assert_extracted_concerns(world: &World, marker: u32, loading_marker: u32) {
        use crate::game_modes::game_mode_loading::{ArrivalPoint, LoadRoutine};

        assert_eq!(world.area_grids().revision(), u64::from(marker));
        assert_eq!(world.saved_hostility_rows(), [(marker as i32, vec![0])]);
        assert_eq!(
            world.loading_routine(),
            Some(LoadRoutine::AreaTransition(ArrivalPoint {
                area: format!("area_{loading_marker}"),
                waypoint: format!("waypoint_{loading_marker}"),
                caller: loading_marker,
            }))
        );
        assert_eq!(world.mode_states().dialog.owner, Some(marker));
        assert!(world.mode_states().gui.finished);
        assert_eq!(world.scene_creatures().of(123), [marker]);
        assert_eq!(world.by_tag(&format!("module_{marker}"), 0), Some(world.module()));
        assert_eq!(world.effect_events().valid, Some(false));
        assert_eq!(world.effect_events().last_id, marker as i32);
    }

    /// Every extracted resource replaces the destination's state, including when the destination
    /// has never had a rules world installed.
    #[test]
    fn extracted_concerns_move_into_bare_and_installed_worlds() {
        for installed in [false, true] {
            let mut made = World::default();
            seed_extracted_concerns(&mut made, 7);
            let mut ecs = bevy_ecs::world::World::new();
            if installed {
                seed_extracted_concerns(World::install(&mut ecs), 3);
            }
            let world = made.move_into(&mut ecs);
            assert_extracted_concerns(world, 7, 7);
            assert!(world.tagged("module_3").is_empty());
        }
    }

    /// Module replacement transfers module concerns while retaining the application's loading
    /// mode and its arrival point, just as before these concerns left WorldState.
    #[test]
    fn extracted_concerns_follow_module_unload_lifetimes() {
        let mut world = World::default();
        seed_extracted_concerns(&mut world, 3);
        let mut made = World::default();
        seed_extracted_concerns(&mut made, 7);
        world.unload_module(made);
        assert_extracted_concerns(&world, 7, 3);
        assert!(world.tagged("module_3").is_empty());
    }

    /// `ReturnToStartMenu` (0x005DD310): with bShowCredits and a module, the module's name is what its credits are
    /// looked for under (`ForScript_GetName` at 0x005DD452); without credits (`JZ` at 0x005DD3FD) or without a module
    /// (`JZ` at 0x005DD449) none.
    #[test]
    fn return_to_start_menu_0x005dd310_keeps_the_modules_name_for_credits_alone() {
        let mut w = World::default();
        w.module_lists_mut().module_name = "My Campaign".into();
        w.return_to_start_menu(true);
        let credits_module = |w: &World| w.pregame_asked().and_then(|d| d.credits_module.clone());
        assert_eq!(credits_module(&w).as_deref(), Some("My Campaign"));
        w.return_to_start_menu(false);
        assert_eq!(credits_module(&w), None);
        w.module = OBJECT_INVALID;
        w.return_to_start_menu(true);
        assert_eq!(credits_module(&w), None, "no module");
    }

    /// `ForScript_LogStoryEvent` (0x00643BF0) appends at the end (0x00643C2F, element count-1 read at 0x00643C4A): the
    /// events already there are kept, in order, and no search comes before the append, so the same id logged twice is
    /// two elements. Field 0x424B is the id as given (SetUInt32 at 0x00643CA8); field 0x424E the string as given
    /// (SetStringById at 0x00643CEF).
    #[test]
    fn for_script_log_story_event_0x00643bf0_appends_the_id_and_string_as_given() {
        let mut w = World::default();
        for (id, shot) in [(3, ""), (12345, "shot_0001"), (5, ""), (5, "")] {
            w.for_script_log_story_event(id, shot);
        }
        let events: Vec<_> = w
            .interface()
            .story_so_far
            .events
            .iter()
            .map(|e| (e.id, e.screenshot.as_str()))
            .collect();
        assert_eq!(events, [(3, ""), (12345, "shot_0001"), (5, ""), (5, "")]);
    }

    /// Field 0x424C is GetPlayTime's answer at the log (0x0069D340, called at 0x00643C92): whole seconds, truncated.
    #[test]
    fn for_script_log_story_event_0x00643bf0_takes_the_play_time_whole_seconds() {
        let mut w = World::default();
        w.tick(10.9);
        w.for_script_log_story_event(1, "");
        w.tick(42.2);
        w.for_script_log_story_event(2, "");
        let times: Vec<u32> = w.interface().story_so_far.events.iter().map(|e| e.play_time).collect();
        assert_eq!(times, [10, 42], "truncated, not rounded, and read at each log");
    }

    /// The play time logged is the one GetPlayTime gives after a reset (`ResetPlayTime` 0x0069D2B0), not the world's
    /// clock.
    #[test]
    fn for_script_log_story_event_0x00643bf0_play_time_counts_from_the_reset() {
        let mut w = World::default();
        w.tick(30.0);
        w.reset_play_time();
        w.tick(37.0);
        w.for_script_log_story_event(1, "");
        assert_eq!(w.interface().story_so_far.events[0].play_time, 7);
    }

    /// Field 0x424D is the UTC time of the log in seconds since 1970 (`_time64` at 0x00643C77, SetUInt64 at
    /// 0x00643CDC).
    #[test]
    fn for_script_log_story_event_0x00643bf0_stamps_the_utc_time_of_the_log() {
        let mut w = World::default();
        let before = crate::save::story_so_far::utc_now();
        w.for_script_log_story_event(1, "");
        let after = crate::save::story_so_far::utc_now();
        let at = w.interface().story_so_far.events[0].logged_at;
        assert!((before..=after).contains(&at), "{before} <= {at} <= {after}");
    }

    /// `GameModeLoading::Enter` (0x006C5950) runs `GameMode::Enter` (0x00694AE0, the CALL at 0x006C595A): entering the
    /// loading mode asks the band pass and is a switch to a mode the host seeds the mode's idle cursor on, and a forced
    /// re-entry does both again and clears the interruptible byte (+0x148, 0x006C5966) and the LOD gate (+0x14B,
    /// 0x006C5953) again.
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
        let mut w = World::default().without_band_pass();
        loading_entered(&mut w);
        w.ask_and_take(GameMode::Loading, true);
        assert_eq!(w.game_mode_controller().mode(), GameMode::Loading);
        assert!(w.band_pass_asked(), "the base enter asks the band pass");
        assert_eq!(
            loading_entered(&mut w),
            1,
            "a switch into a mode: the host seeds its idle cursor"
        );

        w.forget_band_pass();
        w.interface_mut().loading.interruptible = true;
        w.set_loading_lod();
        w.ask_and_take(GameMode::Loading, true);
        assert!(w.band_pass_asked(), "a forced re-entry enters again");
        assert_eq!(loading_entered(&mut w), 1, "a forced re-entry is a switch again");
        assert!(!w.interface().loading.interruptible);
        assert!(!w.interface().loading_lod);
    }

    /// `GameMode::Enter` (0x00694AE0) sets the band pass timer to -1 (0x00694B99) on every enter, a forced enter of the
    /// mode already current included; `GameModeExplore::Enter` (0x0070E820), which `GameModeCombat::Enter` (0x0076E5B0)
    /// runs too, calls it first (0x0070E849), forced or not.
    #[test]
    fn game_mode_enter_0x00694ae0_asks_the_band_pass_on_every_enter() {
        let mut w = World::default().without_band_pass();
        w.ask_and_take(GameMode::Combat, false);
        assert!(w.band_pass_asked(), "an unforced switch enters");
        w.forget_band_pass();
        w.ask_and_take(GameMode::Combat, true);
        assert!(w.band_pass_asked());
        w.forget_band_pass();
        w.ask_and_take(GameMode::Combat, true);
        assert_eq!(w.game_mode_controller().mode(), GameMode::Combat);
        assert!(w.band_pass_asked(), "the same mode forced again is entered again");
        // A switch to no mode enters none (0x00641E50), so asks none.
        w.ask_and_take(GameMode::Dialog, true);
        w.set_game_mode(GameMode::Invalid, false);
        w.forget_band_pass();
        w.leave_dialogue();
        assert_eq!(w.game_mode_controller().mode(), GameMode::Invalid);
        assert!(!w.band_pass_asked());
    }
}
