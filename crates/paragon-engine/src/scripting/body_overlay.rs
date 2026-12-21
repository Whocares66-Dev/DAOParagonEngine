//! The body overlay (anim_base row 99, `mh_o.arms.ani` of the humanoid overlay tree: the arms held a little off the
//! body, the bust's weight on a woman in armour) played at the weight the creature's rules give it. The rules and the
//! request list are core's (`paragon_core::animation::body_overlay`: `AnimWeightRequests::SetRequest` 0x007F4D10 and
//! `Apply` 0x007F4A50, `SetBodyOverlayWeightSlot0` 0x006A6D90, `...Slot1` 0x006A6F60); this is the app's side of them.
//!
//! - **Who asks**: `CCCreature::BuildModel` (0x006BDC70: slot 0 at blend 0.05, 0x00B0F26C; slot 1, whose blend is
//!   ignored for -1), `ApplyWieldModelTrees` (0x006B78D0: slot 0, 0.05) and `SetCombatTrees` (0x006A7F30: both, 3.0).
//!   Here the two slots are worked out each frame from the creature as it is, and asked when what they come to changes
//!   (a chest item put on or taken off, a gender or appearance made over): slot 0 at 0.05, then slot 1 at -1, which
//!   sets the weight at once (`ModelAnimationTree::SetWeight` 0x00813740). A change of the combat trees
//!   (`SetCombatTrees`, which puts the movement controller in the combat speed both slots give 0 under) asks slot 0
//!   at 3.0 (core's `COMBAT_TREES_BLEND`) and slot 1 at -1, so the overlay is gone as combat begins and back as it
//!   ends.
//! - **What the rules read**: the appearance's row is 3 (human, the `+0x58` of the appearance record), the gender (1
//!   male, 2 female), the chest slot's (4) item's base item (`+0x464`), the base item's `WieldModelOverlay` (bitm_base,
//!   table 6, column 0x543CC507) and the global floats of table 105, rows 0x13 (default 0.1) and 0x14 (default 0.2),
//!   column 0x3FC13DE1.
//! - **The clip**: the node `AnimWeightRequests`' constructor gives the animation, id 99 (0x007F4CE0, called with 0x63
//!   at 0x00A60CE5), an override clip, so it goes on at its weight as the flinch and the equip overlays do
//!   (`apply_override`). It is made at the first apply, whatever its weight (`Apply` 0x007F4A50).
//!
//! An equip of an item with EquippableSlots bit 0x10 asks slot 0 again at 0.05 whether or not the weights changed
//! (`ApplyWieldModelTrees` 0x006B78D0, core's `wield_overlay_ask`); `Actor::Bind` (0x007E36B0) sets slot 1 to global
//! 0x17 for a mapped cutscene actor with `appearanceType == 1000` (Shale) and clears it to 0 on release
//! (`Cutscene.cpp:6255`); the rest of the asks are the per-frame change's.

use super::install_data::InstallData;
use super::objects::Draws;
use super::performer::{Performer, clips::RowAssets};
use crate::creature::anim::ClipKinds;
use crate::creature::clipset::{ClipSet, apply_override, sync_overrides_mix};
use crate::creature::pose_gate::DormantAnimation;
use bevy::ecs::change_detection::DetectChangesMut;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::body_overlay::weights;
use paragon_core::animation::body_overlay::{ChestItem, OverlayAsks, Step};
use paragon_core::game::combat::CreatureData;
use paragon_core::game::items::{ItemData, list_item_location::Holdings};
use paragon_core::tables::GLOBAL_VALUE_COLUMN;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object_table::{ObjectId, Objects};
use paragon_data::tables::Tables;

