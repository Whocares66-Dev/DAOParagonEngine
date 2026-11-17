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
//!    command has its `enter` animation (row 100) put in front of its queue, and nothing more; a humanoid with its weapons
//!    sheathed and no command has the draw queued at the back with a random delay, a humanoid with its weapons sheathed,
//!    a command under way and its feet moving draws over its walk (the upper body's overlay); then the trees of combat;
//! 4. for any other value, the leave ([`leave`], `CCCreature::LeaveCombat` 0x006ABBF0): the attack target becomes none;
//!    a creature that is no humanoid and has no command has its `exit` animation (row 101) put in front, and nothing
//!    more; a humanoid whose template keeps its weapons drawn stops there; one with its weapons out has the sheathe
//!    queued at the back with a random delay where it stands still, or sheathes over its walk where it moves; one
//!    already sheathed, and a creature that is no humanoid with a command, gets the trees of exploring;
//! 5. the AI level is chosen again (`UpdateAILevel`).
//!
//! The commands are queued inside the call, so the script that set the state finds them there on its next line (a
//! `WR_ClearAllCommands` after it clears them, as the exe's does). What only the body can do, an overlay played over the
//! legs and the trees swapped, is asked of the host in the order the exe does it ([`BodyChange`], [`World::combat_body`]),
//! which does it at the creature's next turn. Neither queued command sends COMMAND_COMPLETE at its end.
//!
//! [`World::combat_body`]: crate::world::World::combat_body

use crate::game::commands::{CommandData, PLAY_ANIMATION, SHEATHING};
use crate::scripting::commands::Functions;
use crate::world::state::object::{Object, ObjectType};

/// anim_combat 100 `enter`, the start of combat of a creature that is no humanoid (`EnterCombat`'s `SetInteger(0, 100)`).
pub const ENTER: i32 = 100;
/// anim_combat 101 `exit`, its end of combat (`LeaveCombat`'s `SetInteger(0, 0x65)`).
pub const EXIT: i32 = 101;
/// anim_combat 108 `equip`, a humanoid's draw played over its walk (`EnterCombat`'s `PlayOverlayAnimation(0x6C, 0, 3.0)`).
pub const OVERLAY_DRAW: i32 = 108;
/// anim_combat 109, a humanoid's sheathe played over its walk (`LeaveCombat`'s `PlayOverlayAnimation(0x6D, 0, 3.0)`).
pub const OVERLAY_SHEATHE: i32 = 109;

/// The least delay of a humanoid's draw, ms (`EnterCombat::s_weaponDrawDelayMinMs`, the int at 0x00C353B8).
pub const WEAPON_DRAW_DELAY_MIN_MS: i32 = 0;
/// The bound of a humanoid's draw delay, ms, never reached (`EnterCombat::s_weaponDrawDelayMaxMs`, the int at 0x00C021F0).
pub const WEAPON_DRAW_DELAY_MAX_MS: i32 = 100;
/// The least delay of a humanoid's sheathe, ms (`LeaveCombat::s_weaponSheatheDelayMinMs`, the int at 0x00C021F4).
pub const WEAPON_SHEATHE_DELAY_MIN_MS: i32 = 1000;
/// The bound of a humanoid's sheathe delay, ms, never reached (`LeaveCombat::s_weaponSheatheDelayMaxMs`, the int at
/// 0x00C021F8).
pub const WEAPON_SHEATHE_DELAY_MAX_MS: i32 = 3000;

/// The combat state that is "in combat" (`IsInCombat` 0x006A2580); any other value, 0 the creature's first, is not.
pub const IN_COMBAT: i32 = 1;

/// What a change of combat state asks of the creature's body, in the order asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyChange {
    /// The upper body's overlay of `row` played over the legs (`PlayOverlayAnimation(row, 0, 3.0)`), unless either row of
    /// `unless` is active on the creature (`CCObject::IsAnimationActive` 0x00694E20): the draw is not played over a
    /// beginning `enter` or a sheathe under way, the sheathe not over an `exit` or a draw under way.
    Overlay { row: i32, unless: [i32; 2] },
    /// The animation trees of combat (true) or of exploring (`CCCreature::SetCombatTrees` 0x006A7F30).
    Trees(bool),
}

