//! Test harness for command execution (`Bare` `CommandHost` and `step_with_tables`).

use super::*;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::game::commands::CommandData;
use crate::math::{Vec2, Vec3};
use crate::world::World;

/// A body that has no clips, poses or level: the step's rule alone.
#[derive(Default)]
#[cfg_attr(not(test), allow(dead_code, reason = "fields core's own tests read"))]
pub struct Bare {
    pub(crate) carrying: Carrying,
    /// The clock's time of the harness's last step of it ([`step_with_tables`]): its next step is told the time since,
    /// as the owner's timer tells it.
    pub(crate) stepped_at: Option<f32>,
    pub(crate) controller: MovementController<()>,
    /// Where it is drawn: the origin by default.
    pub here: Vec3,
    /// The draws or sheathes (sub-action 48) it was asked: the command's ints and the time.
    pub(crate) sheathed: Vec<(Vec<i32>, f32)>,
    /// The data each draw or sheathe was handed, with the object's active weapon set when it was asked.
    pub(crate) drew: Vec<(CommandData, Option<i32>)>,
    /// The use spot it finds for any placeable: none by default.
    pub(crate) spot: Option<Vec2>,
    /// Optional override returned by `use_spot` when `retry` is true (`skip_primary = true`), plus a log of the
    /// `retry` flags asked.
    pub(crate) retry_spot: Option<Option<Vec2>>,
    pub(crate) spot_retries: std::cell::RefCell<Vec<bool>>,
    /// The radius the last use spot was asked with.
    pub(crate) asked_radius: std::cell::Cell<Option<f32>>,
    /// Whether it has the combat movement tree's strafe leaves.
    pub(crate) strafes: bool,
    /// Whether the movement controller's combat-speed flag (+0xF9, `SetCombatSpeed` 0x00A631D0) is set.
    pub(crate) combat_speed: bool,
    /// The modes its weapon state was set with (`SetWeaponState`'s second argument), in order.
    pub(crate) weapon_modes: Vec<i32>,
    /// The safe spot a jump finds where the step is given no tables ([`Landing`]): none by default.
    pub(crate) landing: Option<Vec3>,
    /// What the last jump's safe spot was asked there: the centre, the reach, whether reachable, and the creatures'
    /// discs.
    pub(crate) jump_asked: std::cell::RefCell<Option<(Vec3, f32, bool, Vec<u32>)>>,
    /// The rows it has clips for, and their seconds: its own nodes' lengths and its rows' step lengths.
    pub(crate) clips: std::collections::HashMap<i32, f32>,
    /// The rows it was asked to play, each with its blend and whether looping.
    pub(crate) played: Vec<(i32, crate::game::commands::animation::Blend, bool)>,
    /// The rows whose clips it was asked to let run out.
    pub(crate) ran_out: Vec<Option<i32>>,
    /// A row's step length where its clip runs on into another: longer than the clip's own seconds.
    pub(crate) step_lengths: std::collections::HashMap<i32, f32>,
    /// The clips it was asked to place: the row, the seconds and the placement.
    pub(crate) placed: Vec<(i32, f32, crate::game::sync::Placement)>,
    /// What a deathblow's start reads of its figure and its target's.
    pub(crate) figures: super::DeathblowFigures,
    /// The row it shows: 0 by default.
    pub(crate) showing: i32,
    /// The clips it was asked to play on a partner: the partner, the row, the blend, whether looping, the
    /// placement.
    pub(crate) partner_played: Vec<(
        u32,
        i32,
        crate::game::commands::animation::Blend,
        bool,
        Option<crate::game::sync::Placement>,
    )>,
    /// What an attack's and a use's steps asked of the body (their hosts' questions, recorded), told the step's
    /// clock and standing where the body is drawn.
    pub(crate) carrier: crate::game::carrier::recorded::Recorded,
    /// Simulate a use callback clearing this caster's command and starting the next one.
    pub(crate) replace_use: Option<u32>,
    /// The projectiles its uses launched, as the world objects made for them.
    pub(crate) launched: Vec<u32>,
}

