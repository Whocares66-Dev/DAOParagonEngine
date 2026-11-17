//! Abilities (DAOLib dev/ABILITIES.md, read in the exe by lib-agent-2; dev/TURN_BASED.md, "A
//! command's timed phases"). One CommandUseAbility is one use, carried out by `use_abilities` for
//! the hero and the placed creatures alike (every creature with a model and an appearance has a
//! Performer, a pause clip or not; the figure a level draws for the hero before the scripts make it,
//! with no appearance (#129), has no clips and its use is timed without them). Its phases: the checks (`paragon_core::can_use`, the
//! queuing step 0x00743F50); the approach, into melee reach for a Range 0 ability, else to
//! ranges.gda's PrimaryRange (line of sight taken as clear: the level's ray test isn't wired); the
//! turn (stand-in: at once); COMMAND_PENDING on the caster's script (`ability_pending`); the
//! conjure, ConjureAnim and loops of its loop clip (`conjure_seconds`); ABILITY_CAST_START on
//! ability_core (`cast_start`: the scripts take the cost); the cast, CastAnim, whose impact comes
//! at a fixed fraction of it (stand-in: the engine's is the clip's animation event, which Paragon's
//! clips do not carry); at the impact, for an ability with a projectile, PROJECTILE_LAUNCHED
//! (`projectile_launched`: the scripts set the cooldown) and a projectile flying to the target's
//! place as it was at the launch (a small glowing ball, its model not drawn; prj_base's speeds
//! integrated simply, `Flight`), whose arrival queues ABILITY_CAST_IMPACT (`cast_impact`); without
//! one, CAST_IMPACT at once. The command completes at the step after the cast ends (`CastPhase::Done`), the projectile flying on
//! (read: the engine's projectile is an object of its own, made by the creature's slot 61 `0x006B6F60`; DAOLib
//! dev/ANIMATION.md:1132, dev/COMBAT.md:161 and dev/ABILITIES.md:91). An aimed ability (abi_base Flags
//! & 1, a bow talent) is shot as a ranged attack is: Aim, its loop, Fire and Withdraw (`CastPhase::Aimed`).

use super::approach::ranged_goal_in;
use super::attack::shot_sight;
use super::install_data::InstallData;
use super::performer::effects::ability_impacts_of;
use super::performer::{
    BLEND, MOVE_BLEND, Performer, TRANSITION_BLEND, clips::TABLE_ANIMATIONS, weapons::play_stance,
    weapons::set_weapon_state,
};
use super::{ScriptCache, ScriptObject, ScriptTrace, ScriptWorld, creature_clock, with_functions};
use crate::creature::clipset::{ClipSet, Next, PAUSE_ROW};
use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_core::ai::move_update::{MoveCx, Walk, walk};
use paragon_core::game::approach::Approach;
use paragon_core::game::carrier::{Blend, CarrierHost};
use paragon_core::game::cast::cast_command_seconds;
use paragon_core::game::cast::use_ability::{Casting as UseAbility, OwnCast, UseHost, current_of};
use paragon_core::math::{Vec2 as CoreVec2, Vec3 as CoreVec3};
use paragon_core::{
    game::commands::{CommandData, USE_ABILITY},
    world::World,
};
use std::time::Duration;

/// A cast clip's events (anim2-cast): when the projectile is made (9 Projectile Load), launched (10
/// Projectile Fire) and an area cast lands (7 Ability Cast Impact), seconds into the clip.
pub fn cast_events(install: &daolib_sys::Index, file: &str) -> [Option<f32>; 3] {
    let _phase = daolib_sys::profile::phase("cast_events");
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default();
    let first = |id: u32| events.iter().find(|e| e.id == id).map(|e| e.time as f32);
    [first(7), first(9), first(10)]
}
use paragon_core::game::performing::CASTS;

/// The projectile drawn: its radius in metres and the height above the feet it flies at (neither
/// read).
const PROJECTILE_RADIUS: f32 = 0.12;
/// m2da_base's Projectiles, prj_base.
const PROJECTILES: i32 = 1006;

/// The approach's countdown of the creature whose turn it is (`CCCreature::TickApproachTimer` 0x006A2D10), run in the host's part of
/// its statue block ([`super::world_pass::CreatureStatue`]): its one caller is the statue block of `CCCreature::Update` (0x006BE7F5, after
/// the threat table), so it ticks by the update's own milliseconds every turn the block is reached, whatever the command is doing, and
/// an approach armed in the turn's command step first ticks in the next turn's. The countdown is the creature's (+0xCEC); here it is
/// kept in the state of the command that armed it, an attack's, an ability's or a move to an object's.
pub(super) fn tick_approach(
    time: Res<Time>,
    world: Res<ScriptWorld>,
    pass: Res<super::world_pass::PassCreature>,
    mut creatures: Query<(&ScriptObject, Option<&mut Performer>, Option<&mut Casting>)>,
) {
    let mut turn = creatures.iter_many_mut(&pass.entities);
    while let Some(Ok((object, performer, casting))) = turn.fetch_next() {
        let update_ms = world
            .0
            .update_ms(object.0, time.delta_secs() * paragon_core::ai::ai_slice::MS_PER_SECOND);
        if let Some(mut casting) = casting {
            casting.approach.tick_in_update(update_ms);
        }
        if let Some(mut performer) = performer {
            performer.carrying.tick_approach(update_ms);
        }
    }
}

/// A creature's use-ability command under way: core's ([`paragon_core::game::cast::use_ability::Casting`], whose rule it is), as
/// the creature's component.
#[derive(Component, Clone, Copy, Deref, DerefMut)]
pub struct Casting(pub paragon_core::game::cast::use_ability::Casting);

/// The ability a creature's use is conjuring now (`Casting::conjuring`).
pub fn conjuring_of(casts: &Query<(&ScriptObject, &Casting)>, o: u32) -> Option<i32> {
    casts.iter().find(|(s, _)| s.0 == o).and_then(|(_, c)| c.conjuring())
}

/// The clip of a cast row in a creature's animation set's trees, in the order the list has them; none where core's lookup falls
/// back to the pause (not a cast). The weapon set's tree is in the creature's animation set (0x006C1812 -> 0x006B78D0, DAOLib
/// dev/ANIMATION.md "Drawing"; `HasAnimation` 0x00694E70 asks each of its trees), and the talents' cast rows are there (#304).
fn own_cast_clip(
    install: &daolib_sys::Index,
    tree: &crate::world::level::ClipTree,
    trees: &paragon_core::animation::trees::TreeSet,
    row: i32,
) -> Option<String> {
    trees
        .ask("", |name| install.anim_clip_in_tree(&format!("{name}.anb"), row))
        .or_else(|| {
            let file = install.anim_clip(tree.appearance, tree.gender, row)?;
            (install.anim_clip(tree.appearance, tree.gender, 1).as_deref() != Some(file.as_str())).then_some(file)
        })
}

/// A projectile in flight (the engine's object made by the creature's slot 61, `0x006B6F60`): core's
/// ([`paragon_core::game::cast::use_ability::Launched`]), as its entity's component.
#[derive(Component, Deref, DerefMut)]
pub struct Projectile(pub paragon_core::game::cast::use_ability::Launched);

/// What an ability's frame needs besides the caster's own components.
struct Abilities<'a> {
    ground: Option<&'a crate::movement::ground::Ground>,
    now: f32,
    /// The frame's milliseconds, the creature's own (`Time`).
    ms: f32,
    grid: Option<&'a mut crate::movement::walk::Grid>,
    world: &'a mut ScriptWorld,
    install: &'a daolib_sys::Index,
    cache: &'a mut ScriptCache,
    talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
    trace: &'a mut ScriptTrace,
    log: bool,
}

/// A carrier's creature's own components for the frame (a caster's, an attacker's): its clips and players where it has
/// them.
pub(super) struct Caster<'a> {
    pub(super) at: &'a Transform,
    /// The trees its animations are looked up by (its weapon set's among them), where it has a body.
    pub(super) tree: Option<crate::world::level::ClipTree>,
    pub(super) walker: &'a mut crate::world::level::Walker,
    pub(super) performer: Option<&'a mut Performer>,
    pub(super) player: Option<&'a mut AnimationPlayer>,
    pub(super) transitions: Option<&'a mut ClipSet>,
}

