//! How an event reaches an object. There are two ways, and the game chooses one where the event is raised.
//!
//! **Delivered now.** The object's script runs inside the call that raised the event: when the call returns, the
//! handler has finished, whatever it queued is on the queue, and the caller goes on. It happens in every game mode,
//! paused or not. The game's own events are of this kind where a later step depends on the handler: a mode change told
//! to the module, a player's command told to the creature, a command's end at the head of a step, the tutorials, a
//! script's SignalEvent with its immediate flag. [`World::deliver_now`] is the one function that does it.
//!
//! **Queued.** The event is put on the world's one list with its due time and nothing runs
//! ([`World::add_event_delta_time`], in `world/state/ai_master.rs`).
//!
//! **The drain.** Once a frame, and only in a frame that runs the world, the events that are due are taken off the
//! list in order and delivered ([`crate::scripting::events::dispatch_budgeted`]). A paused game, a cutscene and a mode
//! that does not run the world deliver nothing from the list.
//!
//! Both ways end in the same delivery ([`crate::scripting::events::deliver`]): the object's switched-off event types
//! are asked, its script is chosen and run, and its listeners are told.
//!
//! A delivery now needs the script machine wherever the event is raised. A script command's handler already runs in
//! one and nests the new run in it. Any other caller uses the machine the host installed in the world
//! ([`ScriptHost`]), which this file holds.
//!
//! In the exe: `AIMaster::DeliverNow` 0x0064AD80 (it makes the event and calls `AIMaster::ProcessEvent` 0x0064A8C0,
//! asking neither the pause nor the mode), and `CCObject::RunEventScript` 0x00698960 and
//! `CCObject::DeliverEventScript` 0x006985F0, which engine code calls on an object it already holds; the machine is the
//! one `CVirtualMachine` (`g_pVirtualMachine` 0x00C1D080). Queued: `AIMaster::AddEventDeltaTime` 0x0064ACE0. The drain:
//! `AIMaster::UpdateState` 0x0064AE30.

use std::sync::Arc;

use crate::game::Game;
use crate::scripting::commands::Functions;
use crate::scripting::events::{Dispatched, EventData, Queued, Scripts, deliver};
use crate::scripting::machine::Script;
use crate::world::World;
use crate::world::game::Data;

/// The script machine as the world reaches it from any call: where the scripts and the data tables come from. The host
/// installs one for the run ([`World::set_script_host`]).
pub trait ScriptHost: Send + Sync {
    /// Calls `run` once with the scripts and the data tables. A script run inside `run` may raise another event now,
    /// which asks again, so nothing is held locked across the call.
    fn with(&self, run: &mut dyn FnMut(&mut dyn Scripts, Option<&dyn Data>));
}

/// The installed [`ScriptHost`], as the world holds it.
#[derive(Clone)]
pub struct InstalledScriptHost(pub Arc<dyn ScriptHost>);

impl std::fmt::Debug for InstalledScriptHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("InstalledScriptHost")
    }
}

/// No script by any name: what a world with no machine installed delivers over.
pub(crate) struct NoScripts;

impl Scripts for NoScripts {
    fn load(&mut self, _name: &str) -> Option<Arc<Script>> {
        None
    }
}

/// The script functions for a call over `world`, with no tables and no scripts given yet: with [`nested`], the one
/// place a call's [`Game`] is made. The caller gives it the tables and the scripts it has.
pub fn functions(world: &mut World) -> Functions<'_> {
    Functions::new(Game::new(world, None, None))
}

