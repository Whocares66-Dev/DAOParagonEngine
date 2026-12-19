use bevy::prelude::*;
use paragon_core::animation::look_at::{CursorHover, Globals, Slot2, controlled_look_offset};
use paragon_core::game::combat::CreatureData;
use paragon_core::input::cursor::{HoverStep, cursor_hover_step};
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::state::object_table::{ObjectId, Objects};

use super::rig::{LookAt, orientation_of};
use crate::creature::figure::{FigureOf, HasFigure};
use crate::input::controls::UnderCursor;
use crate::input::cursor::ResetCursor;
use crate::scripting::Draws;
use crate::vector::ToCore;

#[derive(Default)]
pub(crate) struct ControlledLookState {
    hover: CursorHover,
    was_active: bool,
    last_selected: Option<u32>,
    prev_lead: Option<Entity>,
}

/// The controlled creature's look, from the explore mode after the world pass: each frame in explore (not in combat,
/// whose slot is empty) the resting offset from the camera (`GameModeExplore::UpdateLookAtOffset` 0x0070B7D0, from
/// `UpdateCamera` 0x0070B6C0: [`controlled_look_offset`]), every other creature's at 0 (`CCParty::SetSelection`
/// 0x00636A74 and `Leave` 0x00711598 reset the one that loses it), and slot 2's two writers: the cursor's hover
/// (`UpdateCursorShape` 0x0070F600, [`CursorHover`]) and `SelectTarget`'s selected target (core's
/// `ExploreInput::selected_target`, the global 0x00C06794: a change of it is a call), the last winning. The hover is
/// stepped only where the cursor's choice reaches it (core's `cursor_hover_step`: not while panning, the select button
/// held or an ability aimed). The mode's leave clears the hover.
///
/// The hover counts down by the frame clock's step, whole: `GameMode::Update` (0x00694640) hands `UpdateCursorShape`
/// the `dt` `FrameUpdate` (0x005D7560) read of the frame timer, which the game's pause does not stop and its time
/// scale does not stretch, so a creature hovered while the game is paused is still looked at when its delay is over.
///
/// The creature under the cursor is read from the rules' objects first ([`cursor_spot`]); the hover's draws are the
/// world's random's.
pub(crate) fn controlled_look(
    In(spot): In<Option<(u32, bool)>>,
    frame: Res<Time<crate::frame::Frame>>,
    mut random: ResMut<paragon_core::random::Randoms>,
    controller: Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
    input: Res<paragon_core::input::InputState>,
    inputs: Option<Res<crate::input::Inputs>>,
    camera: Option<Res<crate::camera::GameCamera>>,
    under: Option<Res<UnderCursor>>,
    over: Option<Res<crate::ui::hud::PointerOverGui>>,
    cutoff: Option<Res<crate::camera::cutoff::Cutoff>>,
    controlled: Query<
        (Entity, Option<&Draws>, &Transform, Option<&HasFigure>),
        With<crate::movement::follow::Controlled>,
    >,
    ids: Query<&ObjectId>,
    mut figures: Query<(&FigureOf, &mut LookAt)>,
    mut state: Local<ControlledLookState>,
    mut resets: MessageWriter<ResetCursor>,
) {
    let dt = frame.delta_secs();
    let lead = controlled.iter().next();
    let camera = camera.as_deref().filter(|c| c.is_on());
    let active = controller.mode().is_explore_or_combat() && lead.is_some() && camera.is_some();
    let mut writes = [None; 2];
    let mut cursor_cleared = false;
    let mut offset = (0.0, 0.0);
    if let (true, Some((_, _, at, lead_figure)), Some(camera)) = (active, lead, camera) {
        let view = camera.eye_and_focus().map(|(eye, focus)| (focus - eye).core());
        let facing = orientation_of(at);
        let free_look = inputs
            .as_deref()
            .is_some_and(|i| i.is_down(paragon_core::input::tables::NumberedInput::FreeLookMode));
        // Combat's `UpdateLookAtOffset` does nothing (core's `GameMode::updates_look_at_offset`): the offset stays (0,
        // 0).
        if controller.mode().updates_look_at_offset() {
            // The pitch goes where the camera is above the roof cutoff over its focus (the controller's slot 0x38,
            // 0x0076F6E0, at 0x0070B91D), which is not the tactical view's flag; with no area's cutoff, the default's.
            let above = cutoff.as_deref().map_or_else(
                || crate::camera::cutoff::Cutoff::default().camera_above(camera),
                |c| c.camera_above(camera),
            );
            offset = controlled_look_offset(view, facing.core(), free_look, above);
        }
        // Whether the cursor's choice (0x0070F600) reaches the hover this frame, read as `input::cursor::choose` reads
        // it.
        let panning = inputs
            .as_deref()
            .is_some_and(|i| crate::input::cursor::panning(i, Some(camera)).is_some());
        let selecting = inputs
            .as_deref()
            .is_some_and(|i| i.is_down(paragon_core::input::tables::NumberedInput::PreSelection));
        let over_interface = over.as_deref().is_some_and(|o| o.over);
        let aiming = input.aim.is_in_targeting_mode();
        let object = match under.as_deref() {
            Some(UnderCursor::Object(_)) => Some(spot.is_some()),
            _ => None,
        };
        let hovered = match cursor_hover_step(panning, over_interface, object, selecting, aiming) {
            HoverStep::Untouched => None,
            HoverStep::Clear => state.hover.clear_cursor_look_target(),
            HoverStep::Hover => {
                let globals = lead_figure
                    .and_then(|figure| figures.get(figure.entity()).ok())
                    .map_or_else(Globals::shipped, |(_, look)| *look.look.globals());
                state.hover.update(dt, spot, &globals, &mut random)
            }
        };
        cursor_cleared |= hovered == Some(Slot2::Clear);
        writes[0] = hovered;
        let now = input.explore.selected_target;
        if now != state.last_selected {
            state.last_selected = now;
            writes[1] = Some(now.map_or(Slot2::Clear, Slot2::Set));
        }
    } else if std::mem::take(&mut state.was_active) {
        let cleared = state.hover.clear_cursor_look_target();
        cursor_cleared |= cleared.is_some();
        writes[0] = cleared;
    }
    // Clearing a remembered look target (0x0070BF00) also sets the GUI cursor to "standard", unlike the selected
    // target's change.
    if cursor_cleared {
        resets.write(ResetCursor);
    }
    state.was_active = active;
    let lead_entity = lead.map(|l| l.0);
    let lead_figure = lead.and_then(|l| l.3).map(HasFigure::entity);
    let lead_object = lead
        .and_then(|l| l.1)
        .and_then(|d| ids.get(d.0).ok())
        .map_or(OBJECT_INVALID, |id| id.0);
    if state.prev_lead != lead_figure {
        if let Some(old_figure) = state.prev_lead
            && let Ok((_, mut old_look)) = figures.get_mut(old_figure)
        {
            old_look.look.set_look_at_offset(0.0, 0.0);
        }
        state.prev_lead = lead_figure;
    }
    if let Some(figure) = lead_figure
        && let Ok((of, mut look)) = figures.get_mut(figure)
        && Some(of.0) == lead_entity
    {
        look.look.set_look_at_offset(offset.0, offset.1);
        for write in writes.into_iter().flatten() {
            look.look.set_cursor_target(lead_object, write);
        }
    }
}

