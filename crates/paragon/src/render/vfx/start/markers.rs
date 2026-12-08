//! Keep movement indicator area slots synchronized with the rules.
use crate::scripting::rules;
use bevy::prelude::*;

/// The area slots of the creatures' move orders (core `move_marker`, `UpdatePartyAreaSlot` 0x006AE780): each held one
/// is a "Movement Indicator" (vfx 30000) drawn at the place walked to.
#[derive(Resource, Default)]
pub(crate) struct MoveMarkers(pub(super) paragon_core::game::move_marker::AreaSlots);

/// Each creature's area slot brought up to date, as its update does; and the party's members' slots let go as dialogue
/// mode or a script's cutscene begins (`GameModeDialog::Enter` 0x0068FE40 and `GameModeCutscene::Enter` 0x00692980,
/// step 8: `CCParty::RemoveMembersAreaEntries` 0x006300B0, `CCCreature::ReleaseAreaSlot` 0x006A0D40 of each member of
/// the active party, +0x234; at every enter, a cut following a cut too: each switch published since the last frame into
/// a mode whose enter does it, `GameMode::releases_party_area_slots`, crate::modes), the update then reserving again
/// for whoever still has a move target. The slots are taken out of [`MoveMarkers`] for the update over the rules by
/// [`take_move_markers`] and put back by [`keep_move_markers`]; answers whether any was asked of, which marks the
/// markers changed.
pub(crate) fn update_move_markers(
    In(mut slots): In<paragon_core::game::move_marker::AreaSlots>,
    world: &World,
    mut switches: MessageReader<StateTransitionEvent<paragon_core::gui::GameMode>>,
) -> (paragon_core::game::move_marker::AreaSlots, bool) {
    use paragon_core::gui::GameMode;
    let w = rules::rules(world);
    // Every message read, so none is seen again next frame.
    let scenes = switches
        .read()
        .filter(|switch| switch.entered.is_some_and(GameMode::releases_party_area_slots))
        .count();
    if scenes > 0 {
        slots.remove_members_area_entries(w);
    }
    let ids = w.ids();
    for &id in &ids {
        slots.update(w, id);
    }
    (slots, scenes > 0 || !ids.is_empty())
}

/// The area slots taken out of [`MoveMarkers`] for [`update_move_markers`], which reads the rules' whole world, the
/// markers left unmarked: [`keep_move_markers`] marks them as the update wrote them.
pub(crate) fn take_move_markers(mut markers: ResMut<MoveMarkers>) -> paragon_core::game::move_marker::AreaSlots {
    std::mem::take(&mut markers.bypass_change_detection().0)
}

/// The area slots [`update_move_markers`] brought up to date put back, the markers marked changed where it asked any of
/// them, as its writes through the resource did.
pub(crate) fn keep_move_markers(
    In((slots, asked)): In<(paragon_core::game::move_marker::AreaSlots, bool)>,
    mut markers: ResMut<MoveMarkers>,
) {
    markers.bypass_change_detection().0 = slots;
    if asked {
        markers.set_changed();
    }
}
