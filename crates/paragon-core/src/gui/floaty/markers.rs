use super::{Choices, FloatyLayer, Frame, is_within_camera_range, plot_icon_of};
use crate::game::cast::wants_action_bar;
use crate::game::party::selection;
use crate::gui::floaty_stats;
use crate::world::World;
use crate::world::state::object::{Object, ObjectType};
use crate::world::{creature::effect_queries, interact};
use std::ops::Bound::{Excluded, Unbounded};

/// `CCObject::IsWithinCameraRange` (0x00694DF0, 0x00B03BF8), and a placeable's own camera distance (0x0074CA20,
/// 0x00C0CBC0).
pub(super) const CAMERA_RANGE: f32 = 60.0;
pub(super) const PLACEABLE_RANGE: f32 = 50.0;

impl FloatyLayer {
    /// The layer's scene up or down this frame (`ShowScene(0x2F)` by `ShowHud` 0x00606CA0, or its open): as it comes
    /// up, its `OnShow` ([`FloatyLayer::on_show`] 0x00725200), once.
    pub fn scene_shown(&mut self, up: bool, f: &impl Frame, plot_assist: bool) {
        if up && !self.scene_up {
            self.on_show(f.world(), f.area(), |o, id| plot_icon_of(f, o, id, plot_assist));
        }
        self.scene_up = up;
    }

    /// The markers, as the explore mode's update gives every object of the area its slot 106 each frame (0x0070D340,
    /// with `HighlightObjects` held: `highlight_key`; the object's highlighted byte, +0x42D,
    /// [`crate::world::state::object::model_state::ModelState::highlighted`]), the party's arrows as members join and
    /// leave, and the plot icons.
    ///
    /// - A creature's stats floaty (0x006A52C0, [`crate::gui::floaty_stats`]) while Tab is held, the pointer is over it
    ///   or the whole selection attacks it (the
    ///   party's target, +0xA10, 0x00712700), and it is active, alive, interactive or in the party, able to glow
    ///   (0x006AD200), in the world, within 60 m of the camera and in floaty range.
    /// - A placeable's (0x0074CA80) while Tab is held or the pointer is over it, and it can glow, is interactive and
    ///   active, in
    ///   the world, within 60 m and 50 m of the camera (0x0074CA20).
    /// - Each party member's arrow (0x00637793, 0x0063793D).
    /// - A plot icon (0x006979A0) for an object in the world, with PlotAssist on, not in the party: `PlotDestination`
    ///   for a
    ///   destination, else `PlotGiver` for a giver, else none ([`floaty_stats::plot_icon`]); given again where it
    ///   changes, and to all as the area does and as the layer is shown ([`FloatyLayer::on_show`] 0x00725200).
    pub fn markers(&mut self, f: &impl Frame, highlight_key: bool, options: &Choices) {
        let w = f.world();
        // Gone (`~CCObject` 0x0069A140 -> `FloatyLayer::RemoveFloatiesOfOwner` 0x0063DD70): its floaties go.
        // Visibility/LOD hide (`CCObject::SetVisible` 0x0069A950) updates only plot and interaction markers
        // below, never destroying active damage messages, barks, action bars, or offscreen indicators.
        // Remove an owner's floaties together, in order of the owner's first floaty ID.
        let mut start = Unbounded;
        while let Some((id, owner)) = self
            .floaties
            .range((start, Unbounded))
            .find_map(|(&id, x)| w.get(x.owner).is_none().then_some((id, x.owner)))
        {
            self.remove_owner(owner);
            start = Excluded(id);
        }
        // `UpdateInteractionMarkers` (0x0070D340) walks the objects only for a controlled creature in an area
        // (`GetControlledCreature` 0x0070D343, `CCObject::Area` 0x0070D352): with none, no object has its marker's
        // call. The frame's area may stand on the hero's where none is controlled; the markers do not. The exe's second
        // exit, a controlled creature whose area is no object (0x0070D357), is not ported: the explore update
        // (0x00712F90) runs only with the area loaded and the controlled creature in it.
        let controlled_area = w.place(selection::controlled(w.party_state())).map(|c| c.area);
        let explore = w.game_mode_controller().mode().is_explore_or_combat() && controlled_area.is_some();
        let eye = f.eye();
        let plot_assist = options.plot_assist;
        if self.plot_area != f.area() {
            self.plot_area = f.area();
            self.plot.clear();
        }
        // Iterate in ID order without allocating an ID list or fetching place and model for items.
        for o in w.objects() {
            if !matches!(o.kind, ObjectType::Creature | ObjectType::Placeable) {
                continue;
            }
            let id = o.id;
            let (Some(place), Some(model)) = (w.place(id), w.model_state(id)) else {
                continue;
            };
            if Some(place.area) != f.area() {
                continue;
            }
            let in_world = model.scene.shown();
            let to_camera = place.position.distance(eye);
            let lit = highlight_key || model.highlighted;
            if explore && self.ui_mode == crate::gui::controller::UiMode::Pc {
                let target = o.kind == ObjectType::Creature && w.creature(id).is_some_and(|c| c.cursor_targeted);
                let stats = match o.kind {
                    // No plate unless targeted, hovered or forced. Still clear a previous plate below.
                    ObjectType::Creature if !lit && !target => false,
                    ObjectType::Creature => {
                        // `CCCreature::UpdateInteractionMarker` (0x006A52C0): its tests, which core holds.
                        floaty_stats::creature_stats_floaty(floaty_stats::StatsInputs {
                            // +0xA10, 0x006A52CA: set by `UpdateSelectedTargetMarker` (0x00712700) before this pass.
                            target,
                            hover: model.highlighted, // +0x42D, 0x006A52D3
                            force: highlight_key, // the highlight key's `IsDown`, the call's argument (0x0070D340), 0x006A52DA
                            active: w
                                .activity(id)
                                .is_some_and(crate::world::state::activity::Activity::is_active), // slot 0x6C and +0x421, 0x006A52EE
                            alive: !w.creature_dead(id), // slot 0x1D0, 0x006A530D
                            pickable: crate::world::creature::pickable::is_pickable(w, id),
                            can_glow: interact::creature_can_glow(w, f.data(), id), // slot 0x19C, 0x006A532D
                            in_world,
                            // Slot 0x1A0, its object test `CCObject::IsWithinCameraRange` 0x00694DF0.
                            camera_range: effect_queries::within_camera_range(w, id, to_camera <= CAMERA_RANGE),
                            // CALL `IsObjectNearCameraFocus` (0x007C4AE0) at 0x006A5362.
                            near_focus: floaty_stats::is_object_near_camera_focus(w, id),
                        })
                    }
                    _ => {
                        // `CCPlaceable::UpdateInteractionMarker` (0x0074CA80).
                        lit && interact::can_glow(w, id, model.shown_in_room) // slot 0x19C includes active and interactive, 0x0074CA9B
                            // BaseType (+0x638) is not 1, a door (0x0074CAB6).
                            && !crate::world::objects::door::is_door(w, &crate::game::NO_TABLES, id)
                            && in_world
                            && to_camera <= CAMERA_RANGE
                            && to_camera <= PLACEABLE_RANGE
                            && is_within_camera_range(f, id) // 0x0074CA48
                    }
                };
                self.set_stats_floaty(id, stats);
            }
            // The action bar, past the stats part whatever its answer (0x006A5374).
            if o.kind == ObjectType::Creature && explore && w.progress(id).is_some_and(wants_action_bar) {
                self.ensure_bar(id);
            }
            // The plot icon. In Console UI mode, `FloatyCapsule` owns the active `selected_target` and hides its
            // plot indicator while targeted, so suppress the standalone plot floaty for that target to avoid overlap.
            let suppressed_by_capsule =
                self.ui_mode == crate::gui::controller::UiMode::Console && self.capsule.target == Some(id);
            let icon = if suppressed_by_capsule {
                ""
            } else {
                plot_icon_of(f, o, id, plot_assist)
            };
            self.update_plot_icon(id, icon, false);
        }
        let joined = f.members();
        for (_, id) in self.arrows.extract_if(|owner, _| !joined.contains(owner)) {
            if self.floaties.remove(&id).is_some() {
                self.batch.queue_destroy(id);
            }
        }
        for &m in joined {
            if w.get(m).is_some() {
                self.set_offscreen_indicator_floaty(m, true);
            }
        }
    }