impl Caster<'_> {
    /// The clip of an animation row and its length, where the creature has one loaded.
    pub(super) fn clip(&self, row: i32) -> Option<(AnimationNodeIndex, f32)> {
        self.performer.as_ref()?.clips.get(&row).copied()
    }

    /// The events of a cast clip's row (`cast_events`).
    fn cast_events(&self, row: i32) -> [Option<f32>; 3] {
        self.performer
            .as_ref()
            .and_then(|p| p.cast_events.get(&row).copied())
            .unwrap_or_default()
    }

    /// The animation table's `row` played, `node` its clip (its row recorded by [`ClipSet::play`]).
    pub(super) fn play(&mut self, row: i32, node: AnimationNodeIndex, repeat: bool) {
        self.play_with(row, node, repeat, BLEND);
    }

    /// `CSSubActionHandler::SetWeaponState` (0x007A4F90) with its overlay set ([`set_weapon_state`]: 1 draws, 2 sheathes).
    fn overlay_stance(&mut self, world: &mut World, object: u32, drawn: bool, now: f32) {
        match (self.performer.as_deref_mut(), self.player.as_deref_mut()) {
            (Some(performer), Some(player)) => {
                let mode = if drawn { 1 } else { 2 };
                set_weapon_state(world, performer, player, object, mode, now);
            }
            _ => {
                // No performer to play it: the bytes change at once, as the clipless change does (0x007A28E8).
                if let Some(o) = world.get_mut(object) {
                    paragon_core::world::creature::drawn_weapons::set_weapons_drawn(
                        o,
                        drawn,
                        paragon_core::world::creature::drawn_weapons::DrawnHand::Both,
                    );
                }
            }
        }
    }

    /// `0x007A4F90` with its overlay clear, as the use's sub-action 8 and the attack's `AttackPrepare` (0x007A6150) call it:
    /// weapons not as asked get sub-action 48 (`DrawOrSheathe` 0x007A26E0, done at once while the other half's overlay has
    /// weight: `stance_already`), whose clip's length is answered; weapons as asked only have the combat trees set to match, where the combat flag +0xB29 is not already the wanted
    /// state (0x007A509F, once `WeaponsDrawn` agrees with the wanted state, 0x007A4FDD) and the weapon set record is none (0x007A5099,
    /// 0x007A50CC, [`paragon_core::game::performing::as_asked_trees`]).
    fn full_stance(&mut self, world: &mut World, object: u32, drawn: bool, now: f32) -> Option<f32> {
        let (was, combat_state, has_weapon_set) = world.get(object).map_or((drawn, 0, false), |o| {
            (
                paragon_core::world::creature::drawn_weapons::weapons_drawn(o),
                o.state.get("combat_state").copied().unwrap_or(0),
                // 0x007A50CC: the weapon set record (`CCCombatData` +0x1C) is not `s_weaponSetNone`, a record of -1.
                o.state
                    .get(paragon_core::world::creature::drawn_weapons::WEAPON_RECORD)
                    .copied()
                    .unwrap_or(-1)
                    != -1,
            )
        });
        if was == drawn {
            // 0x007A509F, 0x007A50CC: weapons as asked leave the trees alone where the combat flag already is (`stance_wanted`) or
            // the creature has a weapon set record, else the combat trees follow.
            if let Some(performer) = self.performer.as_deref_mut()
                && let Some(on) =
                    paragon_core::game::performing::as_asked_trees(performer.stance_wanted, drawn, has_weapon_set)
            {
                performer.stance_wanted = on;
            }
            return None;
        }
        let overlay = self
            .performer
            .as_ref()
            .and_then(|p| p.upper.and(p.drawing.map(|d| d.1)));
        if paragon_core::game::performing::stance_already(drawn, was, overlay) {
            return None;
        }
        if let (Some(performer), Some(player), Some(transitions)) = (
            self.performer.as_deref_mut(),
            self.player.as_deref_mut(),
            self.transitions.as_deref_mut(),
        ) {
            return play_stance(world, performer, player, transitions, object, drawn, combat_state, now);
        }
        if let Some(o) = world.get_mut(object) {
            paragon_core::world::creature::drawn_weapons::set_weapons_drawn(
                o,
                drawn,
                paragon_core::world::creature::drawn_weapons::DrawnHand::Both,
            );
        }
        None
    }

    /// What the main clip hands to when it is done (`ClipSet::then`).
    fn then(&mut self, next: Next) {
        if let Some(clips) = self.transitions.as_deref_mut() {
            clips.then(next);
        }
    }

    /// `play` at another blend: a TransitionTo's (`TRANSITION_BLEND`).
    fn play_with(&mut self, row: i32, node: AnimationNodeIndex, repeat: bool, blend: Duration) {
        if let (Some(player), Some(transitions)) = (self.player.as_deref_mut(), self.transitions.as_deref_mut()) {
            let active = transitions.play(player, row, node, blend);
            if repeat {
                active.repeat();
            }
        }
    }

    /// Stopped where it is, its pause playing (a Performer's; the hero's walk.rs plays its own).
    fn stand(&mut self) {
        self.walker.stop_movement(true);
        if let Some(pause) = self.performer.as_ref().map(|p| p.pause) {
            self.play(PAUSE_ROW, pause, true);
        }
    }
}

impl Abilities<'_> {
    fn say(&mut self, line: String) {
        if self.log {
            info!("{line}");
        }
        self.trace.push(line);
    }

    fn with<T>(&mut self, call: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>) -> T) -> T {
        with_functions(self.world, self.install, self.cache, self.talks, call)
    }

    /// The use's rule (core's `Casting`) run over the script functions with this frame and `body` as its host.
    fn hosted<T>(
        &mut self,
        body: &mut Caster<'_>,
        rule: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>, &mut Host<'_, '_, ()>) -> T,
    ) -> T {
        let mut host = Host {
            ground: self.ground,
            now: self.now,
            ms: self.ms,
            grid: self.grid.as_deref_mut(),
            install: self.install,
            talks: self.talks,
            trace: &mut *self.trace,
            log: self.log,
            body,
            own: (),
        };
        with_functions(self.world, self.install, self.cache, self.talks, |f| rule(f, &mut host))
    }

    /// The use begun: the checks, then its state; or the command ended at once (`Casting::begin`).
    fn begin(&mut self, object: u32, command: &CommandData, body: &mut Caster<'_>) -> Option<Casting> {
        self.hosted(body, |f, host| UseAbility::begin(f, host, object, command))
            .map(Casting)
    }

    /// One frame of a use: the state while it goes on, and the projectile it launched this frame (`Casting::carry_out`).
    fn carry_out(
        &mut self,
        object: u32,
        state: Casting,
        body: &mut Caster<'_>,
    ) -> (Option<Casting>, Option<Projectile>) {
        let (left, launched) = self.hosted(body, |f, host| state.0.carry_out(f, host, object));
        (left.map(Casting), launched.map(Projectile))
    }

    /// The conjure effects of the uses that ended other than in success, taken off (`paragon_core::game::cast::use_ability::take_failed_uses`).
    fn take_failed_uses(&mut self) {
        self.with(paragon_core::game::cast::use_ability::take_failed_uses);
    }
}

/// What core's carriers ask of their host ([`CarrierHost`]), answered by the frame and the creature's own components;
/// `own` is what one carrier's own questions need beside (nothing for a use's [`UseHost`], the frame's arrows, sounds and
/// root motions for an attack's, scripting/attack.rs).
pub(super) struct Host<'a, 'b, X> {
    pub(super) ground: Option<&'a crate::movement::ground::Ground>,
    pub(super) now: f32,
    pub(super) ms: f32,
    pub(super) grid: Option<&'a mut crate::movement::walk::Grid>,
    pub(super) install: &'a daolib_sys::Index,
    pub(super) talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
    pub(super) trace: &'a mut ScriptTrace,
    pub(super) log: bool,
    pub(super) body: &'a mut Caster<'b>,
    pub(super) own: X,
}

impl<X> CarrierHost for Host<'_, '_, X> {
    fn now(&self) -> f32 {
        self.now
    }

    fn ms(&self) -> f32 {
        self.ms
    }

    fn say(&mut self, line: String) {
        if self.log {
            info!("{line}");
        }
        self.trace.push(line);
    }

    fn here(&self) -> CoreVec3 {
        self.body.at.translation.core()
    }

    fn orientation(&self) -> paragon_core::math::Vec3 {
        self.body.walker.orientation
    }

    fn clip(&self, row: i32) -> Option<f32> {
        self.body.clip(row).map(|(_, length)| length)
    }

    fn cast_events(&self, row: i32) -> [Option<f32>; 3] {
        self.body.cast_events(row)
    }

