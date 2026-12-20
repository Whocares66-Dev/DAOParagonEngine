//! Entering and leaving combat: a creature's combat state, and what a change of it does at once.
//!
//! The scripts put a creature in and out of combat (`SetCombatState`, rules_core's perception and death handlers). The
//! state is the int the script gave, kept raw; only 1 is "in combat" (`IsInCombat` 0x006A2580), but any change runs the
//! enter or the leave. A change readies the body for the fight or stands it down: weapons drawn or sheathed, a beast's
//! start or end of combat played, and the animation trees of combat or of exploring set.
//!
//! What happens, in order, all inside the script's call (`CCCreature::SetCombatState` 0x006AE0A0, from the script
//! command 0x0065DD60, [`set_combat_state`]):
//! 1. the value the creature holds already does nothing;
//! 2. the value is stored;
//! 3. for 1, the enter ([`enter`], `CCCreature::EnterCombat` 0x006ABA40): a creature that is no humanoid and has no
//!    command has its `enter` animation (row 100) put in front of its queue, and nothing more; a humanoid with its
//!    weapons sheathed and no command has the draw queued at the back with a random delay, a humanoid with its weapons
//!    sheathed, a command under way and its feet moving draws over its walk (the upper body's overlay); then the trees
//!    of combat;
//! 4. for any other value, the leave ([`leave`], `CCCreature::LeaveCombat` 0x006ABBF0): the attack target becomes none;
//!    a creature that is no humanoid and has no command has its `exit` animation (row 101) put in front, and nothing
//!    more; a humanoid whose template keeps its weapons drawn stops there; one with its weapons out has the sheathe
//!    queued at the back with a random delay where it stands still, or sheathes over its walk where it moves; one
//!    already sheathed, and a creature that is no humanoid with a command, gets the trees of exploring;
//! 5. the AI level is chosen again (`UpdateAILevel`).
//!
//! The commands are queued inside the call, so the script that set the state finds them there on its next line (a
//! `WR_ClearAllCommands` after it clears them, as the exe's does). What only the body can do, an overlay played over
//! the legs and the trees swapped, is asked of the host in the order the exe does it ([`BodyChange`],
//! [`PendingCombatBody`]), which does it at the creature's next turn. Neither queued command sends
//! COMMAND_COMPLETE at its end.

use crate::ai::ai_level;
use crate::game::Game;
use crate::game::combat::CreatureData;
use crate::game::combat::attack::deathblow_start;
use crate::game::combat::combat_data::CombatState;
use crate::game::commands;
use crate::game::commands::queue;
use crate::game::commands::{CommandData, PLAY_ANIMATION, SHEATHING};
use crate::world::World;
use crate::world::game::Data;

/// anim_combat 100 `enter`, the start of combat of a creature that is no humanoid (`EnterCombat`'s `SetInteger(0,
/// 100)`).
pub const ENTER: i32 = 100;
/// anim_combat 101 `exit`, its end of combat (`LeaveCombat`'s `SetInteger(0, 0x65)`).
pub const EXIT: i32 = 101;
/// anim_combat 108 `equip`, a humanoid's draw played over its walk (`EnterCombat`'s `PlayOverlayAnimation(0x6C, 0,
/// 3.0)`).
pub const OVERLAY_DRAW: i32 = 108;
/// anim_combat 109, a humanoid's sheathe played over its walk (`LeaveCombat`'s `PlayOverlayAnimation(0x6D, 0, 3.0)`).
pub const OVERLAY_SHEATHE: i32 = 109;

/// The least delay of a humanoid's draw, ms (`EnterCombat::s_weaponDrawDelayMinMs`, the int at 0x00C353B8).
const WEAPON_DRAW_DELAY_MIN_MS: i32 = 0;
/// The bound of a humanoid's draw delay, ms, never reached (`EnterCombat::s_weaponDrawDelayMaxMs`, the int at
/// 0x00C021F0).
const WEAPON_DRAW_DELAY_MAX_MS: i32 = 100;
/// The least delay of a humanoid's sheathe, ms (`LeaveCombat::s_weaponSheatheDelayMinMs`, the int at 0x00C021F4).
const WEAPON_SHEATHE_DELAY_MIN_MS: i32 = 1000;
/// The bound of a humanoid's sheathe delay, ms, never reached (`LeaveCombat::s_weaponSheatheDelayMaxMs`, the int at
/// 0x00C021F8).
const WEAPON_SHEATHE_DELAY_MAX_MS: i32 = 3000;

