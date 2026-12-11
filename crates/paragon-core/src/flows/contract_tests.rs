//! The flows guard the engine's half of the game: which events reach the scripts, in what order and at which update,
//! while the blow's damage (`rules_core`'s ATTACK_IMPACT into `Combat_HandleAttackImpact`, combat_h.nss, and
//! `Effects_ApplyInstantEffectDamage`, effect_damage_h.nss) and the corpse's bag (`creature_core`'s DEATH handler,
//! `SpawnBodyBag` unforced) are the shipped scripts' work, read from the player's install, for which the flows' scripts
//! stand in (DAOLib dev/COMBAT.md, the ATTACK_IMPACT and death event notes; dev/ITEMS.md, the body bags' decay).
//!
//! The game's flows (level 6), each the description of the one test that checks it, a file a flow under
//! `contract_tests/`: a click to an arrival (`click`), an attack to the loot on its victim (`attack`), a fight saved
//! and loaded (`save`), the frame itself, its steps in order (`frame`), and startup and load requests across frame
//! boundaries (`startup`). A flow is built only from what its areas'
//! requirements state: each step is asked through the boundary its area's requirement asks it through, and the test
//! asserts the steps' order over a trace of the frames ([`crate::test_support::trace`]), not only where the flow ends.
//! A flow is run through core's frame ([`crate::frame::walk_frame`]) and nothing else, so it cannot be green by its own
//! scene's order.
//!
//! Each requirement is one sentence, `[scope] [condition] the game shall <timing> <response>. [evidence]`, its evidence
//! the areas' requirements it rests on, by their tests' names, and the exe's functions where a step is the exe's. The
//! timing is `in this order`; each step's own timing (inside the call, at the next update, at the update after another
//! step) is asserted beside the order where the area states it.
//!
//! # Components
//!
//! The one subject is `the game`: a flow crosses the areas, each step's rule being its area's (the party's steering,
//! the command chain, the attack command, the AI master, the creature, the effects manager, the corpse, the saves).
//!
//! # The scene
//!
//! Every test builds its world through [`scene`] and steps it through [`Scene::frame`]: the command chain's stage
//! ([`Stage`]: open ground, each creature's bare body and the attacker's recorded one, the scripts as a book), the
//! hero the creature the player orders. The scene is read through [`Scene::look`], which lists what the step left: the
//! events a creature's script heard since the last look, in the order they ran, then the facts named by [`Fact`] that
//! hold. Each script the scene gives keeps a sequence number on the module for each event it runs (see [`heard`]), so
//! two events of one step are listed in the order they ran, nested runs included.
//!
//! A frame of the scene is core's frame walked ([`crate::frame::walk_frame`], the stage's `walk`: the clock advanced to
//! the frame's end, the switch, the client pass, the drain, each object's update, the area step, the mode's update),
//! the stage's bodies its host parts (the client pass's clip events and movement, each creature's commands' step); then
//! the fighters' playheads moved by the frame, as the animation task's after the game's update; then the host's death
//! clip, begun for a creature that died in the frame (the app's `die`, paragon/src/scripting/death.rs, which plays a
//! dead creature's death and gives its length to `game::effects::death::play_death`).
//!
//! # Open list
//!
//! Gaps between the areas' requirements a flow meets, and what cannot yet be stated exactly, with the evidence; none of
//! them is asserted until settled.
//!
//! 1. Closed: the scene walks core's frame ([`crate::frame::walk_frame`]), the client pass's clip events handed out
//!    before the drain as the exe hands them (`ClientAIMaster::Update` 0x0064A2D0 at 0x00641FC0, the drain at
//!    0x0064B047), so an ATTACK_IMPACT the hand-out queues reaches its script in the same frame.
//! 2. The player's attack order, `Orders::Attack` 0x007F6410 (`gui::explore_actions::attack_order`: the player's ATTACK
//!    queued in front, commands.gda's row 1, then ORDER_RECEIVED), is stated by no area's requirement; the command
//!    chain asks PLAYER_COMMAND_ADDED of a player's attack queued at the back
//!    (`a_players_command_runs_player_command_added_before_its_clear`). The attack flow asserts only the two events'
//!    order, which both share.
//! 3. A blow's damage and a corpse's bag are the shipped scripts' (the head's sentence): the engine queues
//!    ATTACK_IMPACT (`RaiseAttackImpact` 0x006A6080) and runs DEATH (`ExecuteEffect` 0x007AAC10). The attack flow's
//!    stand-ins do the least of each (a write of health 0 through SetCreatureProperty 0x00669890; SpawnBodyBag
//!    0x006A91E0 unforced on DEATH); what the shipped handlers compute (the damage, the bag's decay) is no requirement
//!    here.
//! 4. When the host begins a death's clip is no core requirement: a reading on the effects' open list (its item 17).
//!    The scene plays it as the app does, at the first frame it finds the creature dead.
//! 5. No core call saves or loads a game whole: the app's capture (paragon/src/save/capture) and `world_from_save` join
//!    the areas' pieces in their own order (the saves' open items 1, 3 and 5). The save flow joins core's pieces in the
//!    exe's order, through [`Scene::saved`] and [`Scene::load`]: each creature made again by the scene's set-up, as
//!    the save's creature list makes it (`CCCreature::Load`), its commands read (`World::load_commands`,
//!    `CurrentActionQueue::Read` 0x00747100), the clocks read (`EC::WorldTimer::Load` 0x00A36010) and the queue
//!    appended (`AIMaster::Load` 0x0064AAD0). The file between is the scene's: each written queue record handed back as
//!    the record read, field for field.
//! 6. A creature's combat state across a save: no area states what a load makes of it; a reading on the saves' open
//!    list (its item 7, which combat's open item 5 hands there). The save flow does not ask it: the scene makes its
//!    creatures afresh, so their state 0 would be the fixture's, not the load's. Nor the swing's own blow after a load:
//!    the impact is its clip's mark (`OnAnimEventAttackImpact` 0x006A6230), and where the loaded swing's clip resumes
//!    is stated by no area; the save flow does not assert it.
//! 7. A saved game's first drain and the loading mode's events (MODULE_LOAD, the hero's ENTER, the area's ENTER):
//!    the saves' `loading.rs` states their order through the loading mode; the save flow's load appends the queue to a
//!    world in explore, so where the saved events fall among those is not asked here.
//! 8. The attacker's attack target and the swing's records (the combat record's +4, `AttackRecordList`) across a save
//!    are written by no writer the saves' requirements state; the loaded swing counts down its saved time
//!    (`a_swing_or_conjure_saved_set_up_counts_down_what_was_left`) and needs neither, so the save flow asks neither.