/// anim_base row 99, the overlay.
pub const ROW: i32 = 99;
/// bitm_base, table 6; its `WieldModelOverlay` column.
const BITM_BASE: i32 = 6;
const WIELD_MODEL_OVERLAY: u32 = 0x543C_C507;
/// The `globals.gda` rows that give the two overlay slots' weights.
const GLOBAL_SLOT0: i32 = 0x13;
const GLOBAL_SLOT1: i32 = 0x14;
/// Global float row used by `Actor::Bind` (0x007E36B0) for `appearanceType == 1000` (Shale) slot 1.
const GLOBAL_SHALE_CUTSCENE_SLOT1: i32 = 0x17;
/// `apr_base` row for Shale (`appearanceType == 1000`).
const SHALE_APPEARANCE: i32 = 1000;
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

    /// Resets the overlay request state and cached node when the creature's figure and animation graph are rebuilt.
    pub(crate) fn reset(&mut self) {
        self.asks.reset();
        self.node = None;
    }
}

/// What the overlay's making reads and writes of the app ([`overlay`]).
#[derive(SystemParam)]
pub(super) struct OverlayBodies<'w, 's> {
    assets: RowAssets<'w>,
    creatures: Query<
        'w,
        's,
        (
            &'static Draws,
            &'static mut BodyOverlay,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut AnimationGraphHandle,
            &'static crate::world::level::ClipRest,
            &'static crate::world::level::ClipTree,
            Has<crate::conversation::cutscene::Acting>,
        ),
        With<ClipSet>,
    >,
    ids: Query<'w, 's, &'static ObjectId>,
    objects: Query<'w, 's, (&'static Object, Option<&'static Holdings>, Option<&'static ModelState>)>,
    data: Query<'w, 's, &'static mut CreatureData>,
    items: Query<'w, 's, &'static ItemData>,
}

/// Works out each creature's slots, asks when they change, and makes the overlay clip; [`step_weight`] weighs it.
pub(super) fn overlay(
    install: Option<Res<crate::world::level::Install>>,
    table: Option<Res<Objects>>,
    mut bodies: OverlayBodies,
) {
    let (Some(install), Some(table)) = (install, table) else {
        return;
    };
    let install = &install.0;
    let data = InstallData::new(install, None);
    let (global_13, global_14, global_17) = (
        paragon_core::global_float(&data, GLOBAL_SLOT0, GLOBAL_VALUE_COLUMN, 0.1),
        paragon_core::global_float(&data, GLOBAL_SLOT1, GLOBAL_VALUE_COLUMN, 0.2),
        paragon_core::global_float(&data, GLOBAL_SHALE_CUTSCENE_SLOT1, GLOBAL_VALUE_COLUMN, 0.3),
    );
    for (draws, mut overlay, mut performer, mut player, mut graph, rest, tree, acting) in &mut bodies.creatures {
        let Some(entity) = bodies.ids.get(draws.0).ok().and_then(|id| table.entity(id.0)) else {
            continue;
        };
        // Take the ask ApplyWieldModelTrees made at an equip.
        let mut creature = bodies.data.get_mut(entity).ok();
        let wield = creature.as_ref().is_some_and(|c| c.wield_overlay_ask);
        if wield && let Some(c) = &mut creature {
            c.wield_overlay_ask = false;
        }
        let Ok((_, holdings, model)) = bodies.objects.get(entity) else {
            continue;
        };
        let chest = holdings
            .and_then(|h| h.equipped.get(&CHEST))
            .and_then(|&item| table.entity(item))
            .and_then(|item| bodies.items.get(item).ok())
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
        let gender = paragon_core::world::creature::appearance::gender(creature.as_deref());
        let appearance = model.map_or(0, |m| m.appearance);
        // `SetCombatTrees` sets the combat speed both slots give 0 under, asking them again (0x006A7F97, 0x006A6D90).
        let combat = performer.clips.combat_trees();
        let (slot0, mut slot1) = weights(appearance, gender, chest, combat, global_13, global_14);
        // `Actor::Bind` (0x007E36B0) sets slot 1 to global 0x17 for appearance type 1000 (Shale) and clears it on release.
        if acting && appearance == SHALE_APPEARANCE {
            slot1 = global_17;
        }
        let step = overlay.asks.ask(slot0, slot1, combat, wield);
        if let Step::Make { blend, .. } = step {
            // `AnimWeightRequests::Apply` (0x007F4A50) calls `AnimBase::PlayAnimationById(99)` (0x00A5E670)
            // directly without `CCObject::Play`'s `Replacement` fallback, so creatures without row 99
            // (e.g. wolves) do not alias the overlay onto `PAUSE_ROW` (row 1) and zero out their own idle.
            let made = bodies
                .assets
                .load_exact_row(install, &mut graph, rest, *tree, &mut performer, ROW);
            overlay.clip_made(made.map(|(node, _)| node), blend);
            if let Some((node, _)) = made {
                player.play(node).repeat().set_weight(0.0);
            }
        }
    }
}

/// Part of `ModelAnimationTree::UpdateWeights` (0x00814340): the overlay's entry, its tween stepped every frame by the
/// creature's frame delta, the animation clock's game step (none while the game is paused, slowed with the time scale;
/// movement/walk.rs `step_move_weights` says why a world creature's is that), with the animation's update, and the clip
/// weighed at what it comes to.
pub(super) fn step_weight(
    step: Res<Time<crate::frame::Animation>>,
    plain: Local<ClipKinds>,
    mut graphs: Option<ResMut<Assets<AnimationGraph>>>,
    clips: Option<Res<Assets<AnimationClip>>>,
    mut creatures: Query<
        (
            &mut BodyOverlay,
            Option<&Performer>,
            Option<&AnimationGraphHandle>,
            Option<&mut AnimationPlayer>,
            Has<DormantAnimation>,
        ),
        With<ClipSet>,
    >,
) {
    let dt = step.delta_secs();
    let mut graphs = graphs.as_mut().map(DetectChangesMut::bypass_change_detection);
    let clips = clips.as_deref();
    for (mut overlay, performer, graph_handle, player, dormant) in &mut creatures {
        let Some(node) = overlay.node else { continue };
        // The request keeps its own clock while the player sleeps. Only its current weight
        // matters when the player wakes, after the clip set has applied its other weights.
        let weight = overlay.asks.step(dt);
        if !dormant && let Some(mut player) = player {
            if weight > 0.0 && !player.is_playing_animation(node) {
                player.play(node).repeat().set_weight(0.0);
            }
            let layers = performer.and_then(|p| p.layers);
            let has_override_mix = layers.is_some_and(|l| l.overrides_mix.is_some());
            let kinds = performer.map_or(&*plain, |p| &p.kinds);
            apply_override(player.reborrow(), kinds, has_override_mix, node, weight);
            // The overlay's node is weighed again at once, with the weight just set (the graph's asset reached
            // untracked: its node weights are read as they stand, and no change of them threads the graph again).
            if let (Some(layers), Some(handle), Some(graphs), Some(clips)) =
                (layers, graph_handle, graphs.as_deref_mut(), clips)
                && let Some(graph) = graphs.get_mut_untracked(&handle.0)
            {
                sync_overrides_mix(graph, layers, kinds, &player, clips);
            }
        }
    }
}

#[test]
fn performer_has_its_overlay_before_deferred_despawn() {
    let mut world = World::new();
    let id = world
        .spawn(Performer::new(AnimationNodeIndex::new(0), Default::default()))
        .id();
    assert!(world.get::<BodyOverlay>(id).is_some());
    world.commands().entity(id).despawn();
    world.flush();
    assert!(world.get_entity(id).is_err());
}

#[test]
fn waking_a_dormant_body_does_not_replay_stale_overlay_weights() {
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<Time<crate::frame::Animation>>()
        .add_systems(PostUpdate, (crate::creature::clipset::advance, step_weight).chain());
    let node = AnimationNodeIndex::new(1);
    let mut overlay = BodyOverlay::default();
    let Step::Make { blend, .. } = overlay.asks.ask(0.0, 0.2, false, false) else {
        panic!("the first overlay request must make a clip");
    };
    overlay.clip_made(Some(node), blend);
    assert_eq!(overlay.asks.weight(), 0.2);
    let mut player = AnimationPlayer::default();
    player.play(node).repeat().set_weight(0.0);
    let id = app
        .world_mut()
        .spawn((overlay, ClipSet::default(), player, DormantAnimation))
        .id();
    let set_tick = app.world().entity(id).get_ref::<ClipSet>().unwrap().last_changed();
    for _ in 0..3 {
        app.update();
    }

    // Combat dropped the request while the player slept. Replaying the stale 0.2 values
    // would dirty the player even though its current and requested weights are both zero.
    let before = app
        .world()
        .entity(id)
        .get_ref::<AnimationPlayer>()
        .unwrap()
        .last_changed();
    let mut body = app.world_mut().entity_mut(id);
    body.get_mut::<BodyOverlay>().unwrap().asks.ask(0.0, 0.0, true, false);
    body.remove::<DormantAnimation>();
    app.update();

    let player = app.world().entity(id).get_ref::<AnimationPlayer>().unwrap();
    assert_eq!(player.animation(node).unwrap().weight(), 0.0);
    assert_eq!(player.last_changed(), before);

    // A live request still applies without writing to the clip set.
    app.world_mut()
        .get_mut::<BodyOverlay>(id)
        .unwrap()
        .asks
        .ask(0.0, 0.2, false, false);
    app.update();
    let body = app.world().entity(id);
    assert_eq!(
        body.get::<AnimationPlayer>().unwrap().animation(node).unwrap().weight(),
        0.2
    );
    assert_eq!(body.get_ref::<ClipSet>().unwrap().last_changed(), set_tick);
}

#[test]
fn take_away_resets_body_overlay_and_step_weight_restarts_stopped_node() {
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<Time<crate::frame::Animation>>()
        .add_systems(PostUpdate, step_weight);

    let node = AnimationNodeIndex::new(2);
    let mut overlay = BodyOverlay::default();
    let Step::Make { blend, .. } = overlay.asks.ask(0.0, 0.25, false, false) else {
        panic!("expected Make");
    };
    overlay.clip_made(Some(node), blend);

    // Cutscene release called `stop_all()` on the player, removing the overlay's active entry.
    let mut player = AnimationPlayer::default();
    player.play(node).repeat().set_weight(0.25);
    player.stop_all();
    assert!(!player.is_playing_animation(node));

    let creature = app.world_mut().spawn((overlay, ClipSet::default(), player)).id();
    app.update();

    let active = app
        .world()
        .get::<AnimationPlayer>(creature)
        .unwrap()
        .animation(node)
        .expect("step_weight must restart a stopped body overlay with positive weight");
    assert_eq!(active.weight(), 0.25);

    // Figure rebuild (`take_away`) resets the overlay so the next figure recreates its node cleanly.
    crate::creature::figure::take_away(app.world_mut(), creature);
    let reset = app.world().get::<BodyOverlay>(creature).unwrap();
    assert!(reset.node.is_none());
    assert_eq!(reset.asks.weight(), 0.0);
}

#[test]
fn shale_cutscene_actor_receives_global_17_on_slot1_and_clears_on_release() {
    let mut overlay = BodyOverlay::default();
    let (slot0, mut slot1) = weights(SHALE_APPEARANCE, 0, None, false, 0.1, 0.2);
    assert_eq!((slot0, slot1), (0.0, 0.0));

    // Acting in a cutscene applies global 0x17 (default 0.3) on slot 1 immediately.
    slot1 = 0.3;
    let Step::Make { blend, .. } = overlay.asks.ask(slot0, slot1, false, false) else {
        panic!("expected Make on first ask");
    };
    overlay.clip_made(Some(AnimationNodeIndex::new(1)), blend);
    assert!((overlay.asks.weight() - 0.3).abs() < 1e-6);

    // Leaving the cutscene clears slot 1 back to 0 immediately.
    assert_eq!(overlay.asks.ask(0.0, 0.0, false, false), Step::None);
    assert_eq!(overlay.asks.weight(), 0.0);
}