    fn play(&mut self, row: i32, repeat: bool, blend: Blend) {
        if let Some((node, _)) = self.body.clip(row) {
            let blend = match blend {
                Blend::Usual => BLEND,
                Blend::Transition => TRANSITION_BLEND,
            };
            self.body.play_with(row, node, repeat, blend);
        }
    }

    fn overlay_stance(&mut self, world: &mut World, object: u32, drawn: bool) {
        self.body.overlay_stance(world, object, drawn, self.now);
    }

    fn full_stance(&mut self, world: &mut World, object: u32, drawn: bool) -> Option<f32> {
        self.body.full_stance(world, object, drawn, self.now)
    }

    fn drop_path(&mut self) {
        self.body.walker.path.clear();
        self.body.walker.next = 0;
    }

    fn stop_left(&self, world: &World, object: u32) -> f32 {
        super::approach::stop_left(
            self.install,
            world,
            object,
            self.body.tree,
            &*self.body.walker,
            self.body.performer.as_deref(),
            self.body.player.as_deref(),
        )
    }

    fn walk(
        &mut self,
        world: &mut World,
        approach: &mut Approach,
        object: u32,
        goal: CoreVec2,
        look_ahead: bool,
        stop_left: f32,
        runs: bool,
    ) -> Option<i32> {
        let now = self.now;
        let body = &mut *self.body;
        let here = body.at.translation;
        let ground = self.ground;
        let mut unblocked = paragon_core::ai::in_way::Blocked::Clear;
        let area = super::route::Area::new(self.install);
        let scene = area.scene();
        let strafes = body.walker.strafe.is_some();
        let cx = MoveCx {
            object,
            ms: self.ms,
            here: here.truncate().core(),
            z: here.z,
            world,
            ctx: area.context(&scene),
            grid: self.grid.as_deref_mut().map(|g| &mut g.0),
            walker: &mut body.walker.controller,
            strafes,
            blocked: body
                .performer
                .as_deref_mut()
                .map_or(&mut unblocked, |p| &mut p.carrying.blocked),
            view: &|w, a, b| ground.is_none_or(|g| g.views(w, a, b)),
            look_ahead,
            stop_left,
        };
        let walk = walk(approach, cx, goal, runs);
        // PARAGON_SCRIPT_TRACE: each update of the approach's move update (0x007A9130), for a frame-exact comparison with
        // the game's (#375): the frame's ms, the search's calls so far (RequestPath 0x0073EA80 answering 4), the path the
        // walker holds after the step, and the speed and place the update began with.
        let mut lines = Vec::new();
        if self.log {
            let search = approach.search.map_or(0, |(_, calls)| calls);
            lines.push(format!(
                "{now:.3} s: object {object} approach update: dt {:.1} ms, search calls {search}, path {} next {}, speed {:.2}, at {:.3}, {:.3}",
                self.ms,
                body.walker.path.len(),
                body.walker.next,
                body.walker.speed,
                here.x,
                here.y,
            ));
            if let Some(blocked) = approach.blocked_seen.take() {
                lines.push(format!("{now:.2} s: object {object} approach blocked: {blocked:?}"));
            }
        }
        let status = match walk {
            Walk::Ended(status) => Some(status),
            Walk::Going(Some(started)) => {
                if started.fresh {
                    lines.push(format!(
                        "{now:.2} s: object {object} {} its approach ({} points, flag 1 {runs}, speeds {:.2}/{:.2})",
                        if started.running { "runs" } else { "walks" },
                        started.points,
                        body.walker.walk_speed,
                        body.walker.run_speed,
                    ));
                }
                if started.first
                    && let Some((walk, rate)) = body.performer.as_ref().and_then(|p| p.cycle(started.running))
                    && let (Some(player), Some(transitions)) =
                        (body.player.as_deref_mut(), body.transitions.as_deref_mut())
                {
                    transitions
                        .play_movement(player, walk, MOVE_BLEND)
                        .repeat()
                        .set_speed(rate);
                }
                None
            }
            Walk::Going(None) => None,
        };
        for line in lines {
            self.say(line);
        }
        status
    }

    fn turn_toward(&mut self, way: CoreVec3, drawn: bool, ms: f32) {
        self.body.walker.turning = Some(way);
        self.body.walker.turn_toward_update(drawn, way, ms as i32); // 0x007A534E
    }

    fn turn_done(&mut self) {
        self.body.walker.turning = None;
    }

    fn grid(&mut self) -> Option<&mut paragon_core::ai::pathfinding::grid::WalkGrid> {
        self.grid.as_deref_mut().map(|g| &mut g.0)
    }

    fn shot_sight(
        &self,
        ray: Option<paragon_core::game::combat::attack::line_of_sight::SightRay>,
        target: u32,
    ) -> bool {
        shot_sight(self.ground, ray, target)
    }

    fn point_sight(&self, ray: paragon_core::game::combat::attack::line_of_sight::SightRay) -> bool {
        // `Combat::LineOfSightToPoint` (0x0067C700, raising 0x0067C610 at 0x0067C73A): the ray to the point, nothing ignored;
        // clear where the level has no collision.
        self.ground.is_none_or(|g| {
            g.attack_sight(
                ray.from.to_array(),
                ray.to.to_array(),
                paragon_core::game::combat::attack::line_of_sight::NO_IGNORE,
                ray.end.to_array(),
                ray.mask,
            )
        })
    }

    fn ranged_goal(
        &mut self,
        f: &mut paragon_core::scripting::commands::Functions<'_>,
        object: u32,
        here: CoreVec2,
        place: CoreVec3,
        most: f32,
        least: f32,
    ) -> CoreVec2 {
        ranged_goal_in(
            f,
            self.install,
            self.grid.as_deref(),
            object,
            here.glam(),
            place.glam(),
            most,
            least,
        )
        .core()
    }
}

impl UseHost for Host<'_, '_, ()> {
    fn plays_clips(&self) -> bool {
        self.body.performer.is_some()
    }

    fn play_at_speed(&mut self, row: i32, speed: f32) {
        let body = &mut self.body;
        if let (Some((node, _)), Some(player), Some(transitions)) = (
            body.clip(row),
            body.player.as_deref_mut(),
            body.transitions.as_deref_mut(),
        ) {
            transitions.play(player, row, node, BLEND).set_speed(speed);
        }
    }

    fn then_once(&mut self, row: i32) {
        if let Some((node, _)) = self.body.clip(row) {
            self.body.then(Next::once(node, row));
        }
    }

    fn stand(&mut self) {
        self.body.stand();
    }

    fn drop_walk(&mut self) {
        self.body.walker.drop_walk();
    }

    fn hand_back(&mut self, finished: bool, until: Option<(f32, i32)>) {
        let body = &mut *self.body;
        let end_clip = until.and_then(|(_, row)| body.clip(row)).map(|(node, _)| node);
        match (end_clip, body.performer.as_deref_mut()) {
            (Some(clip), Some(performer)) => {
                body.walker.path.clear();
                body.walker.next = 0;
                // The end clip hands back to the pause when it is done (0x00696C50), unless another clip has taken over.
                if let Some(clips) = body.transitions.as_deref_mut()
                    && clips.main() == Some(clip)
                {
                    clips.then(Next::looping(performer.pause, PAUSE_ROW));
                }
            }
            _ => {
                // A use that did not end in success has its pause played (the creature's slot 0xB0 with row 1, CALL at
                // 0x00746D07), which `stand` is; its form package's release after it (0x00706EB0) is the resource manager's,
                // replaced (ledger). A use that ended in success with no end clip (a talent with no end row) lets its cast clip play on to its
                // own end, where Done hands to the pause (0x00696C50), rather than cutting it at four fifths.
                let playing = finished
                    && body.performer.is_some()
                    && match (body.player.as_deref(), body.transitions.as_deref()) {
                        (Some(player), Some(clips)) => {
                            clips.main().and_then(|m| player.animation(m)).is_some_and(|a| {
                                a.repeat_mode() == bevy::animation::RepeatAnimation::Never && !a.is_finished()
                            })
                        }
                        _ => false,
                    };
                if playing {
                    body.walker.path.clear();
                    body.walker.next = 0;
                    let pause = body.performer.as_ref().map_or_else(|| unreachable!(), |p| p.pause);
                    body.then(Next::looping(pause, PAUSE_ROW));
                } else {
                    body.stand();
                }
            }
        }
    }

    fn own_cast_timing(&self, world: &World, object: u32, row: i32) -> Option<OwnCast> {
        let trees = self.body.performer.as_ref().map(|p| p.clips.trees());
        own_cast_timing(self.install, self.talks, world, object, row, self.body.tree, trees)
    }