use crate::game::carrier::recorded::Recorded;
use crate::game::carry_out::SubAction;
use crate::game::carry_out::tests::Bare;
use crate::game::combat::attack::tests_support::{command_result, impact};
use crate::game::commands::contract_tests::{FRAME_MS, Stage, on, open_body};
use crate::game::commands::saved::SavedCommand;
use crate::game::commands::{ATTACK, COMMAND_COMPLETE, MOVE_TO_LOCATION};
use crate::game::swing::ATTACK_SWING;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    GET_CREATURE_BODY_BAG, GET_CURRENT_EVENT, GET_EVENT_TYPE, GET_LOCAL_INT, GET_MODULE, INT_TO_STRING,
    SET_ATTACK_RESULT, SET_CREATURE_PROPERTY, SET_LOCAL_INT, SPAWN_BODY_BAG,
};
use crate::scripting::machine::{Op, Pair};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{self, Float as F, Int as I, Object as O};
use crate::world::resources::ClipEvents;
use crate::world::state::ai_master::{ReadEvent, ReadScriptEvent};

mod attack;
mod click;
mod frame;
mod save;
mod startup;

// ---- The scene ----

/// Where the hero stands at the start: the middle of the stage's open ground.
pub(super) const START: Vec3 = Vec3::new(10.0, 10.0, 0.0);
/// The hero's walking and running speeds, metres a second (the bare body's controller, as apr_base's
/// `Game_WalkSpeed` and `Game_RunSpeed` give a creature's).
const WALK_SPEED: f32 = 2.0;
const RUN_SPEED: f32 = 4.0;
/// A creature's health in the scene, the current of property 7.
const HEALTH: f32 = 10.0;
/// The foe's distance from the hero, along +x: inside a melee attacker's reach of a human (the attack's requirements'
/// `CLOSE`: the target's space 0.35 + 1.2 plus the attacker's 0.35, `MeleeRing::Claim` 0x007CC2B0, `InMeleeReach`
/// 0x006A3D00).
pub(super) const IN_REACH: f32 = 1.8;
/// The hero's swing clip as its recorded body plays it: its length and the time of its impact event, seconds (the
/// attack's requirements' `CLIP` and `IMPACT`).
const SWING_CLIP: f32 = 2.0;
const SWING_IMPACT: f32 = 1.0;
/// The id of a clip's attack-impact event (`CCCreature::OnAnimationEvent` 0x006C0BF0, its case for id 1).
const ATTACK_IMPACT_EVENT: u32 = 1;
/// The length of the death clip the scene's host plays, seconds.
const DEATH_CLIP: f32 = 1.0;
/// The copper the foe carries: loot, so an unforced SpawnBodyBag makes its bag (`HasLootableItems` 0x006A90D0).
const LOOT_COPPER: i32 = 30;
/// A hit, as the scripts' COMBAT_RESULT_HIT, the result the hero's COMMAND_PENDING sets on its main hand.
const HIT: i32 = 1;
/// The damage of the impact effects the hero's COMMAND_PENDING sets on its two hands (`EffectImpact`'s float).
const MAIN_DAMAGE: f32 = 5.0;
const OFF_DAMAGE: f32 = 9.0;
/// The name of the module's local each script given by the scene counts its runs in, and what it adds to an event's
/// type to name the creature's local that keeps the count at the event's run.
const SEQUENCE: &str = "sequence";
const SEQUENCE_BASE: i32 = 2000;
/// The most frames a test waits for a step of its flow.
pub(super) const MOST_FRAMES: usize = 200;

