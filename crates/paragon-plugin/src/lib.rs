//! Write Paragon mods as ordinary Bevy systems. Import [`prelude`] for Bevy's system parameters
//! and the engine's live ECS types from [`ecs`]. Declare access with `Res`, `ResMut`, and `Query`
//! so Bevy can run systems with compatible access in parallel.
//!
//! The host calls [`prelude::ParagonWorld::install`] once to install the game state. In a mod,
//! register your systems through [`ParagonMod`] and [`AppModExt`].
//!
//! ```
//! use paragon_plugin::prelude::*;
//!
//! struct MyMod;
//! impl ParagonMod for MyMod {
//!     fn metadata(&self) -> ModMetadata {
//!         ModMetadata { id: "my_mod".into(), version: "1.0.0".into(), ..Default::default() }
//!     }
//!     fn register(&self, app: &mut App) {
//!         app.add_systems(Update, inspect_hero.in_set(ModStage::PostWorldTick));
//!     }
//! }
//! fn inspect_hero(
//!     clock: Res<WorldClock>,
//!     hero: Res<ActiveHero>,
//!     objects: Res<Objects>,
//!     creatures: Query<(&Object, &Place), With<CreatureData>>,
//! ) {
//!     if let Some(entity) = objects.entity(hero.0) {
//!         let (hero, place) = creatures.get(entity).unwrap();
//!         assert_eq!(hero.tag, "player");
//!         println!("{} at {:?} (game time {})", hero.tag, place.position, clock.now);
//!     }
//! }
//! let mut app = App::new();
//! ParagonWorld::install(app.world_mut());
//! app.register_paragon_mod(&MyMod)?;
//! app.update();
//! # Ok::<(), ModError>(())
//! ```
//!
//! Use [`ecs::ParagonObjects`] to combine the object table and base-object query. Add other
//! parameters, such as `Res<WorldClock>` or `Query<&Place>`, when the system needs them.
//! For NSS script execution and other operations that require the rules world, use
//! [`prelude::ParagonWorld::from_ecs_mut`] in an exclusive system to call APIs such as
//! [`prelude::ParagonWorld::deliver_now`].
//!
//! Submit mutually dependent mods together through [`AppModExt::register_paragon_mods`].
//! Registration validates the entire batch before any callback, then runs callbacks in dependency
//! order with lexicographic ID order breaking ties. Dependencies name exact, case-sensitive IDs.
//! Versions are descriptive metadata.
//!
//! [`ModStage`] orders systems in [`bevy_app::Update`]. The host places its tick in
//! [`ModStage::WorldTick`] so mods can run before or after it. Gate save systems with host-owned
//! `run_if` conditions. Use explicit system ordering when systems within a set depend on each other.
//!
//! This in-process Rust SDK uses the engine's dependency versions. Enable the `native` feature to
//! use native PhysX/FFmpeg assets.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use bevy_app::{App, Plugin, Update};
use bevy_ecs::prelude::{IntoScheduleConfigs, Resource, SystemSet};

pub use {
    bevy_app, bevy_asset, bevy_camera, bevy_color, bevy_ecs, bevy_image, bevy_input, bevy_log, bevy_state, bevy_text,
    bevy_time, bevy_ui, bevy_window, paragon_anim, paragon_assets, paragon_audio, paragon_camera, paragon_core,
    paragon_gui, paragon_input, paragon_math, paragon_pathfinding, paragon_physics, paragon_rendering, paragon_types,
    paragon_video, serde, serde_json,
};

pub mod actions;
pub mod camera;
pub mod combat;
pub mod ecs;
pub mod gui;
pub mod hooks;
pub mod manifest;
pub mod options;
pub mod ui;
pub mod world_draw;

