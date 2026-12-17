//! The explore mode's input (`GameModeExplore`'s input part and its statics, which the combat mode shares by deriving
//! from it): what the gate's slots hold as the game moves between modes, the two seconds of filter after a conversation
//! or a cutscene, the move click's pressed byte, and the cursor's group each frame.
//!
//! What happens, in order:
//!
//! 1. **A mode switch** (`GameModeController::SwitchMode` 0x00641D30 calls the old mode's Leave, then the new one's
//!    Enter): the old mode's group leaves the gate's game-mode slot and the new one's goes in ([`mode_group`]). Leaving
//!    explore or combat (`GameModeExplore::Leave` 0x00711480) ends the aim unless the next mode is explore or combat,
//!    and pops the filter; entering them (`GameModeExplore::Enter` 0x0070E820) clears the pressed byte when coming from
//!    another mode, sets the filter's two seconds when coming from a conversation or a cutscene and pushes the filter
//!    while any time is left, and pushes the tutorial's group while a training is under way.
//! 2. **Each frame of the mode** (`GameModeExplore::Update` 0x00712F90): the aim is checked (`CheckTargeting`
//!    0x00711E80), then the filter's time runs down and the filter is popped when it runs out.
//! 3. **The messages of a click**, handled as they are dispatched, before the frame's update: the act button's press
//!    arms the move (`PreMoveCharacterToLocationMessage` 0x0070AAF0), its release walks to the ground under the cursor
//!    where it was armed (`MoveCharacterToLocationMessage` 0x0070C9A0). Which of them arrive is the cursor's group's
//!    doing.
//! 4. **The cursor's group** (`UpdateInputContext` 0x00710120, at the end of the update): chosen from what the pick
//!    found ([`explore_update_input_context`]); in every other mode only `CursorOverGUI` is given or taken
//!    (0x00694730).

use super::contexts::{ExploreCursor, explore_update_input_context, mode_group, update_input_context};
use super::modes::Slot;
use super::tables::Group;
use crate::game::Game;
use crate::game::party::follow::MovePressed;
use crate::gui::GameMode;
use crate::world::World;

/// The seconds the post-cutscene filter lasts: the float at 0x00B16154, stored to `s_postCutsceneInputFilterTimer` by
/// `GameModeExplore::Enter` (FLD 0x0070E975, FSTP 0x0070E97B).
pub const POST_CUTSCENE_FILTER_SECONDS: f32 = 2.0;

/// The explore mode's input state between frames: `s_movePressed` (0x00C35E77), `s_postCutsceneInputFilterTimer`, the
/// mode's pending target (+0xBC) and the target the cycling messages selected (`g_selectedTarget`).
#[derive(Clone, Debug, Default)]
pub struct ExploreInput {
    move_pressed: MovePressed,
    /// The filter's time left, seconds; 0 when it is not counting.
    filter_left: f32,
    /// `GameModeExplore` +0xBC (`GetTargetingStartObjectId` 0x0070C7D0 reads it): the controlled creature's last attack
    /// target. The mode's update stores the attack target whenever there is one ([`World::store_pending_target`]), and
    /// the mode's Enter (0x0070E820, which the combat mode's enter runs too) puts -1 in it.
    pending_target: Option<u32>,
    /// `g_selectedTarget` (0x00C06794): the object the target-cycling messages last selected
    /// (`GameModeExplore::SelectTarget` 0x0070D030), read by the actions on the selected target and the hover's and the
    /// look-at's slot 2.
    pub selected_target: Option<u32>,
}

/// What a release of the act button over the world does (`MoveCharacterToLocationMessage` 0x0070C9A0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MoveClick {
    /// The press was not seen (the pressed byte clear): the interface's "Click" alone
    /// ([`crate::game::party::follow::CLICK_SOUND`]).
    Click,
    /// The controlled creature walks to the ground point (`MoveTo` 0x0070BE80, the party's group move).
    Walk([f32; 3]),
    /// Armed, but no living controlled creature or no walkable ground: nothing.
    Nothing,
}

