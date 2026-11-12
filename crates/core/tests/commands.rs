//! The command-clearing contracts (`CCObject::ClearCurrentCommand` 0x0073C730, through its callers): which command under
//! way a script's or the engine's clear ends, and the COMMAND_COMPLETE (36) the object's script then receives.

mod common;

use common::{call, creature, events, world};
use paragon_core::Value::{Int as I, Object as O};
use paragon_core::script_commands::{
    ADD_COMMAND, CLEAR_ALL_COMMANDS, CLEAR_CURRENT_COMMAND, COMMAND_WAIT, ENGINE_APPLY_EFFECT_ON_OBJECT,
    GET_REMAINING_COOLDOWN, LINK_AREA_MINI_MAPS, SET_COOLDOWN, SET_OBJECT_ACTIVE,
};
use paragon_core::{
    ATTACK, CLEARED, COMMAND_COMPLETE, CommandData, EXECUTE_EFFECT, FAILED, SUCCESSFUL, USE_ABILITY, WAIT, World,
    current_command_type,
};

/// `GetCurrentCommandType` (0x0073C600) reads the type of the command at the head of the object's list (+0x2DC), which holds
/// a command not yet begun as well as one under way: a creature with an attack queued and none begun answers ATTACK (so the
/// weapon-set swap clears it, and a modal ability's blend tree comes off at once); only an empty list answers 0
/// (0x0073C60A).
#[test]
fn get_current_command_type_0x0073c600_counts_a_queued_head() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    assert_eq!(current_command_type(&w, c), 0);
    w.get_mut(c).unwrap().commands.push_back(CommandData {
        kind: ATTACK,
        ..CommandData::default()
    });
    assert!(w.get(c).unwrap().current.is_none());
    assert_eq!(current_command_type(&w, c), ATTACK);
}

/// A creature with a command of `kind` under way, static or not, and a static and a plain one waiting.
fn busy(kind: i32, is_static: bool) -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    w.add_command(
        c,
        CommandData {
            kind,
            is_static,
            ..CommandData::default()
        },
    );
    w.start_next(c);
    for is_static in [true, false] {
        w.add_command(
            c,
            CommandData {
                kind: WAIT,
                is_static,
                ..CommandData::default()
            },
        );
    }
    events(&mut w);
    (w, c)
}

/// The COMMAND_COMPLETEs queued to `c`: (the command's type, its status).
fn completions(w: &mut World, c: u32) -> Vec<(i32, i32)> {
    events(w)
        .into_iter()
        .filter(|e| e.0 == c && e.1 == COMMAND_COMPLETE)
        .map(|e| (e.3[0], e.3[1]))
        .collect()
}

/// `ClearCurrentCommand` 0x0073C759: the script command ClearCurrentCommand (`ClearCurrentCommand(-2, 0, 1, 0)`, 0x0065BF8A)
/// leaves a static command under way (a death's ExecuteEffect: +0xC is 1, 0x0073C749 and 0x0073C74E) running, and ends any
/// other as cleared (0x0073C776, its a4 of 1), whatever its step.
#[test]
fn clear_current_command_leaves_a_static_command_running() {
    let (mut w, c) = busy(EXECUTE_EFFECT, true);
    call(&mut w, c, CLEAR_CURRENT_COMMAND, &[O(c)]);
    assert!(
        w.get(c)
            .unwrap()
            .current
            .as_ref()
            .is_some_and(|q| q.kind == EXECUTE_EFFECT)
    );
    assert!(completions(&mut w, c).is_empty());
    let (mut w, c) = busy(EXECUTE_EFFECT, false);
    call(&mut w, c, CLEAR_CURRENT_COMMAND, &[O(c)]);
    assert!(w.get(c).unwrap().current.is_none());
    assert_eq!(completions(&mut w, c), [(EXECUTE_EFFECT, CLEARED)]);
}