/// What the scene gives the hero to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    /// A walker: taken out of the scene, so its move's own runs carry it (the walks' requirement
    /// `a_walker_not_drawn_is_carried_to_its_place_by_its_moves_own_runs`).
    Walker,
    /// An attacker: shown, so it hears its swing clip's events, with a foe in its reach whose script makes its bag on
    /// DEATH, and whose own script answers COMMAND_PENDING with a hit and kills the foe on ATTACK_IMPACT.
    Fighter,
}

/// A creature the scene follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Who {
    Hero,
    Foe,
}

/// A fact the scene's look reads, listed after the step's events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fact {
    /// The hero's current command is a move to a location.
    MoveUnderWay,
    /// The walk at the front of the hero's list walks a path (what a save writes of the walk, `SubAction::Write`
    /// 0x00743C70; the walks' requirements read it so too).
    PathWalked,
    /// The hero stands away from [`START`].
    LeftStart,
    /// The hero's command is finished, its list run empty (the walks' `until_finished`), within `ARRIVED_WITHIN` of the
    /// point.
    Arrived,
    /// The hero's current command is an attack.
    AttackUnderWay,
    /// The hero's recorded body has begun a swing clip.
    Swung,
    /// A playhead of the hero has crossed a mark the client pass has not handed out yet.
    MarkCrossed,
    /// HEARTBEAT2 waits on the AI master's queue for the hero, its update having queued it.
    HeartbeatQueued,
    /// The foe is dead (its health 0 or below, `IsDead`).
    FoeDead,
    /// GetCreatureBodyBag of the foe answers a bag.
    BodyBag,
    /// The foe holds its interactive marker (`AddInteractiveEffect` 0x0069B900).
    Marker,
}

