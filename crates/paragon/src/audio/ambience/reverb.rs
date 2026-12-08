use crate::audio::mixer::Listener;
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::audio::reverb_regions::{AreaReverb, ReverbRegion, ReverbRegionKind};
use paragon_core::math::Vec2 as CoreVec2;
use paragon_core::world::interact::contains_point;
use std::cell::RefCell;

thread_local! {
    // Point queries can run before the listener's area state is available.
    static REVERB_OUTLINE: RefCell<Vec<CoreVec2>> = const { RefCell::new(Vec::new()) };
}

/// The reverb preset of a point (`CCArea::GetReverbPresetAtPoint` 0x0067DCB0, core's `reverb_preset_at_point`), over
/// the area's triggers as its file gives them: each (Type, outline, preset).
pub fn reverb_preset_at<'a>(
    own: &'a str,
    triggers: impl IntoIterator<Item = (i32, &'a [Vec2], &'a str)>,
    point: Vec2,
) -> &'a str {
    let point = point.core();
    paragon_core::audio::reverb_regions::reverb_preset_at(
        own,
        triggers.into_iter().filter_map(|(kind, outline, preset)| {
            ReverbRegionKind::of_type(kind)?;
            REVERB_OUTLINE.with_borrow_mut(|scratch| {
                scratch.clear();
                let (mut min, mut max) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
                for &vertex in outline {
                    scratch.push(vertex.core());
                    min = Vec2::new(min.x.min(vertex.x), min.y.min(vertex.y));
                    max = Vec2::new(max.x.max(vertex.x), max.y.max(vertex.y));
                }
                let holds = contains_point(point, scratch);
                Some((preset, holds, max.x - min.x, max.y - min.y))
            })
        }),
    )
}

/// [`reverb_preset_at`] over an area shown: its own preset and its triggers.
pub fn area_reverb_preset_at(area: &crate::world::area::Area, point: Vec2) -> &str {
    reverb_preset_at(
        &area.reverb_preset,
        area.triggers
            .iter()
            .map(|t| (t.kind, t.outline.as_slice(), t.reverb.as_str())),
        point,
    )
}

/// The listener's reverb: the renderer's three reverb groups with their fade, and the area shown's reverb (core's
/// [`AreaReverb`]: its regions at the listener's point, its three presets). The mixer's reverb buses sound it
/// (reverb.rs).
#[derive(Resource, Default)]
pub struct ListenerReverbState {
    pub groups: paragon_core::audio::reverb_groups::ReverbGroups,
    pub(super) own: String,
    pub(super) regions: Vec<ReverbRegion>,
    pub(super) holding: Vec<bool>,
    pub(super) stack: Vec<usize>,
    pub(super) leaving: Vec<usize>,
}

/// The area's reverb each frame, after the listener is placed (`CClientExoApp::UpdateSound` 0x005D54B0 runs after
/// `UpdateSoundListener`): an area made current gives the player its three presets and the listener its own preset at
/// once (`CCArea::SetCurrent` 0x006880E0); then the regions at the listener's point are entered and left
/// (`CCArea::UpdateTriggersAtListener` 0x00682020), and the groups fade (0x005C09A0).
pub(crate) fn listener_reverb(
    shown: Res<crate::world::level::AreaToShow>,
    time: Res<Time>,
    listener: Res<Listener>,
    state: Option<ResMut<ListenerReverbState>>,
) {
    let Some(mut state) = state else { return };
    let state = &mut *state;
    if shown.is_changed() {
        let Some(area) = &shown.0 else { return };
        state.regions.clear();
        state
            .regions
            .extend(area.triggers.iter().enumerate().filter_map(|(i, t)| {
                Some(ReverbRegion {
                    id: i as u32,
                    kind: ReverbRegionKind::of_type(t.kind)?,
                    preset: t.reverb.clone(),
                    outline: t.outline.iter().map(|p| p.core()).collect(),
                })
            }));
        let reverb = AreaReverb::new(&area.reverb_preset, state.regions.clone());
        info!("reverb: area {} gives the presets {:?}", area.tag, reverb.presets());
        reverb.make_current(&mut state.groups);
        state.own.clone_from(&area.reverb_preset);
        state.holding.clear();
        state.holding.resize(state.regions.len(), false);
        state.stack.clear();
        state.stack.reserve(state.regions.len());
        state.leaving.reserve(state.regions.len());
    }
    state.groups.update_fade(time.delta_secs());
    if shown.0.is_none() {
        return;
    }
    state.update_at_listener(listener.at.truncate().core());
}

impl ListenerReverbState {
    pub(super) fn update_at_listener(&mut self, point: CoreVec2) {
        const CROSS_FADE: f32 = -1.0;
        // Enter in area order first, then leave in the previous frame's area order.
        for (i, (region, held)) in self.regions.iter().zip(&mut self.holding).enumerate() {
            let holds = contains_point(point, &region.outline);
            match (std::mem::replace(held, holds), holds) {
                (false, true) => {
                    self.groups.set_reverb(&region.preset, CROSS_FADE);
                    self.stack.push(i);
                }
                (true, false) => self.leaving.push(i),
                _ => {}
            }
        }
        for i in self.leaving.drain(..) {
            self.stack.retain(|&j| j != i);
            let preset = self
                .stack
                .last()
                .map_or(self.own.as_str(), |&j| &self.regions[j].preset);
            self.groups.set_reverb(preset, CROSS_FADE);
        }
    }
}