/// Common SDK, Bevy and shared Paragon vocabulary. Engine crates retain their original names.
/// Includes the standalone world resources installed by [`crate::prelude::ParagonWorld::install`].
pub mod prelude {
    pub use crate::actions::{ModAction, ModActions};
    pub use crate::camera::{CameraFocusTarget, FreeCameraPose, ModCameraDirector};
    pub use crate::combat::{
        AbilityInfo, AttackApproach, CreatureSheetFacts, CreatureSnapshot, ModTables, ability_info,
        ability_info_with_data, attack_approach, controlled_id, creature_name, creature_property, creatures_in_area,
        distance_between, hero_id, is_hostile, is_mage, party_members, party_pool_members, perceives,
        perceives_hostiles, read_creature_sheet, snapshot_creature,
    };
    pub use crate::ecs::{self, *};
    pub use crate::gui::{
        GuiTaken, Install, ModChildMovieLoad, ModMovieInvoke, ModMovieSpec, ModScaleform, ModSoundRequest,
        PointerOverGui, PortraitNames, RegisteredPortraits, ScaleformReply, ScaleformScaleMode, ScaleformValue,
        SharedTree, UiFontScale, UiScale,
    };
    pub use crate::hooks::{
        AreaChanged, CombatStateChanged, CommandDecision, CommandEnded, CommandGate, CommandSource, CooldownStarted,
        CreatureDied, DamageDealt, DialogueLine, EffectApplied, EffectClockControl, EffectRemoved, GameLoaded,
        ModCoreEvents, ModHooks, ModHudOverrides, ModKeyActionFired, ModPauseGate, ModSaveLifecycle, ModSpeedOverride,
        PauseKeyPressed, ScriptCallDecision, ScriptCommandInterceptor, SpellCast, on_save_capture, on_save_restore,
    };
    pub use crate::manifest::{
        DiscoveredMod, MOD_MANIFEST_FILENAME, ManifestDiscovery, ManifestError, ModManifest, discover_mod_manifests,
        discover_mod_manifests_with_errors, sort_discovered_mods,
    };
    pub use crate::options::{
        KeyChord, ModCoSave, ModOptionEntry, ModOptionSection, ModOptionValue, ModOptionsColumn, ModOptionsRegistry,
        ModOptionsTab,
    };
    pub use crate::ui::{BlocksWorldPointer, ModInteractive, ModUiState};
    pub use crate::world_draw::{GroundDecalKind, ModWorldDraw, WorldOverlay};
    pub use crate::{
        AppModExt, ModError, ModMetadata, ModRegistry, ModStage, ParagonMod, ParagonModHostPlugin, bevy_ecs,
        paragon_anim, paragon_assets, paragon_audio, paragon_camera, paragon_core, paragon_gui, paragon_input,
        paragon_math, paragon_pathfinding, paragon_physics, paragon_rendering, paragon_types, paragon_video, serde,
        serde_json,
    };
    pub use bevy_log::{debug, error, info, trace, warn};
    /// Ergonomic shorthand for `Default::default()`, matching `bevy::prelude::default`.
    #[inline]
    pub fn default<T: Default>() -> T {
        Default::default()
    }
    pub use bevy_app::prelude::*;
    pub use bevy_asset::{Assets, Handle};
    pub use bevy_camera::visibility::Visibility;
    pub use bevy_color::{Color, Srgba};
    pub use bevy_ecs::prelude::*;
    pub use bevy_ecs::system::SystemParam;
    pub use bevy_image::Image;
    pub use bevy_input::ButtonInput;
    pub use bevy_input::keyboard::KeyCode;
    pub use bevy_input::mouse::{AccumulatedMouseMotion, MouseButton, MouseMotion, MouseScrollUnit, MouseWheel};
    pub use bevy_state::prelude::*;
    pub use bevy_text::{Font, TextColor, TextFont, TextLayout};
    pub use bevy_time::{Real, Time};
    pub use bevy_ui::GlobalZIndex;
    pub use bevy_ui::prelude::*;
    pub use bevy_ui::widget::{ImageNode, NodeImageMode};
    pub use paragon_core::world::World as ParagonWorld;
    pub use paragon_math::math::vec4::Vec4;
    pub use paragon_math::math::{Mat4, Quat, Vec2, Vec3};
    pub use paragon_types::{ExploreOrCombat, GameMode, ModeSlots};
}

/// A mod's identity and required mod IDs. IDs must remain stable across releases.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModMetadata {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub dependencies: Vec<String>,
}

/// Dependency validation failed before the batch changed the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModError {
    DuplicateId {
        id: String,
    },
    MissingDependency {
        mod_id: String,
        dependency: String,
    },
    /// All unresolved IDs, sorted; may include mods transitively blocked by a cycle.
    DependencyCycle {
        ids: Vec<String>,
    },
}

