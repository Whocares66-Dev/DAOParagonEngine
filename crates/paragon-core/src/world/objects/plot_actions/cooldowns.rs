use super::PlotActions;
use crate::game::Game;
use crate::scripting::commands::Functions;

/// An action's cooldown (`ScriptBackend::ForScript_SETPLOTACTIONCOOLDOWN` 0x006FCF40).
#[derive(Clone, Debug, PartialEq)]
pub struct Cooldown {
    /// The seconds it was set to (+0x9C) and what is left (`CooldownTime`, +0xA0).
    pub total: f32,
    pub remaining: f32,
    /// `CooldownPercent` (+0xB0): the part left, 1 when set.
    pub percent: f32,
    /// The event sent when it ends (+0xC0), who sends it (+0xC4, the script's caller) and who gets it (+0xC8), and the
    /// script the event runs in place of the target's own (+0xCC), empty for none.
    pub event: i32,
    pub caller: u32,
    pub target: u32,
    pub script: String,
}

impl PlotActions {
    /// Part of `ScriptBackend::ForScript_SETPLOTACTIONCOOLDOWN`: `ForScript_SETPLOTACTIONCOOLDOWN` (0x006FCF40): for an
    /// action in the list and a time of 0 or more, the cooldown starts at that time, 1.0 of it left, with the event to
    /// send when it ends. Any other call does nothing.
    pub fn set_plot_action_cooldown(
        &mut self,
        id: i32,
        seconds: f32,
        event: i32,
        caller: u32,
        target: u32,
        script: &str,
    ) {
        if self.find_army_info_by_id(id).is_some() && seconds >= 0.0 {
            self.cooldowns.insert(
                id,
                Cooldown {
                    total: seconds,
                    remaining: seconds,
                    percent: 1.0,
                    event,
                    caller,
                    target,
                    script: script.to_owned(),
                },
            );
        }
    }
}

/// `CCModule::Update` (0x005FE800) as the mode's update reaches it: `GameMode::Update` (0x00694640) calls it only
/// where there is a module (0x006946AC) and the mode's slot 20 answers true (0x006946B9;
/// [`crate::gui::GameMode::updates_module`]), so not in a load, a full-screen screen or the party picker. It
/// updates the module's current area (`CCArea::Update` 0x0068AF30, which the app runs: the cutoff it hands the
/// scene is camera/cutoff.rs's, `RoomsSeen` and the rooms' fade are world/rooms.rs's, and its layout update is the
/// engine's own streaming of the area's chunks, which Bevy's assets replace) and then the army's cooldowns.
pub fn update_module(game: &mut Game<'_>, dt: f32) {
    if game.world.module() == crate::scripting::value::OBJECT_INVALID
        || !game.world.game_mode_controller().mode().updates_module()
    {
        return;
    }
    update_army_cooldowns(game, dt);
}

/// `ArmyControl::UpdateCooldowns` (0x006FC7B0, from `CCModule::Update` 0x005FE82E each frame): with the game not
/// paused (the client app's byte +0xD8: the pause, `CClientExoApp::SetPaused` 0x005D6740 writes it at 0x005D6769)
/// and a controlled creature, each action in the shown list (ArmyControl +0x68, the list `SetPlotActionSet`
/// 0x006FDB40 builds, read at 0x006FC7F2; not the whole table at +0x58, so an action not shown keeps its time) with
/// time left (0 < it, 0x006FC850) loses `dt` (never below 0) and its percent is what is left of the whole; one that
/// reaches 0 sends its event, at once (`AIMaster::DeliverNow(caller, target, 10, event)`), made by the controlled
/// creature (+0x24, 0x006FC97C), int 0 the action's id (its +0x5C, `SetInteger(0, ..)` 0x006FC9D7) and the script,
/// where it has one, the event's own script (+0x2C, 0x006FC9EC: where the wstring's length +0xE0 is not 0), run in
/// place of the target's. The cooldown stays at 0 afterwards, so the event is sent once.
pub(super) fn update_army_cooldowns(game: &mut Game<'_>, dt: f32) {
    if game.world.paused() {
        return;
    }
    let controlled = crate::game::party::selection::controlled(game.world.party_state());
    if game.world.get(controlled).is_none() {
        return;
    }
    // The list is read again at each step (0x006FCA1B): a script the event runs may change it.
    let mut i = 0;
    while let Some(&id) = game.world.plots().actions.shown.get(i) {
        i += 1;
        let Some(c) = game.world.plots_mut().actions.cooldowns.get_mut(&id) else {
            continue;
        };
        if c.remaining <= 0.0 {
            continue;
        }
        c.remaining = (c.remaining - dt).max(0.0);
        c.percent = c.remaining / c.total;
        // FLDZ; FCOMP of the new cooldown (not the fraction) at 0x006FC941: the event goes where it is exactly 0.
        if c.remaining != 0.0 {
            continue;
        }
        let mut e = crate::scripting::events::EventData::new(c.event);
        e.creator = controlled;
        e.data.set_ints(vec![id]);
        let script = c.script.clone();
        let target = c.target;
        // `AIMaster::DeliverNow(+0xC4, +0xC8, 10, event)` (0x006FCA11): processed before it returns, not queued.
        crate::scripting::delivery::through_functions(game, |f| f.run_event_script_with(target, e, Some(&script)));
    }
}

impl Functions<'_> {
    pub fn update_module(&mut self, dt: f32) {
        update_module(&mut self.game, dt);
    }
}
