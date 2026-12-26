//! Optional tap-to-toggle latch for object highlighting (#639).
//!
//! When **Options → Paragon → Gameplay → Tap to highlight** is enabled, a short tap (< 500 ms) of the highlight key
//! latches [`ObjectGlow::key`] on until the next press, while holding the key longer still highlights only while held.
//! Leaving explore or combat (conversations, cutscenes, menus) turns highlights off as in vanilla, and returning
//! restores a latched highlight; synthetic releases caused by losing window focus (such as Alt+Tab) never count as a
//! tap, and gamepad toggle messages continue to control the glow directly.

use std::time::Duration;

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use paragon_core::input::tables::NumberedInput;

use super::ObjectGlow;
use crate::input::{Inputs, KeyMessage};

/// Longest highlight-key press duration that counts as a tap.
pub(crate) const TAP_MAX_DURATION: Duration = Duration::from_millis(500);

/// Tracks the **Tap to highlight** option and active keyboard latch state.
#[derive(Resource, Default)]
pub(crate) struct GlowLatch {
    enabled: bool,
    on: bool,
    /// Elapsed real time when the highlight key went down for a press that began with the latch off.
    pressed: Option<Duration>,
    /// Whether `ObjectGlowEnabled` was down in the previous frame, used to distinguish keyboard releases from
    /// single-message gamepad toggles.
    down: bool,
}

impl GlowLatch {
    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    pub(crate) fn is_latched(&self) -> bool {
        self.on
    }

    pub(crate) fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.on = false;
            self.pressed = None;
        }
    }
}

/// Runs right after `highlight_key`: applies tap-to-toggle latching when enabled while preserving hold-to-highlight,
/// ignoring focus-loss releases (such as Alt+Tab), and respecting gamepad toggles.
pub(crate) fn latch_key(
    mut messages: MessageReader<KeyMessage>,
    inputs: Res<Inputs>,
    windows: Query<&Window, With<PrimaryWindow>>,
    time: Option<Res<Time<Real>>>,
    mut latch: ResMut<GlowLatch>,
    mut glow: ResMut<ObjectGlow>,
) {
    let down = inputs.is_down(NumberedInput::ObjectGlowEnabled);
    let sent: Vec<bool> = messages
        .read()
        .filter_map(|m| match *m {
            KeyMessage::ObjectGlow(on) => Some(on),
            _ => None,
        })
        .collect();
    let now = time.map_or(Duration::ZERO, |t| t.elapsed());
    // A press and a release in one frame are a quick tap; the gamepad sends one message per press.
    let key = down || latch.down || sent.len() > 1;
    for on in sent {
        if !key {
            // The gamepad's toggle has the last word.
            latch.on &= on;
        } else if on {
            latch.pressed = (!latch.on).then_some(now);
            latch.on = false;
            glow.key = latch.pressed.is_some();
        } else {
            let tapped = latch
                .pressed
                .take()
                .is_some_and(|at| now.saturating_sub(at) < TAP_MAX_DURATION);
            // Focus loss (e.g. Alt+Tab) synthesizes a key release, which must not count as a tap.
            latch.on |= tapped && latch.enabled && windows.iter().all(|w| w.focused);
            glow.key = latch.on;
        }
    }
    latch.down = down;
}

/// Runs right after `glow::enter_explore`: restores latched highlights when returning to explore or combat.
pub(super) fn enter_explore(mut latch: ResMut<GlowLatch>, inputs: Res<Inputs>, mut glow: ResMut<ObjectGlow>) {
    latch.down = inputs.is_down(NumberedInput::ObjectGlowEnabled);
    glow.key |= latch.on;
}

