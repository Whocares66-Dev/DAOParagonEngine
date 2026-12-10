//! The world as the scripts see it (dev/plan.md, workstream 4): the game's objects by id, each
//! with its type, tag, template, place, active state, script and local variables. Paragon builds
//! it from what it loads (the module, its areas and what they place) in a Bevy world, each object
//! an entity; the script functions read and change it.

use crate::math::Vec3;
use crate::random::Randoms;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::object::ObjectType;
use crate::world::state::object_table::Objects;
use crate::world::state::timer::WorldClock;
use bevy_ecs::component::ComponentId;
use resources::*;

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
pub mod resources;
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
/// includes the active module, hero and party IDs, its clock ([`WorldClock`]), and other resources reached through
/// accessors such as [`World::interface`] and [`World::game_mode_controller`].
#[repr(transparent)]
pub struct World(bevy_ecs::world::World);

/// The active module's object ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::resource::Resource)]
pub struct ActiveModule(pub u32);

impl Default for ActiveModule {
    fn default() -> Self {
        Self(OBJECT_INVALID)
    }
}

/// The hero's object ID (the player's creature, tag "player").
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::resource::Resource)]
pub struct ActiveHero(pub u32);

impl Default for ActiveHero {
    fn default() -> Self {
        Self(OBJECT_INVALID)
    }
}

/// The active party's object ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::resource::Resource)]
pub struct ActiveParty(pub u32);

impl Default for ActiveParty {
    fn default() -> Self {
        Self(OBJECT_INVALID)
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
            .field("module", &self.module())
            .field("hero", &self.hero())
            .field("party", &self.party())
            .field("areas", self.ecs().resource::<AreaObjects>())
            .field("event_queue", self.ecs().resource::<EventQueue>())
            .field("command_sequence", self.ecs().resource::<CommandSequence>())
            .field("dialog_deactivated", self.ecs().resource::<DialogDeactivated>())
            .field("visible_order", self.ecs().resource::<VisibleOrder>())
            .field("event_listeners", self.ecs().resource::<EventListeners>())
            .field("plot_depth", self.ecs().resource::<PlotDepth>())
            .field("property_definitions", self.ecs().resource::<PropertyDefinitions>())
            .field("party_properties", self.ecs().resource::<PartyProperties>())
            .field("released_walkers", self.ecs().resource::<ReleasedWalkers>())
            .field("owed_updates", self.ecs().resource::<OwedUpdates>())
            .field("bark_clears", self.ecs().resource::<BarkClears>())
            .field("creature_pools", self.ecs().resource::<CreaturePools>())
            .field("area_list_index", self.ecs().resource::<AreaListIndex>())
            .field("module_packages", self.ecs().resource::<ModulePackages>())
            .field("inventory_flags", self.ecs().resource::<InventoryFlags>())
            .field("script_delivery", self.ecs().resource::<ScriptDelivery>())
            .field("notes", self.ecs().resource::<WorldNotes>())
            .field("game_load", self.ecs().resource::<PendingGameLoad>())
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
            .field("clip_events", self.ecs().resource::<ClipEvents>())
            .field("sync_requests", &self.ecs().resource::<SyncRequests>().0)
            .field("combat_body", &self.ecs().resource::<CombatBody>().0)
            .finish()
    }
}

struct Concern {
    component_id: fn(&bevy_ecs::world::World) -> Option<ComponentId>,
    install_or_move: fn(&mut bevy_ecs::world::World, Option<&mut World>),
    replace_on_unload: bool,
}

impl Concern {
    const fn new<R>(replace_on_unload: bool) -> Self
    where
        R: bevy_ecs::resource::Resource<Mutability = bevy_ecs::component::Mutable> + Default,
    {
        Self {
            component_id: bevy_ecs::world::World::component_id::<R>,
            install_or_move: install_or_move::<R>,
            replace_on_unload,
        }
    }
}

/// Install a resource's default or transfer its value from the prepared world.
fn install_or_move<R>(ecs: &mut bevy_ecs::world::World, made: Option<&mut World>)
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