    fn cast_command_seconds(&self, world: &World, object: u32, row: i32) -> f32 {
        // A body with clips answers for the rows it was given them for; one with none (no `Performer`) has nothing
        // loaded to say a row is missing by, and its step is read from its appearance's trees in the install.
        let loaded = |r: i32| self.body.clip(r).map(|(_, length)| length);
        let loaded: Option<&dyn Fn(i32) -> Option<f32>> = if self.body.performer.is_some() {
            Some(&loaded)
        } else {
            None
        };
        let trees = self.body.performer.as_ref().map(|p| p.clips.trees());
        cast_command_seconds_of(
            self.install,
            self.talks,
            world,
            object,
            row,
            loaded,
            self.body.tree,
            trees,
        )
    }

    fn animation_length(&self, world: &World, object: u32, row: i32) -> f32 {
        // As `cast_command_seconds`: a body with clips answers for the rows it was given them for, any other row is read
        // from its trees in the install.
        let loaded = |r: i32| self.body.clip(r).map(|(_, length)| length);
        let loaded: Option<&dyn Fn(i32) -> Option<f32>> = if self.body.performer.is_some() {
            Some(&loaded)
        } else {
            None
        };
        let trees = self.body.performer.as_ref().map(|p| p.clips.trees());
        animation_seconds_of(
            self.install,
            self.talks,
            world,
            object,
            row,
            loaded,
            self.body.tree,
            trees,
        )
    }
}

/// How long the use command of a cast row a creature has no loaded clip for lasts, and the cast clip's events, from
/// the files. The cast is sub-action 37 with flag 3 (0x007A767F), whose duration is `L - L * 20 / 100` in integer
/// milliseconds (0x007A44AE..0x007A44C7, 0x00694FE0), L being `AnimationStepLength` (0x006957A0): the cast clip plus
/// its TransitionTo chain up to the first looping clip (DAOLib dev/ANIMATION.md, "Sub-action 8, the use"; dev/PARTY.md
/// "Activating with an animation queues a Wait" has the other length, the single clip). Each clip is the creature's
/// own (`InstallData::animation_length`, 0x00A5F7A0). None where the tree has no clip of its own for the row (core's
/// lookup then falls back to the pause, which is not a cast).
/// The clip is looked up in the animation set's trees in the list's order (`AnimBase::GetNodeById` 0x00A5E390 walks the
/// tree names from index 0 and takes the first node found; the weapon set's tree is in the list, `own_cast_clip`), then
/// in apr_base's (#304). With the clip's ability
/// impacts (event 7), each raised in its turn (`CCCreature::OnAnimationEvent` 0x006C0BF0's case 7 ->
/// `RaiseAbilityImpact` 0x006AF430): Assault's `sw_tal_aslt` has four, at 0.60, 1.23, 1.80 and 2.43 s, vanilla's
/// four ABILITY_CAST_IMPACTs at those times with nHit 1 to 4 (Eluvian, #304).
fn own_cast_timing(
    install: &daolib_sys::Index,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    world: &World,
    object: u32,
    row: i32,
    tree: Option<crate::world::level::ClipTree>,
    trees: Option<&paragon_core::animation::trees::TreeSet>,
) -> Option<OwnCast> {
    let tree = tree.or_else(|| super::approach::clip_tree_of(world, object))?;
    let fallback;
    let trees = match trees {
        Some(trees) => trees,
        None => {
            fallback = crate::creature::trees::appearance_set(install, tree.appearance, tree.gender);
            &fallback
        }
    };
    let file = own_cast_clip(install, &tree, trees, row)?;
    let command = cast_command_seconds_of(install, talks, world, object, row, None, Some(tree), Some(trees));
    let impacts = ability_impacts_of(install, &file)
        .into_iter()
        .map(|(at, _)| at)
        .collect();
    Some(OwnCast {
        command,
        events: cast_events(install, &file),
        impacts,
    })
}

/// How long a cast's sub-action 37 lasts (flag 3 set by sub-action 8, 0x007A767F): `L - L * 20 / 100` integer
/// milliseconds (0x007A44AE..0x007A44C7, 0x00694FE0), L the cast row's `AnimationStepLength` (0x006957A0,
/// [`paragon_core::animation::animation_step_length`]) over the creature's own nodes. `loaded` answers for the rows a creature is given
/// clips for (`CASTS`, its own nodes in its trees and its weapon style's, the pause fallback dropped: level.rs);
/// any other row is looked up in its apr_base trees. An object that is no creature of the world has no model, and its
/// step is the 0 `AnimationStepLength` answers with none (the test at 0x006957A6).
fn cast_command_seconds_of(
    install: &daolib_sys::Index,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    world: &World,
    object: u32,
    row: i32,
    loaded: Option<&dyn Fn(i32) -> Option<f32>>,
    tree: Option<crate::world::level::ClipTree>,
    trees: Option<&paragon_core::animation::trees::TreeSet>,
) -> f32 {
    use paragon_core::world::game::Data;
    let Some(tree) = tree.or_else(|| super::approach::clip_tree_of(world, object)) else {
        return cast_command_seconds(0);
    };
    let (appearance, gender) = (tree.appearance, tree.gender);
    let fallback;
    let trees = match trees {
        Some(trees) => trees,
        None => {
            fallback = crate::creature::trees::appearance_set(install, appearance, gender);
            &fallback
        }
    };
    let in_trees = |r: i32| super::performer::clips::tree_clip(install, trees, r);
    let data = InstallData::new(install, talks);
    let own_length = |r: i32| own_node_seconds(install, trees, loaded, r);
    // No node of its own in the creature's trees: the row's AnimName is asked of the model (0x005CB720, 0x00A5EE50; core's
    // `get_node_length_by_id`).
    let node =
        |r: i32| -> i32 { paragon_core::animation::get_node_length_by_id(r, own_length(r), has_anim_name(&data, r)) };
    let looping = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "Type", r, "").unwrap_or(0) & 1 != 0;
    let next = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", r, "").unwrap_or(0);
    // The row's clip, where its events are read (the weapon set's node first, then apr_base's trees').
    let file = |r: i32| in_trees(r).or_else(|| install.anim_clip(appearance, gender, r));
    let step = paragon_core::animation::animation_step_length(
        &paragon_core::animation::StepRows {
            length_ms: &node,
            has_node: &|r| own_length(r).is_some(),
            loops: &looping,
            transition_to: &next,
            event_ms: &|r, id| file(r).and_then(|f| super::performer::clips::clip_event_ms(install, &f, id as u32)),
            killer: paragon_core::game::effects::death::killer_rows(world, object),
        },
        row,
    );
    cast_command_seconds(step)
}

/// The length in seconds of the node a creature's own trees have for `row` (`AnimBase::GetNodeById` 0x00A5E390), none
/// where they have none or for row 0: `loaded`'s clip for a cast row it was given one for, else the first tree of the set
/// that has the node (#304: the weapon set's among them), read from the install.
fn own_node_seconds(
    install: &daolib_sys::Index,
    trees: &paragon_core::animation::trees::TreeSet,
    loaded: Option<&dyn Fn(i32) -> Option<f32>>,
    row: i32,
) -> Option<f32> {
    if row == 0 {
        return None;
    }
    match loaded.filter(|_| CASTS.contains(&row)) {
        Some(loaded) => loaded(row),
        None => trees
            .ask("", |name| install.anim_clip_in_tree(&format!("{name}.anb"), row))
            .map(|file| {
                paragon_data::animation_clips::read_clip(install, &file)
                    .ok()
                    .map_or(0.0, |clip| clip.length)
            }),
    }
}

/// Whether the animation table's `row` names a clip (`GdaTables::GetAnimName` 0x005CB720's found flag, as 0x00A5F7FB
/// tests it): core's [`paragon_core::animation::rows::get_anim_name`] files a name under the row.
fn has_anim_name(data: &InstallData<'_>, row: i32) -> bool {
    paragon_core::animation::rows::get_anim_name(data, row).is_some()
}

