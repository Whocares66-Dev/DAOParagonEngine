//! The body overlay (anim_base row 99, `mh_o.arms.ani` of the humanoid overlay tree: the arms held a little off the body, the
//! bust's weight on a woman in armour) played at the weight the creature's rules give it. The rules and the request list are
//! core's (`paragon_core::animation::body_overlay`: `AnimWeightRequests::SetRequest` 0x007F4D10 and `Apply` 0x007F4A50,
//! `SetBodyOverlayWeightSlot0` 0x006A6D90, `...Slot1` 0x006A6F60); this is the app's side of them.
//!
//! - **Who asks**: `CCCreature::BuildModel` (0x006BDC70: slot 0 at blend 0.05, 0x00B0F26C; slot 1, whose blend is ignored for
//!   -1), `ApplyWieldModelTrees` (0x006B78D0: slot 0, 0.05) and `SetCombatTrees` (0x006A7F30: both, 3.0). Here the two slots are
//!   worked out each frame from the creature as it is, and asked when what they come to changes (a chest item put on or taken
//!   off, a gender or appearance made over): at 0.05 (slot 1 at -1, the animation's own). A change of the combat trees
//!   (`SetCombatTrees`, whose flag `+0xB29` both slots give 0 under) asks again at 3.0 ([`COMBAT_TREES_BLEND`]), so the overlay fades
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
use super::performer::{Performer, load_row};
use super::{ScriptObject, ScriptWorld};
use crate::creature::clipset::ClipSet;
use bevy::prelude::*;
use paragon_core::animation::body_overlay::{
    Applied, COMBAT_TREES_BLEND, ChestItem, MODE_MAX, Slot0, WeightRequests, slot0_weight, slot1_weight,
};
use paragon_core::animation::clip_set::WeightTween;
use std::time::Duration;

/// anim_base row 99, the overlay.
pub const ROW: i32 = 99;
/// The blend `BuildModel` and `ApplyWieldModelTrees` ask slot 0 with (0x00B0F26C).
pub const BLEND: f32 = 0.05;
/// bitm_base, table 6; its `WieldModelOverlay` column.
const BITM_BASE: i32 = 6;
const WIELD_MODEL_OVERLAY: u32 = 0x543C_C507;
/// The global table's column and rows (`GetGlobalFloat(row, 0x3FC13DE1, default)`).
const GLOBAL_COLUMN: i32 = 0x3FC1_3DE1;
const GLOBAL_SLOT0: i32 = 0x13;
const GLOBAL_SLOT1: i32 = 0x14;
/// apr_base's human row.
const HUMAN: i32 = 3;
const CHEST: i32 = 4;

/// A creature's overlay: its request list, the clip's node once it is made and the weight on its way.
#[derive(Component, Default)]
pub struct BodyOverlay {
    requests: WeightRequests,
    /// The two slots' weights last asked for.
    last: Option<(f32, f32)>,
    /// The combat flag (`CCCreature` +0xB29) the weights were last worked out under.
    combat: bool,
    node: Option<AnimationNodeIndex>,
    tween: WeightTween,
}

/// What an apply asks of the clip: its first weight and blend, to be made if there is none.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Nothing to do.
    None,
    /// The clip is wanted, at this weight over this blend: made, then [`BodyOverlay::clip_made`].
    Make { weight: f32, blend: f32 },
}