/// What a change of combat state asks of the creature's body, in the order asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyChange {
    /// The upper body's overlay of `row` played over the legs (`PlayOverlayAnimation(row, 0, 3.0)`), unless either row
    /// of `unless` is active on the creature (`CCObject::IsAnimationActive` 0x00694E20): the draw is not played over a
    /// beginning `enter` or a sheathe under way, the sheathe not over an `exit` or a draw under way.
    Overlay { row: i32, unless: [i32; 2] },
    /// The animation trees of combat (true) or of exploring (`CCCreature::SetCombatTrees` 0x006A7F30).
    Trees(bool),
}

/// Pending combat animation changes for a creature, in the order asked (each [`BodyChange`]): a component of the
/// creature's entity while any waits ([`World::pending_combat_body`]), consumed at the creature's next turn and
/// automatically cleaned up when the entity is despawned.
#[derive(Clone, Debug, Default, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct PendingCombatBody(pub Vec<BodyChange>);

impl World {
    /// The pending combat animation changes of the object of id `id`, in the order asked ([`PendingCombatBody`]);
    /// none where none waits, and for an id naming no object.
    pub fn pending_combat_body(&self, id: u32) -> &[BodyChange] {
        self.part::<PendingCombatBody>(id).map_or_default(|b| b.0.as_slice())
    }

    /// [`World::pending_combat_body`] taken.
    pub fn take_pending_combat_body(&mut self, id: u32) -> Vec<BodyChange> {
        self.remove_part::<PendingCombatBody>(id).map_or_default(|b| b.0)
    }

    /// A combat animation change kept for the object of id `id` ([`PendingCombatBody`]); nothing for an id naming no
    /// object.
    pub(crate) fn push_combat_body(&mut self, id: u32, change: BodyChange) {
        if let Some(pending) = self.made_part(id, PendingCombatBody::default) {
            pending.0.push(change);
        }
    }

    /// Every object's pending combat animation changes, object by object in ascending id order, each object's in the
    /// order asked.
    #[cfg(test)]
    pub(crate) fn all_pending_combat_body(&self) -> Vec<(u32, BodyChange)> {
        self.ids_holding::<PendingCombatBody>()
            .into_iter()
            .flat_map(|id| {
                self.pending_combat_body(id)
                    .iter()
                    .copied()
                    .map(move |change| (id, change))
            })
            .collect()
    }
}

/// `CCCreature::SetCombatState` (0x006AE0A0) on the creature `o`, as the script command 0x0065DD60 calls it for an
/// object that is a creature, `value` the script's int. The `InCombat` attribute's notification at the end (its slot
/// +0x54) has no reader in Paragon.
pub fn set_combat_state(game: &mut Game<'_>, o: u32, value: i32) {
    let Some(x) = game.world.creature_mut(o) else {
        return;
    };
    let state = CombatState::from_script(value);
    if x.combat.state() == state {
        return;
    }
    x.combat.set_state(state);
    if state.is_in_combat() {
        enter(game, o);
    } else {
        x.combat.set_attack_target(None);
        leave(game, o);
    }
    ai_level::update_ai_level(game.world, o);
}

/// The creature as the enter and the leave read it.
struct Readiness {
    /// `ScriptBackend::ForScript_IsHumanoid` (0x006A25A0): its appearance's combat trees are a humanoid's.
    humanoid: bool,
    /// `CCCombatData::WeaponsDrawn` (0x007C34C0).
    weapons_drawn: bool,
    /// The template keeps its weapons drawn (the combat record's byte +0xA).
    keeps_weapons_drawn: bool,
    /// A command under way (`CCObject::GetCurrentCommandType` 0x0073C600 not 0); one queued and not begun is not.
    busy: bool,
    /// Its movement controller's state (+0xB20) is not 0: its feet are moving.
    moving: bool,
}