/// `CCCreature::AnimationLength` (0x00694E50) of a creature's row, in seconds (core's
/// [`paragon_core::animation::animation_length`]): 0 for an object with no model (no clip tree: the animation object the
/// exe tests at 0x00694E56); else the row's node over the creature's own trees, as [`cast_command_seconds_of`] reads them.
fn animation_seconds_of(
    install: &daolib_sys::Index,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    world: &World,
    object: u32,
    row: i32,
    loaded: Option<&dyn Fn(i32) -> Option<f32>>,
    tree: Option<crate::world::level::ClipTree>,
    trees: Option<&paragon_core::animation::trees::TreeSet>,
) -> f32 {
    let ms = match tree.or_else(|| super::approach::clip_tree_of(world, object)) {
        None => paragon_core::animation::animation_length(false, row, None, false),
        Some(tree) => {
            let fallback;
            let trees = match trees {
                Some(trees) => trees,
                None => {
                    fallback = crate::creature::trees::appearance_set(install, tree.appearance, tree.gender);
                    &fallback
                }
            };
            let data = InstallData::new(install, talks);
            let own = own_node_seconds(install, trees, loaded, row);
            paragon_core::animation::animation_length(true, row, own, has_anim_name(&data, row))
        }
    };
    paragon_core::ai::movement::ms_seconds(ms)
}

/// The parts of `use_abilities` that are not a creature's update, each frame before the creatures' updates: the melee
/// rings' sweep (Paragon's catch of the releases its own command ends miss) and the projectiles' flight, their own objects'
/// update (0x007E9170).
pub(super) fn abilities_frame(
    time: Res<Time>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut grid: Option<ResMut<crate::movement::walk::Grid>>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    mut trace_lines: ResMut<ScriptTrace>,
    mut commands: Commands,
    mut projectiles: Query<
        (
            Entity,
            &mut Projectile,
            &mut Transform,
            Has<crate::render::vfx::ModelEffect>,
        ),
        Without<ScriptObject>,
    >,
    mut projectile_sounds: MessageWriter<crate::audio::creature_sound::ProjectileSound>,
    shapes: crate::input::controls::CreatureShapes,
) {
    let now = creature_clock(&world);
    let mut abilities = Abilities {
        ground: ground.as_deref(),
        now,
        ms: time.delta_secs() * paragon_core::ai::ai_slice::MS_PER_SECOND,
        // An approach's RequestPath lifts and puts back its mover's stamp in place, unannounced (`route::request_path`).
        grid: grid.as_mut().map(|g| g.bypass_change_detection()),
        world: &mut world,
        install: &install.0,
        cache: &mut cache,
        talks: talks.as_deref(),
        trace: &mut trace_lines,
        log: super::script_trace(),
    };
    abilities.take_failed_uses(); // 0x007421C1
    // The melee rings: places whose holders have stopped attacking their owner are let go, and the
    // creatures their owners perceive are recorded on the places they stand on.
    paragon_core::game::combat::melee_ring::sweep(&mut abilities.world.0);
    // The projectile manager's update is `ClientAIMaster::Update`'s last step and only in a frame with game time (0x0064A4DB):
    // paused, in a mode that does not run the world, or with no time passed, no projectile flies, lands or is taken away.
    if abilities.world.0.projectile_update_secs(time.delta_secs()).is_none() {
        return;
    }
    // The projectiles the scripts fired fly as the others do, swept by the level's ray (0x007E9170).
    let ground = abilities.ground;
    let index = abilities.install;
    paragon_core::game::effects::projectiles::fly_projectiles(
        &mut abilities.world.0,
        &mut |a, b, m| {
            ground
                .and_then(|g| g.arrow_ray(a.to_array(), b.to_array(), m))
                .map(|(at, struck)| (paragon_core::math::Vec3::from_array(at), struck))
        },
        // `World::RaycastObjectIds` (0x00648FC0): the objects whose shapes the scene meets, the level's placeables' and the
        // creatures', in the order along the segment.
        &mut |world, a, b, m| {
            let mut met = ground.map_or_else(Vec::new, |g| g.object_ids(a.to_array(), b.to_array(), m));
            met.extend(shapes.object_ids(world, index, a.to_array(), b.to_array(), m));
            met.sort_by(|x, y| x.0.total_cmp(&y.0));
            met.into_iter().map(|(_, id)| id).collect()
        },
    );
    // The projectiles: each flies on, strikes on arriving, and says what it did the frame after.
    for (entity, mut p, mut at, drawn_as_model) in &mut projectiles {
        if let Some(health) = p.struck {
            let after = current_of(&abilities.world.0, p.target, 7);
            let line = format!(
                "{now:.2} s: projectile of ability {} struck {}: health {health:?} -> {after:?}",
                p.ability, p.target
            );
            abilities.say(line);
            if drawn_as_model {
                // It stays where it stopped and is removed as CProjectile's states 3 and 4 do
                // (render/vfx/projectile.rs's Landed): prj_base's ImpactTimeout and AlphaFade.
                commands
                    .entity(entity)
                    .remove::<Projectile>()
                    .insert(crate::render::vfx::Landed::of_row(&install.0, p.row));
            } else {
                commands.entity(entity).despawn();
            }
            continue;
        }
        // One frame of the flight, by the game clock's dt (a pause stops it): the aim re-read (the target's hook node, else
        // where it stands, else the point it was aimed at: `GetDestination` 0x007E7120), the velocity and the move, the step
        // swept against the level, and the arrival within a step of the aim (0x007E9170).
        // Flown over 1000 m, `CProjectile::Update` (0x007E9630) begins its cessation before it flies: removed with no impact.
        if p.flying.flown_too_far() {
            commands.entity(entity).despawn();
            continue;
        }
        let dt = (now - p.last).max(0.0);
        p.last = now;
        let (aimed_at, kept) = (p.target, p.to);
        let aim = paragon_core::game::cast::get_destination(&abilities.world.0, aimed_at, &mut p.hook, kept).glam();
        let ground = abilities.ground;
        let mut ray = |a: paragon_core::math::Vec3, b: paragon_core::math::Vec3, m: u32| {
            ground
                .and_then(|g| g.arrow_ray(a.to_array(), b.to_array(), m))
                .map(|(at, struck)| (paragon_core::math::Vec3::from_array(at), struck))
        };
        let (flight, caster, target) = (p.flight, p.caster, p.target);
        // The caster's space as it is now, asked at each sweep (`IsInsideCasterSpace` 0x007E6A10).
        let skip = abilities.with(|f| paragon_core::game::combat::projectile::arrow_sweep_skip(f, caster));
        let mut roll = || abilities.world.0.random.crt_rand();
        let (stop, arrived) = p
            .flying
            .update(&flight, dt, aim.core(), skip, caster, target, &mut roll, &mut ray);
        at.translation = p.flying.at.glam();
        let paragon_core::math::Vec3 { x: vx, y: vy, .. } = p.flying.velocity;
        if drawn_as_model && vx.hypot(vy) > 1e-3 {
            at.rotation = Quat::from_rotation_z(-vx.atan2(vy));
        }
        if arrived && stop.is_none() && p.flying.unreachable() {
            // A launch that found no arc marks it for removal (0x007E6850): it goes with no impact.
            commands.entity(entity).despawn();
            continue;
        }
        if arrived || stop.is_some() {
            // The impact from where it is now (`QueueAbilityCastImpact` 0x007E71C0 from `RaiseImpact` 0x007E89F0, called by
            // `Arrive` 0x007E90B0 at 0x007E961E with no hit list), to its caster (+0x4C4 left -1, so +0x4BC), from the record
            // the launch took; what a stop hit (+0x4C0, 0x007E9170) only drives `StickInTarget`, and the attack record's
            // result 5 (0x007E94A9) is an attack's alone (`RaiseAttackImpact`).
            let health = current_of(&abilities.world.0, p.target, 7);
            let (caster, record, flying) = (p.caster, p.record, p.flying);
            abilities.with(|f| {
                paragon_core::game::combat::ability::queue_ability_cast_impact(
                    f.world, f.data, caster, caster, &record, &flying, None,
                );
            });
            let line = format!(
                "{now:.2} s: projectile of ability {} arrives at {}: ABILITY_CAST_IMPACT queued (at {:.1} m/s)",
                p.ability,
                p.target,
                p.flying.speed()
            );
            abilities.say(line);
            p.struck = Some(health);
            // The object it ended on (+0x4C0): what stopped it (0x007E949B), else its target; it plays the impact there
            // (`Arrive` 0x007E9147).
            let ended_on = stop.map_or(Some(p.target), |stop| stop.object);
            projectile_sounds.write(crate::audio::creature_sound::ProjectileSound {
                shooter: p.caster,
                target: p.target,
                row: p.row,
                phase: crate::audio::creature_sound::ProjectilePhase::Arrived {
                    ended: ended_on.map(|on| (on, p.flying.at.glam())),
                },
            });
            if !drawn_as_model {
                at.scale = Vec3::ZERO;
            }
        }
    }
}