/// `ClearCurrentCommand` 0x0073C752: a deactivation (`CCObject::SetActive` 0x00698CD0's `ClearAllCommands(1, 1)`, here
/// SetObjectActive(FALSE) with no animation) ends even a static command under way, with its COMMAND_COMPLETE, while the
/// clear of the queue (0x0073C985) keeps the static command waiting and frees the other.
#[test]
fn clear_current_command_ends_a_static_command_on_deactivation() {
    let (mut w, c) = busy(EXECUTE_EFFECT, true);
    call(&mut w, c, SET_OBJECT_ACTIVE, &[O(c), I(0), I(0), I(0)]);
    let o = w.get(c).unwrap();
    assert!(!o.active);
    assert!(o.current.is_none());
    assert_eq!(o.commands.iter().map(|q| q.is_static).collect::<Vec<_>>(), [true]);
    assert_eq!(completions(&mut w, c), [(EXECUTE_EFFECT, CLEARED)]);
}

/// `ClearCurrentCommand` with nothing under way does nothing (0x0073C73D); a soft clear (ClearAllCommands(object, FALSE),
/// a4 0) ends a command under way only where its front sub-action gives way, its byte +4 0 (0x0073C77A, 0x0073C77F: a wait,
/// a move), or where it has none left (0x0073C76D, a finished command); a command whose step does not give way (an
/// ExecuteEffect's) keeps running.
#[test]
fn clear_current_command_a_soft_clear_ends_only_a_step_that_gives_way() {
    let (mut w, area) = world();
    let idle = creature(&mut w, area, 0, [0.0; 3]);
    call(&mut w, idle, CLEAR_CURRENT_COMMAND, &[O(idle)]);
    assert!(completions(&mut w, idle).is_empty());
    for (kind, ends) in [(WAIT, true), (EXECUTE_EFFECT, false)] {
        let (mut w, c) = busy(kind, false);
        call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(0)]);
        assert_eq!(w.get(c).unwrap().current.is_none(), ends, "{kind}");
        assert_eq!(completions(&mut w, c).len(), usize::from(ends), "{kind}");
    }
}

/// The script command ClearAllCommands (538, `ScriptCommand::CLEARALLCOMMANDS` 0x0065BDE0): the clear is hard only where the
/// int is exactly 1 (0x0065BE3E `CMP [ESP+0x8], 0x1; SETZ CL`), so a 2 is a soft clear and leaves a step that does not give
/// way running; it answers 1 for any object that exists, whatever it cleared (0x0065BE50), and 0 for none (0x0065BE3C).
#[test]
fn clear_all_commands_is_hard_only_for_1_and_answers_whether_the_object_exists() {
    let (mut w, c) = busy(EXECUTE_EFFECT, false);
    assert_eq!(call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(2)]), [I(1)]);
    assert!(w.get(c).unwrap().current.is_some());
    assert_eq!(call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(1)]), [I(1)]);
    assert!(w.get(c).unwrap().current.is_none());
    assert_eq!(completions(&mut w, c), [(EXECUTE_EFFECT, CLEARED)]);
    assert_eq!(
        call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(1)]),
        [I(1)],
        "nothing left to clear"
    );
    assert_eq!(
        call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(paragon_core::OBJECT_INVALID), I(1)]),
        [I(0)]
    );
}

/// `CCModule::ForScript_LinkAreaMiniMaps` 0x00602AF0: the script gets TRUE (0x00602B4E), and each call keeps the pair as
/// given, in the script's case, with repeats (0x00602B24, 0x00602B38).
#[test]
fn link_area_mini_maps_0x00602af0_answers_true_and_appends_the_pair_as_given() {
    use paragon_core::Value::String as S;
    let (mut w, _) = world();
    let args = [S("Lot100AR".into()), S("lot101ar".into())];
    assert_eq!(call(&mut w, 0, LINK_AREA_MINI_MAPS, &args), [I(1)]);
    assert_eq!(call(&mut w, 0, LINK_AREA_MINI_MAPS, &args), [I(1)]);
    let pair = ("Lot100AR".to_owned(), "lot101ar".to_owned());
    assert_eq!(w.interface.minimap_links, [pair.clone(), pair]);
}

/// `SetCooldown` (0x0066A150, command 194) with 3 arguments pops no tag (`0066a1e6 CMP argc,4 / JL`), and
/// `GetRemainingCooldown` (0x0066A280, command 195) with 2 pops none (`0066a2fc CMP argc,3 / JL`): the empty tag.
#[test]
fn set_cooldown_0x0066a150_and_get_remaining_cooldown_0x0066a280_take_an_empty_tag_when_short() {
    use paragon_core::Value::{Float as F, Int as I, Object as O};
    let (mut w, _) = world();
    let hero = w.hero();
    assert_eq!(call(&mut w, hero, SET_COOLDOWN, &[O(hero), I(1), F(5.0)]), []);
    assert_eq!(call(&mut w, hero, GET_REMAINING_COOLDOWN, &[O(hero), I(1)]), [F(0.0)]);
}