/// Resources that [`World::install`] initializes and [`World::move_into`] transfers.
const CONCERNS: &[Concern] = &[
    Concern::new::<crate::gui::Interface>(false),
    Concern::new::<crate::world::worldmap::WorldMap>(false),
    Concern::new::<crate::game_modes::game_mode_controller::GameModeController>(false),
    Concern::new::<crate::input::InputState>(false),
    Concern::new::<crate::rendering::frame_effects::FrameEffects>(false),
    Concern::new::<crate::save::marks::SaveMarks>(false),
    Concern::new::<crate::world::area_list::ModuleLists>(false),
    Concern::new::<crate::ai::ai_slice::SliceState>(false),
    Concern::new::<crate::game::combat::attack::swing_row::CombatAnimPicker>(false),
    Concern::new::<crate::game::combat::attack::combat_anim_table::DeathblowAnimTable>(false),
    Concern::new::<crate::game::chanters::ChanterBoardKept>(false),
    Concern::new::<crate::world::plots::Plots>(false),
    Concern::new::<crate::game::party::PartyData>(false),
    Concern::new::<crate::conversation::state::ConversationState>(false),
    Concern::new::<crate::world::state::death_effect::Deaths>(false),
    Concern::new::<crate::game::combat::perception::Tracking>(false),
    Concern::new::<crate::ai::pathfinding::area_grids::AreaGrids>(false),
    Concern::new::<crate::world::creature::group_hostility::GroupHostility>(false),
    Concern::new::<crate::game_modes::game_mode_loading::GameModeLoading>(false),
    Concern::new::<crate::game_modes::enter_leave::ModeStates>(false),
    Concern::new::<crate::world::area::creature_tree::SceneCreatures>(false),
    Concern::new::<crate::world::module::TagIndex>(false),
    Concern::new::<crate::game::effects::Running>(false),
    Concern::new::<Randoms>(false),
    Concern::new::<crate::game::performing::LayoutOrigin>(false),
    Concern::new::<crate::game_modes::game_mode_controller::CutscenesAsked>(false),
    Concern::new::<crate::modding::ModHooks>(false),
    Concern::new::<crate::modding::ModCoreEvents>(false),
    Concern::new::<crate::modding::EffectClockControl>(false),
    // These resources are transferred together when a module is unloaded.
    Concern::new::<ActiveModule>(true),
    Concern::new::<ActiveHero>(true),
    Concern::new::<ActiveParty>(true),
    Concern::new::<AreaObjects>(true),
    Concern::new::<EventQueue>(true),
    Concern::new::<CommandSequence>(true),
    Concern::new::<DialogDeactivated>(true),
    Concern::new::<VisibleOrder>(true),
    Concern::new::<EventListeners>(true),
    Concern::new::<PlotDepth>(true),
    Concern::new::<PropertyDefinitions>(true),
    Concern::new::<PartyProperties>(true),
    Concern::new::<ReleasedWalkers>(true),
    Concern::new::<OwedUpdates>(true),
    Concern::new::<BarkClears>(true),
    Concern::new::<CreaturePools>(true),
    Concern::new::<AreaListIndex>(true),
    Concern::new::<ModulePackages>(true),
    Concern::new::<InventoryFlags>(true),
    Concern::new::<ScriptDelivery>(true),
    Concern::new::<WorldNotes>(true),
    Concern::new::<PendingGameLoad>(true),
    Concern::new::<ClipEvents>(true),
    Concern::new::<SyncRequests>(true),
    Concern::new::<CombatBody>(true),
];

impl World {
    /// The rules' world in `ecs`, which [`World::install`] has made one.
    pub fn from_ecs(ecs: &bevy_ecs::world::World) -> &Self {
        debug_assert!(
            ecs.contains_resource::<Objects>(),
            "a Bevy world the rules' world was installed in"
        );
        // SAFETY: `World` is `#[repr(transparent)]` over `bevy_ecs::world::World`, its only field, so the two have one
        // layout and a reference to one is a valid reference to the other, with the same lifetime and the same borrow.
        unsafe { &*std::ptr::from_ref(ecs).cast::<Self>() }
    }

    /// [`World::from_ecs`], to change it.
    pub fn from_ecs_mut(ecs: &mut bevy_ecs::world::World) -> &mut Self {
        debug_assert!(
            ecs.contains_resource::<Objects>(),
            "a Bevy world the rules' world was installed in"
        );
        // SAFETY: as in `from_ecs`: one layout, so the exclusive borrow of the Bevy world is the exclusive borrow of
        // this.
        unsafe { &mut *std::ptr::from_mut(ecs).cast::<Self>() }
    }