/// What a look at the scene lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Seen {
    /// An event a creature's script ran, of this type.
    Heard(Who, i32),
    Is(Fact),
}

/// How near its point a walk that arrived has put its creature, metres: the search may move the goal to the nearest
/// free spot of the grid's half-metre cells (the walks' requirements' `ARRIVED_WITHIN`).
pub(super) const ARRIVED_WITHIN: f32 = 0.5;
/// How far from [`START`] the hero counts as having left it, metres.
const LEFT_BY: f32 = 0.1;

/// A flow's world: the stage, the hero, its foe where it has one, the point it was sent to, and what the looks have
/// already listed.
pub(super) struct Scene {
    pub(super) stage: Stage,
    pub(super) hero: u32,
    pub(super) foe: Option<u32>,
    goal: Option<Vec3>,
    /// The last sequence number a look listed.
    listed_up_to: i32,
    /// The creatures the host has begun a death clip for.
    deaths_played: Vec<u32>,
}

/// A human's personal space for every creature, and the body bag's template.
const HUMAN_SPACES_AND_BAG: crate::test_support::BodyBagInstall =
    crate::test_support::BodyBagInstall(crate::world::game::HUMAN_SPACES);

/// The flows' one set-up: the stage on open ground, the hero at [`START`] made a creature of the stage (alive, active,
/// its timer stepped as by an update behind it, a bare body), its script the scene's; and for a [`Role::Fighter`] its
/// recorded body with the swing clip and the foe [`IN_REACH`] along +x carrying [`LOOT_COPPER`], every creature's
/// personal space a human's.
pub(super) fn scene(role: Role) -> Scene {
    let mut stage = Stage::new();
    stage.give_open_ground();
    // The install's body bag template, which the foe's death makes its bag from (#596).
    stage.data = Some(&crate::test_support::BodyBagInstall::BARE);
    // The module's sequence counter, declared as the campaign declares the module's variables.
    let module = stage.w.module();
    crate::test_support::declare_ints(&mut stage.w, module, &[SEQUENCE]);
    let hero = stage.w.hero();
    stage.w.activity_mut(hero).expect("the hero").active = true;
    stage.w.place_mut(hero).expect("the hero").position = START;
    stage.w.slice_mut().object_timer_update(hero);
    crate::test_support::set_health(&mut stage.w, hero, HEALTH);
    let mut body = Bare::default();
    body.controller.walk_speed = WALK_SPEED;
    body.controller.run_speed = RUN_SPEED;
    stage.bodies.insert(hero, body);
    let mut scene = Scene {
        stage,
        hero,
        foe: None,
        goal: None,
        listed_up_to: 0,
        deaths_played: Vec::new(),
    };
    match role {
        Role::Walker => {
            scene.stage.hide(hero);
            scene.stage.listen(hero, heard());
        }
        Role::Fighter => {
            scene.stage.data = Some(&HUMAN_SPACES_AND_BAG);
            let foe = scene.stage.creature(START + Vec3::X * IN_REACH);
            crate::test_support::set_health(&mut scene.stage.w, foe, HEALTH);
            scene.stage.w.set_money(foe, LOOT_COPPER);
            scene.stage.fighters.insert(hero, swinging_body());
            scene.stage.show(hero);
            let mut attacker = heard();
            attacker.extend(on(
                crate::scripting::event_types::command_pending::KIND,
                [hit_with_both_hands(), command_result(1)].concat(),
            ));
            attacker.extend(on(crate::scripting::event_types::attack_impact::KIND, kill(foe)));
            scene.stage.listen(hero, attacker);
            let mut victim = heard();
            victim.extend(on(crate::scripting::event_types::death::KIND, spawn_own_bag()));
            scene.stage.listen(foe, victim);
            scene.foe = Some(foe);
        }
    }
    scene
}