impl fmt::Display for ModError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateId { id } => write!(f, "mod ID {id:?} is already registered or repeated"),
            Self::MissingDependency { mod_id, dependency } => {
                write!(f, "mod {mod_id:?} requires missing mod {dependency:?}")
            }
            Self::DependencyCycle { ids } => write!(f, "mod dependency cycle blocks: {}", ids.join(", ")),
        }
    }
}

impl std::error::Error for ModError {}

/// Successfully registered metadata in actual callback order, dependencies before dependents.
///
/// Later batches append to this order; previously registered mods are never registered again.
/// Mutation is restricted to [`AppModExt`] to keep validation and callback order consistent.
#[derive(Resource, Debug, Default)]
pub struct ModRegistry {
    mods: Vec<ModMetadata>,
}

impl ModRegistry {
    pub fn mods(&self) -> &[ModMetadata] {
        &self.mods
    }

    pub fn get(&self, id: &str) -> Option<&ModMetadata> {
        self.mods.iter().find(|metadata| metadata.id == id)
    }

    /// Registers or replaces metadata for a dynamically loaded external mod (such as a WASM or asset-only mod).
    pub fn register_external(&mut self, metadata: ModMetadata) {
        if let Some(existing) = self.mods.iter_mut().find(|m| m.id == metadata.id) {
            *existing = metadata;
        } else {
            self.mods.push(metadata);
        }
    }

    /// Removes metadata for a dynamically unloaded mod.
    pub fn unregister(&mut self, id: &str) {
        self.mods.retain(|m| m.id != id);
    }

    fn resolve(&self, batch: &[ModMetadata]) -> Result<Vec<usize>, ModError> {
        resolve_order(
            self.mods.iter().map(|metadata| metadata.id.as_str()),
            batch,
            |metadata| OrderNode {
                id: &metadata.id,
                dependencies: &metadata.dependencies,
                load_after: &[],
            },
        )
    }
}

pub(crate) struct OrderNode<'a> {
    pub id: &'a str,
    pub dependencies: &'a [String],
    pub load_after: &'a [String],
}

/// Topologically orders `items` by hard `dependencies` and optional soft `load_after` hints (lexicographic tie-break).
pub(crate) fn resolve_order<'a, T>(
    already_loaded: impl IntoIterator<Item = &'a str>,
    items: &'a [T],
    node_of: impl Fn(&'a T) -> OrderNode<'a>,
) -> Result<Vec<usize>, ModError> {
    let mut loaded: BTreeSet<&'a str> = already_loaded.into_iter().collect();
    let mut pending = BTreeMap::new();
    for (index, item) in items.iter().enumerate() {
        let id = node_of(item).id;
        if loaded.contains(id) || pending.insert(id, index).is_some() {
            return Err(ModError::DuplicateId { id: id.to_owned() });
        }
    }
    for (&id, &index) in &pending {
        for dependency in node_of(&items[index]).dependencies {
            if !loaded.contains(dependency.as_str()) && !pending.contains_key(dependency.as_str()) {
                return Err(ModError::MissingDependency {
                    mod_id: id.to_owned(),
                    dependency: dependency.clone(),
                });
            }
        }
    }
    let mut order = Vec::with_capacity(items.len());
    while !pending.is_empty() {
        let next = pending
            .iter()
            .find(|&(_, &index)| {
                let node = node_of(&items[index]);
                let deps_ok = node.dependencies.iter().all(|d| loaded.contains(d.as_str()));
                let after_ok = node.load_after.iter().all(|d| !pending.contains_key(d.as_str()));
                deps_ok && after_ok
            })
            .map(|(&id, &index)| (id, index));
        let Some((id, index)) = next else {
            return Err(ModError::DependencyCycle {
                ids: pending.keys().map(|id| (*id).to_owned()).collect(),
            });
        };
        pending.remove(id);
        loaded.insert(id);
        order.push(index);
    }
    Ok(order)
}

/// Ordered extension points in `Update` covering every phase of Paragon's frame loop; save systems must use
/// host-provided run conditions.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModStage {
    PreInput,
    InputDispatch,
    PreWorldTick,
    WorldTick,
    PostWorldTick,
    ModeUpdate,
    FrameStep,
    InterfaceUpdate,
    OnSaveCapture,
    OnSaveRestore,
}