/// Each creature's use-ability command carried out (S5: abilities), and each projectile flown.
pub(super) fn use_abilities(
    time: Res<Time>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut grid: Option<ResMut<crate::movement::walk::Grid>>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    mut trace_lines: ResMut<ScriptTrace>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut casters: Query<(
        Entity,
        &ScriptObject,
        &Transform,
        &mut crate::world::level::Walker,
        Option<&mut Performer>,
        Option<&mut AnimationPlayer>,
        Option<&mut ClipSet>,
        Option<&Casting>,
        Option<&ChildOf>,
        Option<&crate::world::level::ClipTree>,
    )>,
    (children, hooks, names, globals, roots): (
        Query<&Children>,
        Query<&crate::creature::model_parts::CrustHook>,
        Query<&Name>,
        Query<&GlobalTransform>,
        Query<&GlobalTransform, With<crate::world::level::LevelRoot>>,
    ),
    mut projectile_sounds: MessageWriter<crate::audio::creature_sound::ProjectileSound>,
    pass: Res<super::world_pass::PassCreature>,
) {
    let to_level = roots
        .single()
        .map_or(bevy::math::Affine3A::IDENTITY, |r| r.affine().inverse());
    let now = creature_clock(&world);
    let mut abilities = Abilities {
        ground: ground.as_deref(),
        now,
        ms: time.delta_secs() * paragon_core::ai::ai_slice::MS_PER_SECOND,
        // An approach's RequestPath lifts and puts back its mover's stamp in place, unannounced (`route::request_path`).
        grid: grid.as_mut().map(|g| g.bypass_change_detection()),
        world: &mut world,
        install: &install.0,
        cache: &mut cache,
        talks: talks.as_deref(),
        trace: &mut trace_lines,
        log: super::script_trace(),
    };
    let mut turn = casters.iter_many_mut(&pass.entities);
    while let Some(item) = turn.fetch_next() {
        // An entity of the creature that is not of this query (no performer, a stale drawing) is passed by.
        let Ok((entity, object, at, mut walker, performer, player, transitions, casting, parent, tree)) = item else {
            continue;
        };
        let object = object.0;
        // An ability's use is a command of the creature's step, run at its turn in the time slice (World_Update 0x0064B010).
        let mut body = Caster {
            at,
            tree: tree.copied(),
            walker: &mut walker,
            performer: performer.map(Mut::into_inner),
            player: player.map(Mut::into_inner),
            transitions: transitions.map(Mut::into_inner),
        };
        let state = match casting {
            Some(c) => *c,
            None => {
                // The hero takes a use from its queue itself (carry_out does not run its
                // commands); a placed creature's carry_out has taken it as current already.
                let front = abilities
                    .world
                    .0
                    .get(object)
                    .filter(|o| o.current.is_none())
                    .and_then(|o| o.commands.front())
                    .map(|c| c.kind);
                if front == Some(USE_ABILITY) {
                    abilities.world.0.start_next(object);
                }
                // A use whose sub-actions are done waits for its step's end and is not begun again (`under_way`).
                let Some(command) = abilities
                    .world
                    .0
                    .under_way(object)
                    .cloned()
                    .filter(|c| c.kind == USE_ABILITY)
                else {
                    continue;
                };
                let Some(state) = abilities.begin(object, &command, &mut body) else {
                    continue;
                };
                state
            }
        };
        let (left, launched) = abilities.carry_out(object, state, &mut body);
        // A shape taken this frame (level.rs "changes shape") despawns the creature under the cast: the command is dropped
        // by the app's error handler (figure.rs), not each caller's `try_` form (#250: Howe's blood mage).
        match left {
            Some(s) => _ = commands.entity(entity).insert(s),
            None => _ = commands.entity(entity).remove::<Casting>(),
        }
        if let Some(mut p) = launched {
            // Released from where the caster held it, with the held model's turn (0x007E80E0 reads the model's world place and
            // turn, the hold node's: `Flying::held_in`).
            if let Some((hold, turn)) =
                crate::render::vfx::hold_point(entity, p.crust, &children, &hooks, &names, &globals, to_level)
            {
                p.start = hold.core();
                p.flying = paragon_core::game::combat::projectile::Flying::new(hold.core()).held_in(turn.core());
            }
            projectile_sounds.write(crate::audio::creature_sound::ProjectileSound {
                shooter: p.caster,
                target: p.target,
                row: p.row,
                phase: crate::audio::creature_sound::ProjectilePhase::Launched {
                    from: p.start.glam(),
                    to: p.to.glam(),
                    seconds: p.arrives - p.launched,
                },
            });
            // Its look: prj_base's ModelName, an effect's model, played on it as it flies and
            // facing its way (vfx.rs); a sphere where it names none.
            let model = (p.row > 0)
                .then(|| install.0.worksheet_cell(PROJECTILES, p.row, "ModelName").ok())
                .flatten()
                .and_then(|c| c.text().map(str::to_owned))
                .filter(|m| !m.trim().is_empty());
            if let Some(model) = model {
                let way = (p.to - p.from).glam().truncate();
                let turn = Quat::from_rotation_z(-way.x.atan2(way.y));
                let start = Transform::from_translation(p.start.glam()).with_rotation(turn);
                let mut spawned = commands.spawn((
                    Name::new(format!("projectile {model}")),
                    p,
                    start,
                    Visibility::default(),
                    crate::render::vfx::ModelEffect(model),
                ));
                if let Some(parent) = parent {
                    spawned.insert(ChildOf(parent.parent()));
                }
                continue;
            }
            let mesh = meshes.add(Sphere::new(PROJECTILE_RADIUS));
            let material = materials.add(StandardMaterial {
                // Unlit: its colour as given, in the gamma frame's values (#113); an unlit material takes no emissive.
                base_color: crate::render::frame_space::as_stored(Color::srgb(0.6, 0.7, 1.0)),
                unlit: true,
                ..default()
            });
            let start = Transform::from_translation(p.start.glam());
            let mut spawned = commands.spawn((
                Name::new("projectile"),
                p,
                start,
                Mesh3d(mesh),
                MeshMaterial3d(material),
            ));
            if let Some(parent) = parent {
                spawned.insert(ChildOf(parent.parent()));
            }
        }
    }
    // The pass's uses that ended other than in success lose their conjure visuals now, in the frame they ended (the type's end
    // handler run by `CSCommandHandler::End`, CALL EAX at 0x007421C1).
    abilities.take_failed_uses(); // 0x007421C1
}

#[cfg(test)]
mod step_length_tests {
    use crate::scripting::performer::clips::tree_clip;

    /// The arcane horror's own nodes (apr_base row 12, `c_arcanea_*.anb`), as `HasAnimation` (0x00694E70) asks each tree of its
    /// set: Cast Area 247 and Cast Direct end 290, but not Cast Area end 291 nor Talent: Threaten 149 (its taunt), which core's
    /// lookup would give the pause for.
    #[test]
    fn the_arcane_horrors_own_nodes() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let horror = crate::creature::trees::appearance_set(&install, 12, 1);
        assert!(tree_clip(&install, &horror, 247).is_some());
        assert!(tree_clip(&install, &horror, 290).is_some());
        assert!(!tree_clip(&install, &horror, 291).is_some());
        assert!(!tree_clip(&install, &horror, 149).is_some());
    }
}

/// A use whose sub-actions are done ends at the creature's next step, after the events queued meanwhile have run
/// (`CastPhase::Done`: RunCurrentCommand 0x0073CB60, StepCommands 0x0073D320, the world pass running AIMaster::Update
/// 0x0064AF00 before the objects). Skipped where there is no install (the frame's `Abilities` borrows an index).
#[cfg(test)]
mod cast_end_tests {
    use super::*;
    use paragon_core::game::cast::Impacts;
    use paragon_core::game::cast::use_ability::CastPhase;
    use paragon_core::game::commands::CLEARED;
    use paragon_core::game::commands::COMMAND_COMPLETE;
    use paragon_core::game::commands::EXECUTE_EFFECT;
    use paragon_core::game::commands::SUCCESSFUL;
    use paragon_core::world::state::object::ObjectType;

    fn install() -> Option<std::sync::Arc<daolib_sys::Index>> {
        crate::test_support::install()
    }