impl Readiness {
    fn of(world: &World, tables: &dyn Data, o: u32) -> Self {
        let x = world.creature(o);
        Self {
            humanoid: deathblow_start::combat_humanoid(world, tables, o),
            weapons_drawn: x.is_some_and(|x| x.combat.weapons_drawn()),
            keeps_weapons_drawn: x.is_some_and(|x| x.combat.keeps_weapons_drawn()),
            busy: commands::current_command_type(world, o) != 0,
            moving: tables.controller_motion(world, o).map_or_else(
                || x.is_some_and(CreatureData::is_moving),
                |state| state != crate::ai::movement::Motion::Idle,
            ),
        }
    }
}

/// `CCCreature::EnterCombat` (0x006ABA40).
fn enter(game: &mut Game<'_>, o: u32) {
    let me = Readiness::of(game.world, game.tables, o);
    if !me.humanoid {
        if !me.busy {
            play_in_front(game, o, ENTER); // 0x006ABBC9, and the return before the trees
            return;
        }
    } else if !me.weapons_drawn {
        if !me.busy {
            queue_weapon_command(game, o, true); // `rand()` at 0x006ABAB2, queued at 0x006ABB0F
        } else if me.moving {
            ask_overlay(game.world, o, OVERLAY_DRAW, [ENTER, OVERLAY_SHEATHE]); // 0x006ABB30
        }
    }
    if !crate::animation::body_trees::set_combat_trees(game.world, game.tables, o, true) {
        ask(game.world, o, BodyChange::Trees(true));
    }
}

/// `CCCreature::LeaveCombat` (0x006ABBF0).
fn leave(game: &mut Game<'_>, o: u32) {
    let me = Readiness::of(game.world, game.tables, o);
    if !me.humanoid {
        if !me.busy {
            play_in_front(game, o, EXIT); // 0x006ABD8C
            return;
        }
    } else if me.keeps_weapons_drawn {
        return; // 0x006ABC3B
    } else if me.weapons_drawn {
        if me.moving {
            ask_overlay(game.world, o, OVERLAY_SHEATHE, [EXIT, OVERLAY_DRAW]); // 0x006ABC85
        } else {
            queue_weapon_command(game, o, false); // `rand()` at 0x006ABCB1, queued at 0x006ABD15
        }
        return;
    }
    if !crate::animation::body_trees::set_combat_trees(game.world, game.tables, o, false) {
        ask(game.world, o, BodyChange::Trees(false));
    }
}

fn ask(world: &mut World, o: u32, change: BodyChange) {
    world.push_combat_body(o, change);
}

fn ask_overlay(world: &mut World, o: u32, row: i32, unless: [i32; 2]) {
    ask(world, o, BodyChange::Overlay { row, unless });
}

fn queue_weapon_command(game: &mut Game<'_>, o: u32, draw: bool) {
    let command = weapon_command(draw, || game.world.random_mut().crt_rand());
    game.world.add_command(o, command);
}

/// A row of anim_combat played as a command put in front of the queue (`QueueNewCommand(0xE, data, 1, 1, 0, -1, 1)`
/// with `SetInteger(0, row)` and `SetInteger(3, 1)`): static, with commands.gda's add behaviour (override -1). Its data
/// holds nothing else, so it plays once, blending in, without play-next: as
/// [`crate::game::commands::animation::PlayingAnimation::new`] reads them, `[row, loops 0, play next 0, blend in 1]`.
/// The int 3 is one `Commands::PlayAnimationStart` (0x00744870) never reads.
fn play_in_front(game: &mut Game<'_>, o: u32, row: i32) {
    let command = CommandData {
        kind: PLAY_ANIMATION,
        ints: vec![row, 0, 0, 1],
        is_static: true,
        ..CommandData::default()
    };
    queue::queue_new_command(game, o, command, -1, true);
}

/// The Sheathing command of a draw (`draw`) or a sheathe (`QueueNewCommand(0x27, data, 0, 0, 0, 0, 0)`): int 0 whether
/// it draws, int 1 its delay in ms; queued at the back, not static, with override 0 (it clears nothing), and its end
/// sends no COMMAND_COMPLETE. `rand` is the C runtime's shared stream (`Randoms::crt_rand`).
pub fn weapon_command(draw: bool, rand: impl FnMut() -> u32) -> CommandData {
    let (min, max) = if draw {
        (WEAPON_DRAW_DELAY_MIN_MS, WEAPON_DRAW_DELAY_MAX_MS)
    } else {
        (WEAPON_SHEATHE_DELAY_MIN_MS, WEAPON_SHEATHE_DELAY_MAX_MS)
    };
    CommandData {
        kind: SHEATHING,
        ints: vec![i32::from(draw), weapon_delay(min, max, rand)],
        silent: true,
        ..CommandData::default()
    }
}

