//! The combat area's one helper file: the set-up, the calls and the reads its requirements share (the combat
//! record's, the attack's, the melee rings' and the area-of-effect object's), a section a subject. A
//! requirement's file adds nothing of its own here but through the area's keeper.

pub(crate) use crate::game::carrier::recorded::Recorded;
pub(crate) use crate::game::combat::aoe::{AoeData, AreaOfEffectApplied, ENTER, EXIT, HEARTBEAT, listed};
pub(crate) use crate::game::combat::attack::attack_record::Hand;
pub(crate) use crate::game::combat::attack::reach::MELEE_REACH;
pub(crate) use crate::game::combat::attack::swing::FLAG_SWING_DISABLED;
pub(crate) use crate::game::combat::attack::tests_support::{KIT, armed, command_result, impact};
pub(crate) use crate::game::combat::attack::{ATTACK_IMPACT, COMMAND_PENDING, FAILED, RESULT_DEATHBLOW, RESULT_MISS};
pub(crate) use crate::game::combat::melee_ring::{
    RingFit, RingWalls, Walls, claimants, creatures_in_ring, melee_ring_place, melee_ring_spot, nearest_usable_ring,
    refresh_melee_ring, ring_centre,
};
pub(crate) use crate::game::combat::tests::call;
pub(crate) use crate::game::commands::contract_tests::{FRAME_MS, Stage, on, open_body};
pub(crate) use crate::game::commands::{ATTACK, CLEARED, COMMAND_COMPLETE, SUCCESSFUL};
pub(crate) use crate::game::effects::EffectData;
pub(crate) use crate::game::effects::life::Notify;
pub(crate) use crate::game::swing::{ATTACK_SWING, NO_SPACE};
pub(crate) use crate::gui::GameMode;
pub(crate) use crate::math::{Vec2, Vec3};
pub(crate) use crate::scripting::commands::Functions;
pub(crate) use crate::scripting::commands::names::{
    CLEAR_ALL_COMMANDS, COMMAND_ATTACK, EFFECT_AREA_OF_EFFECT, ENGINE_APPLY_EFFECT_ON_OBJECT, GET_CURRENT_EVENT,
    GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_TARGET, GET_EVENT_TYPE, IS_IN_AOE, PRINT_INTEGER,
    PRINT_OBJECT, SET_ATTACK_DURATION, SET_ATTACK_RESULT,
};
pub(crate) use crate::scripting::events::{EventData, Scripts};
pub(crate) use crate::scripting::machine::{Machine, Op, Script};
pub(crate) use crate::scripting::value::OBJECT_INVALID;
pub(crate) use crate::scripting::value::Value::{self, Float as F, Int as I, Object as O};
pub(crate) use crate::test_support::{ANY, Tables, set_health};
pub(crate) use crate::world::World;
pub(crate) use crate::world::state::object::ObjectType;
pub(crate) use std::sync::Arc;

// The combat record's: a creature in an area, another beside it, its queued commands, a script of one command.
/// A script `caller` runs: `cells` pushed (the first on top), then `command` called on them; whether it ran to its
/// end (a command failing the script answers its error).
pub(crate) fn run_script(
    w: &mut World,
    caller: u32,
    command: u16,
    cells: &[Value],
) -> Result<(), crate::scripting::machine::Error> {
    let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: cells.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    machine.run(&script, &mut crate::scripting::delivery::functions(w))
}

/// A creature at `at` in an area of its own, the hero's, so the world's pass updates it.
pub(crate) fn in_area(w: &mut World, at: Vec3) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.place_mut(hero).unwrap().area = area;
    let c = w.add(ObjectType::Creature, "c", "c", area, at);
    w.standing_mut(c).unwrap().allegiance.group = 0;
    c
}

/// Another creature in `c`'s area, at `at`.
pub(crate) fn beside(w: &mut World, c: u32, at: Vec3) -> u32 {
    let area = w.place(c).unwrap().area;
    w.add(ObjectType::Creature, "e", "e", area, at)
}

/// The commands queued on `c`, as (kind, int 0).
pub(crate) fn queued(w: &World, c: u32) -> Vec<(i32, i32)> {
    let commands = &w.orders(c).unwrap().commands;
    commands
        .iter()
        .map(|q| (q.kind, q.ints.first().copied().unwrap_or(0)))
        .collect()
}