impl ExploreInput {
    /// Whether the act button's press armed the move (`s_movePressed`), for the cursor's pressed shapes.
    pub fn move_armed(&self) -> bool {
        self.move_pressed.armed()
    }

    /// The filter's time left, seconds.
    pub fn filter_left(&self) -> f32 {
        self.filter_left
    }

    /// The pending target (+0xBC), none for -1.
    pub fn pending_target(&self) -> Option<u32> {
        self.pending_target
    }
}

impl World {
    /// The input's share of a mode switch (`GameModeController::SwitchMode` 0x00641D30): the old mode's Leave, then the
    /// new one's Enter, on the gate and the explore mode's statics.
    pub(crate) fn switch_input_mode(&mut self, left: GameMode, entered: GameMode) {
        let level_up = self.interface().chargen.level_up;
        let training = self.interface().training_mode;
        let input = self.input_mut();
        // The old mode's Leave takes its group if it is still there. CharGen's takes only `GameModeCharGen` (the name
        // at 0x00B12FF0 pushed at 0x007196B7 for the `Deactivate` at 0x007196E6), so a level-up's stays until the next
        // enter replaces it. The conversation's is its leave's own, under its `began` byte
        // (`World::dialogue_mode_leave`).
        if let Some(group) = mode_group(left, false).filter(|_| left != GameMode::Dialog) {
            input.modes.deactivate(Slot::GameMode, group);
        }
        if left.is_explore_or_combat() {
            input.explore_leave(entered);
        }
        // The new mode's Enter puts its group (character creation's the level-up's where its byte +0x84 is set, the
        // test at 0x00719575). The conversation's enter puts none: its group goes on as its first line is shown
        // (`BeginConversation` 0x006913E0, the `Activate` at 0x00691716), which may be frames later or never.
        if let Some(group) = mode_group(entered, level_up).filter(|_| entered != GameMode::Dialog) {
            input.modes.activate(Slot::GameMode, group);
        }
        if entered.is_explore_or_combat() {
            input.explore_enter(left, training);
        }
    }

    /// The cursor's group for the frame (`GameMode` slot 0x74: `UpdateInputContext`), from what the pick found. In the
    /// explore and combat modes the group [`explore_update_input_context`] chooses goes in the cursor's slot, and the
    /// pressed byte is cleared where it says; in every other mode only `CursorOverGUI` is given or taken
    /// ([`update_input_context`], 0x00694730), so the group the explore mode left stays.
    pub fn update_cursor_input_context(&mut self, cursor: &ExploreCursor) {
        if !self.game_mode_controller().mode().is_explore_or_combat() {
            update_input_context(&mut self.input_mut().modes, cursor.over_gui);
            return;
        }
        let context = explore_update_input_context(self, cursor);
        if context.disarm {
            self.input_mut().explore.move_pressed.disarm();
        }
        self.input_mut().modes.activate(Slot::Cursor, context.group);
    }

    /// `PreMoveCharacterToLocationMessage` (0x0070AAF0): `s_movePressed = 1`.
    pub fn pre_move_character_to_location(&mut self) {
        self.input_mut().explore.move_pressed.press();
    }

    /// Part of `GameModeExplore::Update` (0x00712F90, 0x007130C0 to 0x007130E4, after `UpdateSelectedTargetMarker`):
    /// the controlled creature's attack target, where it has one (`AttackTargetById` != -1, the jump at 0x007130CF),
    /// stored as the pending target (+0xBC); with none the last one stays.
    pub fn store_pending_target(&mut self) {
        let controlled = crate::game::party::selection::controlled(self.party_state()); // 0x007130C0 and 0x007130D7
        let attack = crate::gui::explore_target_marker::attack_target(self, controlled); // 0x007130C8, 0x007130DF
        if let Some(target) = attack {
            self.input_mut().explore.pending_target = Some(target);
        }
    }