impl Bare {
    /// The recorded carrier body at this step's clock, where the body stands.
    fn carrier_at(&mut self, now: f32) -> &mut crate::game::carrier::recorded::Recorded {
        self.carrier.now = now;
        self.carrier.here = self.here;
        &mut self.carrier
    }
}

impl CommandHost<()> for Bare {
    fn parts(&self) -> (&Carrying, &MovementController<()>) {
        (&self.carrying, &self.controller)
    }
    fn carrying_mut(&mut self) -> &mut Carrying {
        &mut self.carrying
    }
    fn controller_mut(&mut self) -> &mut MovementController<()> {
        &mut self.controller
    }
    fn here(&self) -> Vec3 {
        self.here
    }
    fn forward(&self) -> Vec3 {
        Vec3::Y
    }
    fn posed(&self, _: &World) -> bool {
        false
    }
    fn strafes(&self) -> bool {
        self.strafes
    }
    fn combat_speed(&self, _: &World) -> bool {
        self.combat_speed
    }
    fn has_clip(&self, _: &World, _: i32) -> bool {
        false
    }
    fn fly_clip(&self, _: &World, _: i32) -> Option<FlyClip> {
        None
    }
    fn step_seconds(&self, _: &World, _: u32, row: i32) -> f32 {
        let seconds = self.step_lengths.get(&row).or_else(|| self.clips.get(&row));
        seconds.copied().unwrap_or(0.0)
    }
    fn clip_seconds(&self, _: &World, row: i32) -> Option<f32> {
        self.clips.get(&row).copied()
    }
    fn played_clip_seconds(&self, _: &World, row: i32) -> Option<f32> {
        self.clips.get(&row).copied()
    }
    fn playing_row(&self, _: &World) -> i32 {
        self.showing
    }
    fn stop_left(&self, _: &World, _: u32) -> f32 {
        0.0
    }
    fn use_spot(
        &self,
        _: &WalkGrid,
        _: &World,
        _: u32,
        _: Vec3,
        radius: f32,
        _: f32,
        retry: bool,
        _: &crate::world::placement::SafeProbe,
    ) -> Option<Vec2> {
        self.asked_radius.set(Some(radius));
        self.spot_retries.borrow_mut().push(retry);
        if retry && let Some(over) = self.retry_spot {
            over
        } else {
            self.spot
        }
    }
    fn sees(&self, _: Option<crate::game::combat::attack::line_of_sight::SightRay>, _: u32) -> bool {
        true
    }
    fn views(&self, _: &World, _: u32, _: u32) -> bool {
        true
    }
    fn begin_move(&mut self, _: &mut World) {}
    fn set_weapon_state(&mut self, _: &mut World, _: u32, mode: i32, _: f32) {
        self.weapon_modes.push(mode);
    }
    fn let_clip_run_out(&mut self, _: &mut World, row: Option<i32>) {
        self.ran_out.push(row);
    }
    fn play_looping(&mut self, _: &mut World, _: i32) {}
    fn clip_placed(&mut self, _: &World, row: i32, seconds: f32, placement: crate::game::sync::Placement) {
        self.placed.push((row, seconds, placement));
    }
    fn play_on_partner(
        &mut self,
        partner: u32,
        row: i32,
        blend: crate::game::commands::animation::Blend,
        looping: bool,
        placement: Option<crate::game::sync::Placement>,
    ) {
        self.partner_played.push((partner, row, blend, looping, placement));
    }
    fn fetch_clips(&mut self, _: &mut World, _: i32) {}
    fn deathblow_figures(&self, _: &World, _: u32) -> super::DeathblowFigures {
        self.figures
    }
    fn random(&mut self, _: &mut World) -> u32 {
        0
    }
    fn sheathing(&mut self, world: &mut World, object: u32, command: &CommandData, now: f32) -> Option<f32> {
        self.sheathed.push((command.ints.clone(), now));
        let set = world
            .get(object)
            .and_then(|_| world.creature(object))
            .map(|c| c.gear.active_weapon_set);
        self.drew.push((command.clone(), set));
        // The draw's clip runs a second.
        Some(DRAW_SECONDS)
    }
    fn controller_off_at(&mut self, _: f32) {}
    fn end_commands(&mut self, _: &mut World, _: u32) {}
    fn attacking(
        &mut self,
        game: &mut crate::game::Game<'_>,
        now: f32,
        _: f32,
        run: &mut dyn FnMut(&mut crate::game::Game<'_>, &mut dyn crate::game::swing::carry_out::AttackHost),
    ) {
        run(game, self.carrier_at(now));
    }
    fn using(
        &mut self,
        game: &mut crate::game::Game<'_>,
        now: f32,
        _: f32,
        run: &mut dyn FnMut(&mut crate::game::Game<'_>, &mut dyn crate::game::cast::use_ability::UseHost),
    ) {
        run(game, self.carrier_at(now));
        if let Some(caster) = self.replace_use.take() {
            assert!(game.world.clear_current_command(game.tables, caster, true, false));
            game.world.start_next(caster, game.tables);
        }
    }
    fn launched(&mut self, projectile: u32, _: &crate::game::cast::use_ability::Launched) {
        self.launched.push(projectile);
    }
    fn say(&mut self, _: String) {}
    fn log(&mut self, _: &str) {}
    fn info(&mut self, _: &str) {}
    fn debug(&mut self, _: &str) {}
}

/// The seconds of the [`Bare`] body's draw or sheathe clip.
const DRAW_SECONDS: f32 = 1.0;

/// The tables of a [`Bare`] body's step given none: the jumps' GetSafeLocation over a walk grid finds the body's
/// `landing`, else nothing, and keeps what it was asked for the body's `jump_asked` (snap 1 and a least radius of 0
/// asserted, as both jumps ask).
#[cfg(test)]
pub(crate) struct Landing {
    landing: Option<Vec3>,
    asked: std::cell::RefCell<Option<(Vec3, f32, bool, Vec<u32>)>>,
}

#[cfg(test)]
impl Landing {
    pub(crate) fn of(host: &Bare) -> Self {
        Self {
            landing: host.landing,
            asked: Default::default(),
        }
    }

    /// What it was asked, handed to `host`'s `jump_asked`.
    pub(crate) fn tell(self, host: &Bare) {
        if let Some(asked) = self.asked.into_inner() {
            *host.jump_asked.borrow_mut() = Some(asked);
        }
    }
}

#[cfg(test)]
impl crate::world::game::Data for Landing {
    fn has_install(&self) -> bool {
        false
    }
    fn get_safe_location(
        &self,
        grid: Option<&WalkGrid>,
        at: Vec3,
        ask: crate::ai::pathfinding::placement::SafeLocationAsk,
        probe: &crate::world::placement::SafeProbe,
    ) -> Option<crate::world::placement::SafeSearch> {
        grid?;
        assert!(ask.snap && ask.min_radius == 0.0, "{ask:?}");
        let discs = probe.discs.iter().map(|d| d.id).collect();
        *self.asked.borrow_mut() = Some((at, ask.max_radius, ask.reachable, discs));
        Some(crate::test_support::found_or_nothing(self.landing))
    }
}

/// Steps `c`'s commands with the game's tables as `data` gives them, a [`Landing`] where it gives none.
#[cfg(test)]
pub(crate) fn step_with_tables(
    w: &mut World,
    host: &mut Bare,
    c: u32,
    now: f32,
    data: Option<&dyn crate::world::game::Data>,
) {
    let landing = Landing::of(host);
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = data.unwrap_or(&landing);
    step_in(&mut f.game, host, c, now);
    landing.tell(host);
}

/// Steps `c`'s commands over `game`, its tables and scripts.
pub fn step_in(game: &mut crate::game::Game<'_>, host: &mut Bare, c: u32, now: f32) {
    // The owner's timer step: the time since its last step here, a frame's for its first.
    let update_ms = host
        .stepped_at
        .replace(now)
        .map_or(FRAME_MS, |then| (now - then) * 1000.0);
    let mut cx = StepCx {
        game,
        ctx: crate::ai::move_update::PathContext {
            scene: None,
            focus: None,
        },
        object: c,
        now,
        frame_ms: FRAME_MS,
        update_ms,
    };
    step_commands(&mut cx, host);
}

/// The harness's frame, milliseconds: a creature's first step is told it.
const FRAME_MS: f32 = 50.0;