/// Runs `run` as a script call nested in `outer`'s (`HandleEvent`, `ExecuteScript`, a console's `runscript`, a script
/// run for its answer): over the same world, tables and scripts, handling `event`; what the inner call printed follows
/// what the outer one had printed, in order. `outer`'s scripts are lent to the inner call for its run.
pub(crate) fn nested<T>(
    outer: &mut Game<'_>,
    event: Option<EventData>,
    run: impl FnOnce(&mut Functions<'_>) -> T,
) -> T {
    let mut scripts = outer.scripts.take();
    let (answer, printed) = {
        // The cast shortens the scripts' object lifetime to the inner run's, which a `&mut` behind an option does not
        // do alone.
        let lent = scripts.as_deref_mut().map(|s| s as &mut dyn Scripts);
        let mut inner = Functions::new(Game::new(&mut *outer.world, outer.tables, lent));
        inner.event = event;
        let answer = run(&mut inner);
        (answer, inner.game.take_printed())
    };
    outer.scripts = scripts;
    outer.append_printed(printed);
    answer
}

/// A rule of an area not yet given the `Game` (still a method of `Functions`, or taking one), called from a rule that
/// is: run over the same world, tables and scripts, handling no event, what it prints following in order. Each call
/// goes when the callee's area takes its turn of family 1; their count is that turn's work list.
pub(crate) fn through_functions<T>(game: &mut Game<'_>, run: impl FnOnce(&mut Functions<'_>) -> T) -> T {
    nested(game, None, run)
}

/// An event run at once on an object's script by a rule given the `Game` (`CCObject::RunEventScript` 0x00698960, as
/// [`Functions::run_on_object`] runs it): the run nested in the game's.
pub(crate) fn run_on_object(game: &mut Game<'_>, object: u32, event: EventData) -> Result<(), String> {
    nested(game, None, |f| f.run_on_object(object, event))
}

/// The events due delivered at once by a call that holds a game, as `AIMaster::Update(0)` does after a delivery the
/// caller waits for (the unbudgeted drain, [`crate::scripting::events::dispatch`]): nothing in a game with no scripts;
/// what the delivered scripts printed follows what the call had printed.
pub(crate) fn drain_due(game: &mut Game<'_>) {
    if let Some(scripts) = game.scripts.as_deref_mut() {
        let done = crate::scripting::events::dispatch(game.world, scripts, game.tables);
        game.append_printed(done.log);
    }
}

impl World {
    /// Delivers `event` to the object `to` now: its handler has run to the end when this returns. `script` is the
    /// event's own script, run in place of the object's where it names one.
    ///
    /// In order: the object's script runs, nested in the running script where there is one (the nesting counts against
    /// the machine's ten levels, [`crate::scripting::machine`]); what that script queued is on the queue for the drain;
    /// what it ran and printed is kept for the host's log ([`Self::take_delivered_now`]); the caller goes on. Nothing
    /// is put on the queue for the event itself, and neither the pause nor the game mode is asked. In a world with no
    /// machine installed there is no script to run: the delivery's engine side is still done and nothing is queued.
    ///
    /// `AIMaster::DeliverNow` (0x0064AD80), and `CCObject::RunEventScript` (0x00698960) where the engine calls it on
    /// an object directly (a player's command added, 0x0073CDD1; a command's immediate end, 0x00743EFA).
    pub fn deliver_now(&mut self, to: u32, event: EventData, script: Option<String>) {
        let at = self.world_ms();
        let delivery = Queued { at, event, script };
        #[cfg(test)]
        self.script_delivery_mut().raised_now.push((to, delivery.clone()));
        let ran = self.with_script_machine(|world, scripts, data| {
            let mut ran = Dispatched::default();
            match scripts {
                Some(scripts) => deliver(world, scripts, data, &mut ran, to, delivery),
                None => deliver(world, &mut NoScripts, None, &mut ran, to, delivery),
            }
            ran
        });
        if self.script_delivery().host.is_some() {
            self.script_delivery_mut().delivered.absorb(ran);
        }
    }

