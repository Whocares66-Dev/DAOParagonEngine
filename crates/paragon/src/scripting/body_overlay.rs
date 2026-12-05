//! The body overlay (anim_base row 99, `mh_o.arms.ani` of the humanoid overlay tree: the arms held a little off the body, the
//! bust's weight on a woman in armour) played at the weight the creature's rules give it. The rules and the request list are
//! core's (`paragon_core::animation::body_overlay`: `AnimWeightRequests::SetRequest` 0x007F4D10 and `Apply` 0x007F4A50,
//! `SetBodyOverlayWeightSlot0` 0x006A6D90, `...Slot1` 0x006A6F60); this is the app's side of them.
//!
//! - **Who asks**: `CCCreature::BuildModel` (0x006BDC70: slot 0 at blend 0.05, 0x00B0F26C; slot 1, whose blend is ignored for
//!   -1), `ApplyWieldModelTrees` (0x006B78D0: slot 0, 0.05) and `SetCombatTrees` (0x006A7F30: both, 3.0). Here the two slots are
//!   worked out each frame from the creature as it is, and asked when what they come to changes (a chest item put on or taken
//!   off, a gender or appearance made over): at 0.05 (slot 1 at -1, the animation's own). A change of the combat trees
//!   (`SetCombatTrees`, which puts the movement controller in the combat speed both slots give 0 under) asks again at 3.0
//!   (core's `COMBAT_TREES_BLEND`), so the overlay fades
//!   out as combat begins and back as it ends.
//! - **What the rules read**: the appearance's row is 3 (human, the `+0x58` of the appearance record), the gender (1 male, 2
//!   female), the chest slot's (4) item's base item (`+0x464`), the base item's `WieldModelOverlay` (bitm_base, table 6, column
//!   0x543CC507) and the global floats of table 105, rows 0x13 (default 0.1) and 0x14 (default 0.2), column 0x3FC13DE1.
//! - **The clip**: the node `AnimWeightRequests`' constructor gives the animation, id 99 (0x007F4CE0, called with 0x63 at
//!   0x00A60CE5), an override clip, so it goes on at its weight as the flinch and the equip overlays do (`set_override`). The
//!   exe adds it at the first apply; here it is made when the weight first rises above 0 (a clip of weight 0 changes nothing).
//!
//! An equip of an item with EquippableSlots bit 0x10 asks slot 0 again at 0.05 whether or not the weights changed
//! (`ApplyWieldModelTrees` 0x006B78D0, core's `wield_overlay_ask`); the rest of the asks are the per-frame change's.
//!
//! Unread (#169): the weight of a clip just added, rising from 0 over its blend (the add's weight argument). Not wired: `Actor::Bind`
//! (0x007E3CD6) setting slot 1 to global 0x17 for a race 1000 actor in a cutscene (slot 1's request here is the creature's).

use super::install_data::InstallData;
use super::objects::Draws;
use super::performer::{Performer, clips::load_row};
use super::rules;
use crate::creature::clipset::ClipSet;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::prelude::*;
use paragon_core::animation::body_overlay::weights;
use paragon_core::animation::body_overlay::{ChestItem, OverlayAsks, Step};
use paragon_core::world::state::object_table::ObjectId;
use paragon_data::tables::Tables;

/// anim_base row 99, the overlay.
pub const ROW: i32 = 99;
/// bitm_base, table 6; its `WieldModelOverlay` column.
const BITM_BASE: i32 = 6;
const WIELD_MODEL_OVERLAY: u32 = 0x543C_C507;
/// The global table's column and rows (`GetGlobalFloat(row, 0x3FC13DE1, default)`).
const GLOBAL_COLUMN: i32 = 0x3FC1_3DE1;
const GLOBAL_SLOT0: i32 = 0x13;
const GLOBAL_SLOT1: i32 = 0x14;
const CHEST: i32 = 4;

/// A creature's overlay: what its asks leave (core's `OverlayAsks`: the request list and the weight on its way) and the
/// clip's node once it is made.
#[derive(Component, Default)]
pub struct BodyOverlay {
    asks: OverlayAsks,
    node: Option<AnimationNodeIndex>,
}

impl BodyOverlay {
    /// The clip is made at `node` (or could not be): the exe stores the result of its adding (+0x18).
    fn clip_made(&mut self, node: Option<AnimationNodeIndex>, blend: f32) {
        self.asks.clip_made(node.is_some(), blend);
        self.node = node;
    }
}

/// Gives each creature its overlay.
pub(super) fn attach(mut commands: Commands, creatures: Query<Entity, (With<Performer>, Without<BodyOverlay>)>) {
    for entity in &creatures {
        commands.entity(entity).insert(BodyOverlay::default());
    }
}