// The attack's stage: the recorded body on open ground, the fight, the scripts' answers and the clip's times.
/// Where the attacker stands: the middle of the open ground.
pub(crate) const HERE: Vec3 = Vec3::new(10.0, 10.0, 0.0);
/// A distance between two humans' centres from which a melee attacker strikes without a step: inside the ring's stand
/// distance (the target's space 0.35 + 1.2, plus the attacker's 0.35: `MeleeRing::Claim` 0x007CC2B0) and within both
/// spaces and 1.2 m (`InMeleeReach` 0x006A3D00).
pub(crate) const CLOSE: f32 = 1.8;
/// A distance out of a melee attacker's reach.
pub(crate) const FAR: f32 = 6.0;
/// The swing clip's length, the time of its impact event and of its "Left" impact event, seconds.
pub(crate) const CLIP: f32 = 2.0;
pub(crate) const IMPACT: f32 = 1.0;
pub(crate) const LEFT_IMPACT: f32 = 0.5;
/// The clip less its blend, a fifth of it (`Animation::BlendLength` with the code -2.0, in `CCCreature::
/// PlayAttackAnimationRow` 0x006A41A0).
pub(crate) const SWING: f32 = CLIP - CLIP / 5.0;
/// The scripts' attack duration in a test that sets one.
pub(crate) const DURATION: f32 = 1.25;
/// A hit, as the scripts' COMBAT_RESULT_HIT.
pub(crate) const HIT: i32 = 1;
/// The id of the clip's attack-impact event (`CCCreature::OnAnimationEvent` 0x006C0BF0, its case for id 1), and of
/// its impact-reaction event (its case for id 2).
pub(crate) const EVENT_ATTACK_IMPACT: u32 = 1;
pub(crate) const EVENT_ATTACK_IMPACT_REACTION: u32 = 2;
/// The time of the reaction event in a test's clip that has one, seconds.
pub(crate) const REACTION: f32 = 0.5;
/// The most frames a test waits for a stage of the attack.
pub(crate) const MOST_FRAMES: usize = 100;

/// A body at `here` facing +x, with the swing clip and its marks.
pub(crate) fn body(here: Vec3) -> Recorded {
    let mut body = open_body(here);
    body.clips.insert(ATTACK_SWING, CLIP);
    body.marks.insert(
        ATTACK_SWING,
        vec![
            (IMPACT, EVENT_ATTACK_IMPACT, ""),
            (LEFT_IMPACT, EVENT_ATTACK_IMPACT, "Left"),
        ],
    );
    body
}

/// A stage with an attacker at [`HERE`] facing its target, `away` metres along +x, every creature's personal space a
/// human's. The attacker is shown, so it hears its swing clip's events.
pub(crate) fn fight(away: f32) -> (Stage, u32, u32) {
    let (mut s, attacker, target) = fight_with_no_ground(away);
    s.give_open_ground();
    (s, attacker, target)
}

/// [`fight`] in an area with no walk grid.
pub(crate) fn fight_with_no_ground(away: f32) -> (Stage, u32, u32) {
    let mut s = Stage::new();
    s.data = Some(&crate::world::game::HUMAN_SPACES);
    let attacker = s.creature(HERE);
    let target = s.creature(HERE + Vec3::X * away);
    s.fighters.insert(attacker, body(HERE));
    s.show(attacker);
    (s, attacker, target)
}

/// `AddCommand(attacker, CommandAttack(target, forced))`.
pub(crate) fn attack(s: &mut Stage, attacker: u32, target: u32, forced: i32) {
    let command = s.cmd(attacker, COMMAND_ATTACK, &[O(target), I(forced)]).remove(0);
    s.give(attacker, &command);
}

/// `SetAttackResult(OBJECT_SELF, main, an impact effect, off, an impact effect)`.
pub(crate) fn set_results(main: i32, off: i32) -> Vec<Op> {
    let mut ops = impact(9.0);
    ops.push(Op::Const(I(off)));
    ops.extend(impact(5.0));
    ops.push(Op::Const(I(main)));
    ops.push(Op::SelfObject);
    ops.push(Op::Action {
        command: SET_ATTACK_RESULT,
        args: 5,
    });
    ops
}

/// `SetAttackDuration(OBJECT_SELF, seconds)`.
pub(crate) fn set_duration(seconds: f32) -> Vec<Op> {
    vec![
        Op::Const(F(seconds)),
        Op::SelfObject,
        Op::Action {
            command: SET_ATTACK_DURATION,
            args: 2,
        },
    ]
}

/// The attacker's script answers COMMAND_PENDING with the two hands' results and the command result 1.
pub(crate) fn answers(s: &mut Stage, attacker: u32, main: i32, off: i32) {
    let mut ops = set_results(main, off);
    ops.extend(command_result(1));
    s.listen(attacker, on(COMMAND_PENDING, ops));
}

/// Frames until the attacker's swing clip has begun: the seconds at which it began.
pub(crate) fn until_swing(s: &mut Stage, attacker: u32) -> f32 {
    for _ in 0..MOST_FRAMES {
        s.frame(FRAME_MS);
        if !s.fighters[&attacker].played.is_empty() {
            return s.now;
        }
    }
    let body = &s.fighters[&attacker];
    panic!("no swing began: {:?} {:?}", body.asked, body.lines);
}

/// Frames until `seconds` after `since`.
pub(crate) fn until(s: &mut Stage, since: f32, seconds: f32) {
    while s.now < since + seconds {
        s.frame(FRAME_MS);
    }
}

/// Frames until the attacker's Attack is its previous command: the seconds at which it was.
pub(crate) fn until_ended(s: &mut Stage, attacker: u32) -> f32 {
    for _ in 0..MOST_FRAMES {
        s.frame(FRAME_MS);
        if s.current(attacker) == 0 && s.previous(attacker) == ATTACK {
            return s.now;
        }
    }
    let body = &s.fighters[&attacker];
    panic!("the attack never ended: {:?} {:?}", body.asked, body.lines);
}

