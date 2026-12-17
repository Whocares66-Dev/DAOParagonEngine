//! The frame's declared order and its walk between host parts.

use super::{CreatureHost, HostPart, Pass, update_step};
use crate::game::Game;
use crate::scripting::events::Dispatched;
use crate::world::World;
use crate::world::objects::plot_actions::update_module;

/// How a step of the frame is gated (the head's step 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    /// Run in every frame: the switch's host part and the mode's update (each mode asks its own, 0x00641FD6).
    Always,
    /// Passed over where the mode does not run the world (its slot +0x48 at 0x00641FA8).
    Mode,
    /// Run in every frame, the step asking its own gate, which holds it wherever the exe's does and lets through the
    /// other callers of the same code.
    Own,
}

/// A step of the frame: core's function over the game, or a part only the host runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// [`HostPart::Switched`].
    Switched,
    /// [`HostPart::Client`].
    Client,
    /// Core's parts of the client pass ([`client_parts`]).
    ClientParts,
    /// [`HostPart::Projectiles`].
    Projectiles,
    /// The AI events' drain ([`drain`]).
    Drain,
    /// World_Update past its drain: the creature trees, the pass and every object's update in it ([`super::begin`], [`Pass`]).
    Objects,
    /// The area list's step ([`update_step`]), where the objects' update ran.
    AreaStep,
    /// The area load's steps past its world update ([`crate::world::area::area_load_steps`]), in the loading mode.
    AreaLoad,
    /// Core's part of the mode's update ([`mode_update`]).
    ModeUpdate,
}

/// A step as the frame declares it: what it is and how it is gated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declared {
    pub step: Step,
    pub gate: Gate,
}

/// The frame's steps after its head (the clock and the switch, [`FrameRun::begin`]), in the exe's order: the module's
/// head says each one's address and requirement.
pub const FRAME: [Declared; 9] = [
    Declared {
        step: Step::Switched,
        gate: Gate::Always,
    },
    Declared {
        step: Step::Client,
        gate: Gate::Mode,
    },
    Declared {
        step: Step::ClientParts,
        gate: Gate::Mode,
    },
    // The projectiles' own gate (`World::projectile_update_secs`); the host's part also takes the uses that failed in
    // the frame before (0x007421C1), which no gate holds.
    Declared {
        step: Step::Projectiles,
        gate: Gate::Own,
    },
    Declared {
        step: Step::Drain,
        gate: Gate::Own,
    },
    Declared {
        step: Step::Objects,
        gate: Gate::Mode,
    },
    Declared {
        step: Step::AreaStep,
        gate: Gate::Mode,
    },
    // The loading mode's own routine: it asks whether the area's load steps are under way.
    Declared {
        step: Step::AreaLoad,
        gate: Gate::Own,
    },
    Declared {
        step: Step::ModeUpdate,
        gate: Gate::Always,
    },
];

/// Core's parts of the client pass (`ClientAIMaster::Update` 0x0064A2D0, called at 0x00641FC0), for every object whose
/// client update runs this frame ([`World::client_secs`]), after its movement and in `CCCreature::AIUpdate`'s
/// (0x006BD4D0) order: the shown corpses' decay (0x006BD58C), the melee rings' centres (0x006BD5F4, their one refresh
/// in the client update), the cooldowns' tick (`TickCooldowns` 0x0071CA70), the quickbar's step and rebuild
/// (0x006BD6B0, 0x006BD6BE). The drain after it so reads them as this frame's pass left them.
pub fn client_parts(f: &mut Game<'_>, seconds: f32) {
    crate::game::combat::decay::decay_corpses_shown(f, seconds); // 0x006BD58C
    crate::game::combat::melee_ring::update_melee_ring_centres_shown(f.world, seconds); // 0x006BD5F4
    crate::world::properties::tick_cooldowns(f.world, seconds); // TickCooldowns 0x0071CA70
    crate::gui::quickbar::update_quickbars_in_client_update(f, seconds); // 0x006BD6B0, 0x006BD6BE
}

/// The AI events' drain (`AIMaster::Update` 0x0064AF00, the first call of `World_Update` at 0x0064B047;
/// [`crate::scripting::events::dispatch_budgeted`], which asks its own gate) over the call's scripts and tables, what
/// it ran added to `done`.
pub fn drain(game: &mut Game<'_>, done: &mut Dispatched) {
    let tables = game.tables;
    let world = &mut *game.world;
    let drained = match game.scripts.as_deref_mut() {
        Some(scripts) => crate::scripting::events::dispatch_budgeted(world, scripts, tables),
        None => crate::scripting::events::dispatch_budgeted(world, &mut crate::scripting::delivery::NoScripts, tables),
    };
    done.absorb(drained);
}

/// Core's part of the mode's update (the mode's slot +0x20, CALL at 0x00641FEA): the explore mode lets a colour fade go
/// (`GameModeExplore::Update` 0x00712F90, 0x0071318F; combat's update is the explore mode's), and `GameMode::Update`
/// (0x00694640) updates the module where the mode allows (0x006946B9, [`update_module`]).
pub fn mode_update(game: &mut Game<'_>, seconds: f32) {
    if game.world.game_mode_controller().mode().is_explore_or_combat() {
        game.world.frame_effects_mut().explore_colour_fade(seconds);
    }
    update_module(game, seconds);
}