/// What the overlay's making reads and writes of the app ([`overlay`]).
#[derive(SystemParam)]
pub(super) struct OverlayBodies<'w, 's> {
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    clip_assets: crate::audio::creature_sound::NamedClips<'w>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut BodyOverlay,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static AnimationGraphHandle,
            &'static crate::world::level::ClipRest,
            &'static crate::world::level::ClipTree,
        ),
        With<ClipSet>,
    >,
    ids: Query<'w, 's, &'static ObjectId>,
}

/// Works out each creature's slots, asks when they change, and makes the overlay clip; [`step_weight`] weighs it. Exclusive:
/// the asks the equips left are taken from the rules (each creature's flag cleared where it is set), and each creature's
/// look read, before the bodies are written; the rules read nothing of the bodies.
pub(super) fn overlay(world: &mut World, bodies: &mut SystemState<OverlayBodies>) {
    if !rules::has_rules(world) {
        return;
    }
    let Some(install) = world
        .get_resource::<crate::world::level::Install>()
        .map(|i| i.0.clone())
    else {
        return;
    };
    let data = InstallData::new(&install, None);
    let (global_13, global_14) = (
        paragon_core::global_float(Some(&data), GLOBAL_SLOT0, GLOBAL_COLUMN, 0.1),
        paragon_core::global_float(Some(&data), GLOBAL_SLOT1, GLOBAL_COLUMN, 0.2),
    );
    let drawn: Vec<(Entity, u32)> = match bodies.get_mut(world) {
        Ok(b) => b
            .creatures
            .iter()
            .filter_map(|(entity, draws, ..)| Some((entity, b.ids.get(draws.0).ok()?.0)))
            .collect(),
        Err(_) => return,
    };
    let mut looks = Vec::with_capacity(drawn.len());
    for &(entity, id) in &drawn {
        // The ask `ApplyWieldModelTrees` made at an equip, taken (the world is only written where there is one).
        let wield = rules::rules(world).creature(id).is_some_and(|o| o.wield_overlay_ask);
        if wield && let Some(c) = rules::rules_mut(world).creature_mut(id) {
            c.wield_overlay_ask = false;
        }
        let w = rules::rules(world);
        let Some(o) = w.get(id) else { continue };
        let chest = w
            .holdings(id)
            .and_then(|h| h.equipped.get(&CHEST))
            .and_then(|i| w.get(*i))
            .and_then(|i| i.item.as_ref())
            .map(|item| {
                let named = install
                    .worksheet_cell_hashed(BITM_BASE, item.base_item, WIELD_MODEL_OVERLAY)
                    .ok()
                    .and_then(|c| c.text().map(|t| !t.is_empty()))
                    .unwrap_or(false);
                ChestItem {
                    base_item: item.base_item as u16,
                    has_overlay_tree: named,
                }
            });
        let gender = paragon_core::world::creature::appearance::gender(o);
        let appearance = w.model_state(id).map_or(0, |m| m.appearance);
        looks.push((entity, wield, appearance, gender, chest));
    }
    let Ok(OverlayBodies {
        mut graphs,
        mut clip_assets,
        mut creatures,
        ..
    }) = bodies.get_mut(world)
    else {
        return;
    };
    for (entity, wield, appearance, gender, chest) in looks {
        let Ok((_, _, mut overlay, mut performer, mut player, graph, rest, tree)) = creatures.get_mut(entity) else {
            continue;
        };
        // `SetCombatTrees` sets the combat speed both slots give 0 under, asking them again (0x006A7F97, 0x006A6D90).
        let combat = performer.clips.combat_trees();
        let (slot0, slot1) = weights(appearance, gender, chest, combat, global_13, global_14);
        let step = overlay.asks.ask(slot0, slot1, combat, wield);
        if let Step::Make { blend, .. } = step {
            let made = load_row(
                &install,
                &mut graphs,
                &mut clip_assets,
                graph,
                rest,
                tree,
                &mut performer,
                ROW,
            );
            overlay.clip_made(made.map(|(node, _)| node), blend);
            if let Some((node, _)) = made {
                player.play(node).repeat().set_weight(0.0);
            }
        }
    }
}

/// `ModelAnimationTree::UpdateWeights` (0x00814340) of the overlay's entry: its tween stepped every frame by the creature's
/// frame delta, the animation clock's game step (none while the game is paused, slowed with the time scale; movement/walk.rs
/// `step_move_weights` says why a world creature's is that), with the animation's update, and the clip weighed at what it
/// comes to.
pub(super) fn step_weight(
    step: Res<Time<crate::frame::Animation>>,
    mut creatures: Query<(&mut BodyOverlay, &mut ClipSet)>,
) {
    let dt = step.delta_secs();
    for (mut overlay, mut set) in &mut creatures {
        if let Some(node) = overlay.node {
            let weight = overlay.asks.step(dt);
            set.set_override(node, weight);
        }
    }
}