    /// `GUI::GUIFloatyLayer::OnShow` (0x00725200): as the layer's scene is shown, every object of the controlled
    /// creature's area (its list +0x690, `GetControlledCreatureArea` 0x005D6B30) is given its plot marker again (slot
    /// 0x18C, `UpdatePlotMarker` 0x006979A0 into `ShowFloatyIcon`): its icon removed and, where `icon` gives it one,
    /// made anew. The objects are the creatures and placeables of the area, the ones [`FloatyLayer::markers`] gives
    /// icons.
    pub fn on_show(&mut self, w: &World, area: Option<u32>, icon: impl Fn(&Object, u32) -> &'static str) {
        for id in w.ids() {
            let (Some(o), Some(place)) = (w.get(id), w.place(id)) else {
                continue;
            };
            if !matches!(o.kind, ObjectType::Creature | ObjectType::Placeable) || Some(place.area) != area {
                continue;
            }
            let suppressed_by_capsule =
                self.ui_mode == crate::gui::controller::UiMode::Console && self.capsule.target == Some(id);
            let icon = if suppressed_by_capsule { "" } else { icon(o, id) };
            self.update_plot_icon(id, icon, true);
        }
        self.plot_area = area;
    }

    fn update_plot_icon(&mut self, id: u32, icon: &'static str, force: bool) {
        let previous = if icon.is_empty() {
            self.plot.remove(&id)
        } else {
            self.plot.insert(id, icon)
        };
        if force || previous.unwrap_or("") != icon {
            self.show_floaty_icon(id, icon);
        }
    }
}