    /// `MoveCharacterToLocationMessage` (0x0070C9A0): with the pressed byte clear only the interface's "Click" plays;
    /// armed, the byte is cleared and the controlled creature, where there is one and it lives (slot 0x1D0 `IsDead`
    /// answering 0), walks to `ground`, the cursor's ground record (+0xD0) where its walkable byte (+0xD4) is set
    /// ([`crate::game::party::follow::move_destination`]).
    pub fn move_character_to_location(&mut self, ground: Option<([f32; 3], bool)>) -> MoveClick {
        if !self.input_mut().explore.move_pressed.release() {
            return MoveClick::Click;
        }
        let controlled = crate::game::party::selection::controlled(self.party_state());
        if self.get(controlled).is_none() || self.creature_dead(controlled) {
            return MoveClick::Nothing;
        }
        ground
            .and_then(|(at, walkable)| crate::game::party::follow::move_destination(at, walkable))
            .map_or(MoveClick::Nothing, MoveClick::Walk)
    }
}

/// `GameModeExplore::Update` (0x00712F90, which the combat mode's update 0x0076E6C0 runs first), its rules in the exe's
/// order: the aim checked (0x00711E80, [`super::aim::check_targeting`] with the tables `game` carries); the filter's time
/// run down by the mode's `dt` seconds, the game's pause not stopping it; the party's common attack target marked
/// (`UpdateSelectedTargetMarker` 0x00712700, at 0x007130B5); the controlled creature's attack target kept as the
/// pending target ([`World::store_pending_target`], 0x007130C0..0x007130E4); and `SetPaused(1, 0)` (0x00713135) where
/// one of the pausing inputs is down (`pausing`, [`super::target_mode_down`]: it only pauses).
///
/// Its parts the host carries out at their place in the frame, for they need the scene; each answers the scene's query
/// and hands it to core, which decides: the pick's countdown (`paragon_input::cursor::PickCountdowns::explore_update`)
/// and the pick (`UpdateCursor` 0x0070F270: the host's ray, core's [`crate::input::pick::pick`] with
/// [`crate::input::pick::object_verdict`] and [`crate::input::pick::update_cursor`]), the highlight on it
/// (`UpdateHighlightedObject` 0x0070D6E0, core's [`crate::input::pick::update_highlighted_object`]), the hover and the
/// glow (`UpdateHoverObject` 0x0070D170, core's `update_hover_object`; `UpdateGlow` 0x006965E0, core's
/// `object_glow_colour`), the box select (`UpdateDragSelect` 0x00712450, core's `DragSelect`, the host giving the
/// members' pixels), the steering (`UpdatePlayerSteering` 0x0070BE60) and the aim's mark (`UpdateAim` 0x00710F80, core's
/// `update_aim` and `mark_aimed_area`).
pub fn game_mode_explore_update(game: &mut Game<'_>, dt: f32, pausing: bool) {
    super::aim::check_targeting(game);
    game.world.input_mut().run_down_filter(dt);
    crate::gui::explore_target_marker::update_selected_target_marker(game.world, game.tables);
    game.world.store_pending_target();
    if pausing {
        game.world.set_paused(true, false);
    }
}

impl super::InputState {
    /// `GameModeExplore::Leave` (0x00711480), its input part: the aim ended unless the next mode is explore or combat
    /// (`EndTargeting` at 0x00711567, behind the tests at 0x00711555 and 0x00711559), and the filter popped
    /// (0x00711640), its time left as it is. The explore group's own `Deactivate` (0x0071153F) is the switch's
    /// ([`mode_group`]). Its part the host's: the glow put out (`ClearAllGlow`, `SetHoverObject(-1)`, the
    /// `DisableObjectGlowMessage` handler: render/glow.rs's `ObjectGlow::leave_explore`, on the switch's message).
    fn explore_leave(&mut self, entered: GameMode) {
        if !entered.is_explore_or_combat() {
            self.aim.end();
        }
        self.modes.pop(Group::PostCutsceneInputFilter);
    }