/// The hero's recorded body: at [`START`] facing +x, with the swing clip of [`SWING_CLIP`] and its impact event at
/// [`SWING_IMPACT`].
fn swinging_body() -> Recorded {
    let mut body = open_body(START);
    body.clips.insert(ATTACK_SWING, SWING_CLIP);
    body.marks
        .insert(ATTACK_SWING, vec![(SWING_IMPACT, ATTACK_IMPACT_EVENT, "")]);
    body
}

// ---- The scripts the scene gives ----

/// `GetCurrentEvent()`.
fn current_event() -> Op {
    Op::Action {
        command: GET_CURRENT_EVENT,
        args: 0,
    }
}

/// `GetModule()`.
fn module() -> Op {
    Op::Action {
        command: GET_MODULE,
        args: 0,
    }
}

/// `GetLocalInt(GetModule(), "sequence")`.
fn sequence_now() -> Vec<Op> {
    vec![
        Op::Const(Value::String(SEQUENCE.into())),
        module(),
        Op::Action {
            command: GET_LOCAL_INT,
            args: 2,
        },
    ]
}

/// The part of every script the scene gives that keeps the order of the events run: the module's sequence counted on,
/// then kept on the creature under the event's type plus [`SEQUENCE_BASE`]. A run nested in another (a death inside the
/// blow's script) is counted after the run it is nested in and before what that run does after it.
fn heard() -> Vec<Op> {
    let mut ops = sequence_now();
    ops.extend([
        Op::Const(I(1)),
        Op::Add(Pair::IntInt),
        Op::Const(Value::String(SEQUENCE.into())),
        module(),
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
    ]);
    ops.extend(sequence_now());
    ops.extend([
        current_event(),
        Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        },
        Op::Const(I(SEQUENCE_BASE)),
        Op::Add(Pair::IntInt),
        Op::Action {
            command: INT_TO_STRING,
            args: 1,
        },
        Op::SelfObject,
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
    ]);
    ops
}

/// `SetAttackResult(OBJECT_SELF, HIT, an impact effect, HIT, an impact effect)`: both hands hit.
fn hit_with_both_hands() -> Vec<Op> {
    let mut ops = impact(OFF_DAMAGE);
    ops.push(Op::Const(I(HIT)));
    ops.extend(impact(MAIN_DAMAGE));
    ops.push(Op::Const(I(HIT)));
    ops.push(Op::SelfObject);
    ops.push(Op::Action {
        command: SET_ATTACK_RESULT,
        args: 5,
    });
    ops
}

/// `SetCreatureProperty(victim, 7, 0.0, PROPERTY_VALUE_CURRENT)`: its health written to 0 by the writer that tells the
/// creature (0x00669890).
fn kill(victim: u32) -> Vec<Op> {
    vec![
        Op::Const(I(crate::world::properties::CURRENT.number())),
        Op::Const(F(0.0)),
        Op::Const(I(crate::game::combat::HEALTH)),
        Op::Const(O(victim)),
        Op::Action {
            command: SET_CREATURE_PROPERTY,
            args: 4,
        },
    ]
}

/// `SpawnBodyBag(OBJECT_SELF, FALSE)`.
fn spawn_own_bag() -> Vec<Op> {
    vec![
        Op::Const(I(0)),
        Op::SelfObject,
        Op::Action {
            command: SPAWN_BODY_BAG,
            args: 2,
        },
    ]
}

impl Scene {
    /// The creature named.
    pub(super) fn id(&self, who: Who) -> u32 {
        match who {
            Who::Hero => self.hero,
            Who::Foe => self.foe.expect("a fighter's scene"),
        }
    }

    // ---- What the player does ----

    /// The player's move click at `point` (`HandleMessage_MoveCharacterToLocationMessage` 0x0070C9A0 once pressed:
    /// `game::party::follow::move_click`).
    pub(super) fn click(&mut self, point: Vec3) {
        self.goal = Some(point);
        let mut f = self.stage.functions();
        crate::game::party::follow::move_click(&mut f.game, point, None);
    }