/// A creature's combat state, 0 for one never set.
pub fn combat_state(o: &Object) -> i32 {
    o.state.get("combat_state").copied().unwrap_or(0)
}

/// `CCCreature::SetCombatState` (0x006AE0A0) on the creature `o`, as the script command 0x0065DD60 calls it for an object
/// that is a creature. The `InCombat` attribute's notification at the end (its slot +0x54) has no reader in Paragon.
pub fn set_combat_state(f: &mut Functions<'_>, o: u32, value: i32) {
    let Some(x) = f.world.get_mut(o).filter(|x| x.kind == ObjectType::Creature) else {
        return;
    };
    if combat_state(x) == value {
        return;
    }
    x.state.insert("combat_state", value);
    if value == IN_COMBAT {
        enter(f, o);
    } else {
        leave(f, o);
    }
    crate::ai::ai_level::update_ai_level(f.world, o);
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
    fn of(f: &Functions<'_>, o: u32) -> Self {
        let x = f.world.get(o);
        let humanoid = if f.data.is_some() {
            crate::game::combat::attack::deathblow_start::combat_humanoid(f, o)
        } else {
            x.is_some_and(|x| x.state.get("humanoid").copied().unwrap_or(0) != 0)
        };
        Readiness {
            humanoid,
            weapons_drawn: x.is_some_and(crate::world::creature::drawn_weapons::weapons_drawn),
            keeps_weapons_drawn: x.is_some_and(|x| {
                x.state
                    .get(crate::world::creature::drawn_weapons::TEMPLATE_DRAWN)
                    .copied()
                    .unwrap_or(0)
                    != 0
            }),
            busy: crate::game::commands::current_command_type(f.world, o) != 0,
            moving: x.is_some_and(|x| x.creature.movement_state != 0),
        }
    }
}

/// `CCCreature::EnterCombat` (0x006ABA40).
fn enter(f: &mut Functions<'_>, o: u32) {
    let me = Readiness::of(f, o);
    if !me.humanoid {
        if !me.busy {
            play_in_front(f, o, ENTER); // 0x006ABBC9, and the return before the trees
            return;
        }
    } else if !me.weapons_drawn {
        if !me.busy {
            let draw = weapon_command(true, || f.world.random.crt_rand()); // `rand()` at 0x006ABAB2
            f.world.add_command(o, draw); // 0x006ABB0F
        } else if me.moving {
            ask(
                f,
                o,
                BodyChange::Overlay {
                    row: OVERLAY_DRAW,
                    unless: [ENTER, OVERLAY_SHEATHE],
                },
            ); // 0x006ABB30
        }
    }
    ask(f, o, BodyChange::Trees(true));
}

/// `CCCreature::LeaveCombat` (0x006ABBF0).
fn leave(f: &mut Functions<'_>, o: u32) {
    if let Some(x) = f.world.get_mut(o) {
        x.creature.attack_target = None;
    }
    let me = Readiness::of(f, o);
    if !me.humanoid {
        if !me.busy {
            play_in_front(f, o, EXIT); // 0x006ABD8C
            return;
        }
    } else if me.keeps_weapons_drawn {
        return; // 0x006ABC3B
    } else if me.weapons_drawn {
        if me.moving {
            ask(
                f,
                o,
                BodyChange::Overlay {
                    row: OVERLAY_SHEATHE,
                    unless: [EXIT, OVERLAY_DRAW],
                },
            ); // 0x006ABC85
        } else {
            let sheathe = weapon_command(false, || f.world.random.crt_rand()); // `rand()` at 0x006ABCB1
            f.world.add_command(o, sheathe); // 0x006ABD15
        }
        return;
    }
    ask(f, o, BodyChange::Trees(false));
}

fn ask(f: &mut Functions<'_>, o: u32, change: BodyChange) {
    f.world.combat_body.push((o, change));
}