/// A draw's or a sheathe's delay from its bounds (0x006ABA95..0x006ABABA, and the leave's like it): the least where it
/// is above 0, else 0 (`SETLE; SUB 1; AND`), plus `rand() % (max - min)` (`CDQ; IDIV`) where `max - min` is above 0,
/// the one draw of the runtime's stream (`JLE` at 0x006ABAB0 passes the call otherwise).
fn weapon_delay(min: i32, max: i32, mut rand: impl FnMut() -> u32) -> i32 {
    let span = max.wrapping_sub(min);
    let least = if min > 0 { min } else { 0 };
    if span > 0 {
        // rand() is 0..=0x7FFF, so the signed remainder is the plain one.
        least.wrapping_add(rand() as i32 % span)
    } else {
        least
    }
}

/// Whether a creature is loaded with the trees of combat: its combat state is 1 (the load, 0x006BDC70, calls
/// `SetCombatTrees(state == 1)`), or its template keeps its weapons drawn and they are (a WeaponsDrawn instance's load,
/// 0x006C04C0 to 0x006A8580(1, 0), calls `SetCombatTrees(1)`).
pub fn combat_trees_at_load(combat_state: CombatState, keeps_weapons_drawn: bool, weapons_drawn: bool) -> bool {
    combat_state.is_in_combat() || (keeps_weapons_drawn && weapons_drawn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    #[test]
    fn pending_combat_body_auto_cleans_on_destroy_and_transfers_across_move_and_unload() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.push_combat_body(c, BodyChange::Trees(false));
        assert_eq!(w.all_pending_combat_body(), [(c, BodyChange::Trees(false))]);
        w.destroy(c);
        assert!(w.all_pending_combat_body().is_empty());

        let mut made = World::default();
        let m_area = made.add(ObjectType::Area, "a", "a", made.module(), Vec3::ZERO);
        let m_c = made.add(ObjectType::Creature, "c", "c", m_area, Vec3::ZERO);
        made.push_combat_body(m_c, BodyChange::Trees(true));
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(world.pending_combat_body(m_c), [BodyChange::Trees(true)]);

        let mut next = World::default();
        let n_area = next.add(ObjectType::Area, "a", "a", next.module(), Vec3::ZERO);
        let n_c = next.add(ObjectType::Creature, "c", "c", n_area, Vec3::ZERO);
        next.push_combat_body(n_c, BodyChange::Trees(false));
        world.unload_module(next);
        assert_eq!(world.all_pending_combat_body(), [(n_c, BodyChange::Trees(false))]);
    }

    #[test]
    fn readiness_reads_controller_motion_over_fading_is_moving() {
        use crate::ai::movement::Motion;
        use crate::game::combat::MovementState;

        struct MotionHost(Option<Motion>);
        impl Data for MotionHost {
            fn controller_motion(&self, _: &World, _: u32) -> Option<Motion> {
                self.0
            }
        }

        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        // Animation still fading (`is_moving == true`), but raw controller state is Idle.
        w.set_moving(c, true);
        assert!(!Readiness::of(&w, &MotionHost(Some(Motion::Idle)), c).moving);
        assert!(Readiness::of(&w, &MotionHost(Some(Motion::Moving)), c).moving);
        assert!(Readiness::of(&w, &MotionHost(Some(Motion::Stopping)), c).moving);
        assert!(Readiness::of(&w, &MotionHost(Some(Motion::Turning)), c).moving);
        // Without a live controller, falls back to CreatureData::is_moving: the state byte (+0xB20) the host last
        // wrote, not the `Moving` mark of a tree still fading.
        assert!(!Readiness::of(&w, &MotionHost(None), c).moving);
        // The state byte of a walk (`MovementController::sound_state`'s 1).
        let walking = 1;
        assert_eq!(MovementState::from_raw(walking), MovementState::Walking);
        w.creature_data_mut(c).movement_state = walking;
        assert!(Readiness::of(&w, &MotionHost(None), c).moving);
    }
}