impl BodyOverlay {
    /// Asks for both slots' weights if they are not the ones last asked for: slot 0 at [`BLEND`], slot 1 at -1.
    ///
    /// `combat` is the combat flag `SetCombatTrees` set (0x006A7F30): a change of it asks again at its own blend, both slots
    /// (slot 1's blend is its own, -1).
    ///
    /// `wield`: `ApplyWieldModelTrees` (0x006B78D0, for an item whose EquippableSlots has bit 0x10) asked slot 0 for the creature
    /// (`CreatureData::wield_overlay_ask`): asked again at [`BLEND`] though the weights are as they were.
    fn ask(&mut self, slot0: f32, slot1: f32, combat: bool, wield: bool) -> Step {
        let switched = combat != self.combat;
        self.combat = combat;
        if self.last == Some((slot0, slot1)) && !switched && !wield {
            return Step::None;
        }
        self.last = Some((slot0, slot1));
        let blend0 = if switched { COMBAT_TREES_BLEND } else { BLEND };
        let mut step = Step::None;
        let mut faded = false;
        for (slot, weight, blend) in [(0, slot0, blend0), (1, slot1, -1.0)] {
            match self.requests.set_request(slot, MODE_MAX, weight, blend, true) {
                Some(Applied::SetWeight { weight, blend }) => {
                    // Both slots are filed by now: the weight is what they give together.
                    let _ = weight;
                    // A negative blend is the animation's own, which this keeps to what slot 0's just began.
                    if blend >= 0.0 || !faded {
                        self.tween
                            .set_linear(self.requests.combined(), Duration::from_secs_f32(blend.max(0.0)));
                    }
                    faded = true;
                }
                // A clip of weight 0 changes nothing: it waits until there is some.
                Some(Applied::AddClip { weight, blend }) if weight > 0.0 && step == Step::None => {
                    step = Step::Make { weight, blend }
                }
                _ => {}
            }
        }
        step
    }

    /// The clip is made at `node` (or could not be): the exe stores the result of its adding (+0x18).
    fn clip_made(&mut self, node: Option<AnimationNodeIndex>, weight: f32, blend: f32) {
        self.requests.clip_added(node.is_some());
        self.node = node;
        if node.is_some() {
            self.tween = WeightTween::at(0.0);
            // Both slots are filed by now: the weight is what they give together.
            let _ = weight;
            self.tween
                .set_linear(self.requests.combined(), Duration::from_secs_f32(blend.max(0.0)));
        }
    }
}

/// The two slots' weights for a creature, as `SetBodyOverlayWeightSlot0` and `...Slot1` give them.
pub fn weights(
    appearance: i32,
    gender: i32,
    chest: Option<ChestItem>,
    flag_b29: bool,
    global_13: f32,
    global_14: f32,
) -> (f32, f32) {
    let human = appearance == HUMAN;
    let slot0 = slot0_weight(&Slot0 {
        human_female: human && gender == 2,
        flag_b29,
        chest,
        global_13,
    });
    (slot0, slot1_weight(human, gender == 1, flag_b29, global_14))
}

/// Gives each creature its overlay.
pub(super) fn attach(mut commands: Commands, creatures: Query<Entity, (With<Performer>, Without<BodyOverlay>)>) {
    for entity in &creatures {
        commands.entity(entity).insert(BodyOverlay::default());
    }
}