/// A row of anim_combat played as a command put in front of the queue (`QueueNewCommand(0xE, data, 1, 1, 0, -1, 1)` with
/// `SetInteger(0, row)` and `SetInteger(3, 1)`): static, with commands.gda's add behaviour (override -1). Its data holds
/// nothing else, so it plays once, blending in, without play-next: as [`crate::game::commands::animation::PlayingAnimation::new`]
/// reads them, `[row, loops 0, play next 0, blend in 1]`. The int 3 is one `Commands::PlayAnimationStart` (0x00744870)
/// never reads.
fn play_in_front(f: &mut Functions<'_>, o: u32, row: i32) {
    let command = CommandData {
        kind: PLAY_ANIMATION,
        ints: vec![row, 0, 0, 1],
        is_static: true,
        ..CommandData::default()
    };
    crate::game::commands::queue::queue_new_command(f, o, command, -1, true);
}

/// The Sheathing command of a draw (`draw`) or a sheathe (`QueueNewCommand(0x27, data, 0, 0, 0, 0, 0)`): int 0 whether it
/// draws, int 1 its delay in ms; queued at the back, not static, with override 0 (it clears nothing), and its end sends
/// no COMMAND_COMPLETE. `rand` is the C runtime's shared stream (`Randoms::crt_rand`).
pub fn weapon_command(draw: bool, rand: impl FnMut() -> u32) -> CommandData {
    let delay = if draw {
        weapon_delay(WEAPON_DRAW_DELAY_MIN_MS, WEAPON_DRAW_DELAY_MAX_MS, rand)
    } else {
        weapon_delay(WEAPON_SHEATHE_DELAY_MIN_MS, WEAPON_SHEATHE_DELAY_MAX_MS, rand)
    };
    CommandData {
        kind: SHEATHING,
        ints: vec![i32::from(draw), delay],
        silent: true,
        ..CommandData::default()
    }
}