/// Installs the registry and stage ordering without changing the host's game state.
#[derive(Clone, Copy, Debug, Default)]
pub struct ParagonModHostPlugin;

impl Plugin for ParagonModHostPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ModRegistry>()
            .init_resource::<hooks::ModPauseGate>()
            .init_resource::<hooks::ModSpeedOverride>()
            .init_resource::<hooks::ModHudOverrides>()
            .init_resource::<hooks::ModSaveLifecycle>()
            .init_resource::<actions::ModActions>()
            .init_resource::<gui::ModScaleform>()
            .insert_resource(gui::UiScale::from_env())
            .init_resource::<gui::UiFontScale>()
            .init_resource::<ui::ModUiState>()
            .init_resource::<camera::ModCameraDirector>()
            .init_resource::<world_draw::ModWorldDraw>()
            .init_resource::<options::ModOptionsRegistry>()
            .init_resource::<options::ModCoSave>()
            .init_resource::<combat::ModTables>()
            .add_message::<hooks::CommandEnded>()
            .add_message::<hooks::CooldownStarted>()
            .add_message::<hooks::GameLoaded>()
            .add_message::<hooks::PauseKeyPressed>()
            .add_message::<hooks::ModKeyActionFired>()
            .add_message::<hooks::DamageDealt>()
            .add_message::<hooks::SpellCast>()
            .add_message::<hooks::EffectApplied>()
            .add_message::<hooks::EffectRemoved>()
            .add_message::<hooks::CreatureDied>()
            .add_message::<hooks::AreaChanged>()
            .add_message::<hooks::DialogueLine>()
            .add_message::<hooks::CombatStateChanged>()
            .configure_sets(
                Update,
                (
                    ModStage::PreInput,
                    ModStage::InputDispatch,
                    ModStage::PreWorldTick,
                    ModStage::WorldTick,
                    ModStage::PostWorldTick,
                    ModStage::ModeUpdate,
                    ModStage::FrameStep,
                    ModStage::InterfaceUpdate,
                    ModStage::OnSaveCapture,
                    ModStage::OnSaveRestore,
                )
                    .chain(),
            );
    }
}

/// An in-process mod. `register` may add ordinary Bevy plugins and app configuration.
///
/// The callback is infallible; dependency errors are returned before any callback runs. Panics and
/// arbitrary app changes made by callbacks cannot be rolled back. Keep registry ownership with the
/// SDK and avoid recursively registering mods from callbacks; submit dependencies in the same batch.
pub trait ParagonMod {
    fn metadata(&self) -> ModMetadata;
    fn register(&self, app: &mut App);
}

/// Dependency-checked mod registration for a standard Bevy app.
pub trait AppModExt {
    /// Registers one mod whose dependencies have already been registered.
    fn register_paragon_mod(&mut self, mod_: &dyn ParagonMod) -> Result<&mut Self, ModError>;

    /// Registers a heterogeneous batch in dependency order, installing the host plugin if needed.
    /// On validation failure, the app and its registry are unchanged. Metadata is read once per mod.
    fn register_paragon_mods(&mut self, mods: &[&dyn ParagonMod]) -> Result<&mut Self, ModError>;
}

impl AppModExt for App {
    fn register_paragon_mod(&mut self, mod_: &dyn ParagonMod) -> Result<&mut Self, ModError> {
        self.register_paragon_mods(&[mod_])
    }

    fn register_paragon_mods(&mut self, mods: &[&dyn ParagonMod]) -> Result<&mut Self, ModError> {
        let metadata: Vec<_> = mods.iter().map(|mod_| mod_.metadata()).collect();
        let order = self
            .world()
            .get_resource::<ModRegistry>()
            .unwrap_or(&ModRegistry::default())
            .resolve(&metadata)?;
        if !self.is_plugin_added::<ParagonModHostPlugin>() {
            self.add_plugins(ParagonModHostPlugin);
        }
        for index in order {
            mods[index].register(self);
            self.world_mut()
                .resource_mut::<ModRegistry>()
                .mods
                .push(metadata[index].clone());
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests;