    /// The registered resources and object components through which systems access the rules' world.
    /// The frame's order check uses these IDs after initializing the schedule, which may register types of its own.
    pub fn rules_component_ids(ecs: &bevy_ecs::world::World) -> impl Iterator<Item = ComponentId> + '_ {
        let concerns = CONCERNS.iter().filter_map(|concern| (concern.component_id)(ecs));
        let other = [
            // The object table, the clock and the host's handoffs have their own lifecycles.
            ecs.component_id::<Objects>(),
            ecs.component_id::<WorldClock>(),
            ecs.component_id::<crate::app::host_orders::HostOrders>(),
            ecs.component_id::<crate::gui::panels::item_list::NewlyAcquiredShown>(),
            // The object entity's identity, state, kind parts and optional records.
            ecs.component_id::<state::script_variables::DeclaredVars>(),
            ecs.component_id::<state::object_table::ObjectId>(),
            ecs.component_id::<state::object_table::Kind>(),
            ecs.component_id::<state::object::Object>(),
            ecs.component_id::<state::effects_holder::Effects>(),
            ecs.component_id::<state::object::place::Place>(),
            ecs.component_id::<state::activity::Activity>(),
            ecs.component_id::<crate::game::commands::queue::Orders>(),
            ecs.component_id::<state::script_variables::ScriptState>(),
            ecs.component_id::<state::object::model_state::ModelState>(),
            ecs.component_id::<crate::game::items::list_item_location::Holdings>(),
            ecs.component_id::<state::standing::Standing>(),
            ecs.component_id::<crate::game::abilities::held::Abilities>(),
            ecs.component_id::<properties::set::CreatureProperties>(),
            ecs.component_id::<crate::game::cast::SubActionProgress>(),
            ecs.component_id::<crate::game::end_shared::LoadedShots>(),
            ecs.component_id::<crate::game::combat::CreatureData>(),
            ecs.component_id::<crate::game::items::ItemData>(),
            ecs.component_id::<crate::game::effects::projectiles::Projectile>(),
            ecs.component_id::<crate::game::store::Store>(),
            ecs.component_id::<crate::game::combat::aoe::AoeData>(),
            ecs.component_id::<objects::placeable::Placeable>(),
            ecs.component_id::<objects::trigger::Trigger>(),
            ecs.component_id::<objects::sound::Sound>(),
            ecs.component_id::<objects::waypoint::Waypoint>(),
            ecs.component_id::<state::movement_controller::Moving>(),
            ecs.component_id::<state::movement_controller::MovementOff>(),
            ecs.component_id::<state::movement_controller::MoveDirection>(),
            ecs.component_id::<state::movement_controller::PathTarget>(),
            ecs.component_id::<state::movement_controller::PathBlocker>(),
            ecs.component_id::<crate::game::end_shared::CommandEnds>(),
            ecs.component_id::<objects::trigger::TriggerOutline>(),
            ecs.component_id::<crate::animation::sync_align::SyncAlign>(),
            ecs.component_id::<crate::animation::idle_twitch::TwitchCountdown>(),
            ecs.component_id::<crate::animation::idle_twitch::TwitchReset>(),
            ecs.component_id::<crate::animation::looking::LookAtWrites>(),
            ecs.component_id::<crate::animation::play::Requests>(),
            ecs.component_id::<crate::rendering::model_lod_level::ModelLevel>(),
            ecs.component_id::<creature::minimap::MapIcon>(),
            ecs.component_id::<crate::game::creature_throttle::ThrottleStore>(),
            ecs.component_id::<crate::conversation::dialog_participant::Frozen>(),
            ecs.component_id::<crate::conversation::dialog_participant::SceneBound>(),
            ecs.component_id::<crate::animation::playing::PlayingRows>(),
            ecs.component_id::<crate::audio::movement_sound_state::MovementSoundState>(),
        ];
        concerns.chain(other.into_iter().flatten())
    }

    /// Makes the rules' world in `ecs`: its object table, state and clock, then its module, the party and the hero, as
    /// a new world has them.
    pub fn install(ecs: &mut bevy_ecs::world::World) -> &mut Self {
        ecs.insert_resource(Objects::default());
        ecs.insert_resource(WorldClock::default());
        for concern in CONCERNS {
            (concern.install_or_move)(ecs, None);
        }
        told::register(ecs);
        let world = Self::from_ecs_mut(ecs);
        let module = world.add(ObjectType::Module, "", "", OBJECT_INVALID, Vec3::ZERO);
        world.0.resource_mut::<ActiveModule>().0 = module;
        // The hero (the player's creature, tag "player") and the party, which exist from the
        // start; the hero is placed where the player is.
        world.create_party();
        let hero = world.create_hero();
        // The hero's making ends in its `RestoreState` (0x006A8AC0), whose `SetFollowerState(hero, 1)` joins it to the
        // empty party, which makes it the leader and the selection (`CCParty::Add` 0x006376A3). A save's load starts
        // again from an empty party (`membership::empty_for_load`).
        crate::game::party::membership::set_follower_state(world, hero, crate::game::party::membership::ACTIVE);
        world
    }

    /// This world made the rules' world of `ecs`, whole: its objects moved in under their ids (with its id pools), its
    /// state and clock put in, randoms and all, and what it told the host and the host has not taken ([`told`]), in
    /// place of the rules' world `ecs` held, whose objects are despawned with their entities; `ecs`'s own entities and
    /// resources stay. A host's start takes the campaign's world it made beside so (the exe's first module is made in
    /// place, no `UnloadModule`: [`World::unload_module`] is the change of module), and a test the world it made.
    pub fn move_into(mut self, ecs: &mut bevy_ecs::world::World) -> &mut Self {
        if !ecs.contains_resource::<Objects>() {
            ecs.insert_resource(Objects::default());
        }
        if !ecs.contains_resource::<WorldClock>() {
            ecs.insert_resource(WorldClock::default());
        }
        told::register(ecs);
        let world = Self::from_ecs_mut(ecs);
        world.replace_objects(&mut self);
        told::replace(&mut world.0, &mut self.0);
        *world.clock_mut() = std::mem::take(self.clock_mut());
        for concern in CONCERNS {
            (concern.install_or_move)(&mut world.0, Some(&mut self));
        }
        world
    }

    /// Replace the resources that transfer together on module unload.
    pub(crate) fn replace_module_concerns(&mut self, made: &mut Self) {
        for concern in CONCERNS.iter().filter(|c| c.replace_on_unload) {
            (concern.install_or_move)(&mut self.0, Some(made));
        }
    }

    /// `made`'s resource `R` in place of this world's (put in where this world has none yet), `made` left with `R`'s
    /// default. Returns the value previously held by this world.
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

    /// The active module's object ID.
    pub fn module(&self) -> u32 {
        self.0.resource::<ActiveModule>().0
    }

    /// The hero's object ID.
    pub fn hero(&self) -> u32 {
        self.0.resource::<ActiveHero>().0
    }

    /// The active party's object ID.
    pub fn party(&self) -> u32 {
        self.0.resource::<ActiveParty>().0
    }

    /// This world with its clock changed by `set` (`World::default().with_clock(|c| c.now = 5.0)`).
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
        std::mem::take(&mut self.notes_mut().0)
    }

    /// A diagnostic noted ([`crate::game::Game::note`]).
    pub(crate) fn add_note(&mut self, line: String) {
        self.notes_mut().0.push(line);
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

    #[test]
    fn every_installed_concern_has_a_rules_component_id() {
        let world = World::default();
        let ecs = world.ecs();
        let ids: std::collections::HashSet<_> = World::rules_component_ids(ecs).collect();
        for concern in CONCERNS {
            let id = (concern.component_id)(ecs).expect("installed concern");
            assert!(ids.contains(&id), "missing {:?}", ecs.components().get_info(id));
        }
    }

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

    /// These resources are installed before object creation and can be borrowed independently by Bevy systems.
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
        let mut schedule = bevy_ecs::schedule::Schedule::default();
        schedule.add_systems(borrow_concerns);
        schedule.run(&mut ecs);
        assert_eq!(ecs.resource::<Running>().last_id, 42);
    }

    fn seed_module_concerns(world: &mut World, marker: u32) {
        use crate::animation::clip_events::{ClipEvent, ClipEventKind};
        use crate::animation::sync_align::SyncRequest;
        use crate::game::combat::combat_state::BodyChange;
        use crate::scripting::delivery::{NoScripts, ScriptHost};
        use crate::scripting::events::{EventData, Queued};
        use crate::world::game::Data;

        struct Host;
        impl ScriptHost for Host {
            fn with(&self, run: &mut dyn FnMut(&mut dyn crate::scripting::events::Scripts, Option<&dyn Data>)) {
                run(&mut NoScripts, None);
            }
        }

        let queued = Queued {
            at: i64::from(marker),
            event: EventData::new(39),
            script: None,
        };
        let ecs = world.ecs_mut();
        ecs.resource_mut::<AreaObjects>().0.insert(marker, Default::default());
        ecs.resource_mut::<EventQueue>()
            .0
            .push((marker, queued.clone(), marker, Some(1)));
        ecs.resource_mut::<CommandSequence>().0 = marker as u16;
        ecs.resource_mut::<DialogDeactivated>().0.push(marker);
        ecs.resource_mut::<VisibleOrder>().0.push(marker);
        ecs.resource_mut::<EventListeners>().0.push((marker, marker, 39));
        ecs.resource_mut::<PlotDepth>().0 = marker;
        ecs.resource_mut::<PropertyDefinitions>().tables_read = true;
        let mut party = ecs.resource_mut::<PartyProperties>();
        party.rows_loaded = true;
        party.properties[0].as_mut().unwrap().set_base(marker as f32, 0.0);
        ecs.resource_mut::<ReleasedWalkers>().0.push(marker);
        ecs.resource_mut::<OwedUpdates>().0.push(crate::frame::Owed {
            id: marker,
            ms: 3.0,
            perceives: true,
        });
        ecs.resource_mut::<BarkClears>()
            .0
            .push(crate::conversation::ambient::BarkClear::of(marker, true));
        ecs.resource_mut::<CreaturePools>().due = true;
        ecs.resource_mut::<AreaListIndex>()
            .0
            .insert("area".to_owned(), marker.to_string());
        ecs.resource_mut::<ModulePackages>().0.push(marker.to_string());
        ecs.resource_mut::<InventoryFlags>().0 = marker;
        let mut delivery = ecs.resource_mut::<ScriptDelivery>();
        delivery.delivered.log.push(marker.to_string());
        delivery.raised_now.push((marker, queued));
        ecs.resource_mut::<WorldNotes>().0.push(marker.to_string());
        let mut clips = ecs.resource_mut::<ClipEvents>();
        for owner in 10_000..marker {
            clips.raise(ClipEvent {
                owner,
                kind: ClipEventKind::HideNode,
                clip: "test".into(),
                text: "hood".into(),
            });
        }
        ecs.resource_mut::<SyncRequests>()
            .0
            .push(SyncRequest::ResetRootMotion(marker));
        ecs.resource_mut::<CombatBody>()
            .0
            .push((marker, BodyChange::Trees(true)));
        world.set_script_host(std::sync::Arc::new(Host));
        world.hold_for_game_load(Vec::new(), marker);
        world.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
        assert!(world.create_pool(marker, "creature", 1));
    }

    fn assert_module_concerns(world: &World, marker: Option<u32>) {
        use crate::animation::sync_align::SyncRequest;
        use crate::game::combat::combat_state::BodyChange;

        let ecs = world.ecs();
        let seeded = marker.is_some();
        let marks = marker.as_slice();
        let strings: Vec<_> = marks.iter().map(u32::to_string).collect();
        assert_eq!(
            ecs.resource::<AreaObjects>()
                .0
                .keys()
                .filter(|&&id| (10_000..20_000).contains(&id))
                .copied()
                .collect::<Vec<_>>(),
            marks
        );
        assert_eq!(
            ecs.resource::<EventQueue>()
                .0
                .iter()
                .map(|(to, q, caller, day)| (*to, q.at, *caller, *day))
                .collect::<Vec<_>>(),
            marks
                .iter()
                .map(|&id| (id, i64::from(id), id, Some(1)))
                .collect::<Vec<_>>(),
        );
        assert_eq!(ecs.resource::<CommandSequence>().0, marker.map_or(1, |id| id as u16));
        assert_eq!(ecs.resource::<DialogDeactivated>().0, marks);
        assert_eq!(
            ecs.resource::<VisibleOrder>()
                .0
                .iter()
                .filter(|&&id| (10_000..20_000).contains(&id))
                .copied()
                .collect::<Vec<_>>(),
            marks
        );
        assert_eq!(
            ecs.resource::<EventListeners>().0,
            marks.iter().map(|&id| (id, id, 39)).collect::<Vec<_>>()
        );
        assert_eq!(ecs.resource::<PlotDepth>().0, marker.unwrap_or_default());
        assert_eq!(ecs.resource::<PropertyDefinitions>().tables_read, seeded);
        let party = ecs.resource::<PartyProperties>();
        assert_eq!(party.rows_loaded, seeded);
        assert_eq!(
            party.properties[0].as_ref().unwrap().base(),
            marker.unwrap_or_default() as f32
        );
        assert_eq!(ecs.resource::<ReleasedWalkers>().0, marks);
        assert_eq!(
            ecs.resource::<OwedUpdates>()
                .0
                .iter()
                .map(|owes| owes.id)
                .collect::<Vec<_>>(),
            marks
        );
        assert_eq!(
            ecs.resource::<BarkClears>().0,
            marks
                .iter()
                .map(|&id| crate::conversation::ambient::BarkClear::of(id, true))
                .collect::<Vec<_>>()
        );
        let pools = ecs.resource::<CreaturePools>();
        assert_eq!(pools.due, seeded);
        assert_eq!(pools.pools.len(), marks.len());
        if let Some(id) = marker {
            assert_eq!(world.pool(id, "creature").map(<[_]>::len), Some(1));
        }
        assert_eq!(ecs.resource::<AreaListIndex>().0.get("area"), strings.first());
        assert_eq!(ecs.resource::<ModulePackages>().0, strings);
        assert_eq!(ecs.resource::<InventoryFlags>().0, marker.unwrap_or_default());
        let delivery = ecs.resource::<ScriptDelivery>();
        assert_eq!(delivery.host.is_some(), seeded);
        assert_eq!(delivery.delivered.log, strings);
        assert_eq!(
            delivery
                .raised_now
                .iter()
                .filter(|(id, _)| (10_000..20_000).contains(id))
                .map(|(id, _)| *id)
                .collect::<Vec<_>>(),
            marks
        );
        assert_eq!(ecs.resource::<WorldNotes>().0, strings);
        assert_eq!(ecs.resource::<PendingGameLoad>().0.is_some(), seeded);
        assert_eq!(
            ecs.resource::<ClipEvents>().waiting(),
            marker.map_or(0, |id| (id - 10_000) as usize)
        );
        assert_eq!(
            ecs.resource::<SyncRequests>().0,
            marks
                .iter()
                .copied()
                .map(SyncRequest::ResetRootMotion)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            ecs.resource::<CombatBody>().0,
            marks
                .iter()
                .map(|&id| (id, BodyChange::Trees(true)))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn module_concerns_are_installed_moved_and_replaced_on_unload() {
        const OLD: u32 = 10_001;
        const MADE: u32 = 10_002;
        const NEXT: u32 = 10_003;

        let mut ecs = bevy_ecs::world::World::new();
        let installed = World::install(&mut ecs);
        assert_module_concerns(installed, None);
        seed_module_concerns(installed, OLD);

        let mut made = World::default();
        seed_module_concerns(&mut made, MADE);
        let world = made.move_into(&mut ecs);
        assert_module_concerns(world, Some(MADE));

        let mut next = World::default();
        seed_module_concerns(&mut next, NEXT);
        world.unload_module(next);
        assert_module_concerns(world, Some(NEXT));

        world.unload_module(World::default());
        assert_module_concerns(world, None);
    }

    #[test]
    fn a_module_moved_into_a_bare_world_registers_its_concerns() {
        const MADE: u32 = 10_001;
        let mut made = World::default();
        seed_module_concerns(&mut made, MADE);
        let mut ecs = bevy_ecs::world::World::new();
        assert_module_concerns(made.move_into(&mut ecs), Some(MADE));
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
        world.rekey(world.hero(), 1000 + marker);
        world.rekey(world.party(), 2000 + marker);
        world.rekey(world.module(), 3000 + marker);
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
        assert_eq!(world.hero(), 1000 + marker);
        assert_eq!(world.party(), 2000 + marker);
        assert_eq!(world.module(), 3000 + marker);
        assert_eq!(world.get(world.hero()).unwrap().kind, ObjectType::Creature);
        assert_eq!(world.get(world.party()).unwrap().kind, ObjectType::Party);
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
    /// mode and its arrival point.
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
        w.ecs_mut().resource_mut::<ActiveModule>().0 = OBJECT_INVALID;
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
