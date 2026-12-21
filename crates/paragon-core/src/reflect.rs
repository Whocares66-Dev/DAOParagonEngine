//! Bevy [`TypeRegistry`] registration for reflected `paragon-core` ECS components, resources, and value types.

use bevy_reflect::TypeRegistry;
use bevy_state::state::State;
use paragon_camera::camera_rig::{CameraRig, CollisionMode};
use paragon_camera::controller::CameraController;
use paragon_math::math::{Quat, Vec2, Vec3};
use paragon_types::{CutsceneLight, GameMode};

use crate::app::time_scale::AnimationPause;
use crate::game::abilities::cooldowns::{CooldownEntry, Cooldowns, Standing};
use crate::game::abilities::held::Abilities;
use crate::game::combat::CreatureData;
use crate::game::combat::combat_data::{CombatData, CombatState};
use crate::game::commands::CommandData;
use crate::game::commands::queue::Orders;
use crate::game::data_arrays::{DataArrays, Lists};
use crate::game::effects::{EffectData, EffectList};
use crate::game::items::ItemData;
use crate::game::items::list_item_location::Holdings;
use crate::game::party::PartyData;
use crate::game::party::membership::Membership;
use crate::game::party::selection::Selection;
use crate::modding::EffectClockControl;
use crate::world::creature::records::{Concealment, Identity, Profile};
use crate::world::objects::placeable::{Key, Placeable};
use crate::world::objects::trigger::{Trigger, TriggerOutline};
use crate::world::objects::waypoint::{MapNote, Waypoint};
use crate::world::state::activity::Activity;
use crate::world::state::effects_holder::Effects;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Dialog, Lifecycle, Object, ObjectType, Placement, TlkString};
use crate::world::state::timer::WorldClock;
use crate::world::{ActiveHero, ActiveModule, ActiveParty};

/// Registers all reflected `paragon-core` components, resources, and value types into `registry`.
pub fn register_types(registry: &mut TypeRegistry) {
    // Math & shared value types
    registry.register::<Vec2>();
    registry.register::<Vec3>();
    registry.register::<Quat>();
    registry.register::<CutsceneLight>();
    registry.register::<GameMode>();
    registry.register::<State<GameMode>>();
    registry.register::<CollisionMode>();
    registry.register::<CameraRig>();
    registry.register::<CameraController>();

    // Core ECS components
    registry.register::<ObjectType>();
    registry.register::<TlkString>();
    registry.register::<Placement>();
    registry.register::<Lifecycle>();
    registry.register::<Dialog>();
    registry.register::<Object>();
    registry.register::<Place>();
    registry.register::<Activity>();
    registry.register::<ModelState>();
    registry.register::<Profile>();
    registry.register::<Identity>();
    registry.register::<Concealment>();
    registry.register::<CombatState>();
    registry.register::<CombatData>();
    registry.register::<CreatureData>();
    registry.register::<CommandData>();
    registry.register::<Orders>();
    registry.register::<Lists>();
    registry.register::<DataArrays>();
    registry.register::<EffectData>();
    registry.register::<EffectList>();
    registry.register::<Effects>();
    registry.register::<Standing>();
    registry.register::<CooldownEntry>();
    registry.register::<Cooldowns>();
    registry.register::<Abilities>();
    registry.register::<Holdings>();
    registry.register::<ItemData>();
    registry.register::<Key>();
    registry.register::<Placeable>();
    registry.register::<Trigger>();
    registry.register::<TriggerOutline>();
    registry.register::<MapNote>();
    registry.register::<Waypoint>();

    // Core ECS resources
    registry.register::<AnimationPause>();
    registry.register::<WorldClock>();
    registry.register::<ActiveModule>();
    registry.register::<ActiveHero>();
    registry.register::<ActiveParty>();
    registry.register::<Membership>();
    registry.register::<Selection>();
    registry.register::<PartyData>();
    registry.register::<EffectClockControl>();
}
