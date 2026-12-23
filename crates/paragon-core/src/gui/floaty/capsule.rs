//! Console target interaction capsule (`FloatyCapsule`, `FLOATY_SYMBOL_CAPSULE = 6`) for `gp_floatylayer.gfx`.
//!
//! Tracks a single floating `(action icon) Name [+ health bar] + arrow` indicator over the active
//! `ExploreInput::selected_target` while console UI mode is active, suppressing any duplicate PC
//! `FloatyStats` plate for that same target.

use super::{Batch, FloatyLayer, Frame, height};
use crate::gui::explore_actions::{KIND_ATTACK, KIND_TALK, KIND_USE, get_primary_action_kind};
use crate::math::Vec3;
use crate::tables::placeable_interactions;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::placeable::placeable_action;
use crate::world::properties::PropertyValue;
use crate::world::state::object::ObjectType;

/// `FloatyCapsule` flag bits from `gp_floatylayer.gfx` (`__Packages.Floaty` + `__Packages.FloatyCapsule`).
pub mod capsule_flags {
    pub const SHOW_NAME: i32 = 1;
    pub const SHOW_HEALTH_BAR: i32 = 2;
    pub const IS_DEAD: i32 = 16;
    pub const IS_HOSTILE: i32 = 32;
    pub const IS_IN_PARTY: i32 = 64;
    pub const IS_TARGETED: i32 = 512;
}

/// Tracks the live `FloatyCapsule` instance inside [`FloatyLayer`].
///
/// Each capsule allocates a fresh monotonic ID from `FloatyLayer::next` (matching vanilla `AddFloaty` 0x0063E530)
/// rather than reusing a fixed ID, because `gp_floatylayer.gfx`'s `ProcessBatchUpdates()` executes `BatchCreateIDs`
/// before `BatchDestroyIDs` — reusing an ID across a merged batch overwrites `m_mapFloaties[id]` and permanently
/// orphans the previous capsule clip on stage.
#[derive(Default)]
pub(super) struct ConsoleCapsule {
    id: Option<u32>,
    pub(super) target: Option<u32>,
    last_icon: String,
    last_stats: Option<(i32, String, i32, i32, i32)>,
}

/// Maps a creature or placeable's primary interaction to `gp_floatylayer.gfx`'s exported `Target*` capsule icon.
pub fn capsule_icon(w: &World, data: &dyn Data, target: u32) -> &'static str {
    let Some(obj) = w.get(target) else {
        return "TargetExamine";
    };
    if w.party_state().membership.active().contains(&target) {
        return "TargetPartyMember";
    }
    match obj.kind {
        ObjectType::Creature => match get_primary_action_kind(w, data, target) {
            KIND_ATTACK => "TargetAttack",
            KIND_TALK => "TargetDialogue",
            KIND_USE => "TargetOpenContainer",
            _ => "TargetExamine",
        },
        ObjectType::Placeable => {
            let action = placeable_action(w, data, target, 0);
            let cursor = placeable_interactions::cursor_id(data, action)
                .unwrap_or_default()
                .to_ascii_lowercase();
            if cursor.contains("transition") || cursor.contains("area") {
                "TargetAreaTransition"
            } else if cursor.contains("chest") || cursor.contains("loot") || cursor.contains("container") {
                "TargetOpenContainer"
            } else if cursor.contains("unlock") || cursor.contains("lockpick") {
                "TargetUnlock"
            } else if cursor.contains("lock") {
                "TargetLock"
            } else if cursor.contains("disarm") || cursor.contains("trap") {
                "TargetDisarm"
            } else if cursor.contains("close") {
                "TargetClose"
            } else if cursor.contains("open") || cursor.contains("door") {
                "TargetOpen"
            } else if cursor.contains("attack") || cursor.contains("destroy") {
                "TargetDestroy"
            } else if cursor.contains("converse") || cursor.contains("talk") {
                "TargetDialogue"
            } else {
                "TargetExamine"
            }
        }
        _ => "TargetExamine",
    }
}