    /// Part of `GameModeExplore::Enter` (0x0070E820), its input part: the pending target forgotten from whatever mode
    /// (0x0070E92F: `MOV [ESI+0xBC], -1`); from a mode other than explore or combat (0x0070E92D) the pressed byte
    /// cleared (0x0070E943); from a conversation (4) or a cutscene (5) the filter's time set (0x0070E96B, 0x0070E97B),
    /// and the filter pushed whenever time is left (0x0070E9B4), so time left from an earlier entry pushes it again;
    /// the tutorial's group pushed while a training is under way (0x0070EA6D). The look target it forgets there
    /// (0x0070E93E) is already gone, the leave having cleared it.
    fn explore_enter(&mut self, left: GameMode, training: i32) {
        self.explore.pending_target = None;
        if !left.is_explore_or_combat() {
            self.explore.move_pressed.disarm();
        }
        if left.is_dialog_or_cutscene() {
            self.explore.filter_left = POST_CUTSCENE_FILTER_SECONDS;
        }
        if self.explore.filter_left > 0.0 {
            self.modes.push(Group::PostCutsceneInputFilter);
        }
        if training != 0 {
            self.modes.push(Group::TrainingTutorialMode);
        }
    }

    /// The filter's time run down (0x00712FD4 to 0x00713023): while it is counting it loses `dt`, and the frame that
    /// leaves it at 0 or below pops the filter and stores 0.
    fn run_down_filter(&mut self, dt: f32) {
        if self.explore.filter_left == 0.0 {
            return;
        }
        self.explore.filter_left -= dt;
        if self.explore.filter_left <= 0.0 {
            self.modes.pop(Group::PostCutsceneInputFilter);
            self.explore.filter_left = 0.0;
        }
    }
}