/// The ATTACK_IMPACT events queued, taken off the queue: to whom, and the event.
pub(crate) fn impacts(s: &mut Stage) -> Vec<(u32, EventData)> {
    let mut events = s.queued();
    events.retain(|(_, e)| e.kind == ATTACK_IMPACT);
    events
}

/// The result of the one COMMAND_COMPLETE the attacker's script has had, the queue drained first.
pub(crate) fn result_heard(s: &mut Stage, attacker: u32) -> i32 {
    s.drain();
    assert_eq!(s.ran(attacker, COMMAND_COMPLETE), 1);
    s.seen(attacker, &COMMAND_COMPLETE.to_string())
}

/// The attacker's two hands' records.
pub(crate) fn hands(s: &Stage, attacker: u32) -> [Hand; 2] {
    crate::test_support::creature_data(s.w.get(attacker).unwrap())
        .attack
        .hands
}

// The melee rings': the test install of appearance rows and meleering tables, the ring's numbers, claims, refreshes
// and the probes that read places from outside.
/// The degrees of one place: 360 over the ring's 40 places (`MeleeRing::BuildPlaces` 0x007CB427..0x007CB451).
pub(crate) const STEP: f32 = 9.0;
/// The places of a ring (the table at 0x00B230F8).
pub(crate) const PLACES: usize = 40;
/// What `BuildPlaces` adds to a ring's clamped radius (0x007CB41B) and `MeleeRing::Claim` takes off for the stand
/// distance (0x007CC2FE).
pub(crate) const PAD: f32 = 0.1;
/// The share of `MeleeRingOffset` ring 0 keeps as its offset (0x00B0F500, multiplied at 0x006AC39E).
pub(crate) const OFFSET_SHARE: f32 = 0.6;
/// The bound `MeleeRingOffset` is held to either way (the float at 0x00C02204).
pub(crate) const MOST_OFFSET: f32 = 0.5;
/// How far a probe stands from the ring's centre: outside every stand distance here.
pub(crate) const RING_FAR: f32 = 5.0;
/// How close two points must be to be one: the arithmetic is the exe's in floats, the answers to a tenth of a
/// millimetre.
pub(crate) const RING_CLOSE: f32 = 1e-4;

/// Appearance rows of the fixtures' install (table 2, apr_base); every row has a `PerSpace` of [`HUMAN_SPACE`] unless
/// it says otherwise.
pub(crate) const HUMAN: i32 = 0;
/// `PerSpace` [`WIDE_SPACE`].
pub(crate) const WIDE: i32 = 1;
/// `PerSpace` [`NARROW_SPACE`]: a run and a body of one place on a human's ring.
pub(crate) const NARROW: i32 = 2;
/// `MeleeRingOffset` [`OFFSET`].
pub(crate) const OFFSET_ROW: i32 = 3;
/// `MeleeRingOffset` [`PAST_LIMIT`], and its negation.
pub(crate) const FAR_FORWARD: i32 = 4;
pub(crate) const FAR_BACK: i32 = 5;
/// Ring 0 disabled 0 to 360: closed all round.
pub(crate) const CLOSED: i32 = 6;
/// `MeleeRingUpdateAlways` set, no arc.
pub(crate) const ALWAYS: i32 = 7;
/// Update-always rings disabled from -45 to 45, 0 to 18, 0 to 18.5, 350 to 10, and 369 to 0.
pub(crate) const ARC: i32 = 8;
pub(crate) const ARC_18: i32 = 9;
pub(crate) const ARC_18_5: i32 = 10;
pub(crate) const WRAP_10: i32 = 11;
pub(crate) const PAST_TURN: i32 = 12;
/// A broodmother's ring 0: `PerSpace` [`BROOD_SPACE`], disabled 75 to -67, update-always.
pub(crate) const BROOD: i32 = 13;
/// A dragon's: ring 0 of `PerSpace` 0.5 closed all round with an offset past the limit; `meleering1` on node [`LEFT`]
/// (`Radius` [`LEFT_RADIUS`]), `meleering2` on node [`RIGHT`] (`Radius` [`RIGHT_RADIUS`]), `meleering3` without the
/// row, `meleering4` on node [`NEVER`].
pub(crate) const HANDS: i32 = 14;
/// Ring 0 of `PerSpace` 0.5 disabled 90 to 180 and update-always; `meleering1` on [`LEFT`] with no column of its own,
/// `meleering2` on [`RIGHT`] with `Radius` [`SPARSE_RADIUS`] alone.
pub(crate) const SPARSE: i32 = 15;
/// Ring 0 of `PerSpace` 0.5, `meleering1` on [`LEFT`] of `Radius` 0.5: two rings of one radius, open.
pub(crate) const TWO: i32 = 16;
/// [`TWO`] with ring 1 disabled 0 to 360.
pub(crate) const TWO_CLOSED_1: i32 = 17;
/// Ring 0 of `PerSpace` 0.5, `meleering1` on [`LEFT`] of `Radius` 3.0, `meleering2` on [`RIGHT`] of `Radius` 0.5.
pub(crate) const EDGE: i32 = 18;
/// Ring 0 of `PerSpace` 0.5 disabled 0 to 360, 0 to 350, 350 to 340, or from an end not a number to 360; each with
/// `meleering1` on [`LEFT`] of `Radius` 0.5, open.
pub(crate) const CLOSED_R1: i32 = 19;
pub(crate) const ALMOST_R1: i32 = 20;
pub(crate) const WRAPPED_R1: i32 = 21;
pub(crate) const NAN_R1: i32 = 22;