impl FloatyLayer {
    /// Records the active console target before [`Self::markers`] runs so standalone plot icons (`PlotGiver` /
    /// `PlotDestination`) are suppressed for the object currently owned by `FloatyCapsule`, preventing the `V`
    /// marker from overlapping the capsule's name text.
    pub fn set_console_target(&mut self, selected_target: Option<u32>) {
        self.capsule.target = selected_target.filter(|_| self.ui_mode == crate::gui::controller::UiMode::Console);
    }

    /// Updates `gp_floatylayer.gfx`'s `FloatyCapsule` for `selected_target` while [`Self::ui_mode`] is
    /// [`crate::gui::controller::UiMode::Console`], destroying any active capsule in PC mode.
    pub fn update_console_capsule(&mut self, selected_target: Option<u32>, frame: &impl Frame, batch: &mut Batch) {
        let w = frame.world();
        let target = selected_target.filter(|_| self.ui_mode == crate::gui::controller::UiMode::Console);
        self.capsule.target = target;

        let projected = target.and_then(|id| {
            let obj = w.get(id)?;
            let place = w.place(id)?;
            let raw_height = height(frame, obj);
            let z_offset = if obj.kind == ObjectType::Creature {
                raw_height + 0.1
            } else if raw_height > 0.05 {
                raw_height + 0.15
            } else {
                1.1
            };
            let world_pos = place.position + Vec3::Z * z_offset;
            let (x, y, on_screen) = frame.project(world_pos, false)?;
            if !on_screen {
                return None;
            }
            let dist = frame.distance(world_pos);
            Some((id, obj, x, y, dist))
        });

        let Some((id, obj, x, y, dist)) = projected else {
            if let Some(capsule_id) = self.capsule.id.take() {
                batch.destroy_console_capsule(capsule_id);
                self.capsule = ConsoleCapsule::default();
            }
            return;
        };

        let Some(capsule_id) = self.capsule.id else {
            // Create on frame 1 only; send icon/stats/position starting next frame once Scaleform
            // has executed `FloatyCapsule.FinalizeInstance` (matching `FloatyLayer::pass`).
            self.next += 1;
            let capsule_id = self.next;
            batch.create_console_capsule(capsule_id);
            self.capsule.id = Some(capsule_id);
            self.capsule.last_icon.clear();
            self.capsule.last_stats = None;
            return;
        };

        let icon = capsule_icon(w, frame.data(), id);
        let icon_update = if self.capsule.last_icon == icon {
            None
        } else {
            self.capsule.last_icon.clear();
            self.capsule.last_icon.push_str(icon);
            Some(icon)
        };

        let mut name = frame.name(obj);
        if name.is_empty() {
            name.clone_from(&obj.tag);
        }
        let (flags, current_hp, total_hp, rank) = if obj.kind == ObjectType::Creature {
            let is_hostile = w.creature(id).is_some_and(|c| c.hostility.is_hostile);
            let is_party = w.party_state().membership.active().contains(&id);
            let is_dead = w.creature_dead(id);
            let current = w
                .property(id, crate::game::combat::HEALTH, PropertyValue::Current)
                .round() as i32;
            let total = w
                .property(id, crate::game::combat::HEALTH, PropertyValue::Total)
                .round() as i32;
            let mut f = capsule_flags::SHOW_NAME | capsule_flags::IS_TARGETED;
            if is_hostile || is_party {
                f |= capsule_flags::SHOW_HEALTH_BAR;
            }
            if is_dead {
                f |= capsule_flags::IS_DEAD;
            }
            if is_hostile {
                f |= capsule_flags::IS_HOSTILE;
            }
            if is_party {
                f |= capsule_flags::IS_IN_PARTY;
            }
            let rank = w.creature(id).map_or(0, |c| c.profile.rank);
            (f, current.max(0), total.max(1), rank)
        } else {
            (capsule_flags::SHOW_NAME | capsule_flags::IS_TARGETED, 0, 0, 0)
        };

        let stats_tuple = (flags, name, current_hp, total_hp, rank);
        let stats_update = if self.capsule.last_stats.as_ref() == Some(&stats_tuple) {
            None
        } else {
            self.capsule.last_stats = Some(stats_tuple.clone());
            Some(stats_tuple)
        };

        batch.update_console_capsule(capsule_id, x, y, dist, icon_update, stats_update);
    }
}