impl World {
    /// `CCCreature::RefreshInputEffectGroups` (0x0069F200,
    /// [`crate::game::creature_update::refresh_input_effect_groups`]) on the gate for each creature the party asked it
    /// of since the last call ([`crate::game::party::selection::take_input_group_refreshes`]); `data` the install's
    /// tables.
    pub fn refresh_input_effect_groups(&mut self, data: &dyn crate::world::game::Data) {
        let refreshes = crate::game::party::selection::take_input_group_refreshes(self);
        if refreshes.is_empty() {
            return;
        }
        let mut modes = std::mem::take(&mut self.input_mut().modes);
        for id in refreshes {
            crate::game::creature_update::refresh_input_effect_groups(self, data, id, &mut modes);
        }
        self.input_mut().modes = modes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a training session's number.
    const SESSION: i32 = 3;

    /// A world in `mode`, entered as the game enters one.
    fn world_in(mode: GameMode) -> World {
        let mut w = World::default();
        if w.game_mode_controller().mode() != mode {
            w.enter_mode(mode);
        }
        w
    }

    fn filtered(w: &World) -> bool {
        w.input().modes.is_pushed(Group::PostCutsceneInputFilter)
    }

    /// `GameModeExplore::Enter` after a conversation (4, 0x0070E96B) or a cutscene (5, 0x0070E970) sets the timer and
    /// pushes the filter (0x0070E9B4); from a screen nothing.
    #[test]
    fn entering_explore_from_a_conversation_or_cutscene_filters_the_input() {
        for from in [GameMode::Dialog, GameMode::Cutscene] {
            let mut w = World::default();
            w.switch_input_mode(from, GameMode::Explore);
            assert!(filtered(&w), "{from:?}");
            assert_eq!(w.input().explore.filter_left(), POST_CUTSCENE_FILTER_SECONDS);
        }
        let mut w = World::default();
        w.switch_input_mode(GameMode::Gui, GameMode::Explore);
        assert!(!filtered(&w));
    }

    /// From a mode not 4 or 5 the filter is pushed only with time left (0x0070E983-0x0070E990): left from an earlier
    /// entry (the timer runs only in the explore update), pushed again; the leave (0x00711640) pops it and keeps the
    /// time.
    #[test]
    fn time_left_from_an_earlier_entry_filters_again() {
        let mut w = World::default();
        w.switch_input_mode(GameMode::Cutscene, GameMode::Explore);
        w.switch_input_mode(GameMode::Explore, GameMode::Gui);
        assert!(!filtered(&w), "the leave pops it");
        w.switch_input_mode(GameMode::Gui, GameMode::Explore);
        assert!(filtered(&w), "the 2 s are still left");
    }

    /// `GameModeExplore::Update` (0x00712FD4 to 0x00713023): the timer loses each frame's dt; while above 0 the filter
    /// stays, the frame that leaves it at 0 pops it, and it is stored back at 0, so a later entry pushes nothing.
    #[test]
    fn the_filter_runs_out_after_two_seconds_of_the_mode() {
        let mut w = world_in(GameMode::Explore);
        w.switch_input_mode(GameMode::Dialog, GameMode::Explore);
        w.input_mut().run_down_filter(POST_CUTSCENE_FILTER_SECONDS / 2.0);
        assert!(filtered(&w), "half the time left");
        w.input_mut().run_down_filter(POST_CUTSCENE_FILTER_SECONDS / 2.0);
        assert!(!filtered(&w), "at 0 the group is popped");
        assert_eq!(w.input().explore.filter_left(), 0.0);
        w.switch_input_mode(GameMode::Explore, GameMode::Gui);
        w.switch_input_mode(GameMode::Gui, GameMode::Explore);
        assert!(!filtered(&w));
    }

    /// `GameModeExplore::Leave` (0x00711480, the tests at 0x0071154F): leaving for any mode but explore or combat ends
    /// the aim; explore to combat keeps it.
    #[test]
    fn leaving_explore_for_another_mode_ends_the_aim() {
        let request = || crate::gui::explore_targeting::ScriptTarget {
            target_type: 0x20,
            event: 1,
            caller: 0,
            receiver: 0,
            text: String::new(),
            size: 1.0,
        };
        let mut w = World::default();
        w.input_mut().aim.begin_script_targeting(request());
        w.switch_input_mode(GameMode::Explore, GameMode::Combat);
        assert!(w.input().aim.is_in_targeting_mode(), "explore to combat keeps it");
        w.switch_input_mode(GameMode::Combat, GameMode::Gui);
        assert!(!w.input().aim.is_in_targeting_mode(), "combat to a screen ends it");
        assert_eq!(
            w.input_mut().aim.take_ended_cursor(),
            Some(crate::input::cursor::STANDARD)
        );
    }

    /// `GameModeExplore::Enter` (0x0070E92D-0x0070E943): from any mode but explore and combat the pressed byte is
    /// cleared; from either it stays.
    #[test]
    fn entering_explore_from_another_mode_forgets_the_press() {
        let mut w = World::default();
        w.pre_move_character_to_location();
        w.switch_input_mode(GameMode::Explore, GameMode::Combat);
        assert!(w.input().explore.move_armed());
        w.switch_input_mode(GameMode::Dialog, GameMode::Explore);
        assert!(!w.input().explore.move_armed());
    }

    /// The enter pushes `TrainingTutorialMode` while a training is under way (0x0070EA6D), in explore and in combat.
    #[test]
    fn entering_explore_during_a_training_pushes_the_tutorials_group() {
        let mut w = World::default();
        w.interface_mut().training_mode = SESSION;
        w.switch_input_mode(GameMode::Gui, GameMode::Combat);
        assert!(w.input().modes.is_pushed(Group::TrainingTutorialMode));
    }

    /// Each mode's Leave takes its group from the game mode's slot and the next one's Enter puts its own; the combat
    /// mode's group is its own though its enter runs explore's.
    #[test]
    fn a_switch_moves_the_game_mode_slot_to_the_new_modes_group() {
        let mut w = World::default();
        w.switch_input_mode(GameMode::Invalid, GameMode::Explore);
        assert!(
            w.input()
                .modes
                .allows_input(crate::input::tables::NumberedInput::MoveCharacterForward)
        );
        w.switch_input_mode(GameMode::Explore, GameMode::Combat);
        assert_eq!(w.input().modes.slot(Slot::GameMode), Some(Group::GameModeCombat.into()));
        w.switch_input_mode(GameMode::Combat, GameMode::Dialog);
        assert_eq!(
            w.input().modes.slot(Slot::GameMode),
            None,
            "the conversation's group waits for its begin"
        );
        w.switch_input_mode(GameMode::Dialog, GameMode::Loading);
        assert_eq!(w.input().modes.slot(Slot::GameMode), None, "loading has no group");
    }

    /// `GameModeExplore::Enter` (0x0070E820, 0x0070E92F: `MOV [ESI+0xBC], -1`) forgets the pending target, the combat
    /// mode's enter too (it runs the explore mode's).
    #[test]
    fn game_mode_explore_enter_0x0070e820_forgets_the_pending_target() {
        let mut w = World::default();
        w.input_mut().explore.pending_target = Some(5);
        w.switch_input_mode(GameMode::Explore, GameMode::Dialog);
        assert_eq!(w.input().explore.pending_target(), Some(5), "not in explore: kept");
        w.switch_input_mode(GameMode::Dialog, GameMode::Explore);
        assert_eq!(w.input().explore.pending_target(), None);
        w.input_mut().explore.pending_target = Some(5);
        w.switch_input_mode(GameMode::Explore, GameMode::Combat);
        assert_eq!(w.input().explore.pending_target(), None);
    }

    /// `GameModeExplore::Update` (0x00712F90, 0x007130C0 to 0x007130E4): the controlled creature's attack target is
    /// stored as the pending target (+0xBC) each frame it has one; with none (-1, the jump at 0x007130CF) the last one
    /// stays.
    #[test]
    fn game_mode_explore_update_0x00712f90_stores_the_controlled_creatures_attack_target() {
        let mut w = World::default();
        let hero = w.hero();
        crate::game::party::selection::set_selection(&mut w, hero, false);
        let set = |w: &mut World, target: Option<u32>| {
            w.creature_mut(hero).unwrap().combat.set_attack_target(target);
        };
        w.store_pending_target();
        assert_eq!(w.input().explore.pending_target(), None);
        set(&mut w, Some(9));
        w.store_pending_target();
        assert_eq!(w.input().explore.pending_target(), Some(9));
        set(&mut w, Some(12));
        w.store_pending_target();
        assert_eq!(w.input().explore.pending_target(), Some(12));
        set(&mut w, None);
        w.store_pending_target();
        assert_eq!(
            w.input().explore.pending_target(),
            Some(12),
            "no attack target: the last one stays"
        );
    }

    /// `MoveCharacterToLocationMessage` (0x0070C9A0): unarmed, the Click; armed, a walk to walkable ground with a
    /// living controlled creature, and the byte cleared, so a second release clicks.
    #[test]
    fn a_release_walks_only_after_its_press_over_walkable_ground() {
        let mut w = World::default();
        let hero = w.hero();
        crate::game::party::selection::restore_selected(&mut w, hero, crate::scripting::value::OBJECT_INVALID);
        crate::test_support::set_health(&mut w, hero, 10.0);
        let at = [1.0, 2.0, 0.0];
        assert_eq!(w.move_character_to_location(Some((at, true))), MoveClick::Click);
        w.pre_move_character_to_location();
        assert_eq!(w.move_character_to_location(Some((at, true))), MoveClick::Walk(at));
        assert_eq!(w.move_character_to_location(Some((at, true))), MoveClick::Click);
        w.pre_move_character_to_location();
        assert_eq!(w.move_character_to_location(Some((at, false))), MoveClick::Nothing);
        w.pre_move_character_to_location();
        crate::test_support::set_health(&mut w, hero, 0.0);
        assert_eq!(w.move_character_to_location(Some((at, true))), MoveClick::Nothing);
    }
}