/// Works out each creature's slots, asks when they change, and plays the overlay clip at the weight they give.
#[allow(clippy::type_complexity)]
pub(super) fn overlay(
    time: Res<Time>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut creatures: Query<(
        &ScriptObject,
        &mut BodyOverlay,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
) {
    let data = InstallData::new(&install.0, None);
    let (global_13, global_14) = (
        paragon_core::global_float(Some(&data), GLOBAL_SLOT0, GLOBAL_COLUMN, 0.1),
        paragon_core::global_float(Some(&data), GLOBAL_SLOT1, GLOBAL_COLUMN, 0.2),
    );
    for (object, mut overlay, mut performer, mut player, mut set, graph, rest, tree) in &mut creatures {
        // The ask `ApplyWieldModelTrees` made at an equip, taken (the world is only written where there is one).
        let wield = world.0.get(object.0).is_some_and(|o| o.creature.wield_overlay_ask);
        if wield && let Some(o) = world.0.get_mut(object.0) {
            o.creature.wield_overlay_ask = false;
        }
        let w = &world.0;
        let Some(o) = w.get(object.0) else { continue };
        let chest = o
            .equipped
            .get(&CHEST)
            .and_then(|i| w.get(*i))
            .and_then(|i| i.item.as_ref())
            .map(|item| {
                let named = install
                    .0
                    .worksheet_cell_hashed(BITM_BASE, item.base_item, WIELD_MODEL_OVERLAY)
                    .ok()
                    .and_then(|c| c.text().map(|t| !t.is_empty()))
                    .unwrap_or(false);
                ChestItem {
                    armour_class: item.base_item as u16,
                    row_named: named,
                }
            });
        let gender = o.state.get("gender").copied().unwrap_or(1);
        // `SetCombatTrees` sets the flag (+0xB29) both slots give 0 under, asking them again (0x006A7F97, 0x006A6D90).
        let combat = performer.clips.combat_trees();
        let (slot0, slot1) = weights(o.appearance, gender, chest, combat, global_13, global_14);
        let step = overlay.ask(slot0, slot1, combat, wield);
        if let Step::Make { weight, blend } = step {
            let made = load_row(
                &install.0,
                &mut graphs,
                &mut clip_assets,
                graph,
                rest,
                tree,
                &mut performer,
                ROW,
            );
            overlay.clip_made(made.map(|(node, _)| node), weight, blend);
            if let Some((node, _)) = made {
                player.play(node).repeat().set_weight(0.0);
            }
        }
        if let Some(node) = overlay.node {
            let weight = overlay.tween.update(time.delta_secs());
            set.set_override(node, weight);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chest(class: u16) -> Option<ChestItem> {
        Some(ChestItem {
            armour_class: class,
            row_named: false,
        })
    }

    /// A human woman in heavy chest armour gets the largest overlay, a man none from the chest and the global from slot 1; a
    /// dwarf nothing (0x006A6D90, 0x006A6F60).
    #[test]
    fn the_slots_follow_race_gender_and_chest() {
        assert_eq!(weights(3, 2, chest(12), false, 0.1, 0.2), (0.2, 0.1));
        assert_eq!(weights(3, 2, None, false, 0.1, 0.2), (0.0, 0.1));
        assert_eq!(weights(3, 1, chest(12), false, 0.1, 0.25), (0.0, 0.25));
        assert_eq!(weights(1, 2, chest(12), false, 0.1, 0.2), (0.0, 0.0));
    }

    /// The clip is wanted at the first apply with a weight, then only its weight moves; a change asks again, an unchanged
    /// pair does not.
    #[test]
    fn the_clip_is_made_once_and_then_weighed() {
        let mut o = BodyOverlay::default();
        assert_eq!(o.ask(0.0, 0.0, false, false), Step::None, "a clip of weight 0 waits");
        assert_eq!(
            o.ask(0.2, 0.1, false, false),
            Step::Make {
                weight: 0.2,
                blend: BLEND
            }
        );
        o.clip_made(Some(AnimationNodeIndex::new(5)), 0.2, BLEND);
        assert_eq!(o.ask(0.2, 0.1, false, false), Step::None);
        // Taken off: the weight goes back to slot 1's alone, over the blend.
        assert_eq!(o.ask(0.0, 0.1, false, false), Step::None);
        let mut w = o.tween.weight();
        for _ in 0..10 {
            w = o.tween.update(0.1);
        }
        assert!((w - 0.1).abs() < 1e-6, "{w}");
    }

    /// An equip's ask of slot 0 (0x006B79C0) goes out whatever the weights are: a clip that could not be made is tried again
    /// by it, where the same weights asked for by the frame's own check would not.
    #[test]
    fn a_wield_ask_is_made_though_the_weights_are_the_same() {
        let mut o = BodyOverlay::default();
        assert!(matches!(o.ask(0.2, 0.1, false, false), Step::Make { .. }));
        o.clip_made(None, 0.2, BLEND);
        assert_eq!(
            o.ask(0.2, 0.1, false, false),
            Step::None,
            "the same weights ask nothing"
        );
        assert!(
            matches!(o.ask(0.2, 0.1, false, true), Step::Make { .. }),
            "an equip asks anyway"
        );
    }

    /// A clip that could not be made is asked for again at the next change.
    #[test]
    fn a_clip_that_failed_is_tried_again() {
        let mut o = BodyOverlay::default();
        assert!(matches!(o.ask(0.2, 0.0, false, false), Step::Make { .. }));
        o.clip_made(None, 0.2, BLEND);
        assert!(matches!(o.ask(0.15, 0.0, false, false), Step::Make { .. }));
    }
}
