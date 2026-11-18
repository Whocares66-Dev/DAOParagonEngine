//! The game's rules (combat, items, effects, the party, commands and what carries them out), and what every rule is
//! given to work with: the [`Game`].
//!
//! # What it is for the game
//!
//! In the exe a rule reaches what it works on through globals set once at start: the script machine `g_pVirtualMachine`
//! 0x00C1D080 (built in `CClientExoApp::Initialize` 0x005DB7F0, which runs every object, area and module script), the
//! rules object `g_rules` 0x00C1D090 through which every 2DA is read (`GdaTables::LoadAnimNames` 0x005CB4F0 reads
//! through it), the talk table `g_tlkTable` 0x00C1D08C, and the app `g_clientExoApp` 0x00C327EC that holds the module,
//! the areas and the objects. No rule is handed any of them; none of them is ever absent while a rule runs. The tables
//! in particular are loaded before the first object exists, so no rule of the exe has a branch for "no tables".
//!
//! Paragon has no globals (a test builds a world of its own, and several worlds exist at once in the tests), so what
//! the exe's globals hold is one value handed down: the [`Game`]. Everything a rule can reach is in it or in the rule's
//! own parameters, and nothing a rule reaches is optional.
//!
//! # The one design
//!
//! ```ignore
//! /// What the exe's globals hold, for one call into the game: the world, the tables, the scripts, and what the scripts
//! /// printed. Taken only by a call inside which a script may run.
//! pub struct Game<'g> {
//!     /// The module, its areas and objects, the clock, the walk grids (`g_clientExoApp` 0x00C327EC's).
//!     pub world: &'g mut World,
//!     /// The game's data tables and the talk table (`g_rules` 0x00C1D090, `g_tlkTable` 0x00C1D08C): always there.
//!     pub tables: &'g dyn Data,
//!     /// Where a script is found by its name (`g_pVirtualMachine` 0x00C1D080's loader): always there.
//!     pub(crate) scripts: &'g mut dyn Scripts,
//!     /// What the scripts printed in this call, in order, for the host's log (PrintString 0x0064E0F0 writes nothing in
//!     /// the exe; the lines are Paragon's trace). Taken by whoever made the `Game`.
//!     pub(crate) printed: Vec<String>,
//!     // Family 4: the frame's orders to the host.
//! }
//! ```
//!
//! **What `Game` holds and why each part is there.** The world, because every rule reads or changes it. The tables, as
//! `&dyn Data` and never an option: the app always has its install's, a test has the empty fixture or the rows it
//! gives. The scripts, because a rule that raises an event now (an effect's APPLY_EFFECT, a property's change, a
//! command's end) runs the receiver's script inside the call, as `AIMaster::DeliverNow` 0x0064AD80 and
//! `CCObject::RunEventScript` 0x00698960 do. The print log, because what a script prints is one trace for the whole
//! call, however deep the scripts nest: today the inner run's log is appended to the outer at each nesting
//! (`Functions::handle_event`) and the installed machine's runs go to a third list (`World::delivered_now`); held once
//! in the `Game`, nothing is appended anywhere. This places the print log differently from the plan, which left it on
//! `Functions`: a rule outside a script call (an update that ages an effect whose REMOVE_EFFECT prints) has no
//! `Functions` to print into. Later, family 4 adds the frame's orders.
//!
//! The world stays a borrow, not owned by `Game`, for two reasons. The app keeps the world as its resource
//! (`ScriptWorld`) and builds a `Game` for each call into core. A test keeps its own `w` and reads it after the call
//! (`w.get(c)`), so its assert lines stay as they are. Level 6 may make an owned `Game` the app's resource, once the
//! frame function is core's; nothing here prevents it.
//!
//! **How a rule takes it: three tiers.** `game` in a signature means one thing: a script may run inside this call.
//! Nothing else takes it. A rule takes the least that holds what its body reaches, as the standing rule of 2026-11-11
//! has it (a rule is a method of the type it is about and takes only what it reads; a function that takes the whole
//! context is the god context made explicit):
//! 1. **A rule about one value** is a method of that value's type and takes what it reads: an effect (`EffectData`), a
//!    holder's list (`EffectList`), a holder's record, a creature's equipment; the tables as `tables: &dyn Data` where
//!    it reads one (`EffectData::camera_follows(&self, tables)`).
//! 2. **A rule over the world's objects that runs no script** takes `world: &mut World` or `&World`, with `tables: &dyn
//!    Data` beside it when it reads a table (`totals::recompute(world, holder, changed, change)`, as now;
//!    `follow_with_camera(world, tables, holder, e)`).
//! 3. **A rule that raises an event now or runs a script**, itself or through anything it calls, takes `game: &mut
//!    Game` and its own parameters (`life::hold_effect(game, holder, e)`, which runs the holder's APPLY_EFFECT).
//!
//! A rule calls a smaller one with the part it needs (`totals::recompute(game.world, ...)`,
//! `e.camera_follows(game.tables)`), never by building another context. Rules of tiers 2 and 3 are free functions in
//! their mechanism's module, and callers name them by their path. There is no `impl Game` of rules: `Game` has only its
//! constructor, `take_printed`, `note`, and the runner's three functions below.
//!
//! The family's script does the form only (a method of `Functions` becomes a function taking `game`). The area's worker
//! then narrows each rule to its tier, and condition 6 holds the result: no function takes `game` that cannot reach the
//! runner.
//!
//! **What `Functions` keeps.** Only what belongs to one script call: the `Game` it runs in, and the event the script is
//! handling (`GetCurrentEvent`).
//!
//! ```ignore
//! pub struct Functions<'a> {
//!     pub game: Game<'a>,
//!     /// The event the script is handling (`GetCurrentEvent`).
//!     pub event: Option<EventData>,
//! }
//! ```
//!
//! The machine's own side (its stack, its caller, its depth) is `Machine`, handed to each handler as it is now.
//! `Functions` owns its `Game`, so `Functions<'_>` keeps its one lifetime in the signatures that name it, and a rule is
//! handed `&mut f.game`. A nested run (`HandleEvent`, an event delivered now inside a handler) makes a `Game` over the
//! same world, tables and scripts and appends what it printed to the outer one's. A `Functions` holding `&'f mut
//! Game<'g>` would need a second lifetime in every one of those signatures, and a nested run could not lend it on:
//! `&mut Game<'a>` does not shorten to a nested run's `&mut Game<'b>`.
//!
//! **Where a `Game` is made.** Only the runner makes one ([`crate::scripting::delivery`]): `functions(world)` for a
//! call over a world, which its caller gives the tables and the scripts it has, and `nested(outer, event, run)` for a
//! script run inside another, the one place what an inner run printed is appended to the outer's. The print log is
//! private to the `Game`: a print goes through `print`, a reader through `printed` or `take_printed`. So no rule builds
//! a context of its own, and the log has one owner.
//!
//! **How a handler reaches a rule.** The handler table is unchanged (`t[n::X] = Some(|f, m, _, args| f.x(m, args))`). A
//! handler pops its arguments as the exe's does, calls the rule by its path with `&mut f.game` and the popped values, and
//! pushes the answer. The end-of-family check that no handler holds a rule (the plan's 63 handlers over 20 lines) is
//! read after the wide pass and is not part of it.
//!
//! **The script runner.** Running a script needs a `Machine` and a `Functions`, both made inside the runner:
//! `scripting::delivery::run_now(game, object, event)` (today `Functions::run_on_object`), `deliver_now(game, to,
//! event, own)` (today `World::deliver_now` with the installed machine), and `handle_event(game, caller, event, name)`.
//! A rule raises an event now through them with its `game`. The installed machine leaves core: `World::script_host`,
//! `set_script_host`, `with_script_host` and `with_tables` go, and the app's `InstallHost` becomes the way the app
//! builds a `Game`: `ScriptWorld::game(|game| ...)` from its resources (the install's tables and talk table, the script
//! cache), the one place the app makes one. Every function that today reaches the installed machine through the world
//! alone takes `game` instead: in core, 69 functions that take the world and 40 methods of `World`; in the app, 145
//! functions. That is the wide pass's last stage, after the `Functions` methods have gone, because most of the 758
//! functions that reach the machine are `Functions` methods and are converted anyway. A world-only signature that runs
//! scripts is the same mislabelling as a rule written as a method of `Functions`, so this stage belongs to the family.
//!
//! **Diagnostics.** What a rule says for the developer (a script not found, an event dropped past its depth) is not
//! what a script printed. It goes to `game.note(line)`, one call. A `Game` lives for one call into the game, so the
//! notes are kept for the process ([`take_notes`]) and the app writes them as warnings each frame; no test reads them.
//! The print log then holds only what scripts print. An area's diagnostics move with their own commit after its
//! conversion.
//!
//! # How a test gets a `Game`
//!
//! In one place, `crate::test_support`:
//!
//! ```ignore
//! /// The tables of a test that needs no row: every cell absent, every other answer the trait's own.
//! pub(crate) const NO_TABLES: &Tables = &Tables::NONE;
//! /// A game over a test's world, with no tables and no scripts: a script raised finds none and runs nothing.
//! pub(crate) fn game(world: &mut World) -> Game<'_>;
//! /// A game over a test's world with the tables and scripts the test gives.
//! pub(crate) fn game_with<'g>(world: &'g mut World, tables: &'g dyn Data, scripts: &'g mut dyn Scripts) -> Game<'g>;
//! ```
//!
//! `game` hands the `Game` a `NoScripts` (a type with no fields, so `Box::leak` of it allocates nothing) and
//! `NO_TABLES`. An area's own set-up helpers (effects' `cmd`, `update`, `requested`) build theirs with `game_with`, and
//! nowhere else does a test name `Game::new`. `game_with` comes with each area's join or wide pass; until then the
//! foundation's line-for-line rewrite (part B) builds a test's `Game` with `game` and sets its fields, which stay
//! settable from tests while the old tests live (`g.tables = &x`, `g.scripts = &mut s`, `g.printed`).
//!
//! `test_support::call(&mut w, caller, command, &args)`, `call_counted`, `world()`, `creature(..)` and `Trace::run`
//! keep their signatures: `call` builds its `Game` inside, and a trace's step is a closure over `&mut World` that calls
//! a helper. Under the overseer's rule of 2026-11-17, the wide pass rewrites by script how a test reaches a rule, and
//! nothing else: no sentence, case row or assert line changes, and the overseer compares the tokens with the call forms
//! normalised. The three shapes, from effects' requirement files as they are on `spec-effects` (the join that runs
//! before the pilot gives effects one helper vocabulary; the shapes stay these three):
//!
//! *A script command, through the helper.* The helper's tables parameter loses its option; `None` becomes `NO_TABLES`
//! and `Some(&x)` becomes `&x`, at each of the 264 call sites.
//!
//! ```ignore
//! // before (contract_tests/life.rs:523)
//! let log = apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
//! // after
//! let log = apply_kind(&mut w, NO_TABLES, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
//!
//! // before, inside the helper (contract_tests.rs, `cmd_with`)
//! let mut f = Functions::new(w);
//! f.scripts = Some(scripts);
//! f.data = data;
//! machine.run(&script, &mut f).unwrap();
//! (machine.stack().to_vec(), std::mem::take(&mut f.log))
//! // after
//! let mut game = game_with(w, tables, scripts);
//! machine.run(&script, &mut Functions::new(&mut game)).unwrap();
//! (machine.stack().to_vec(), game.take_printed())
//! ```
//!
//! *A rule called directly.* The method call becomes the path call with the test's game; a test that set the tables or
//! scripts on `f` names them in `game_with`.
//!
//! ```ignore
//! // before (contract_tests/animation.rs:2059)
//! Functions::new(&mut w).hold_effect(victim, half(5, TYPE_GRABBED, ogre, GRAB, victim));
//! // after
//! life::hold_effect(&mut game(&mut w), victim, half(5, TYPE_GRABBED, ogre, GRAB, victim));
//!
//! // before (contract_tests/animation.rs:536)
//! let mut f = Functions::new(&mut w);
//! f.data = Some(&clips);
//! crate::game::effects::suspend::apply_all_effects(&mut f, c, Notify::Quiet);
//! // after
//! crate::game::effects::suspend::apply_all_effects(&mut game_with(&mut w, &clips, &mut NoScripts), c, Notify::Quiet);
//! ```
//!
//! *An update.* The helper is the one that changes; its call sites change only as the first shape's do.
//!
//! ```ignore
//! // before (contract_tests.rs, `update`; called as `update(&mut w, None, c)` at life.rs:1645)
//! let mut scripts = table();
//! let mut f = Functions::new(w);
//! f.scripts = Some(&mut scripts);
//! f.data = data;
//! super::age::age_effects(&mut f, holder);
//! std::mem::take(&mut f.log)
//! // after (called as `update(&mut w, NO_TABLES, c)`)
//! let mut scripts = table();
//! let mut game = game_with(w, tables, &mut scripts);
//! super::age::age_effects(&mut game, holder);
//! game.take_printed()
//! ```
//!
//! **What replaces `None`.** `NO_TABLES`, a table with no cell. To a rule it is an install whose tables lack the row,
//! which the game can be in (a modded or missing row); `None` was a state the game cannot be in. A test whose answer
//! changes under `NO_TABLES` was pinning the rule's no-tables branch. It is listed with what was done: the rows it
//! needs given, or the test retired with the verdict that the game cannot be in that state. One example on
//! `spec-effects` already says so in its message: animation.rs:2060, `"never too far: no tables"`.
//!
//! # The family's conditions, and the searches that check them
//!
//! 1. No `impl Functions` outside `scripting/commands`, no function outside `scripting` that takes a `Functions`, and
//!    no field of type `Functions` outside `scripting` (today `StepCx::f`).
//! 2. No `Option<&dyn Data>` in core outside tests: no parameter, no field, no return.
//! 3. No function that takes the world and a walk grid as two parameters, but `World::set_walk_grid`, the call that
//!    hands the grid in.
//! 4. No struct but `Game` that holds the world (or a `Game`, or a `Functions`) and the tables together: today's
//!    `Offers` and `ItemRecords` go; `StepCx`, `MoveCx` and `MultiMoveWalker` hold a `&mut Game` and their own fields,
//!    and `PathContext` loses its tables.
//! 5. `World` holds no script machine (no `script_host`), and core has no `World::with_script_host`, `with_tables` or
//!    `deliver_now`.
//! 6. Every function that takes `game` reaches the script runner, itself or through what it calls.
//!
//! Conditions 1 to 5 are searched on the compiler's view, not on the text: `measure_rustdoc.py` over `cargo rustdoc -p
//! paragon-core --lib -- -Z unstable-options --output-format json --document-private-items` (with `RUSTC_BOOTSTRAP=1`
//! on the pinned 1.99.1; rustdoc leaves `cfg(test)` out, so "outside tests" is exact), which lists each impl by the
//! type it is for, each function's parameters and each struct's fields as resolved types. Condition 6 is searched with
//! rust-analyzer's call hierarchy: `measure_reach.py` walks the runner's callers to the top and lists every function
//! taking `game` that is not among them; the list is empty. Each hand-back prints both commands and their output. The
//! compiler holds 2 and 5 once they are true: `Game::tables` is `&dyn Data`, and `World` has no field to install a
//! machine in. Conditions 1, 3, 4 and 6 become one line each in the port brief and the area brief.

