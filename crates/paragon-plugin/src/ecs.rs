//! Paragon's Bevy resources, object components, and system parameters.
//!
//! The host installs these resources with [`crate::prelude::ParagonWorld::install`]. Use `Res`,
//! `ResMut`, and `Query` to declare the access each system needs. Use the engine's rule APIs for
//! changes that coordinate several pieces of state, such as retagging an object.

use bevy_ecs::entity::Entity;
use bevy_ecs::system::{Query, Res, SystemParam};

// Standalone resources installed by the core world.
pub use paragon_core::{
    ai::{ai_slice::SliceState, pathfinding::area_grids::AreaGrids},
    conversation::state::ConversationState,
    game::{
        chanters::ChanterBoardKept,
        combat::{
            attack::{combat_anim_table::DeathblowAnimTable, swing_row::CombatAnimPicker},
            perception::Tracking,
        },
        effects::Running,
        party::PartyData,
        performing::LayoutOrigin,
    },
    game_modes::{
        enter_leave::ModeStates,
        game_mode_controller::{CutscenesAsked, GameModeController},
        game_mode_loading::GameModeLoading,
    },
    gui::Interface,
    input::InputState,
    modding::{CommandDecision, CommandGate, CommandSource, EffectClockControl, ModCoreEvents, ModHooks},
    random::Randoms,
    rendering::frame_effects::FrameEffects,
    save::marks::SaveMarks,
    world::{
        ActiveHero, ActiveModule, ActiveParty,
        area::creature_tree::SceneCreatures,
        area_list::ModuleLists,
        creature::group_hostility::GroupHostility,
        module::TagIndex,
        plots::Plots,
        resources::{
            AreaListIndex, AreaObjects, BarkClears, ClipEvents, CombatBody, CommandSequence, CreaturePools,
            DialogDeactivated, EventListeners, EventQueue, InventoryFlags, ModulePackages, OwedUpdates,
            PartyProperties, PendingGameLoad, PlotDepth, PropertyDefinitions, ReleasedWalkers, ScriptDelivery,
            SyncRequests, VisibleOrder, WorldNotes,
        },
        state::{death_effect::Deaths, object_table::Objects, timer::WorldClock},
        worldmap::WorldMap,
    },
};

// Common object components, including creature state, attributes, inventory, and effects.
pub use paragon_core::{
    game::{
        abilities::{cooldowns::Cooldowns, held::Abilities},
        combat::CreatureData,
        commands::queue::Orders,
        items::{ItemData, list_item_location::Holdings},
        store::Store,
    },
    world::{
        objects::{placeable::Placeable, sound::Sound, trigger::Trigger, waypoint::Waypoint},
        properties::set::CreatureProperties,
        state::{
            activity::Activity,
            effects_holder::Effects,
            object::{Object, model_state::ModelState, place::Place},
            object_table::{Kind, ObjectId},
            script_variables::ScriptState,
            standing::Standing,
        },
    },
};

// Values carried by the components above.
pub use paragon_core::{
    game::{combat::combat_data::CombatData, effects::EffectList},
    world::state::object::ObjectType,
};

/// Read-only lookup of game objects by Paragon object ID.
///
/// Borrows [`Objects`] and queries [`Object`]. It can run alongside systems with compatible
/// access, including those that write other components or resources such as [`WorldClock`].
///
/// ```
/// use paragon_plugin::prelude::*;
///
/// fn check_hero(hero: Res<ActiveHero>, objects: ParagonObjects, creatures: Query<&CreatureData>) {
///     let player = objects.get(hero.0).unwrap();
///     assert_eq!(player.tag, "player");
///     assert!(creatures.get(objects.entity(hero.0).unwrap()).is_ok());
/// }
///
/// let mut app = App::new();
/// ParagonWorld::install(app.world_mut());
/// app.add_systems(Update, check_hero);
/// app.update();
/// ```
#[derive(SystemParam)]
pub struct ParagonObjects<'w, 's> {
    index: Res<'w, Objects>,
    objects: Query<'w, 's, &'static Object>,
}

impl ParagonObjects<'_, '_> {
    /// Resolves a Paragon object ID to its Bevy entity for use with other queries.
    pub fn entity(&self, id: u32) -> Option<Entity> {
        self.index.entity(id)
    }

    /// Reads the base component of an object with this ID, if present.
    pub fn get(&self, id: u32) -> Option<&Object> {
        self.objects.get(self.entity(id)?).ok()
    }
}