    /// The player's attack order of the hero on its foe (`Orders::Attack` 0x007F6410: the open list's item 2).
    pub(super) fn order_attack(&mut self) {
        let (hero, foe) = (self.hero, self.id(Who::Foe));
        let mut f = self.stage.functions();
        crate::gui::explore_actions::attack_order(&mut f.game, hero, foe);
    }

    // ---- The frame ----

    /// One frame of [`FRAME_MS`], as the head says.
    pub(super) fn frame(&mut self) {
        self.frame_seen(&mut |_, _, _| {});
    }

    /// [`Scene::frame`], `at` told the game at each host part of the walk, before it runs (false) and after (true).
    pub(super) fn frame_seen(&mut self, at: &mut dyn FnMut(&crate::world::World, crate::frame::HostPart, bool)) {
        self.stage.walk(FRAME_MS, at);
        let followed: Vec<u32> = [Some(self.hero), self.foe].into_iter().flatten().collect();
        for c in followed {
            if self.stage.w.creature_dead(c) && !self.deaths_played.contains(&c) {
                self.deaths_played.push(c);
                crate::game::effects::death::play_death(&mut self.stage.w, c, DEATH_CLIP);
            }
        }
    }

    // ---- Reading the scene ----

    /// What the step left: the events the followed creatures' scripts ran since the last look, in the order they ran,
    /// then each of `facts` that holds, in the order given.
    pub(super) fn look(&mut self, events: &[(Who, i32)], facts: &[Fact]) -> Vec<Seen> {
        let mut ran: Vec<(i32, Seen)> = Vec::new();
        for &(who, kind) in events {
            let at = self.sequence_of(who, kind);
            if at > self.listed_up_to {
                ran.push((at, Seen::Heard(who, kind)));
            }
        }
        ran.sort_by_key(|(at, _)| *at);
        if let Some(&(last, _)) = ran.last() {
            self.listed_up_to = last;
        }
        let mut seen: Vec<Seen> = ran.into_iter().map(|(_, s)| s).collect();
        seen.extend(facts.iter().filter(|&&f| self.holds(f)).map(|&f| Seen::Is(f)));
        seen
    }

    /// The sequence number `who`'s script kept at its last run of an event of `kind`: 0 where it ran none.
    fn sequence_of(&mut self, who: Who, kind: i32) -> i32 {
        let o = self.id(who);
        self.stage.seen(o, &(kind + SEQUENCE_BASE).to_string())
    }

    /// How many events of `kind` `who`'s script has run.
    pub(super) fn ran(&mut self, who: Who, kind: i32) -> i32 {
        let o = self.id(who);
        self.stage.ran(o, kind)
    }

    /// The result the last COMMAND_COMPLETE `who`'s script ran named (its int 1, kept by the stage's recorder).
    pub(super) fn completed_with(&mut self, who: Who) -> i32 {
        let o = self.id(who);
        self.stage.seen(o, &COMMAND_COMPLETE.to_string())
    }

    /// The type of `who`'s previous command: the one GetPreviousCommand answers.
    pub(super) fn previous(&mut self, who: Who) -> i32 {
        let o = self.id(who);
        self.stage.previous(o)
    }

    /// Whether `fact` holds now.
    pub(super) fn holds(&mut self, fact: Fact) -> bool {
        let hero = self.hero;
        match fact {
            Fact::MoveUnderWay => self.stage.current(hero) == MOVE_TO_LOCATION,
            Fact::PathWalked => self.walks_a_path(),
            Fact::LeftStart => self.away_from(START) > LEFT_BY,
            // No point clicked yet: nowhere to have arrived at.
            Fact::Arrived => self
                .goal
                .is_some_and(|goal| self.stage.w.finished(hero) && self.away_from(goal) < ARRIVED_WITHIN),
            Fact::AttackUnderWay => self.stage.current(hero) == ATTACK,
            Fact::Swung => !self.stage.fighters[&hero].played.is_empty(),
            Fact::MarkCrossed => self.stage.w.ecs().resource::<ClipEvents>().waiting() > 0,
            Fact::HeartbeatQueued => self
                .stage
                .w
                .pending_events()
                .iter()
                .any(|(to, q)| *to == hero && q.event.kind == crate::scripting::event_types::heartbeat2::KIND),
            Fact::FoeDead => self.stage.w.creature_dead(self.id(Who::Foe)),
            Fact::BodyBag => self.bag() != OBJECT_INVALID,
            Fact::Marker => crate::game::effects::shimmer::has_marker(&self.stage.w, self.id(Who::Foe)),
        }
    }

