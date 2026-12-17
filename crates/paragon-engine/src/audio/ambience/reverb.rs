use crate::audio::mixer::Listener;
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::audio::reverb_regions::{AreaReverb, ReverbRegion, ReverbRegionKind, reverb_preset_at_point};

/// The reverb preset of a point of an area shown (`CCArea::GetReverbPresetAtPoint` 0x0067DCB0, core's
/// [`reverb_preset_at_point`]): over its own preset and its triggers.
pub fn area_reverb_preset_at(area: &crate::world::area::Area, point: Vec2) -> &str {
    let outlines: Vec<Vec<paragon_core::math::Vec2>> = area
        .triggers
        .iter()
        .map(|t| t.outline.iter().map(|p| p.core()).collect())
        .collect();
    reverb_preset_at_point(
        &area.reverb_preset,
        area.triggers
            .iter()
            .zip(&outlines)
            .map(|(t, outline)| (t.kind, outline.as_slice(), t.reverb.as_str())),
        point.core(),
    )
}

/// The listener's reverb: the renderer's three reverb groups with their fade, and the area shown's reverb (core's
/// [`AreaReverb`]: its regions at the listener's point, its three presets). The mixer's reverb buses sound it
/// (reverb.rs).
#[derive(Resource, Default)]
pub struct ListenerReverbState {
    pub groups: paragon_core::audio::reverb_groups::ReverbGroups,
    pub(super) area: AreaReverb,
}

/// The area's reverb each frame, after the listener is placed (`CClientExoApp::UpdateSound` 0x005D54B0 runs after
/// `UpdateSoundListener`): an area made current gives the player its three presets and the listener its own preset at
/// once (`CCArea::SetCurrent` 0x006880E0, [`AreaReverb::make_current`]); then the regions at the listener's point are
/// entered and left (`CCArea::UpdateTriggersAtListener` 0x00682020, [`AreaReverb::update_at_listener`]) before the
/// renderer's update moves the groups' fade (`SoundManager::Update` 0x005BD880 → 0x005C09A0) on `Time<Frame>`, so a
/// crossfade begun this frame has already moved by its step.
pub(crate) fn listener_reverb(
    shown: Res<crate::world::level::AreaToShow>,
    time: Res<Time<crate::frame::Frame>>,
    listener: Res<Listener>,
    state: Option<ResMut<ListenerReverbState>>,
) {
    let Some(mut state) = state else { return };
    let ListenerReverbState { groups, area } = &mut *state;
    if shown.is_changed()
        && let Some(shown) = &shown.0
    {
        let regions = shown.triggers.iter().enumerate().filter_map(|(i, t)| {
            Some(ReverbRegion {
                id: i as u32,
                kind: ReverbRegionKind::of_type(t.kind)?,
                preset: t.reverb.clone(),
                outline: t.outline.iter().map(|p| p.core()).collect(),
            })
        });
        *area = AreaReverb::new(&shown.reverb_preset, regions.collect());
        info!("reverb: area {} gives the presets {:?}", shown.tag, area.presets());
        area.make_current(groups);
    }
    if shown.0.is_some() {
        area.update_at_listener(listener.at.truncate().core(), groups);
    }
    groups.update_fade(time.delta_secs());
}