pub(crate) const HUMAN_SPACE: f32 = 0.35;
pub(crate) const WIDE_SPACE: f32 = 1.0;
pub(crate) const NARROW_SPACE: f32 = 0.01;
/// [`TWO`]'s, [`HANDS`]', [`SPARSE`]'s and [`EDGE`]'s ring 0 `PerSpace`.
pub(crate) const HALF_SPACE: f32 = 0.5;
pub(crate) const BROOD_SPACE: f32 = 1.8;
pub(crate) const OFFSET: f32 = 0.3;
pub(crate) const PAST_LIMIT: f32 = 2.0;
pub(crate) const LEFT_RADIUS: f32 = 0.3;
pub(crate) const RIGHT_RADIUS: f32 = 0.5;
pub(crate) const SPARSE_RADIUS: f32 = 0.2;
pub(crate) const EDGE_RADIUS: f32 = 3.0;
/// The crust node ids the meleering rows name.
pub(crate) const LEFT: i32 = 40;
pub(crate) const RIGHT: i32 = 41;
pub(crate) const NEVER: i32 = 42;

/// The tables a ring is read from: apr_base (2) and `meleering1` to `meleering9` (125 to 133).
pub(crate) const APPEARANCE: i32 = crate::TABLE_APPEARANCE;
pub(crate) const MELEERING_1: i32 = 125;
pub(crate) const MELEERING_2: i32 = 126;
pub(crate) const MELEERING_3: i32 = 127;
pub(crate) const MELEERING_4: i32 = 128;

/// The fixtures' install: the appearance rows above and their meleering rows.
pub(crate) struct Book;

impl crate::world::game::Data for Book {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if column != "CrustID" {
            return None;
        }
        match (table, row) {
            (MELEERING_1, HANDS | SPARSE | TWO | TWO_CLOSED_1 | EDGE | CLOSED_R1 | ALMOST_R1 | WRAPPED_R1 | NAN_R1) => {
                Some(LEFT)
            }
            (MELEERING_2, HANDS | SPARSE | EDGE) => Some(RIGHT),
            (MELEERING_4, HANDS) => Some(NEVER),
            _ => None,
        }
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        let arc = |start: f32, end: f32| match column {
            "MeleeRingDisabledStart" => Some(start),
            "MeleeRingDisabledEnd" => Some(end),
            _ => None,
        };
        let always = column == "MeleeRingUpdateAlways";
        if table == APPEARANCE {
            let space = match row {
                WIDE => WIDE_SPACE,
                NARROW => NARROW_SPACE,
                BROOD => BROOD_SPACE,
                HANDS | SPARSE | TWO | TWO_CLOSED_1 | EDGE | CLOSED_R1 | ALMOST_R1 | WRAPPED_R1 | NAN_R1 => HALF_SPACE,
                _ => HUMAN_SPACE,
            };
            if column == "PerSpace" {
                return Some(space);
            }
            if column == "MeleeRingOffset" {
                return match row {
                    OFFSET_ROW => Some(OFFSET),
                    FAR_FORWARD | HANDS => Some(PAST_LIMIT),
                    FAR_BACK => Some(-PAST_LIMIT),
                    _ => None,
                };
            }
            if always {
                return matches!(
                    row,
                    ALWAYS | ARC | ARC_18 | ARC_18_5 | WRAP_10 | PAST_TURN | BROOD | SPARSE
                )
                .then_some(1.0);
            }
            return match row {
                CLOSED | HANDS | CLOSED_R1 => arc(0.0, 360.0),
                ARC => arc(-45.0, 45.0),
                ARC_18 => arc(0.0, 18.0),
                ARC_18_5 => arc(0.0, 18.5),
                WRAP_10 => arc(350.0, 10.0),
                PAST_TURN => arc(369.0, 0.0),
                BROOD => arc(75.0, -67.0),
                SPARSE => arc(90.0, 180.0),
                ALMOST_R1 => arc(0.0, 350.0),
                WRAPPED_R1 => arc(350.0, 340.0),
                NAN_R1 => arc(f32::NAN, 360.0),
                _ => None,
            };
        }
        let radius = column == "Radius";
        match (table, row) {
            (MELEERING_1, HANDS) if radius => Some(LEFT_RADIUS),
            (MELEERING_2, HANDS) if radius => Some(RIGHT_RADIUS),
            (MELEERING_1 | MELEERING_2, HANDS) => arc(0.0, 0.0).or(always.then_some(0.0)),
            (MELEERING_2, SPARSE) if radius => Some(SPARSE_RADIUS),
            (MELEERING_1, TWO | CLOSED_R1 | ALMOST_R1 | WRAPPED_R1 | NAN_R1) if radius => Some(HALF_SPACE),
            (MELEERING_1, TWO | CLOSED_R1 | ALMOST_R1 | WRAPPED_R1 | NAN_R1) => arc(0.0, 0.0),
            (MELEERING_1, TWO_CLOSED_1) if radius => Some(HALF_SPACE),
            (MELEERING_1, TWO_CLOSED_1) => arc(0.0, 360.0),
            (MELEERING_1, EDGE) if radius => Some(EDGE_RADIUS),
            (MELEERING_2, EDGE) if radius => Some(RIGHT_RADIUS),
            _ => None,
        }
    }

    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }

    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        // `meleering3` has no row for any appearance; `meleering5` to `meleering9` are not in the install.
        matches!(table, MELEERING_1 | MELEERING_2 | MELEERING_3 | MELEERING_4).then_some(1)
    }
}

