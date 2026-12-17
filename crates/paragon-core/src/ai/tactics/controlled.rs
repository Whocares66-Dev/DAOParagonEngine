//! Controlled-character combat tactics option (`Gameplay` -> `Controlled character tactics`).
//!
//! In vanilla Dragon Age, `rules_core.ncs`'s `AI_DetermineCombatRound` checks `IsControlled(OBJECT_SELF)`
//! and skips the tactics table for the controlled character, running only partial auto-attack continuation.
//! When [`ControlledTactics`] is enabled (default `false`):
//!
//! 1. During `EVENT_TYPE_COMMAND_COMPLETE` for an active, living, controlled party member in combat (with
//!    party AI enabled and Hold Position off), `IsControlled(OBJECT_SELF)` answers `0` so vanilla
//!    `rules_core.ncs` runs its own tactics loop unmodified. Every other script, event, and non-self call
//!    still sees the true controlled state.
//! 2. At the end of a creature's update (`after_statue_block`, immediately before the command step), if a
//!    controlled party member is completely idle in combat (`current.is_none() && commands.is_empty()`),
//!    we deliver a synthetic `EVENT_TYPE_COMMAND_COMPLETE` (`WAIT`, `SUCCESSFUL`) so tactics kick in
//!    promptly when combat starts, when another ally pulls aggro, after weapon-draw animations (which do
//!    not emit `COMMAND_COMPLETE`), or when toggled on mid-combat — without ever interrupting player
//!    commands or WASD movement.
//!
//! Workaround, owed a root-cause fix: the same poke goes, whatever the option, to an active member deselected in combat
//! or idle after a silent command (`on_selection_changed`, `on_silent_command_finished`), added against followers
//! standing still in combat (`01d907f71`, `33a7a18d0`). The exe sends no such event: `COMMAND_COMPLETE` is raised only by
//! `CSCommandHandler::EndShared` (0x00746900) for a command whose `signalComplete` is set; `CCPlayer::SetControlled`
//! (0x0069D540) only updates the AI levels (`CCCreature::UpdateAILevel` 0x006A53E0); the weapon draw is queued with the
//! byte clear (`RecheckWeaponsDrawn` 0x006A8580). It goes once the event that should wake such a follower is found.

use std::collections::{BTreeMap, BTreeSet};

use crate::ai::tactics::party_tactics::PartyTactics;
use crate::game::Game;
use crate::game::commands::{COMMAND_COMPLETE, PATH_ACTION_REQUIRED};
use crate::game::party::{membership, selection};
use crate::gui::GameMode;
use crate::scripting::event_types::command_complete;
use crate::scripting::events::{Dispatched, run_event_now};
use crate::world::World;

/// Minimum interval (world ms) between synthetic idle pokes for the same creature so disabled/stunned
/// creatures that reject commands do not re-run `rules_core` every frame.
const POKE_INTERVAL_MS: i64 = 250;

/// Engine gameplay option enabling automatic party tactics for the controlled character(s) during combat.
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct ControlledTactics {
    enabled: bool,
    last_poke_ms: BTreeMap<u32, i64>,
    /// Active party members recently deselected during combat that need a synthetic `COMMAND_COMPLETE`
    /// if they become idle so regular companion tactics resume immediately instead of leaving them frozen.
    resume_uncontrolled: BTreeSet<u32>,
}

impl ControlledTactics {
    /// Whether controlled-character tactics are enabled (default `false`, preserving vanilla behavior).
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Enables or disables controlled-character tactics. Enabling clears any poke throttle so an idle
    /// controlled character in combat responds on the next tick.
    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled != enabled {
            self.enabled = enabled;
            self.last_poke_ms.clear();
        }
    }

    /// Clears per-creature poke timestamps when unloading a module so stale object IDs cannot throttle a new session.
    pub(crate) fn clear_pokes(&mut self) {
        self.last_poke_ms.clear();
        self.resume_uncontrolled.clear();
    }

    #[cfg(test)]
    pub(crate) fn has_pokes(&self) -> bool {
        !self.last_poke_ms.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn record_poke_for_test(&mut self, creature: u32, ms: i64) {
        self.last_poke_ms.insert(creature, ms);
    }
}

impl World {
    /// Whether controlled-character combat tactics are enabled.
    pub fn controlled_tactics(&self) -> bool {
        self.ecs().resource::<ControlledTactics>().enabled()
    }