pub mod abilities;
pub mod approach;
pub mod carrier;
pub mod carry_out;
pub mod cast;
pub mod chanters;
pub mod combat;
pub mod commands;
pub mod crafting;
pub mod creature_throttle;
pub mod creature_update;
pub mod effects;
pub mod end_shared;
pub mod items;
pub mod move_marker;
pub mod party;
pub mod performing;
pub mod store;
pub mod swing;
pub mod sync;
pub mod traps;

use crate::scripting::events::Scripts;
use crate::world::World;
use crate::world::game::Data;

/// The game's diagnostics noted since the host last took them ([`Game::note`]). A `Game` lives for one call into the
/// game, so its notes are kept for the process until the host writes them to its log.
static NOTES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The diagnostics noted since the last call, in order, for the host's log.
pub fn take_notes() -> Vec<String> {
    std::mem::take(&mut *NOTES.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

/// What the exe's globals hold, for one call into the game: the world, the tables, the scripts, and what the scripts
/// printed (the module's head says why each is here). The runner makes one ([`crate::scripting::delivery`]).
///
/// The tables and the scripts are options while the areas' rules still take them so: each area's turn of the family
/// makes its rules read them as the game has them, and the last turn makes them plain (the module's conditions 2 and 5).
pub struct Game<'g> {
    /// The module, its areas and objects, the clock, the walk grids (`g_clientExoApp` 0x00C327EC's).
    pub world: &'g mut World,
    /// The game's data tables and the talk table (`g_rules` 0x00C1D090, `g_tlkTable` 0x00C1D08C).
    pub tables: Option<&'g dyn Data>,
    /// Where a script is found by its name (`g_pVirtualMachine` 0x00C1D080's loader).
    pub scripts: Option<&'g mut dyn Scripts>,
    /// What the scripts printed in this call, in order, for the host's log (PrintString 0x0064E0F0 writes nothing in the
    /// exe; the lines are Paragon's trace).
    printed: Vec<String>,
}

impl<'g> Game<'g> {
    /// A game over `world` with the tables and scripts given, nothing printed yet: the runner's alone
    /// ([`crate::scripting::delivery::functions`], [`crate::scripting::delivery::nested`]).
    pub(crate) fn new(
        world: &'g mut World,
        tables: Option<&'g dyn Data>,
        scripts: Option<&'g mut dyn Scripts>,
    ) -> Self {
        Self {
            world,
            tables,
            scripts,
            printed: Vec::new(),
        }
    }

    /// The game's tables, as a rule reads them: the installed ones, or [`NoTables`] where none were installed (no rule
    /// of the exe has a branch for "no tables"; the module's head says why). The answer outlives the borrow of the game,
    /// so a rule reads the tables while it changes the world.
    pub fn tables(&self) -> &'g dyn Data {
        self.tables.unwrap_or(&NoTables)
    }

    /// A line printed, after those printed before it.
    pub fn print(&mut self, line: String) {
        self.printed.push(line);
    }

    /// What has been printed, in order.
    pub fn printed(&self) -> &[String] {
        &self.printed
    }

    /// What has been printed, taken: the log is empty after.
    pub fn take_printed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.printed)
    }

    /// A line for the developer that no script printed (a run that failed, an event dropped past its depth, a refusal's
    /// reason): the game's diagnostic, kept for the host's log apart from the print log ([`take_notes`]).
    pub fn note(&mut self, line: String) {
        NOTES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(line);
    }

    /// A line for the developer that no script printed (a run that failed, an event dropped past its depth, a refusal's
    /// reason): the game's diagnostic, kept for the host's log apart from the print log ([`take_notes`]).
    pub fn note(&mut self, line: String) {
        NOTES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(line);
    }

    /// Lines printed elsewhere (a nested run's, a dispatch's), after those printed here: the runner's alone.
    pub(crate) fn append_printed(&mut self, mut lines: Vec<String>) {
        self.printed.append(&mut lines);
    }
}

/// The tables of a game with none installed: every cell absent, every other answer the trait's own. What a caller that
/// holds no install (a test's world) reads through [`Game::tables`].
pub struct NoTables;

impl Data for NoTables {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}