/// A ring's radius for a space: the space, the reach and the pad (`CreateMeleeRings` 0x006AC3B0, `BuildPlaces`
/// 0x007CB400).
pub(crate) fn radius(space: f32) -> f32 {
    space + MELEE_REACH + PAD
}

/// Where an attacker of `space` and ring offset `offset` stands from the centre of a ring of `radius`
/// (`MeleeRing::Claim` 0x007CC2FB..0x007CC313).
pub(crate) fn stand(radius: f32, space: f32, offset: f32) -> f32 {
    radius - PAD + space + offset
}

/// Functions over `world` with the fixtures' install.
pub(crate) fn with_book(world: &mut World) -> Functions<'_> {
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = Some(&Book);
    f
}

/// A creature of appearance `row` at `at`, facing +Y, in the hero's area (so updated: a ring's refresh is its owner's).
pub(crate) fn creature(world: &mut World, row: i32, at: Vec3) -> u32 {
    let area = world.place(world.hero()).unwrap().area;
    let c = world.add(ObjectType::Creature, "c", "c", area, at);
    world.model_state_mut(c).unwrap().appearance = row;
    world.place_mut(c).unwrap().orientation = Vec3::Y;
    c
}

/// The unit direction of a bearing, degrees clockwise from +Y.
pub(crate) fn toward(bearing: f32) -> Vec2 {
    let (s, c) = bearing.to_radians().sin_cos();
    Vec2::new(s, c)
}

/// The point at `bearing` and `distance` from `centre`, at `centre`'s height.
pub(crate) fn at_bearing(centre: Vec3, bearing: f32, distance: f32) -> Vec3 {
    centre + (toward(bearing) * distance).extend(0.0)
}

/// The middle bearing of place `p`.
pub(crate) fn middle(p: usize) -> f32 {
    p as f32 * STEP + STEP / 2.0
}

/// The bearing of `p` from `centre`, in [0, 360).
pub(crate) fn bearing(p: Vec2, centre: Vec2) -> f32 {
    let d = p - centre;
    d.x.atan2(d.y).to_degrees().rem_euclid(360.0)
}

/// The place `p` stands over on a ring centred at `centre`.
pub(crate) fn place_of(p: Vec2, centre: Vec2) -> usize {
    (bearing(p, centre) / STEP) as usize % PLACES
}

/// Ring `ring`'s centre of `target`, as GetMeleeRingPosition answers it.
pub(crate) fn centre(world: &mut World, target: u32, ring: i32) -> Vec3 {
    ring_centre(world, &Book, target, ring).expect("the ring")
}

/// `attacker`'s claim on `target`'s rings, every point fitting on level ground at height 0.
pub(crate) fn claim(world: &mut World, attacker: u32, target: u32) -> Option<Vec2> {
    melee_ring_spot(world, &Book, attacker, target, true, &|_, _| Some(0.0))
}

/// `attacker`'s find on `target`'s rings (no claim), every point fitting.
pub(crate) fn find(world: &mut World, attacker: u32, target: u32) -> Option<Vec2> {
    melee_ring_spot(world, &Book, attacker, target, false, &|_, _| Some(0.0))
}

/// `attacker`'s claim with `fits` the walk grid's answer for a point (its height, or none).
pub(crate) fn claim_fitting(
    world: &mut World,
    attacker: u32,
    target: u32,
    fits: &dyn Fn(Vec2) -> Option<f32>,
) -> Option<Vec3> {
    let fit = |p: Vec2, _: f32| fits(p);
    melee_ring_place(world, &Book, attacker, target, true, RingFit::By(&fit))
}

/// `owner`'s own refresh of its rings (its update's), over `walls`.
pub(crate) fn refresh(world: &mut World, owner: u32, walls: &RingWalls<'_>) {
    refresh_melee_ring(world, &Book, owner, Walls::Given(walls));
}

/// `owner`'s refresh with no wall anywhere and the ground at 0.
pub(crate) fn refresh_open(world: &mut World, owner: u32) {
    refresh(world, owner, &RingWalls::open());
}

/// `owner` perceives exactly `ids`.
pub(crate) fn perceive(world: &mut World, owner: u32, ids: &[u32]) {
    crate::test_support::creature_data_mut(world.get_mut(owner).unwrap())
        .perception
        .replace(ids.iter().copied());
}

/// The bodies GetCreaturesInMeleeRing lists on place `p` of `owner`'s ring `ring` (the owner facing +Y).
pub(crate) fn bodies_on(world: &World, owner: u32, ring: i32, p: usize) -> Vec<u32> {
    let start = p as f32 * STEP;
    creatures_in_ring(world, owner, start, start + 1.0, false, ring)
}