/// Runs right after `glow::leave_explore`: cancels any in-progress press so a press cut short is no tap.
pub(super) fn leave_explore(mut latch: ResMut<GlowLatch>) {
    latch.pressed = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::glow::{
        enter_explore as glow_enter_explore, highlight_key, leave_explore as glow_leave_explore,
    };
    use paragon_core::gui::GameMode;

    fn test_app(enabled: bool) -> App {
        let mut world = paragon_core::world::World::default();
        world.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        let mut app = App::new();
        world.move_into(app.world_mut());
        let mut latch = GlowLatch::default();
        latch.set_enabled(enabled);
        app.insert_resource(Inputs::default())
            .insert_resource(Time::<Real>::default())
            .init_resource::<ObjectGlow>()
            .insert_resource(latch)
            .add_message::<KeyMessage>()
            .add_plugins(crate::modes::ModesPlugin)
            .add_systems(Update, (highlight_key, latch_key).chain())
            .add_systems(
                OnEnter(crate::modes::ExploreOrCombat),
                (glow_enter_explore, enter_explore).chain(),
            )
            .add_systems(
                OnExit(crate::modes::ExploreOrCombat),
                (glow_leave_explore, leave_explore).chain(),
            );
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.update();
        app
    }

    fn advance_time(app: &mut App, delta: Duration) {
        app.world_mut().resource_mut::<Time<Real>>().advance_by(delta);
    }

    fn key_down(app: &mut App) {
        app.world_mut()
            .resource_mut::<Inputs>()
            .hold(NumberedInput::ObjectGlowEnabled);
        app.world_mut().write_message(KeyMessage::ObjectGlow(true));
        app.update();
    }

    fn key_up(app: &mut App) {
        app.world_mut()
            .resource_mut::<Inputs>()
            .release(NumberedInput::ObjectGlowEnabled);
        app.world_mut().write_message(KeyMessage::ObjectGlow(false));
        app.update();
    }

    fn enter_mode(app: &mut App, mode: GameMode) -> bool {
        crate::modes::enter_for_test(app.world_mut(), mode);
        app.update();
        app.world().resource::<ObjectGlow>().key
    }

    #[test]
    fn disabled_keeps_vanilla_hold_behavior() {
        let mut app = test_app(false);
        key_down(&mut app);
        assert!(app.world().resource::<ObjectGlow>().key);
        advance_time(&mut app, Duration::from_millis(100));
        key_up(&mut app);
        assert!(!app.world().resource::<ObjectGlow>().key);
        assert!(!app.world().resource::<GlowLatch>().is_latched());
    }

    #[test]
    fn short_tap_toggles_highlights_on_and_next_tap_turns_them_off() {
        let mut app = test_app(true);

        // First tap latches highlights on.
        key_down(&mut app);
        assert!(app.world().resource::<ObjectGlow>().key);
        advance_time(&mut app, Duration::from_millis(150));
        key_up(&mut app);
        assert!(app.world().resource::<ObjectGlow>().key);
        assert!(app.world().resource::<GlowLatch>().is_latched());

        // Subsequent frames keep highlights on.
        advance_time(&mut app, Duration::from_secs(2));
        app.update();
        assert!(app.world().resource::<ObjectGlow>().key);

        // Second press turns highlights off immediately and stays off on release.
        key_down(&mut app);
        assert!(!app.world().resource::<ObjectGlow>().key);
        assert!(!app.world().resource::<GlowLatch>().is_latched());
        advance_time(&mut app, Duration::from_millis(100));
        key_up(&mut app);
        assert!(!app.world().resource::<ObjectGlow>().key);
        assert!(!app.world().resource::<GlowLatch>().is_latched());
    }

    #[test]
    fn same_frame_tap_toggles_on_then_off() {
        let mut app = test_app(true);

        app.world_mut().write_message(KeyMessage::ObjectGlow(true));
        app.world_mut().write_message(KeyMessage::ObjectGlow(false));
        app.update();
        assert!(app.world().resource::<ObjectGlow>().key);
        assert!(app.world().resource::<GlowLatch>().is_latched());

        app.world_mut().write_message(KeyMessage::ObjectGlow(true));
        app.world_mut().write_message(KeyMessage::ObjectGlow(false));
        app.update();
        assert!(!app.world().resource::<ObjectGlow>().key);
        assert!(!app.world().resource::<GlowLatch>().is_latched());
    }

    #[test]
    fn long_hold_turns_off_on_release() {
        let mut app = test_app(true);

        key_down(&mut app);
        assert!(app.world().resource::<ObjectGlow>().key);
        advance_time(&mut app, TAP_MAX_DURATION);
        key_up(&mut app);
        assert!(!app.world().resource::<ObjectGlow>().key);
        assert!(!app.world().resource::<GlowLatch>().is_latched());
    }

    #[test]
    fn mode_transition_hides_and_restores_latched_highlights_and_cancels_partial_press() {
        let mut app = test_app(true);

        // Latch highlights on.
        key_down(&mut app);
        advance_time(&mut app, Duration::from_millis(100));
        key_up(&mut app);
        assert!(app.world().resource::<ObjectGlow>().key);

        // Leaving explore for dialog/cutscene/menu clears highlights, returning restores them.
        assert!(!enter_mode(&mut app, GameMode::Dialog));
        assert!(enter_mode(&mut app, GameMode::Explore));
        assert!(!enter_mode(&mut app, GameMode::Cutscene));
        assert!(enter_mode(&mut app, GameMode::Combat));

        // Turn off, then start a press that gets cut short by leaving explore: releasing afterward must not latch.
        key_down(&mut app);
        key_up(&mut app);
        assert!(!app.world().resource::<ObjectGlow>().key);

        key_down(&mut app);
        assert!(app.world().resource::<ObjectGlow>().key);
        assert!(!enter_mode(&mut app, GameMode::Dialog));
        assert!(enter_mode(&mut app, GameMode::Explore));
        advance_time(&mut app, Duration::from_millis(50));
        key_up(&mut app);
        assert!(!app.world().resource::<ObjectGlow>().key);
        assert!(!app.world().resource::<GlowLatch>().is_latched());
    }

    #[test]
    fn unfocused_release_such_as_alt_tab_does_not_latch() {
        let mut app = test_app(true);

        key_down(&mut app);
        assert!(app.world().resource::<ObjectGlow>().key);
        advance_time(&mut app, Duration::from_millis(80));
        let mut windows = app.world_mut().query_filtered::<&mut Window, With<PrimaryWindow>>();
        for mut window in windows.iter_mut(app.world_mut()) {
            window.focused = false;
        }
        key_up(&mut app);
        assert!(!app.world().resource::<ObjectGlow>().key);
        assert!(!app.world().resource::<GlowLatch>().is_latched());
    }

    #[test]
    fn gamepad_toggle_continues_working_and_clears_keyboard_latch_when_turning_off() {
        let mut app = test_app(true);

        // Gamepad turns glow on (single message, keyboard key not held).
        app.world_mut().write_message(KeyMessage::ObjectGlow(true));
        app.update();
        assert!(app.world().resource::<ObjectGlow>().key);
        assert!(!app.world().resource::<GlowLatch>().is_latched());

        // Gamepad turns glow off.
        app.world_mut().write_message(KeyMessage::ObjectGlow(false));
        app.update();
        assert!(!app.world().resource::<ObjectGlow>().key);

        // Keyboard latches glow on, then gamepad turns it off: latch must clear too so it stays off after dialog.
        key_down(&mut app);
        advance_time(&mut app, Duration::from_millis(100));
        key_up(&mut app);
        assert!(app.world().resource::<GlowLatch>().is_latched());

        app.world_mut().write_message(KeyMessage::ObjectGlow(false));
        app.update();
        assert!(!app.world().resource::<ObjectGlow>().key);
        assert!(!app.world().resource::<GlowLatch>().is_latched());
        assert!(!enter_mode(&mut app, GameMode::Dialog));
        assert!(!enter_mode(&mut app, GameMode::Explore));
    }
}