    /// A caster with Overwhelm (90129, CastAnim 0) under way at a target, its use at the cast.
    fn casting(world: &mut World) -> (u32, u32, Casting) {
        let area = world.add(
            ObjectType::Area,
            "a",
            "a",
            world.module(),
            paragon_core::math::Vec3::ZERO,
        );
        let caster = world.add(ObjectType::Creature, "caster", "", area, paragon_core::math::Vec3::ZERO);
        let target = world.add(
            ObjectType::Creature,
            "target",
            "",
            area,
            Vec3::new(1.0, 0.0, 0.0).core(),
        );
        world.add_command(
            caster,
            CommandData {
                kind: USE_ABILITY,
                ints: vec![90129],
                objects: vec![target],
                ..CommandData::default()
            },
        );
        world.start_next(caster);
        let command = world.get(caster).unwrap().current.as_ref().unwrap().id;
        let state = Casting(UseAbility {
            command,
            ability: 90129,
            target,
            point: CoreVec3::ZERO,
            seen: CoreVec3::ZERO,
            vector: CoreVec3::ZERO,
            item: paragon_core::scripting::value::OBJECT_INVALID,
            row: paragon_core::game::combat::ability::AbilityRow::default(),
            reach: Some(1.0),
            melee: true,
            loop_anim: None,
            flight: None,
            stance: None,
            moves: paragon_core::game::combat::ability::UseMoves {
                approach: true,
                turn: true,
            },
            conjure: 0.0,
            conjure_effect: 0,
            conjure_speed: 1.0,
            walked_off: false,
            turning: false,
            approach_begun: false,
            turn_begun: false,
            aim_fire: false,
            approach: Approach::default(),
            load: None,
            loaded: None,
            away: 0.0,
            // CastAnim 0: no clip, so the impact and the end of the sub-actions come at once (0x007A7440).
            phase: CastPhase::Cast {
                impacts: Impacts::at([0.0]),
                until: 0.0,
                then: None,
            },
        });
        (caster, target, state)
    }

    /// One frame of the use, as `use_abilities` runs it.
    fn frame(world: &mut ScriptWorld, install: &daolib_sys::Index, object: u32, state: Casting) -> Option<Casting> {
        let (mut cache, mut trace) = (ScriptCache::default(), ScriptTrace::default());
        let mut abilities = Abilities {
            ground: None,
            now: world.0.now as f32,
            ms: 16.0,
            grid: None,
            world,
            install,
            cache: &mut cache,
            talks: None,
            trace: &mut trace,
            log: false,
        };
        let at = Transform::default();
        let mut walker = crate::world::level::Walker::default();
        let mut body = Caster {
            at: &at,
            tree: None,
            walker: &mut walker,
            performer: None,
            player: None,
            transitions: None,
        };
        abilities.carry_out(object, state, &mut body).0
    }

    /// A script machine with one script under every name: it keeps the handled event's ints 0 and 1 in its object's
    /// locals `i0` and `i1`.
    struct KeepsEventInts(std::sync::Arc<paragon_core::scripting::machine::Script>);

    impl paragon_core::scripting::events::Scripts for KeepsEventInts {
        fn load(&mut self, _name: &str) -> Option<std::sync::Arc<paragon_core::scripting::machine::Script>> {
            Some(self.0.clone())
        }
    }

    impl paragon_core::scripting::delivery::ScriptHost for KeepsEventInts {
        fn with(
            &self,
            run: &mut dyn FnMut(
                &mut dyn paragon_core::scripting::events::Scripts,
                Option<&dyn paragon_core::world::game::Data>,
            ),
        ) {
            run(&mut KeepsEventInts(self.0.clone()), None);
        }
    }

    /// Installs [`KeepsEventInts`] and gives `object` a script, so an event delivered to it inside a call (a command's
    /// COMMAND_COMPLETE at its end) leaves its type and status in the object's locals.
    fn keep_event_ints(world: &mut World, object: u32) {
        use paragon_core::scripting::commands::names::{GET_CURRENT_EVENT, GET_EVENT_INTEGER, SET_LOCAL_INT};
        use paragon_core::scripting::machine::{Op, Script};
        use paragon_core::scripting::value::Value;
        let mut ops = Vec::new();
        for i in 0..2 {
            ops.extend([
                Op::Const(Value::Int(i)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Const(Value::String(format!("i{i}").into())),
                Op::SelfObject,
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
            ]);
        }
        ops.push(Op::Retn);
        world.set_script_host(std::sync::Arc::new(KeepsEventInts(std::sync::Arc::new(
            Script::assemble("keeps", ops),
        ))));
        world.get_mut(object).unwrap().script = "keeps".into();
    }

    /// The ints 0 and 1 of the event `object`'s script last handled ([`keep_event_ints`]).
    fn kept_event_ints(world: &World, object: u32) -> (Option<i32>, Option<i32>) {
        let ints = &world.get(object).unwrap().locals.ints;
        (ints.get("i0").copied(), ints.get("i1").copied())
    }

    /// The events due now, as the next frame's dispatcher takes them: (kind, ints).
    fn due(world: &mut World) -> Vec<(i32, Vec<i32>)> {
        std::iter::from_fn(|| world.next_due_to())
            .map(|(_, q)| (q.event.kind, q.event.ints))
            .collect()
    }

    #[test]
    fn a_use_with_no_cast_anim_is_current_when_its_impact_runs() {
        let Some(install) = install() else { return };
        let mut world = ScriptWorld(World::default());
        let (caster, _, state) = casting(&mut world.0);
        // The frame of the cast: the impact queued, the use still current, no COMMAND_COMPLETE yet.
        let state = frame(&mut world, &install, caster, state).expect("the use waits for its next step");
        assert!(matches!(state.phase, CastPhase::Done { keep: None }));
        assert_eq!(
            world.0.get(caster).unwrap().current.as_ref().map(|c| c.kind),
            Some(USE_ABILITY)
        );
        let events = due(&mut world.0);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, paragon_core::game::combat::ability::ABILITY_CAST_IMPACT);
        // The impact's script queues ExecuteEffect in front (slot 0x1C, add behaviour 2): the use is cleared under it.
        let execute = CommandData {
            kind: EXECUTE_EFFECT,
            is_static: true,
            ..CommandData::default()
        };
        paragon_core::game::commands::queue::queue_command_front(&mut world.0, caster, execute, 2);
        // The next step's head finds it cleared: nothing to end.
        world.0.advance_step();
        assert!(frame(&mut world, &install, caster, state).is_none());
        let completes: Vec<_> = due(&mut world.0)
            .into_iter()
            .filter(|(kind, _)| *kind == COMMAND_COMPLETE)
            .collect();
        assert_eq!(completes.len(), 1);
        assert_eq!(completes[0].1[..2], [USE_ABILITY, CLEARED]);
    }

    /// `CCCreature::OnAnimEventProjectileLoad` (0x006B6F60 at 0x006B729A): the projectile's making, the clip's event 9, hands the
    /// caster's cast record on (its resistance is what the impact the launch makes carries), before the launch's own step.
    #[test]
    fn a_projectile_load_hands_the_cast_record_on() {
        /// Fixture: the resistance the cast record holds when the load runs.
        const RESISTANCE: i32 = 3;
        let Some(install) = install() else { return };
        let mut world = ScriptWorld(World::default());
        let (caster, _, mut state) = casting(&mut world.0);
        world.0.get_mut(caster).unwrap().creature.cast.resistance = RESISTANCE;
        state.load = Some(0.0);
        let state = frame(&mut world, &install, caster, state).expect("the use waits for its next step");
        assert_eq!(
            (state.load, state.loaded.map(|r| r.resistance)),
            (None, Some(RESISTANCE))
        );
        assert!(
            world.0.get(caster).unwrap().creature.loaded.look_loaded,
            "the look-at's loaded set"
        );
    }

    /// Sub-action 8 fails a `Range` 0 use with -1, before CAST_START, where its creature target is out of striking reach
    /// (0x007A74FE-0x007A7553, `InStrikingReach` 0x006A3DC0).
    #[test]
    fn a_melee_use_out_of_striking_reach_fails_before_its_cast_start() {
        let Some(install) = install() else { return };
        let mut world = ScriptWorld(World::default());
        let (caster, target, state) = casting(&mut world.0);
        keep_event_ints(&mut world.0, caster);
        world.0.get_mut(target).unwrap().position = Vec3::new(10.0, 0.0, 0.0).core();
        let (mut cache, mut trace) = (ScriptCache::default(), ScriptTrace::default());
        let mut abilities = Abilities {
            ground: None,
            now: 0.0,
            ms: 16.0,
            grid: None,
            world: &mut world,
            install: &install,
            cache: &mut cache,
            talks: None,
            trace: &mut trace,
            log: false,
        };
        let at = Transform::default();
        let mut walker = crate::world::level::Walker::default();
        let mut body = Caster {
            at: &at,
            tree: None,
            walker: &mut walker,
            performer: None,
            player: None,
            transitions: None,
        };
        let cast = abilities.hosted(&mut body, |f, host| state.0.cast(f, host, caster));
        assert!(cast.0.is_none());
        let events = due(&mut world.0);
        assert!(
            events
                .iter()
                .all(|(kind, _)| *kind != paragon_core::game::combat::ability::ABILITY_CAST_START)
        );
        // Its COMMAND_COMPLETE ran inside the end (`RunEventScript` at 0x00743EFA): the handler saw the type and status.
        assert_eq!(
            kept_event_ints(&world.0, caster),
            (Some(USE_ABILITY), Some(-1)),
            "the use completed"
        );
    }