/// The places of `owner`'s ring 0 that list `body`.
pub(crate) fn places_of(world: &World, owner: u32, body: u32) -> Vec<usize> {
    (0..PLACES)
        .filter(|&p| bodies_on(world, owner, 0, p).contains(&body))
        .collect()
}

/// The place a narrow attacker standing `distance` from ring 0's centre under place `p` is given by a find: `p` itself
/// where the place is free to it, another where it is not, none where no place is.
pub(crate) fn given(world: &mut World, target: u32, p: usize, distance: f32) -> Option<usize> {
    let c = centre(world, target, 0);
    let probe = creature(world, NARROW, at_bearing(c, middle(p), distance));
    find(world, probe, target).map(|q| place_of(q, c.xy()))
}

/// The places of `target`'s ring 0 a narrow attacker from outside every stand distance is refused.
pub(crate) fn refused_from_afar(world: &mut World, target: u32) -> Vec<usize> {
    (0..PLACES)
        .filter(|&p| given(world, target, p, RING_FAR) != Some(p))
        .collect()
}

/// The claimants of ring `ring` of `target`.
pub(crate) fn holders(world: &World, target: u32, ring: usize) -> Vec<u32> {
    claimants(world, target, ring)
}

/// Whether `a` is within [`RING_CLOSE`] of `b`.
pub(crate) fn near(a: Vec3, b: Vec3) -> bool {
    a.distance(b) < RING_CLOSE
}

/// The centre and radius of the ring the strike point takes from `from` (`NearestUsableRing` 0x007CC1A0).
pub(crate) fn nearest(world: &mut World, target: u32, from: Vec3) -> Option<(Vec3, f32)> {
    // A creature never given its model is built at its first ask that can write its rings.
    let _ = ring_centre(world, &Book, target, 0);
    nearest_usable_ring(with_book(world).game.world, target, from)
}

// The area-of-effect object's: the persistent table, the plate's script, the events printed as a script sees them,
// the scan's world.
/// m2da_base's `VFX PERSISTENT`, `persistent.gda`: an area effect's row of shape and sizes.
pub(crate) const TABLE_PERSISTENT: i32 = 96;

/// persistent.gda's rows the requirements use: 10 the dwarven pressure plate (a 1.5 by 1.5 rectangle), 1 a sphere of 3.
pub(crate) const PERSISTENT: Tables = Tables {
    floats: &[
        (TABLE_PERSISTENT, "Width", 10, 1.5),
        (TABLE_PERSISTENT, "Length", 10, 1.5),
        (TABLE_PERSISTENT, "Radius", 1, 3.0),
    ],
    strings: &[
        (TABLE_PERSISTENT, "Shape", 10, "R"),
        (TABLE_PERSISTENT, "Shape", 1, "C"),
        (TABLE_PERSISTENT, "Label", 10, "AOE_PRESSURE_PLATE_SQR_DWF"),
    ],
    ..Tables::NONE
};

/// The row of [`PERSISTENT`] that is a sphere of radius 3.
pub(crate) const SPHERE_ROW: i32 = 1;
/// The row of [`PERSISTENT`] that is the dwarven pressure plate.
pub(crate) const PLATE_ROW: i32 = 10;
/// The effect's ability in [`aoe_effect`].
pub(crate) const ABILITY: i32 = 7;
/// The effect's id in [`aoe_effect`].
pub(crate) const EFFECT_ID: i32 = 41;
/// The visual row the effect's engine int 2 names in [`aoe_effect`].
pub(crate) const VISUAL_ROW: i32 = 5;
/// objects.rs's array of objects (`object[]`), the type GetCreaturesInAOE answers.
pub(crate) const OBJECTS: u8 = 0x43;

/// The area effect's script, "plate": prints its event's type, creator, target, int 0 and object 0, and whether the
/// target is listed in OBJECT_SELF (IsInAOE).
pub(crate) fn plate_script() -> Arc<Script> {
    let int = |i| Op::Const(Value::Int(i));
    let ev = || Op::Action {
        command: GET_CURRENT_EVENT,
        args: 0,
    };
    let action = |command, args| Op::Action { command, args };
    let print = |command: u16, mut get: Vec<Op>| {
        let mut ops = vec![int(0)];
        ops.append(&mut get);
        ops.push(Op::Action { command, args: 2 });
        ops
    };
    let mut ops = Vec::new();
    ops.extend(print(PRINT_INTEGER, vec![ev(), action(GET_EVENT_TYPE, 1)]));
    ops.extend(print(PRINT_OBJECT, vec![ev(), action(GET_EVENT_CREATOR, 1)]));
    ops.extend(print(PRINT_OBJECT, vec![ev(), action(GET_EVENT_TARGET, 1)]));
    ops.extend(print(PRINT_INTEGER, vec![int(0), ev(), action(GET_EVENT_INTEGER, 2)]));
    ops.extend(print(PRINT_OBJECT, vec![int(0), ev(), action(GET_EVENT_OBJECT, 2)]));
    ops.extend(print(
        PRINT_INTEGER,
        vec![Op::SelfObject, ev(), action(GET_EVENT_TARGET, 1), action(IS_IN_AOE, 2)],
    ));
    ops.push(Op::Retn);
    Arc::new(Script::assemble("plate", ops))
}