    /// Enables or disables controlled-character combat tactics.
    pub fn set_controlled_tactics(&mut self, enabled: bool) {
        self.ecs_mut().resource_mut::<ControlledTactics>().set_enabled(enabled);
    }
}

/// Records party members deselected during combat so regular companion tactics kick back in if they are
/// (or become) idle after losing player control.
pub(crate) fn on_selection_changed(world: &mut World, previous: &[u32], current: &[u32]) {
    let combat_mode = world.game_mode_controller().mode() == GameMode::Combat;
    let deselected: Vec<u32> = previous
        .iter()
        .copied()
        .filter(|id| {
            !current.contains(id)
                && membership::is_active_party_member(world, *id)
                && (combat_mode || world.creature(*id).is_some_and(|c| c.combat.is_in_combat()))
        })
        .collect();
    let mut state = world.ecs_mut().resource_mut::<ControlledTactics>();
    for &id in current {
        state.resume_uncontrolled.remove(&id);
    }
    for id in deselected {
        state.resume_uncontrolled.insert(id);
        state.last_poke_ms.remove(&id);
    }
}

/// Marks an uncontrolled active party member whose silent command (such as a weapon-draw `SHEATHING`
/// queued on entering combat) finished with an empty queue so `poke_if_idle` resumes its combat tactics.
pub(crate) fn on_silent_command_finished(world: &mut World, object: u32) {
    if !membership::is_active_party_member(world, object)
        || selection::selection(world).contains(&object)
        || !world.creature(object).is_some_and(|c| c.combat.is_in_combat())
        || world
            .orders(object)
            .is_some_and(|orders| orders.current.is_some() || !orders.commands.is_empty())
    {
        return;
    }
    let mut state = world.ecs_mut().resource_mut::<ControlledTactics>();
    state.resume_uncontrolled.insert(object);
    state.last_poke_ms.remove(&object);
}

/// Whether `creature` is currently eligible for automatic controlled-character combat tactics.
pub(crate) fn is_active_for(world: &World, creature: u32) -> bool {
    world.controlled_tactics()
        && world.game_mode_controller().mode() == GameMode::Combat
        && !world.party_state().hold
        && selection::selection(world).contains(&creature)
        && membership::is_active_party_member(world, creature)
        && PartyTactics::of(world, creature).is_some_and(PartyTactics::party_ai)
        && world.creature(creature).is_some_and(|c| c.combat.is_in_combat())
        && world.activity(creature).is_some_and(|a| a.active)
        && !world.is_dead(creature)
}

/// Whether an uncontrolled active party member that recently left player control during combat should be
/// poked when idle so regular companion tactics resume (respecting the tactics menu enable toggle and
/// Hold Position).
fn should_resume_uncontrolled(world: &World, creature: u32) -> bool {
    world.game_mode_controller().mode() == GameMode::Combat
        && !world.party_state().hold
        && !selection::selection(world).contains(&creature)
        && world
            .ecs()
            .resource::<ControlledTactics>()
            .resume_uncontrolled
            .contains(&creature)
        && membership::is_active_party_member(world, creature)
        && PartyTactics::of(world, creature).is_some_and(PartyTactics::party_ai)
        && world.activity(creature).is_some_and(|a| a.active)
        && !world.is_dead(creature)
}

/// Whether `IsControlled(target)` called by `caller` should answer `0` so vanilla `rules_core` evaluates
/// tactics for the controlled character.
///
/// Improvement over the exe, an option off by default (PROTECTED_IMPROVEMENTS A41): `ISCONTROLLED` (0x00660C90) reads
/// the controlled id alone; with "Controlled character tactics" on, the controlled creature's own completion reads
/// itself uncontrolled so its tactics run.
///
/// Scoped strictly to `caller == target` inside `EVENT_TYPE_COMMAND_COMPLETE` (excluding
/// `COMMAND_FAILED_PATH_ACTION_REQUIRED` blocked-door handling), leaving all plot scripts, cutscenes,
/// perception barks, command-pending handlers, and cross-creature queries untouched.
pub(crate) fn override_is_controlled(world: &World, caller: u32, target: u32) -> bool {
    if caller != target || !is_active_for(world, target) {
        return false;
    }
    let Some(event) = world
        .script_state(caller)
        .and_then(crate::world::state::script_variables::ScriptState::current_event_ref)
    else {
        return false;
    };
    event.kind == COMMAND_COMPLETE && event.data.ints().get(1).copied() != Some(PATH_ACTION_REQUIRED)
}