/// The object under the cursor (+0xCC) where it is a creature, with whether it is stealthed by its word +0x7F0: what
/// [`controlled_look`]'s hover reads of the rules' objects.
pub(super) fn cursor_spot(
    objects: Res<Objects>,
    creatures: Query<&CreatureData>,
    under: Option<Res<UnderCursor>>,
) -> Option<(u32, bool)> {
    match under.as_deref() {
        Some(UnderCursor::Object(id)) => creatures
            .get(objects.entity(*id)?)
            .ok()
            .map(|o| (*id, o.concealment.stealthed())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Fixture: a frame clock's step.
    const FRAME: Duration = Duration::from_millis(33);

    /// While the app has no game clock at all (as a pause leaves it with no step), the controlled creature's look
    /// shall still run each frame from the frame clock. [GameMode::Update 0x00694640 -> UpdateCursorShape 0x0070F600
    /// with FrameUpdate's `dt`, 0x005D7560: the frame timer's, not the world timer's]
    #[test]
    fn the_controlled_look_reads_the_frame_clock_and_no_game_clock() {
        let mut app = App::new();
        crate::scripting::rules::rules_into(app.world_mut(), default());
        let mut frame = Time::<crate::frame::Frame>::default();
        frame.advance_by(FRAME);
        app.insert_resource(frame)
            .add_message::<ResetCursor>()
            .add_systems(Update, cursor_spot.pipe(controlled_look));
        // A reader of `Time` or `Time<Virtual>` would fail the system's parameters here: neither clock exists.
        assert!(app.world().get_resource::<Time>().is_none());
        assert!(app.world().get_resource::<Time<Virtual>>().is_none());
        app.update();
        assert_eq!(
            app.world().resource::<Time<crate::frame::Frame>>().delta(),
            FRAME,
            "the look leaves the frame clock as it found it"
        );
    }
}