/// A draw's or a sheathe's delay from its bounds (0x006ABA95..0x006ABABA, and the leave's like it): the least where it is
/// above 0, else 0 (`SETLE; SUB 1; AND`), plus `rand() % (max - min)` (`CDQ; IDIV`) where `max - min` is above 0, the one
/// draw of the runtime's stream (`JLE` at 0x006ABAB0 passes the call otherwise).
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
pub fn combat_trees_at_load(combat_state: i32, keeps_weapons_drawn: bool, weapons_drawn: bool) -> bool {
    combat_state == IN_COMBAT || (keeps_weapons_drawn && weapons_drawn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::commands::WAIT;
    use crate::math::Vec3;
    use crate::scripting::commands::names::SET_COMBAT_STATE;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::world::World;
    use crate::world::creature::drawn_weapons::{DRAWN_MAIN, TEMPLATE_DRAWN};

    /// A creature as a change finds it.
    #[derive(Clone, Copy, Default)]
    struct Before {
        humanoid: bool,
        drawn: bool,
        keeps_drawn: bool,
        busy: bool,
        moving: bool,
    }

    /// What a change left: the commands queued (kind, int 0), the body's changes, whether the attack target is kept.
    #[derive(Debug, PartialEq)]
    struct After {
        queued: Vec<(i32, i32)>,
        body: Vec<BodyChange>,
        target_kept: bool,
    }

    /// The creature made as `before`, its combat state `from`, with an attack target and one Wait queued; then
    /// SetCombatState(`to`) by a script.
    fn change(before: Before, from: i32, to: i32) -> After {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let x = w.get_mut(c).unwrap();
        x.state.insert("combat_state", from);
        x.state.insert("humanoid", i32::from(before.humanoid));
        x.state.insert(DRAWN_MAIN, i32::from(before.drawn));
        x.state.insert(TEMPLATE_DRAWN, i32::from(before.keeps_drawn));
        x.creature.movement_state = u8::from(before.moving);
        x.creature.attack_target = Some(7);
        if before.busy {
            x.current = Some(CommandData {
                kind: WAIT,
                ..CommandData::default()
            });
        }
        w.add_command(
            c,
            CommandData {
                kind: WAIT,
                ..CommandData::default()
            },
        );
        let hero = w.hero();
        crate::game::combat::tests::call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(to)]);
        let x = w.get(c).unwrap();
        After {
            queued: x
                .commands
                .iter()
                .filter(|c| c.kind != WAIT)
                .map(|c| (c.kind, c.ints.first().copied().unwrap_or(0)))
                .collect(),
            body: w.combat_body.iter().filter(|(o, _)| *o == c).map(|(_, b)| *b).collect(),
            target_kept: x.creature.attack_target == Some(7),
        }
    }

    const DRAW_OVER_WALK: BodyChange = BodyChange::Overlay {
        row: OVERLAY_DRAW,
        unless: [ENTER, OVERLAY_SHEATHE],
    };
    const SHEATHE_OVER_WALK: BodyChange = BodyChange::Overlay {
        row: OVERLAY_SHEATHE,
        unless: [EXIT, OVERLAY_DRAW],
    };

    /// The enter and the leave, each branch of the exe's: (case, the creature, from, to, the commands queued, the body's
    /// changes, the attack target kept).
    #[test]
    fn a_change_of_combat_state_readies_the_body_inside_the_call() {
        let beast = Before::default();
        let human = Before {
            humanoid: true,
            ..Before::default()
        };
        let armed = Before { drawn: true, ..human };
        let play = |row| vec![(PLAY_ANIMATION, row)];
        let draw = vec![(SHEATHING, 1)];
        let sheathe = vec![(SHEATHING, 0)];
        let none: Vec<(i32, i32)> = Vec::new();
        use BodyChange::Trees;
        let cases: Vec<(&str, Before, i32, i32, Vec<(i32, i32)>, Vec<BodyChange>, bool)> = vec![
            (
                "an idle beast plays its enter, and nothing more (0x006ABBC9)",
                beast,
                0,
                1,
                play(ENTER),
                vec![],
                true,
            ),
            (
                "a busy beast gets the trees of combat (0x006ABB73)",
                Before { busy: true, ..beast },
                0,
                1,
                none.clone(),
                vec![Trees(true)],
                true,
            ),
            (
                "an idle sheathed humanoid queues the draw, then the trees (0x006ABB0F)",
                human,
                0,
                1,
                draw.clone(),
                vec![Trees(true)],
                true,
            ),
            (
                "a busy sheathed humanoid on the move draws over its walk (0x006ABB30)",
                Before {
                    busy: true,
                    moving: true,
                    ..human
                },
                0,
                1,
                none.clone(),
                vec![DRAW_OVER_WALK, Trees(true)],
                true,
            ),
            (
                "a busy sheathed humanoid standing gets the trees alone",
                Before { busy: true, ..human },
                0,
                1,
                none.clone(),
                vec![Trees(true)],
                true,
            ),
            (
                "an armed humanoid gets the trees alone (0x006ABA80)",
                Before { moving: true, ..armed },
                0,
                1,
                none.clone(),
                vec![Trees(true)],
                true,
            ),
            (
                "an idle beast plays its exit, and nothing more (0x006ABD8C)",
                beast,
                1,
                0,
                play(EXIT),
                vec![],
                false,
            ),
            (
                "a busy beast gets the trees of exploring (0x006ABD36)",
                Before { busy: true, ..beast },
                1,
                0,
                none.clone(),
                vec![Trees(false)],
                false,
            ),
            (
                "a humanoid whose template keeps its weapons drawn does nothing more (0x006ABC3B)",
                Before {
                    keeps_drawn: true,
                    ..armed
                },
                1,
                0,
                none.clone(),
                vec![],
                false,
            ),
            (
                "an armed humanoid standing queues the sheathe, and no trees (0x006ABD15)",
                Before { busy: true, ..armed },
                1,
                0,
                sheathe,
                vec![],
                false,
            ),
            (
                "an armed humanoid on the move sheathes over its walk, and no trees (0x006ABC85)",
                Before { moving: true, ..armed },
                1,
                0,
                none.clone(),
                vec![SHEATHE_OVER_WALK],
                false,
            ),
            (
                "a sheathed humanoid gets the trees of exploring (0x006ABDA4)",
                Before { moving: true, ..human },
                1,
                2,
                none.clone(),
                vec![Trees(false)],
                false,
            ),
            (
                "the value held does nothing (0x006AE0B0)",
                armed,
                2,
                2,
                none.clone(),
                vec![],
                true,
            ),
            ("1 again does nothing", human, 1, 1, none, vec![], true),
        ];
        for (case, before, from, to, queued, body, target_kept) in cases {
            assert_eq!(
                change(before, from, to),
                After {
                    queued,
                    body,
                    target_kept
                },
                "{case}"
            );
        }
    }

    /// The enter's row is put in front of what is queued (`QueueNewCommand`'s front 1), the draw behind it (front 0,
    /// override 0 clearing nothing): the queue after an idle beast's enter, and after an idle humanoid's.
    #[test]
    fn the_enter_plays_in_front_and_the_draw_waits_its_turn() {
        for (humanoid, kinds) in [(false, [PLAY_ANIMATION, WAIT]), (true, [WAIT, SHEATHING])] {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.get_mut(c).unwrap().state.insert("humanoid", i32::from(humanoid));
            w.add_command(
                c,
                CommandData {
                    kind: WAIT,
                    ..CommandData::default()
                },
            );
            let hero = w.hero();
            crate::game::combat::tests::call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(1)]);
            let queue: Vec<i32> = w.get(c).unwrap().commands.iter().map(|c| c.kind).collect();
            assert_eq!(queue, kinds, "humanoid {humanoid}");
            let first = w.get(c).unwrap().commands.iter().find(|c| c.kind != WAIT).unwrap();
            assert!(first.silent || first.kind == PLAY_ANIMATION);
            if !humanoid {
                assert_eq!((first.ints.clone(), first.is_static), (vec![ENTER, 0, 0, 1], true));
            }
        }
    }

    /// The draw's and the sheathe's delays: max(least, 0) + rand() % (bound - least), one draw of the runtime's stream; the
    /// draw's bounds 0 and 100 ms, the sheathe's 1000 and 3000 ms (0x006ABA95..0x006ABABA, 0x006ABCA1..0x006ABCC6). Neither
    /// sends COMMAND_COMPLETE at its end (`QueueNewCommand`'s last argument 0).
    #[test]
    fn a_draw_waits_up_to_a_tenth_of_a_second_and_a_sheathe_one_to_three_seconds() {
        for (draw, r, delay) in [
            (true, 0, 0),
            (true, 12345, 45),
            (true, 0x7FFF, 67),
            (false, 0, 1000),
            (false, 12345, 1345),
            (false, 0x7FFF, 1767),
        ] {
            let c = weapon_command(draw, || r);
            assert_eq!(
                (c.kind, c.ints.clone(), c.silent),
                (SHEATHING, vec![i32::from(draw), delay], true)
            );
        }
        let mut stream = crate::random::Randoms::default();
        let mut once = stream;
        let want = once.crt_rand();
        let mut calls = 0;
        let c = weapon_command(false, || {
            calls += 1;
            stream.crt_rand()
        });
        assert_eq!((calls, c.ints[1]), (1, 1000 + (want % 2000) as i32));
        assert_eq!(stream, once, "the stream stepped once");
    }

    /// The trees a creature is loaded with: combat's for a state of 1, or for a template that keeps its weapons drawn
    /// while they are.
    #[test]
    fn a_creature_is_loaded_with_the_trees_of_combat_while_in_combat_or_kept_armed() {
        assert!(combat_trees_at_load(1, false, false));
        assert!(!combat_trees_at_load(2, false, true));
        assert!(combat_trees_at_load(0, true, true));
        assert!(!combat_trees_at_load(0, true, false));
    }
}