/// If `creature` is an eligible controlled party member (with controlled tactics enabled) or a recently
/// deselected party member standing completely idle in combat, delivers a synthetic
/// `EVENT_TYPE_COMMAND_COMPLETE` so `rules_core`'s tactics loop kicks in immediately.
pub(crate) fn poke_if_idle(game: &mut Game<'_>, creature: u32, done: &mut Dispatched) {
    if game.world.game_mode_controller().mode() != GameMode::Combat {
        let mut state = game.world.ecs_mut().resource_mut::<ControlledTactics>();
        if !state.resume_uncontrolled.is_empty() {
            state.resume_uncontrolled.clear();
        }
        return;
    }
    let resuming_uncontrolled = should_resume_uncontrolled(game.world, creature);
    if !is_active_for(game.world, creature) && !resuming_uncontrolled {
        return;
    }
    let idle = game
        .world
        .orders(creature)
        .is_some_and(|orders| orders.current.is_none() && orders.commands.is_empty());
    if !idle {
        return;
    }
    let now = game.world.world_ms();
    {
        let mut state = game.world.ecs_mut().resource_mut::<ControlledTactics>();
        if let Some(&last) = state.last_poke_ms.get(&creature)
            && now >= last
            && now.saturating_sub(last) < POKE_INTERVAL_MS
        {
            return;
        }
        state.last_poke_ms.insert(creature, now);
    }

    let ev = command_complete::successful_wait(creature);
    if let Some(scripts) = game.scripts.as_deref_mut() {
        run_event_now(game.world, scripts, game.tables, done, creature, ev);
    } else if game.world.has_script_host() {
        game.world.deliver_now(creature, ev, None);
        done.absorb(game.world.take_delivered_now());
    }
    if resuming_uncontrolled {
        let now_busy = game
            .world
            .orders(creature)
            .is_some_and(|orders| orders.current.is_some() || !orders.commands.is_empty());
        if now_busy {
            game.world
                .ecs_mut()
                .resource_mut::<ControlledTactics>()
                .resume_uncontrolled
                .remove(&creature);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::ai::tactics::party_tactics::PartyTactics;
    use crate::frame::{OpenHost, update_creatures};
    use crate::game::carry_out::{Entry, SubAction, SubActionList};
    use crate::game::commands::{ATTACK, CommandData, DRIVE, MOVE_TO_LOCATION, SUCCESSFUL, WAIT};
    use crate::game::party::membership::ACTIVE;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{GET_CURRENT_EVENT, GET_EVENT_TYPE, IS_CONTROLLED, SET_LOCAL_INT};
    use crate::scripting::events::{EventData, Scripts};
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::world::game::NO_TABLES;
    use crate::world::state::object::ObjectType;

    struct FixedScripts(Arc<Script>);
    impl Scripts for FixedScripts {
        fn load(&mut self, _name: &str) -> Option<Arc<Script>> {
            Some(self.0.clone())
        }
    }

    fn local_int(w: &World, o: u32, name: &str) -> i32 {
        w.script_state(o)
            .and_then(|s| s.locals.ints.get(name).copied())
            .unwrap_or(0)
    }

    /// Script that writes `IsControlled(OBJECT_SELF)` into local int `"seen_controlled"` and
    /// increments `"runs"`, optionally queueing a `WAIT` command when `IsControlled(OBJECT_SELF) == 0`.
    fn probe_script(queue_command_when_ai: bool) -> Arc<Script> {
        let mut ops = vec![
            // SetLocalInt(OBJECT_SELF, "seen_controlled", IsControlled(OBJECT_SELF))
            Op::SelfObject,
            Op::Action {
                command: IS_CONTROLLED,
                args: 1,
            },
            Op::Const(Value::String(Arc::from("seen_controlled"))),
            Op::SelfObject,
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
            // SetLocalInt(OBJECT_SELF, "event_type", GetEventType(GetCurrentEvent()))
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
            Op::Const(Value::String(Arc::from("event_type"))),
            Op::SelfObject,
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
        ];
        if queue_command_when_ai {
            // SetLocalInt(OBJECT_SELF, "tactics_ran", !IsControlled(OBJECT_SELF))
            ops.extend([
                Op::SelfObject,
                Op::Action {
                    command: IS_CONTROLLED,
                    args: 1,
                },
                Op::Not,
                Op::Const(Value::String(Arc::from("tactics_ran"))),
                Op::SelfObject,
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
            ]);
        }
        ops.push(Op::Retn);
        Arc::new(Script::assemble("rules_core", ops))
    }

    fn combat_fixture() -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
        let ally = w.add(ObjectType::Creature, "ally", "ally", area, Vec3::new(2.0, 0.0, 0.0));
        w.script_state_mut(hero).unwrap().script = "rules_core".to_owned();
        w.script_state_mut(ally).unwrap().script = "rules_core".to_owned();
        for name in ["seen_controlled", "event_type", "tactics_ran"] {
            w.script_state_mut(hero)
                .unwrap()
                .locals
                .ints
                .insert(name.to_owned(), -1);
        }
        w.script_state_mut(ally)
            .unwrap()
            .locals
            .ints
            .insert("hero_ctrl".to_owned(), -1);
        w.activity_mut(hero).unwrap().active = true;
        w.activity_mut(ally).unwrap().active = true;
        membership::set_follower_state(&mut w, hero, ACTIVE);
        membership::set_follower_state(&mut w, ally, ACTIVE);
        selection::select(&mut Game::bare(&mut w), hero, false);
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Combat);
        w.creature_data_mut(hero).combat.set_word("combat_state", 1);
        w.creature_data_mut(ally).combat.set_word("combat_state", 1);
        (w, hero, ally)
    }

    fn run_event_on(w: &mut World, script: Arc<Script>, target: u32, ev: EventData) {
        let mut scripts = FixedScripts(script);
        let mut done = Dispatched::default();
        run_event_now(w, &mut scripts, &NO_TABLES, &mut done, target, ev);
    }

    fn run_creature_update(w: &mut World, script: Arc<Script>, _id: u32, frame_ms: u32) -> Dispatched {
        let next = w.clock().now + f64::from(frame_ms) / 1000.0;
        w.advance_clock(next);
        let mut scripts = FixedScripts(script);
        let mut game = Game::new(w, &NO_TABLES, Some(&mut scripts));
        update_creatures(&mut game, frame_ms as f32, false, &OpenHost, &mut |_, _| {})
    }

    #[test]
    fn default_off_preserves_vanilla_is_controlled_and_never_pokes() {
        let (mut w, hero, _) = combat_fixture();
        assert!(!w.controlled_tactics());

        let mut ev = EventData::new(COMMAND_COMPLETE);
        ev.data.set_ints(vec![WAIT, SUCCESSFUL]);
        run_event_on(&mut w, probe_script(true), hero, ev);
        assert_eq!(local_int(&w, hero, "seen_controlled"), 1);
        assert_eq!(local_int(&w, hero, "tactics_ran"), 0);

        let done = run_creature_update(&mut w, probe_script(true), hero, 100);
        assert!(done.ran.is_empty(), "must not poke when option is off");
    }

    #[test]
    fn enabled_in_combat_overrides_is_controlled_only_for_self_command_complete() {
        let (mut w, hero, ally) = combat_fixture();
        w.set_controlled_tactics(true);

        // 1. Self COMMAND_COMPLETE in combat -> IsControlled(SELF) answers 0 so tactics run.
        let mut ev = EventData::new(COMMAND_COMPLETE);
        ev.data.set_ints(vec![WAIT, SUCCESSFUL]);
        run_event_on(&mut w, probe_script(true), hero, ev);
        assert_eq!(local_int(&w, hero, "seen_controlled"), 0);
        assert_eq!(local_int(&w, hero, "tactics_ran"), 1);

        // 2. Non-COMMAND_COMPLETE event (e.g., PERCEPTION_APPEAR = 25) still sees IsControlled == 1.
        let perception = EventData::new(25);
        run_event_on(&mut w, probe_script(true), hero, perception);
        assert_eq!(local_int(&w, hero, "seen_controlled"), 1);
        assert_eq!(local_int(&w, hero, "tactics_ran"), 0);

        // 3. Blocked-door COMMAND_COMPLETE (status = -9) still sees IsControlled == 1.
        let mut blocked = EventData::new(COMMAND_COMPLETE);
        blocked.data.set_ints(vec![MOVE_TO_LOCATION, PATH_ACTION_REQUIRED]);
        run_event_on(&mut w, probe_script(true), hero, blocked);
        assert_eq!(local_int(&w, hero, "seen_controlled"), 1);

        // 4. Another creature asking IsControlled(hero) during its own COMMAND_COMPLETE still sees 1.
        let ask_hero = Arc::new(Script::assemble(
            "plot_check",
            vec![
                Op::Const(Value::Object(hero)),
                Op::Action {
                    command: IS_CONTROLLED,
                    args: 1,
                },
                Op::Const(Value::String(Arc::from("hero_ctrl"))),
                Op::SelfObject,
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut ally_ev = EventData::new(COMMAND_COMPLETE);
        ally_ev.data.set_ints(vec![WAIT, SUCCESSFUL]);
        run_event_on(&mut w, ask_hero, ally, ally_ev);
        assert_eq!(local_int(&w, ally, "hero_ctrl"), 1);
    }

    #[test]
    fn respects_party_ai_disabled_and_hold_position_and_out_of_combat() {
        let (mut w, hero, _) = combat_fixture();
        w.set_controlled_tactics(true);

        // Tactics toggled off on controlled character -> IsControlled stays 1, no idle poke.
        PartyTactics::of_mut(&mut w, hero).unwrap().set_party_ai(false);
        let mut ev = EventData::new(COMMAND_COMPLETE);
        ev.data.set_ints(vec![WAIT, SUCCESSFUL]);
        run_event_on(&mut w, probe_script(true), hero, ev.clone());
        assert_eq!(local_int(&w, hero, "seen_controlled"), 1);
        assert!(
            run_creature_update(&mut w, probe_script(true), hero, 300)
                .ran
                .is_empty()
        );

        // Re-enable party AI, enable Hold Position -> IsControlled stays 1, no idle poke.
        PartyTactics::of_mut(&mut w, hero).unwrap().set_party_ai(true);
        w.party_state_mut().hold = true;
        run_event_on(&mut w, probe_script(true), hero, ev.clone());
        assert_eq!(local_int(&w, hero, "seen_controlled"), 1);
        assert!(
            run_creature_update(&mut w, probe_script(true), hero, 300)
                .ran
                .is_empty()
        );

        // Clear Hold Position, leave combat (Explore mode) -> IsControlled stays 1, no idle poke.
        w.party_state_mut().hold = false;
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        run_event_on(&mut w, probe_script(true), hero, ev.clone());
        assert_eq!(local_int(&w, hero, "seen_controlled"), 1);
        assert!(
            run_creature_update(&mut w, probe_script(true), hero, 300)
                .ran
                .is_empty()
        );

        // In Combat mode, but creature's own combat_state == 0 -> IsControlled stays 1, no idle poke.
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Combat);
        w.creature_data_mut(hero).combat.set_word("combat_state", 0);
        run_event_on(&mut w, probe_script(true), hero, ev);
        assert_eq!(local_int(&w, hero, "seen_controlled"), 1);
        assert!(
            run_creature_update(&mut w, probe_script(true), hero, 300)
                .ran
                .is_empty()
        );
    }

    #[test]
    fn idle_poke_exposes_the_same_owner_as_a_successful_wait() {
        use crate::scripting::commands::names::{GET_EVENT_OBJECT, SET_LOCAL_OBJECT};
        let (mut w, hero, _) = combat_fixture();
        w.script_state_mut(hero)
            .unwrap()
            .locals
            .objects
            .declare("owner".into(), 0);
        let script = Arc::new(Script::assemble(
            "rules_core",
            vec![
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_OBJECT,
                    args: 2,
                },
                Op::Const(Value::String("owner".into())),
                Op::SelfObject,
                Op::Action {
                    command: SET_LOCAL_OBJECT,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let owner = |w: &World| w.script_state(hero).unwrap().locals.objects.get("owner").copied();
        w.command_ended(
            &NO_TABLES,
            hero,
            &CommandData {
                kind: WAIT,
                ..CommandData::default()
            },
            SUCCESSFUL,
            true,
        );
        let wait = w
            .take_raised_now()
            .into_iter()
            .find(|(_, e)| e.kind == COMMAND_COMPLETE)
            .unwrap()
            .1;
        run_event_on(&mut w, script.clone(), hero, wait);
        assert_eq!(owner(&w), Some(hero));
        w.script_state_mut(hero)
            .unwrap()
            .locals
            .objects
            .insert("owner".into(), 0);
        w.set_controlled_tactics(true);
        let done = run_creature_update(&mut w, script, hero, 50);
        assert_eq!(done.ran.len(), 1);
        assert_eq!(owner(&w), Some(hero));
    }

    #[test]
    fn idle_poke_triggers_in_combat_and_never_interrupts_manual_or_wasd_commands() {
        let (mut w, hero, _) = combat_fixture();
        w.set_controlled_tactics(true);

        // Active WASD Drive command -> must NOT poke or interrupt.
        {
            let orders = w.orders_mut(hero).unwrap();
            orders.current = Some(CommandData {
                kind: DRIVE,
                ..CommandData::default()
            });
            orders.sub_actions = SubActionList::of(vec![Entry::giving_way(SubAction::Drive)]);
        }
        assert!(run_creature_update(&mut w, probe_script(true), hero, 50).ran.is_empty());

        // Queued manual Attack command -> must NOT poke or interrupt.
        {
            let orders = w.orders_mut(hero).unwrap();
            orders.current = None;
            orders.sub_actions = SubActionList::default();
            orders.commands.push_back(CommandData {
                kind: ATTACK,
                objects: vec![OBJECT_INVALID],
                player_issued: true,
                ..CommandData::default()
            });
        }
        assert!(run_creature_update(&mut w, probe_script(true), hero, 50).ran.is_empty());

        // Completely idle in combat -> pokes immediately with COMMAND_COMPLETE and tactics see IsControlled == 0.
        w.orders_mut(hero).unwrap().commands.clear();
        let done = run_creature_update(&mut w, probe_script(true), hero, 50);
        assert_eq!(done.ran.len(), 1);
        assert_eq!(local_int(&w, hero, "event_type"), COMMAND_COMPLETE);
        assert_eq!(local_int(&w, hero, "seen_controlled"), 0);
        assert_eq!(local_int(&w, hero, "tactics_ran"), 1);

        // Throttle prevents per-frame re-poking while still idle (e.g., if stunned/disabled).
        assert!(run_creature_update(&mut w, probe_script(true), hero, 50).ran.is_empty());
        // WorldClock caps each frame to 100 ms; advancing three 100 ms frames crosses POKE_INTERVAL_MS.
        let mut repoked = 0;
        for _ in 0..3 {
            repoked += run_creature_update(&mut w, probe_script(true), hero, 100).ran.len();
        }
        assert_eq!(repoked, 1);
    }

    #[test]
    fn switching_away_from_controlled_character_resumes_regular_tactics_unless_disabled() {
        let (mut w, hero, ally) = combat_fixture();
        w.set_controlled_tactics(true);

        // Give ally an active command with a live sub-action so only hero is idle when control leaves hero.
        {
            let orders = w.orders_mut(ally).unwrap();
            orders.current = Some(CommandData {
                kind: ATTACK,
                objects: vec![OBJECT_INVALID],
                ..CommandData::default()
            });
            orders.sub_actions = SubActionList::of(vec![Entry::giving_way(SubAction::Drive)]);
        }

        // Switch control from hero to ally during combat -> hero is now uncontrolled and idle.
        selection::select(&mut Game::bare(&mut w), ally, false);
        let done = run_creature_update(&mut w, probe_script(true), hero, 50);
        assert_eq!(
            done.ran.len(),
            1,
            "deselected hero must be poked to resume regular tactics"
        );
        assert_eq!(local_int(&w, hero, "event_type"), COMMAND_COMPLETE);
        assert_eq!(local_int(&w, hero, "seen_controlled"), 0);
        assert_eq!(local_int(&w, hero, "tactics_ran"), 1);

        // If tactics are disabled from the tactics menu on the deselected character, do NOT poke them.
        selection::select(&mut Game::bare(&mut w), hero, false);
        PartyTactics::of_mut(&mut w, hero).unwrap().set_party_ai(false);
        selection::select(&mut Game::bare(&mut w), ally, false);
        assert!(
            run_creature_update(&mut w, probe_script(true), hero, 300)
                .ran
                .is_empty(),
            "deselected character with tactics disabled must stay silent"
        );

        // Re-enable tactics, turn Hold Position on -> must not poke while holding.
        PartyTactics::of_mut(&mut w, hero).unwrap().set_party_ai(true);
        w.party_state_mut().hold = true;
        assert!(
            run_creature_update(&mut w, probe_script(true), hero, 300)
                .ran
                .is_empty(),
            "deselected character must respect Hold Position"
        );
    }
}