    /// #304: a hurlock with mace and shield (apr_base 16, WS.anb) has its talents' cast rows in its weapon set's tree, as
    /// vanilla's casts show (Eluvian, Arl Eamon's estate): Shield Bash (CastAnim 147, `sw_tal_sbash` 1.567 s) began at
    /// 4.17 s, struck at 5.15 s and ended at 5.44 s; Assault (2001, `sw_tal_aslt` 3.433 s) began at 4.14 s, struck at 4.74,
    /// 5.37, 5.96 and 6.57 s and ended at 6.91 s. Both commands last four fifths of the clip (sub-action 37, 0x007A44AE),
    /// the impacts at the clip's events 7. Without the weapon set's tree both lasted -0.8 s and struck once at once.
    #[test]
    fn a_hurlocks_talents_are_timed_by_its_weapon_sets_clips() {
        let Some(install) = install() else { return };
        let mut world = ScriptWorld(World::default());
        let (mut cache, mut trace) = (ScriptCache::default(), ScriptTrace::default());
        let abilities = Abilities {
            ground: None,
            now: 0.0,
            ms: 16.0,
            grid: None,
            world: &mut world,
            install: &install,
            cache: &mut cache,
            talks: None,
            trace: &mut trace,
            log: false,
        };
        // A hurlock whose weapon set is WS: its appearance's trees and WS.anb after them (`built_trees`).
        let hurlock = crate::world::level::ClipTree {
            appearance: 16,
            gender: 1,
        };
        let mut with_ws = crate::creature::trees::appearance_set(&install, 16, 1);
        with_ws.apply(paragon_core::animation::trees::APPLY, "WS.anb", None);
        let bash = own_cast_timing(
            abilities.install,
            abilities.talks,
            &abilities.world.0,
            1,
            147,
            Some(hurlock),
            Some(&with_ws),
        )
        .expect("WS.anb's talent_charge");
        assert!((bash.command - 1.253).abs() < 0.01, "{}", bash.command);
        assert_eq!(bash.impacts.len(), 1);
        assert!((bash.impacts[0] - 0.967).abs() < 0.01, "{:?}", bash.impacts);
        let assault = own_cast_timing(
            abilities.install,
            abilities.talks,
            &abilities.world.0,
            1,
            2001,
            Some(hurlock),
            Some(&with_ws),
        )
        .expect("WS.anb's talent_flurry");
        assert!((assault.command - 2.746).abs() < 0.01, "{}", assault.command);
        let expected = [0.60, 1.23, 1.80, 2.43];
        assert_eq!(assault.impacts.len(), expected.len(), "{:?}", assault.impacts);
        for (got, want) in assault.impacts.iter().zip(expected) {
            assert!((got - want).abs() < 0.02, "{:?}", assault.impacts);
        }
        // Without its weapon set (the trees apr_base gives alone) the row is missing: the -1 s node, no clip.
        let bare = crate::creature::trees::appearance_set(&install, 16, 1);
        assert!(
            own_cast_timing(
                abilities.install,
                abilities.talks,
                &abilities.world.0,
                1,
                147,
                Some(hurlock),
                Some(&bare)
            )
            .is_none_or(|own| own.command < 0.0)
        );
    }

    #[test]
    fn a_use_nothing_clears_ends_in_success_at_its_next_step() {
        let Some(install) = install() else { return };
        let mut world = ScriptWorld(World::default());
        let (caster, _, state) = casting(&mut world.0);
        let state = frame(&mut world, &install, caster, state).expect("the use waits for its next step");
        assert!(due(&mut world.0).iter().all(|(kind, _)| *kind != COMMAND_COMPLETE));
        // Its runner again in the same step (no head between): it still waits, ended by nothing.
        let state = frame(&mut world, &install, caster, state).expect("still waiting");
        assert!(world.0.finished(caster));
        assert!(due(&mut world.0).iter().all(|(kind, _)| *kind != COMMAND_COMPLETE));
        // The next step's head ends it (`end_finished_command`, at its turn in the world pass), then the runner lets it go.
        keep_event_ints(&mut world.0, caster);
        world.0.advance_step();
        assert!(world.0.get(caster).unwrap().current.is_none());
        assert!(frame(&mut world, &install, caster, state).is_none());
        // Its COMMAND_COMPLETE ran inside the end (`RunEventScript` at 0x00743EFA), and none waits on the queue.
        assert_eq!(kept_event_ints(&world.0, caster), (Some(USE_ABILITY), Some(SUCCESSFUL)));
        assert!(due(&mut world.0).iter().all(|(kind, _)| *kind != COMMAND_COMPLETE));
    }
}

#[cfg(test)]
mod approach_timer_tests {
    use super::*;
    use bevy::animation::graph::AnimationNodeIndex;
    use paragon_core::game::approach::Approach;
    use paragon_core::game::carry_out::{Searching, Then};

    /// A move to an object's countdown (+0xCEC) runs by the creature's update in its statue block (`TickApproachTimer`
    /// 0x006A2D10), its search's while the path is searched and the walk's after, and `ApproachTimedOut` (0x007A2210) reads it
    /// out only once the update's milliseconds have used its float 5 up, not by the clock.
    #[test]
    fn a_move_to_an_objects_countdown_runs_by_the_creatures_update() {
        /// Fixture: the command's float 5, one second.
        const TIMEOUT_S: f32 = 1.0;
        /// Fixture: the update given, 600 ms.
        const UPDATE: std::time::Duration = std::time::Duration::from_millis(600);
        let mut app = App::new();
        let mut time = Time::<()>::default();
        time.advance_by(UPDATE);
        app.insert_resource(time)
            .insert_resource(ScriptWorld(paragon_core::world::World::default()))
            .add_systems(Update, tick_approach);
        let timer = Some(Approach::new(0.0, Some(TIMEOUT_S)));
        let mut searching = Performer::new(AnimationNodeIndex::new(0), Default::default());
        searching.carrying.searching = Some(Searching {
            command: 1,
            goal: paragon_core::math::Vec3::ZERO,
            range: (0.0, 0.0),
            calls: 0,
            then: Then::Object { timer },
        });
        let mut walking = Performer::new(AnimationNodeIndex::new(0), Default::default());
        walking.carrying.approach_timer = timer;
        /// Fixture: the searching creature's id.
        const SEARCHING: u32 = 1;
        /// Fixture: the walking creature's id.
        const WALKING: u32 = 2;
        /// Fixture: the id of a creature whose turn it is not.
        const OFF_TURN: u32 = 3;
        let a = app.world_mut().spawn((ScriptObject(SEARCHING), searching)).id();
        let b = app.world_mut().spawn((ScriptObject(WALKING), walking)).id();
        let off_turn = app
            .world_mut()
            .spawn((
                ScriptObject(OFF_TURN),
                Performer::new(AnimationNodeIndex::new(0), Default::default()),
            ))
            .id();
        app.world_mut()
            .get_mut::<Performer>(off_turn)
            .unwrap()
            .carrying
            .approach_timer = timer;
        app.insert_resource(super::super::world_pass::PassCreature {
            entities: vec![a, b],
            ..Default::default()
        });
        let timer_of = |app: &mut App, e: Entity| {
            let mut p = app.world_mut().get_mut::<Performer>(e).unwrap();
            let p = &mut p.carrying;
            let searched = p.searching.as_mut().and_then(|s| match &mut s.then {
                Then::Object { timer } => *timer,
                _ => None,
            });
            searched.or(p.approach_timer).unwrap()
        };
        app.update();
        for e in [a, b] {
            assert!(!timer_of(&mut app, e).timed_out());
        }
        app.update();
        for e in [a, b] {
            assert!(timer_of(&mut app, e).timed_out());
        }
        // Not this creature's turn: its countdown waits.
        assert_eq!(
            timer_of(&mut app, off_turn).countdown_ms,
            (TIMEOUT_S * paragon_core::ai::ai_slice::MS_PER_SECOND) as i32
        );
    }
}