pub(crate) struct Table;

impl Scripts for Table {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        (name == "plate").then(plate_script)
    }
}

/// What one event printed on the plate's script: type, creator, target, int 0, object 0, IsInAOE(target, self).
/// Whether IsInAOE answers the event's creature listed in the object, as the plate's script prints it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Listing {
    WhileListed,
    WhileUnlisted,
}

pub(crate) fn printed(kind: i32, creator: u32, target: u32, ability: i32, aoe: u32, listing: Listing) -> Vec<String> {
    vec![
        kind.to_string(),
        format!("{creator:x}"),
        format!("{target:x}"),
        ability.to_string(),
        format!("{aoe:x}"),
        i32::from(listing == Listing::WhileListed).to_string(),
    ]
}

/// A script of `ops` run by `caller`: what the scripts printed.
pub(crate) fn run(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<String> {
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut scripts = Table;
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.scripts = Some(&mut scripts);
    functions.game.tables = Some(&PERSISTENT);
    machine.run(&script, &mut functions).unwrap();
    functions.game.take_printed()
}

/// A [`Functions`] over `world` with the plate's script and [`PERSISTENT`], given to `body`: what the scripts printed.
pub(crate) fn with_scripts(world: &mut World, body: impl FnOnce(&mut Functions<'_>)) -> Vec<String> {
    let mut scripts = Table;
    let mut f = crate::scripting::delivery::functions(world);
    f.game.scripts = Some(&mut scripts);
    f.game.tables = Some(&PERSISTENT);
    body(&mut f);
    f.game.take_printed()
}

/// One update of the world: the area effects' updates, the creatures' crossings, then the events due: what ran.
pub(crate) fn frame(world: &mut World, ms: u32) -> Vec<String> {
    let mut log = with_scripts(world, |f| crate::game::combat::aoe::update_areas_of_effect(f, ms));
    crate::game::combat::aoe::creatures_moved(world);
    log.extend(crate::scripting::events::dispatch(world, &mut Table, Some(&PERSISTENT)).log);
    log
}

/// The events queued so far, run on their scripts: what they printed.
pub(crate) fn drain(world: &mut World) -> Vec<String> {
    crate::scripting::events::dispatch(world, &mut Table, Some(&PERSISTENT)).log
}

/// `ApplyEffectOnObject(duration_type, EffectAreaOfEffect(row, "plate.ncs"), target, duration)` run by `caller`.
pub(crate) fn apply_on(
    world: &mut World,
    caller: u32,
    target: u32,
    row: i32,
    duration_type: i32,
    duration: f32,
) -> Vec<String> {
    run(
        world,
        caller,
        vec![
            Op::Const(I(0)),
            Op::SelfObject,
            Op::Const(Value::Float(duration)),
            Op::Const(O(target)),
            Op::Const(I(0)),
            Op::Const(Value::Resource(Arc::from("plate.ncs"))),
            Op::Const(I(row)),
            Op::Action {
                command: EFFECT_AREA_OF_EFFECT,
                args: 3,
            },
            Op::Const(I(duration_type)),
            Op::Action {
                command: ENGINE_APPLY_EFFECT_ON_OBJECT,
                args: 6,
            },
            Op::Retn,
        ],
    )
}

/// The first area of effect of the world.
pub(crate) fn the_aoe(world: &World) -> Option<u32> {
    world
        .ids()
        .into_iter()
        .find(|&id| world.get(id).is_some_and(|o| o.kind == ObjectType::AreaOfEffect))
}

/// How many areas of effect the world holds.
pub(crate) fn areas_of_effect(w: &World) -> usize {
    w.ids()
        .into_iter()
        .filter(|&id| w.get(id).is_some_and(|o| o.kind == ObjectType::AreaOfEffect))
        .count()
}

/// An EFFECT_TYPE_AOE effect of persistent.gda row `row`, ability [`ABILITY`], no creator, its script "plate", its
/// visual marked stopped so a run of `StartEffectVisual` (0x0079FC10, which starts it) shows.
pub(crate) fn aoe_effect(row: i32) -> EffectData {
    EffectData {
        id: EFFECT_ID,
        kind: crate::game::effects::TYPE_AOE,
        duration_type: crate::game::effects::DURATION_TEMPORARY,
        creator: OBJECT_INVALID,
        ability: ABILITY,
        engine: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            ints: vec![0, 0, VISUAL_ROW],
            ..Default::default()
        }),
        visual: crate::game::effects::Visual::None,
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            ints: vec![row],
            strings: vec!["plate".into()],
            ..crate::game::data_arrays::Lists::default()
        }),
        ..Default::default()
    }
}

/// The type-5 apply handler (`ApplyAreaOfEffect` 0x007A0230) on `holder` over `tables`, its scripts told or not.
pub(crate) fn apply_with(
    w: &mut World,
    tables: &Tables,
    holder: u32,
    e: &mut EffectData,
    notify: Notify,
) -> AreaOfEffectApplied {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(tables);
    crate::game::combat::aoe::apply_area_of_effect(f.game.world, f.game.tables(), holder, e, notify)
}