    /// Runs a rule that needs scripts or tables, now, for a caller that was handed neither: `run` is called with the
    /// script functions over this world and the installed machine's scripts and tables (over none in a world with no
    /// machine). What the scripts printed is kept for the host's log.
    pub(crate) fn with_script_host<T>(&mut self, run: impl FnOnce(&mut Functions<'_>) -> T) -> T {
        self.with_script_machine(|world, scripts, data| {
            let (answer, mut printed) = {
                let mut functions = crate::scripting::delivery::functions(&mut *world);
                functions.game.scripts = scripts.map(|scripts| scripts as &mut dyn Scripts);
                functions.game.tables = data;
                let answer = run(&mut functions);
                (answer, functions.game.take_printed())
            };
            world.script_delivery_mut().delivered.log.append(&mut printed);
            answer
        })
    }

    /// Runs a rule that reads the game's tables, for a caller that holds only the world: `run` is called with the
    /// script functions over this world and the installed machine's tables (none in a world with no machine), and no
    /// scripts of its own, so an event the rule raises now is delivered by the installed machine as
    /// [`Self::deliver_now`] delivers it. The exe's rules read their tables through `g_rules` (0x00C1D090), loaded
    /// before the first object exists, so no caller in the game runs a rule without them. What the scripts printed is
    /// kept for the host's log.
    pub fn with_installed_tables<T>(&mut self, run: impl FnOnce(&mut Functions<'_>) -> T) -> T {
        self.with_script_machine(|world, _, data| {
            let (answer, mut printed) = {
                let mut functions = crate::scripting::delivery::functions(&mut *world);
                functions.game.tables = data;
                let answer = run(&mut functions);
                (answer, functions.game.take_printed())
            };
            world.script_delivery_mut().delivered.log.append(&mut printed);
            answer
        })
    }

    /// Calls `run` with the installed machine's rules tables, none where no machine is installed or it does not answer:
    /// for a reader that holds the world only to read it (a save's writer).
    pub fn with_tables<T>(&self, run: impl for<'a> FnOnce(Option<&'a (dyn Data + 'a)>) -> T) -> T {
        let Some(host) = self.script_delivery().host.clone() else {
            return run(None);
        };
        let mut run = Some(run);
        let mut answer = None;
        host.0.with(&mut |_, data| {
            if let Some(run) = run.take() {
                answer = Some(run(data));
            }
        });
        match (answer, run) {
            (Some(answer), _) => answer,
            (None, Some(run)) => run(None),
            (None, None) => unreachable!("the run was taken, so it answered"),
        }
    }

    /// Calls `run` once with this world and the installed machine's scripts and tables; with none of either where no
    /// machine is installed.
    fn with_script_machine<T>(
        &mut self,
        run: impl for<'a> FnOnce(&'a mut Self, Option<&'a mut (dyn Scripts + 'a)>, Option<&'a (dyn Data + 'a)>) -> T,
    ) -> T {
        let Some(host) = self.script_delivery().host.clone() else {
            return run(self, None, None);
        };
        let mut run = Some(run);
        let mut answer = None;
        host.0.with(&mut |scripts, data| {
            if let Some(run) = run.take() {
                answer = Some(run(self, Some(scripts), data));
            }
        });
        match (answer, run) {
            (Some(answer), _) => answer,
            // A host that did not call back: as a world with no machine.
            (None, Some(run)) => run(self, None, None),
            (None, None) => unreachable!("the run was taken, so it answered"),
        }
    }

    /// Installs the script machine the world's own calls deliver events with.
    pub fn set_script_host(&mut self, host: Arc<dyn ScriptHost>) {
        self.script_delivery_mut().host = Some(InstalledScriptHost(host));
    }

    /// Whether a script machine is installed.
    pub fn has_script_host(&self) -> bool {
        self.script_delivery().host.is_some()
    }

    /// What the deliveries made now through the installed machine ran and printed since the last call, for the
    /// host's log.
    pub(crate) fn take_delivered_now(&mut self) -> Dispatched {
        std::mem::take(&mut self.script_delivery_mut().delivered)
    }

    /// The deliveries made now since the last call (the object, the event), for a test.
    #[cfg(test)]
    pub(crate) fn take_raised_now(&mut self) -> Vec<(u32, EventData)> {
        std::mem::take(&mut self.script_delivery_mut().raised_now)
            .into_iter()
            .map(|(to, q)| (to, q.event))
            .collect()
    }
}