/// `AddCommand` (0x0066E0E0, command 533): only a front of exactly 1 queues at the front (`0073ce93`, QueueCommand's
/// `param_3 == 1`); the behaviour is popped for more than 4 arguments alone (`0066e165 CMP argc,4 / JLE`).
#[test]
fn add_command_0x0066e0e0_fronts_only_for_one_and_takes_a_default_behaviour() {
    use paragon_core::Value::{Float as F, Int as I, Object as O};
    use paragon_core::{Functions, Machine, Op, Script};
    use std::sync::Arc;
    let (mut w, _) = world();
    let hero = w.hero();
    let add = |w: &mut paragon_core::World, seconds: f32, front: i32| {
        let ops = vec![
            Op::Const(I(0)),
            Op::Const(I(front)),
            Op::Const(F(seconds)),
            Op::Action {
                command: COMMAND_WAIT,
                args: 1,
            },
            Op::Const(O(hero)),
            Op::Action {
                command: ADD_COMMAND,
                args: 4,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = hero;
        machine.run(&script, &mut Functions::new(w)).unwrap();
    };
    add(&mut w, 1.0, 0);
    add(&mut w, 2.0, 2);
    add(&mut w, 3.0, 1);
    let waits: Vec<f32> = w.get(hero).unwrap().commands.iter().map(|c| c.floats[0]).collect();
    assert_eq!(waits, [3.0, 1.0, 2.0], "0073ce93: 2 goes to the back, 1 to the front");
}

/// `SetCooldown` (0x0066A150, command 194) reaches `CooldownManager::SetCooldown` 0x0071D630 (CALL at 0x0066A247), which
/// writes only an entry that exists: the ability's own (an empty tag) for a creature that has it, or the item ability's
/// instance for its tag; an item tag no instance holds, or an ability the creature lacks, keeps no cooldown.
#[test]
fn set_cooldown_0x0066a150_writes_only_an_existing_entry() {
    use paragon_core::Value::{Float as F, Int as I, Object as O, String as S};
    use paragon_core::{ItemInstance, ObjectType};
    let (mut w, _) = world();
    let hero = w.hero();
    assert_eq!(w.get(hero).unwrap().kind, ObjectType::Creature);
    w.get_mut(hero).unwrap().abilities.add_ability(10);
    w.party_state.item_abilities.insert(
        hero,
        vec![ItemInstance {
            ability: 20,
            tag: "ring".into(),
            item: 5,
        }],
    );
    let set = |w: &mut paragon_core::World, ability: i32, tag: &str| {
        call(w, hero, SET_COOLDOWN, &[O(hero), I(ability), F(5.0), S(tag.into())]);
        call(w, hero, GET_REMAINING_COOLDOWN, &[O(hero), I(ability), S(tag.into())])
    };
    assert_eq!(set(&mut w, 10, ""), [F(5.0)], "the creature's own ability");
    assert_eq!(set(&mut w, 11, ""), [F(0.0)], "an ability it does not have");
    assert_eq!(set(&mut w, 20, "ring"), [F(5.0)], "an item ability's instance");
    assert_eq!(set(&mut w, 20, "belt"), [F(0.0)], "an item tag with no instance");
}

/// `CCCreature::SetIsStatue` runs `ClearAllCommands(1, 1)` (PUSH 1 / PUSH 1 / CALL 0x0073C930 at 0x0069F4B3): with
/// and_static, a static command under way is ended as cleared too.
#[test]
fn set_is_statue_ends_a_static_command_under_way_0x0069f4b3() {
    let (mut w, c) = busy(WAIT, true);
    paragon_core::set_is_statue(&mut w, c, true);
    assert!(w.get(c).unwrap().current.is_none());
    assert_eq!(completions(&mut w, c), [(WAIT, CLEARED)]);
}

/// `CCCreature::SetIsStatue` (0x0069F4A0) freezes a statue's animation (pause 0x0069F4C9, its next animation played again at
/// 0x0069F4F1, speed 0 at 0x0069F500) and thaws a creature made one again (0x0069F515, 0x0069F524): both are queued for the host,
/// in order, a creature's only.
#[test]
fn set_is_statue_0x0069f4a0_queues_the_freeze_and_the_thaw() {
    let (mut w, c) = busy(WAIT, true);
    paragon_core::set_is_statue(&mut w, c, true);
    paragon_core::set_is_statue(&mut w, c, false);
    assert_eq!(w.statues, [(c, true), (c, false)]);
}

/// `EffectsManager::ApplyEffectType2` (0x007A01A0, 0x007A01CD): the type 2 effect's visual starts only with the LootShimmer
/// option on; engine int 0 is written either way.
#[test]
fn apply_effect_type_2_0x007a01a0_starts_its_visual_only_with_loot_shimmer_on() {
    use paragon_core::Value::{Engine as E, Float, Int, Object};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    let shown = |w: &mut World, on: bool| {
        w.interface.loot_shimmer = on;
        let id = w.keep(paragon_core::EngineData::Effect(paragon_core::EffectData {
            kind: 2,
            ints: vec![77],
            ..Default::default()
        }));
        let effect = E(paragon_core::Engine { kind: 0x13, id });
        call(
            w,
            hero,
            ENGINE_APPLY_EFFECT_ON_OBJECT,
            &[Int(1), effect, Object(c), Float(0.0), Object(hero), Int(0)],
        );
        let e = w
            .get(c)
            .unwrap()
            .effects
            .iter()
            .rev()
            .find(|e| e.kind == 2)
            .unwrap()
            .clone();
        assert_eq!(e.engine.ints.first(), Some(&0x47B));
        e.engine.ints.get(2).copied().unwrap_or(0)
    };
    assert_eq!(shown(&mut w, false), 0);
    assert_eq!(shown(&mut w, true), 77);
}

/// `CSSubActionHandler::RemoveTemporaryTrees` (0x007A2110): a creature owner is done (1, 0x007A21DD) with its tree change; any
/// other owner fails the sub-action (-1, 0x007A2157).
#[test]
fn remove_temporary_trees_0x007a2110_answers_failed_without_a_creature() {
    use paragon_core::carry_out::{TreeChange, remove_temporary_trees};
    assert_eq!(remove_temporary_trees(false, 1, "t", true, false), Err(-1));
    assert_eq!(
        remove_temporary_trees(true, 1, "t", true, false),
        Ok(TreeChange::RemoveTemporary)
    );
}

/// `CooldownManager::SetCooldown` (0x0071D630): a time under 0 is stored as 0 (`0071D66E JP` keeps what is not under 0).
#[test]
fn set_cooldown_0x0071d630_stores_a_negative_time_as_0() {
    use paragon_core::Value::{Float as F, Int as I, Object as O, String as S};
    let (mut w, _) = world();
    let hero = w.hero();
    w.get_mut(hero).unwrap().abilities.add_ability(7);
    call(&mut w, hero, SET_COOLDOWN, &[O(hero), I(7), F(5.0), S("".into())]);
    assert_eq!(
        call(&mut w, hero, GET_REMAINING_COOLDOWN, &[O(hero), I(7), S("".into())]),
        [F(5.0)]
    );
    call(&mut w, hero, SET_COOLDOWN, &[O(hero), I(7), F(-3.0), S("".into())]);
    assert_eq!(
        call(&mut w, hero, GET_REMAINING_COOLDOWN, &[O(hero), I(7), S("".into())]),
        [F(0.0)]
    );
}

/// `CCCreature::PlayMissEvadeReaction` (0x006AAE20) counts the attacker's waiting commands (the list at +0x2CC, size +0x2D4,
/// 0x006AAEC6): `StartNextCommand` (0x0073C7D0) pops the head into the command under way, so an attacker mid-attack with nothing
/// queued after it counts 0 and the idle target may evade; one more queued behind it counts 1 and the target may not.
#[test]
fn play_miss_evade_reaction_0x006aae20_counts_only_the_waiting_commands() {
    use paragon_core::performing::{evade_allowed, waiting_commands};
    let (mut w, area) = world();
    let attacker = creature(&mut w, area, 0, [0.0; 3]);
    let attack = || CommandData {
        kind: ATTACK,
        ..CommandData::default()
    };
    w.add_command(attacker, attack());
    assert_eq!(waiting_commands(&w, attacker), 1);
    w.start_next(attacker);
    assert!(w.get(attacker).unwrap().current.is_some());
    assert_eq!(waiting_commands(&w, attacker), 0);
    assert!(evade_allowed(None, waiting_commands(&w, attacker), false));
    w.add_command(attacker, attack());
    assert!(!evade_allowed(None, waiting_commands(&w, attacker), false));
}

/// `Commands::DeathblowStart` (0x00745E10) answers 0 at 0x00745EAF and 0x00745F3D with no sub-action queued; `StartNextCommand`
/// (0x0073C7D0) drops the answer and the command, left current with nothing to run, ends in success at the next step's head
/// (`StepCommands` 0x0073D320, `ClearCurrentCommand(1, 1, 1, 0)`): finished, its COMMAND_COMPLETE not sent before that.
#[test]
fn deathblow_start_0x00745e10_refused_ends_as_a_finished_success() {
    use paragon_core::START_REFUSED_END;
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    w.add_command(
        c,
        CommandData {
            kind: paragon_core::DEATHBLOW,
            ..CommandData::default()
        },
    );
    w.start_next(c);
    events(&mut w);
    w.complete(c, START_REFUSED_END);
    assert!(w.finished(c));
    assert!(w.get(c).unwrap().current.is_some());
    assert!(completions(&mut w, c).is_empty());
}

/// `CCCreature::PlayMissEvadeReaction` (0x006AAE20): 176 on an even rand() and 181 on an odd one, whatever the clips
/// (0x006AAFBA to 0x006AAFD2); the facing test takes the 3-D way to the attacker normalised, then `Vector3::AngleBetween` on the
/// ground against the orientation vector, so a height difference alone does not refuse, and an attacker on the target's own
/// spot is at (1, 0, 0).
#[test]
fn play_miss_evade_reaction_0x006aae20_draws_the_row_by_parity_and_faces_on_the_ground() {
    use paragon_core::performing::{evade_faces, evade_row};
    /// Fixture: rand() draws, one even and one odd.
    const EVEN: u32 = 4;
    /// Fixture: an odd rand() draw.
    const ODD: u32 = 7;
    /// Fixture: an attacker straight ahead of a target facing north, and well above it.
    const AHEAD_ABOVE: [f32; 3] = [0.0, 2.0, 3.0];
    /// Fixture: an attacker 45 degrees off to the side.
    const AT_45: [f32; 3] = [2.0, 2.0, 0.0];
    use paragon_core::performing::{EVADE_V1, EVADE_V2};
    assert_eq!((evade_row(EVEN), evade_row(ODD)), (EVADE_V2, EVADE_V1));
    let north = [0.0, 1.0, 0.0];
    // Straight ahead and well above: the angle on the ground is 0.
    assert!(evade_faces([0.0; 3], AHEAD_ABOVE, north));
    // 45 degrees off to the side refuses.
    assert!(!evade_faces([0.0; 3], AT_45, north));
    // On the target's spot the way is (1, 0, 0): 90 degrees from north, so refused; from east, faced.
    assert!(!evade_faces([0.0; 3], [0.0; 3], north));
    assert!(evade_faces([0.0; 3], [0.0; 3], [1.0, 0.0, 0.0]));
}

/// `Commands::UseAbilityEnd` (0x00746BA0): a use that ends other than in success (its status against 1 at 0x00746BE6) has its
/// conjure visual taken off by the ability (0x00746C29), which the world hands the host with the ability, the command's int 0;
/// one that ends in success does not.
#[test]
fn use_ability_end_0x00746ba0_lets_the_conjure_go_only_on_a_failure() {
    /// Fixture: an ability id.
    const ABILITY: i32 = 10_000;
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let ends = |w: &mut World, status: i32| {
        w.add_command(
            c,
            CommandData {
                kind: USE_ABILITY,
                ints: vec![ABILITY],
                ..CommandData::default()
            },
        );
        w.start_next(c);
        w.complete(c, status);
        events(w);
    };
    ends(&mut w, FAILED);
    assert_eq!(std::mem::take(&mut w.failed_uses), [(c, ABILITY)]);
    ends(&mut w, SUCCESSFUL);
    assert!(w.failed_uses.is_empty());
}