/// [`apply_with`] over [`PERSISTENT`], the holder's scripts told.
pub(crate) fn apply(w: &mut World, holder: u32, e: &mut EffectData) -> AreaOfEffectApplied {
    apply_with(w, &PERSISTENT, holder, e, Notify::Told)
}

/// A world with one area of its own: (world, area).
pub(crate) fn scan_world() -> (World, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    (w, area)
}

/// An object of `kind` put in `area` at `at` (joining its lists now, `AddToObjectLists` 0x00682450), alive.
pub(crate) fn joined_at(w: &mut World, kind: ObjectType, area: u32, at: Vec3) -> u32 {
    let id = w.add(kind, "o", "o", OBJECT_INVALID, at);
    w.put_in_area(id, area);
    w.set_dead_for_test(id, false);
    id
}

/// A living creature in `area` at (`x`, 0, 0).
pub(crate) fn creature_at(w: &mut World, area: u32, x: f32) -> u32 {
    joined_at(w, ObjectType::Creature, area, Vec3::new(x, 0.0, 0.0))
}

/// A sphere area of effect of `radius` at (`x`, 0, 0) in `area`, its script "plate".
pub(crate) fn sphere_at(w: &mut World, area: u32, x: f32, radius: f32) -> u32 {
    let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, Vec3::new(x, 0.0, 0.0));
    w.script_state_mut(aoe).unwrap().script = "plate".into();
    w.get_mut(aoe).unwrap().aoe = Some(AoeData {
        shape: b'S',
        radius,
        ..AoeData::default()
    });
    aoe
}

/// A rectangle 2 by 2 of radius 5 at (`x`, 0, 0) in `area`, facing 0, its corners laid.
pub(crate) fn rectangle_at(w: &mut World, area: u32, x: f32) -> u32 {
    let at = Vec3::new(x, 0.0, 0.0);
    let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, at);
    let mut a = AoeData {
        shape: b'R',
        radius: 5.0,
        width: 2.0,
        length: 2.0,
        ..AoeData::default()
    };
    a.place_corners(at, 0.0);
    w.get_mut(aoe).unwrap().aoe = Some(a);
    aoe
}

/// `c` listed in `aoe` with no event, as a scan left it (a creature's region list: an object of another class has none).
pub(crate) fn list_on(w: &mut World, c: u32, aoe: u32) {
    if let Some(c) = w.creature_mut(c) {
        c.regions.push(aoe);
    }
}

/// `c`'s regions (+0xBA8), in their order; an object of another class has none.
pub(crate) fn regions(w: &World, c: u32) -> Vec<u32> {
    w.get(c)
        .unwrap()
        .creature_data()
        .map_or_else(Vec::new, |c| c.regions.clone())
}

/// The area effect's own record.
pub(crate) fn record(w: &World, aoe: u32) -> &AoeData {
    w.get(aoe).unwrap().aoe.as_ref().unwrap()
}

/// The area effect's own record, to change.
pub(crate) fn record_mut(w: &mut World, aoe: u32) -> &mut AoeData {
    w.get_mut(aoe).unwrap().aoe.as_mut().unwrap()
}

/// Every event queued, taken in order: (to whom, the event).
pub(crate) fn queued_events(w: &mut World) -> Vec<(u32, EventData)> {
    std::iter::from_fn(|| w.next_due_to())
        .map(|(to, q)| (to, q.event))
        .collect()
}

/// The ENTER and EXIT events queued, taken in order: (the object told, kind, the creature it is about).
pub(crate) fn crossings(w: &mut World) -> Vec<(u32, i32, u32)> {
    queued_events(w)
        .into_iter()
        .filter(|(_, e)| e.kind == ENTER || e.kind == EXIT)
        .map(|(to, e)| (to, e.kind, e.target))
        .collect()
}

/// IsInAOE(`c`, `aoe`) as a script asks it.
pub(crate) fn is_in_aoe(w: &mut World, c: u32, aoe: u32) -> bool {
    call(w, c, IS_IN_AOE, &[O(c), O(aoe)]) == [I(1)]
}

/// A trigger in `area` the host walks, its outline the square (-1..1, -1..1), its script "plate".
pub(crate) fn square_trigger(w: &mut World, area: u32) -> u32 {
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    w.script_state_mut(trigger).unwrap().script = "plate".into();
    let square = vec![
        Vec2::new(-1.0, -1.0),
        Vec2::new(1.0, -1.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(-1.0, 1.0),
    ];
    w.triggers.push((trigger, square));
    trigger
}

/// `world`'s game mode the running conversation's, with `creatures` its participants.
pub(crate) fn in_conversation(world: &mut World, creatures: &[u32]) {
    world.game_mode_controller.set_mode_for_test(GameMode::Dialog);
    world.frozen.extend(creatures.iter().copied());
}

// The ground's rows: the short names a case row writes a point with, so that a row stays on one line.

/// The point (x, y, z), in the game's metres.
pub(crate) const fn xyz(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

/// The flat point (x, y), in the game's metres.
pub(crate) const fn xy(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}