    /// Whether the walk at the front of the hero's list walks a path.
    fn walks_a_path(&self) -> bool {
        let Some(o) = self.stage.w.orders(self.hero) else {
            return false;
        };
        match o.sub_actions.entries().first().map(|e| &e.action) {
            Some(SubAction::MoveToLocation(step)) => step.walk.moving,
            _ => false,
        }
    }

    /// How far the hero stands from `from` over the ground, metres.
    fn away_from(&self, from: Vec3) -> f32 {
        self.stage
            .w
            .place(self.hero)
            .expect("the hero")
            .position
            .xy()
            .distance(from.xy())
    }

    /// GetCreatureBodyBag of the foe.
    fn bag(&mut self) -> u32 {
        let foe = self.id(Who::Foe);
        match self.stage.cmd(foe, GET_CREATURE_BODY_BAG, &[O(foe)])[..] {
            [O(bag)] => bag,
            ref other => panic!("{other:?}"),
        }
    }

    // ---- A save and a load ----

    /// What a save of the scene holds: each followed creature's commands (`CCObject::SaveToStruct` 0x00697EE0 through
    /// `World::saved_commands`), the AI master's queue (`AIMaster::WriteEventQueue` 0x0064A9D0) handed back as the
    /// records a load reads, the world timer and the time played.
    pub(super) fn saved(&self) -> Saved {
        let w = &self.stage.w;
        let commands = [Some(self.hero), self.foe]
            .into_iter()
            .flatten()
            .map(|o| {
                let (queue, current, list) = w.saved_commands(o, &|_, _| None);
                SavedCommands {
                    object: o,
                    queue,
                    current,
                    list,
                }
            })
            .collect();
        let queue = w
            .write_event_queue()
            .into_iter()
            .map(|e| ReadEvent {
                day: e.day,
                time: e.time,
                caller: e.caller,
                target: e.target,
                id: e.id,
                data: e.data.map(|q| ReadScriptEvent {
                    event: q.event.clone(),
                    script: q.script.clone(),
                }),
            })
            .collect();
        Saved {
            commands,
            queue,
            clock: w.world_timer(),
            played: w.play_time(),
        }
    }

    /// A scene of `role` loaded from `saved`, in the load's order (the open list's item 5): the scene made again, so
    /// its creatures stand as the save's list makes them under the same ids; their commands read; the clocks read; the
    /// queue appended.
    pub(super) fn load(role: Role, saved: &Saved) -> Self {
        let mut scene = scene(role);
        for c in &saved.commands {
            assert!(
                scene.stage.w.get(c.object).is_some(),
                "fixture: the save's ids made again"
            );
            scene
                .stage
                .w
                .load_commands(c.object, c.current.as_ref(), &c.queue, c.list.clone());
        }
        let (day, ms) = saved.clock;
        scene.stage.w.set_clocks(day, ms, saved.played);
        scene.stage.w.load(saved.queue.clone());
        scene
    }
}

/// A save of a scene, as [`Scene::saved`] takes it.
pub(super) struct Saved {
    commands: Vec<SavedCommands>,
    pub(super) queue: Vec<ReadEvent>,
    clock: (i32, i32),
    played: f64,
}

/// One creature's commands in a save: its queue, its command under way and that command's sub-actions.
struct SavedCommands {
    object: u32,
    queue: Vec<SavedCommand>,
    current: Option<SavedCommand>,
    list: Option<Vec<crate::game::commands::Subaction>>,
}