/// One frame as it is walked: where it stands in [`FRAME`], whether its mode runs the world, its seconds, and the
/// objects' pass while it is under way. It holds no borrow of the game: the host lends the game to each
/// [`FrameRun::next`].
#[derive(Debug)]
pub struct FrameRun {
    at: usize,
    runs_world: bool,
    seconds: f32,
    /// The frame timer's step (`EclipseGame` +0xB4, `GetDeltaSeconds` at 0x005D7591), which `FrameUpdate` 0x005D7560
    /// hands the mode's update (0x00641F90 -> slot +0x20), paused or not.
    frame_seconds: f32,
    pass: Option<Pass>,
    /// Whether the objects' update runs: World_Update did not return at its head (0x0064B027), asked before its drain.
    updated: bool,
    /// Whether this frame's world update is step 5 of an area's load (`AIMaster::UpdateObjects` at 0x006C915E), which
    /// the loading mode, a mode that does not run the world, runs once.
    load_update: bool,
    /// The switch the frame's head made, if any ([`World::update_game_mode`]).
    switched: Option<crate::game_modes::game_mode_controller::Switch>,
}

impl FrameRun {
    /// The frame's head: the world clock advanced to the host's reading `elapsed` (`EC::WorldTimer::Advance`
    /// 0x00A35A10), the controller's switch with the host's mode parts (`SwitchMode` at 0x00641F9A), then the gate
    /// asked of the mode the switch entered (slot +0x48 at 0x00641FA8; no mode, `JZ` 0x00641FA4, runs none). `seconds`
    /// is the world clock's step, `frame_seconds` the frame timer's, the mode's update's.
    pub fn begin(
        world: &mut World,
        modes: &mut dyn crate::game_modes::game_mode_controller::FrameHost,
        elapsed: f64,
        seconds: f32,
        frame_seconds: f32,
    ) -> Self {
        world.advance_clock(elapsed);
        let switched = world.update_game_mode(modes);
        let mode = world.game_mode_controller().mode();
        Self {
            at: 0,
            runs_world: mode != crate::gui::GameMode::Invalid && mode.runs_world(),
            seconds,
            frame_seconds,
            pass: None,
            updated: false,
            load_update: false,
            switched,
        }
    }

    /// The switch the frame's head made (`SwitchMode` at 0x00641F9A), none where the current mode took no request: what
    /// the host publishes at [`HostPart::Switched`].
    pub fn switched(&self) -> Option<crate::game_modes::game_mode_controller::Switch> {
        self.switched
    }

    /// Core's steps over the game, in [`FRAME`]'s order, up to the next part only the host runs, which it answers; none
    /// once the frame is over. What their scripts ran is added to `done`.
    pub fn next(&mut self, f: &mut Game<'_>, host: &dyn CreatureHost, done: &mut Dispatched) -> Option<HostPart> {
        loop {
            if let Some(pass) = &mut self.pass {
                if let Some(part) = pass.next(f, host, done) {
                    return Some(part);
                }
                self.pass = None;
            }
            let declared = FRAME.get(self.at)?;
            self.at += 1;
            let world_update = matches!(declared.step, Step::Objects | Step::AreaStep) && self.load_update;
            if declared.gate == Gate::Mode && !self.runs_world && !world_update {
                continue;
            }
            match declared.step {
                Step::Switched => return Some(HostPart::Switched),
                Step::Client => return Some(HostPart::Client),
                Step::Projectiles => return Some(HostPart::Projectiles),
                Step::ClientParts => client_parts(f, self.seconds),
                Step::Drain => {
                    // World_Update's head: the clocks asked once (0x0064B027), so a drained pause stops no walk.
                    let loading = f.world.game_mode_controller().mode() == crate::gui::GameMode::Loading;
                    self.updated = crate::ai::ai_slice::world_update_runs(f.world, loading);
                    drain(f, done);
                    self.load_update = crate::world::area::area_load_drained(f.world);
                }
                Step::Objects => {
                    let mode = f.world.game_mode_controller().mode();
                    let ms = self.seconds * crate::ai::ai_slice::MS_PER_SECOND;
                    // The loading mode's pass serves all (0x0064B0C0); perception stops in a conversation, whose mode
                    // does not perceive (slot +0x4C), the creature trees rebuilt all the same (0x0064B05F).
                    let loading = mode == crate::gui::GameMode::Loading;
                    let perceives = mode != crate::gui::GameMode::Dialog;
                    self.pass = Pass::begin(f, host, ms, loading, perceives, self.updated);
                }
                Step::AreaStep => {
                    if self.updated {
                        update_step(f, done); // CALL 0x005FE20D
                    }
                }
                Step::AreaLoad => crate::world::area::area_load_finish(f, done),
                Step::ModeUpdate => mode_update(f, self.frame_seconds),
            }
        }
    }
}

/// A whole frame for a host whose parts need only the game (a test, a tool, the flows' scene): [`FrameRun`] walked over
/// `f`, each host part handed to `part` with the game, `modes` the switch's host. Answers what the frame's scripts ran.
pub fn walk_frame(
    game: &mut Game<'_>,
    modes: &mut dyn crate::game_modes::game_mode_controller::FrameHost,
    elapsed: f64,
    seconds: f32,
    host: &dyn CreatureHost,
    part: &mut dyn FnMut(&mut Game<'_>, HostPart),
) -> Dispatched {
    let mut done = Dispatched::default();
    let mut run = FrameRun::begin(game.world, modes, elapsed, seconds, seconds);
    while let Some(p) = run.next(game, host, &mut done) {
        part(game, p);
    }
    done
}
