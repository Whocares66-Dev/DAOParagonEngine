//! Load and cache installed scripts, and run the game's synchronous script events.

use super::{ScriptTrace, install_data::InstallData, rules, trace_ran};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::scripting::delivery::InstalledScriptHost;
use paragon_core::world::World;
use paragon_core::world::resources::ScriptDelivery;
use paragon_core::world::state::timer::WorldClock;
use paragon_data::save::campaign::load_script;
use std::sync::Arc;

/// The scripts read so far, by name, shared by the event dispatcher, the conversations and the machine installed in the
/// script world ([`InstallHost`]). Locked for one load at a time, never across a script's run: a run may raise an event
/// at once, whose handler loads in turn.
#[derive(Resource, Default, Clone)]
pub struct ScriptCache(pub(super) Arc<CachedScripts>);

type CachedScripts = std::sync::Mutex<HashMap<String, Option<Arc<paragon_core::scripting::machine::Script>>>>;

impl ScriptCache {
    /// Clears all cached script lookups (both decoded bytecode and cached misses) so later lookups re-read
    /// from the asset index after override reloads or index replacement.
    pub fn clear(&self) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    }

    #[cfg(test)]
    pub(crate) fn insert_for_test(&self, name: &str, script: paragon_core::scripting::machine::Script) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(name.to_ascii_lowercase(), Some(Arc::new(script)));
    }

    /// Runs `call` with a [`paragon_core::scripting::events::Scripts`] loader backed by `install` and this cache.
    pub(crate) fn with_scripts<R>(
        &self,
        install: &paragon_assets::Index,
        call: impl FnOnce(&mut dyn paragon_core::scripting::events::Scripts) -> R,
    ) -> R {
        let mut scripts = InstallScripts {
            install,
            cache: &self.0,
        };
        call(&mut scripts)
    }
}

#[cfg(test)]
impl ScriptCache {
    /// A cache holding `script` under its name, as a read from the install leaves one: for a test that gives a creature
    /// a script the install does not have.
    pub(crate) fn holding(script: paragon_core::scripting::machine::Script) -> Self {
        let cache = Self::default();
        cache
            .0
            .lock()
            .unwrap()
            .insert(script.name.to_ascii_lowercase(), Some(Arc::new(script)));
        cache
    }
}

/// The install's scripts and tables as the script world's own machine (`paragon_core::scripting::delivery::ScriptHost`,
/// the exe's one `CVirtualMachine`): what core runs an event with when it is raised at once inside a call that was
/// handed no scripts (`World::deliver_now`, `AIMaster::DeliverNow` 0x0064AD80).
pub(crate) struct InstallHost {
    pub(super) install: Arc<paragon_assets::Index>,
    pub(super) talks: Option<crate::conversation::dialogue::talks::Talks>,
    pub(super) cache: ScriptCache,
}

impl paragon_core::scripting::delivery::ScriptHost for InstallHost {
    fn with(
        &self,
        run: &mut dyn FnMut(&mut dyn paragon_core::scripting::events::Scripts, &dyn paragon_core::world::game::Data),
    ) {
        let mut scripts = InstallScripts {
            install: &self.install,
            cache: &self.cache.0,
        };
        let data = InstallData::new(&self.install, self.talks.as_ref());
        run(&mut scripts, &data);
    }
}

/// Installs the script world's machine where it has none, and again once the talk tables exist: before any system of
/// the frame calls into core.
pub(super) fn ensure_script_host(
    install: Option<Res<crate::world::level::Install>>,
    cache: Option<Res<ScriptCache>>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    delivery: Option<ResMut<ScriptDelivery>>,
    mut with_talks: Local<bool>,
) {
    let (Some(install), Some(cache), Some(mut delivery)) = (install, cache, delivery) else {
        return;
    };
    let install_changed = delivery.host.is_some() && install.is_changed();
    if delivery.host.is_some() && *with_talks == talks.is_some() && !install_changed {
        return;
    }
    if install_changed {
        cache.clear();
    }
    *with_talks = talks.is_some();
    let host = super::InstallHost {
        install: install.0.clone(),
        talks: talks.as_deref().cloned(),
        cache: (*cache).clone(),
    };
    delivery.host = Some(InstalledScriptHost(Arc::new(host)));
}

/// Immediately refreshes [`ScriptDelivery::host`] from the current [`Install`], [`ScriptCache`], and [`Talks`]
/// resources (e.g. synchronously after a campaign switch before module start scripts run).
pub(crate) fn refresh_script_host_now(world: &mut bevy::prelude::World) {
    let Some(install) = world
        .get_resource::<crate::world::level::Install>()
        .map(|i| i.0.clone())
    else {
        return;
    };
    let Some(cache) = world.get_resource::<ScriptCache>().cloned() else {
        return;
    };
    let talks = world
        .get_resource::<crate::conversation::dialogue::talks::Talks>()
        .cloned();
    if let Some(mut delivery) = world.get_resource_mut::<ScriptDelivery>() {
        delivery.host = Some(InstalledScriptHost(Arc::new(InstallHost { install, talks, cache })));
    }
}

/// Runs a script at once for `caller` (`OBJECT_SELF`), as the engine's RunScript does for a conversation's condition or
/// action (0x00A31E70; through the core's rules: `Conversation::RunAction`'s call at 0x007EEE37 and
/// `RunLineConditionScript`'s at 0x007F04FA): the int it returns, if it returns one.
///
/// OBJECT_SELF counts as valid here where `caller` is an id ([`run_script_in`] takes the flag itself): so the console's
/// run has it (`objectId != -1`, `Command_RunScript` 0x006D8130), and a cutscene's end script, run with -1 and 0
/// (0x006925DC), is one with no valid self. The conversation's two calls pass 1 whatever the owner, which differs for
/// a conversation of no owner alone; its caller is to say so through [`run_script_in`].
pub(crate) fn run_now_in(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    name: &str,
    caller: u32,
) -> Result<Option<i32>, String> {
    let self_valid = caller != paragon_core::scripting::value::OBJECT_INVALID;
    run_script_in(world, install, cache, talks, name, caller, self_valid)
}

/// [`run_now_in`] with RunScript's third argument given: whether OBJECT_SELF counts as valid in the run (`selfValid`,
/// stored apart from the id at 0x00A31E70's `selfValid[nestingLevel] = valid`), which the commands that need a self
/// test and not the id. The script is found without case and runs under `name` as it was given: `LoadScript`
/// (0x00A2DC10) keeps the caller's string as the running script's name, which GetCurrentScriptName (0x00654D40) and
/// GetCurrentScriptResource (0x00654D70) answer.
pub(crate) fn run_script_in(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    name: &str,
    caller: u32,
    self_valid: bool,
) -> Result<Option<i32>, String> {
    use paragon_core::scripting::events::Scripts as _;
    // `RunScript` (0x00A31E70) hands the name to `LoadScript` as it is (the call at 0x00A31EE7, which adds ".ncs"
    // itself), so a name given with its extension finds no script and the run answers 0.
    let mut scripts = InstallScripts {
        install,
        cache: &cache.0,
    };
    let script = scripts.load(name).ok_or_else(|| format!("no script {name}"))?;
    let data = InstallData::new(install, talks);
    let mut functions = paragon_core::scripting::delivery::functions(world);
    functions.game.scripts = Some(&mut scripts);
    functions.game.tables = &data;
    let mut machine = paragon_core::scripting::machine::Machine::default();
    machine.caller = caller;
    machine.set_self_valid(self_valid);
    let result = machine.run_as(&script, name, &mut functions);
    for line in functions.game.take_printed() {
        debug!("script: {line}");
    }
    result.map_err(|e| e.to_string())?;
    // A run that left more than a returned value counts as not run (0x00A32075, `RunScript` answers 0).
    if !machine.left_balanced() {
        return Err(format!(
            "script {name} left {} cells on the stack",
            machine.stack().len()
        ));
    }
    Ok(machine.return_integer()) // GetReturnInteger 0x00A2D1B0
}

/// Runs an object's script on an event at once (not queued), as the engine does for the character
/// creation screen's events (CScriptEvent run on the module, DAOLib dev/CHARGEN.md): the log the
/// scripts wrote. Events they queue in turn are left for the dispatcher.
pub fn event_now(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    target: u32,
    event: paragon_core::scripting::events::EventData,
) -> Result<Vec<String>, String> {
    // `RunEventScript` 0x00698960 (DeliverNow, 0x0064AD80).
    event_now_with(world, install, cache, talks, target, event, None)
}

/// Deliver through the same handler as queued events. A module runs its campaign script and then
/// each add-in's script (`CCModule::RunEventScripts` 0x005FEB00), leaving an unset event target intact.
/// Only an ordinary object's handler considers the script override.
pub fn event_now_with(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    target: u32,
    event: paragon_core::scripting::events::EventData,
    own: Option<&str>,
) -> Result<Vec<String>, String> {
    use paragon_core::scripting::events::{Dispatched, Queued, deliver};
    let mut scripts = InstallScripts {
        install,
        cache: &cache.0,
    };
    let data = InstallData::new(install, talks);
    let mut done = Dispatched::default();
    let queued = Queued {
        at: world.world_ms(),
        event,
        script: own.map(str::to_owned),
    };
    deliver(world, &mut scripts, &data, &mut done, target, queued);
    // The host waits on the receiver's result (notably before joining the hero at CHARGEN_END).
    // A failed add-in must not cancel that step after the campaign's script has succeeded.
    let mut runs = done.ran.into_iter();
    let Some((_, _, _, result)) = runs.next() else {
        return Err(done
            .log
            .pop()
            .unwrap_or_else(|| format!("object {target} has no script")));
    };
    result.map_err(|e| e.to_string())?;
    for (name, _, kind, result) in runs {
        if let Err(error) = result {
            warn!("script {name}: event {kind}: {error}");
        }
    }
    Ok(done.log)
}

/// The script functions over the world with the install's scripts and data, for one call; what the scripts print,
/// logged. The seam's `with_game` and `with_scripts` (scripting/rules.rs) call it, and a save's load, which runs the
/// scripts before the app holds the world. It is the one way the player's orders reach the core (`Orders::Attack`,
/// `Talk`, `UseObject`, `OrderReceived`, the move click): their events run at once on the scripts, as
/// `CCObject::RunEventScript` (0x00698960) runs them, and commands.gda's add behaviours are read.
pub(crate) fn with_world_functions<T>(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    call: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>) -> T,
) -> T {
    let mut scripts = InstallScripts {
        install,
        cache: &cache.0,
    };
    let data = InstallData::new(install, talks);
    let mut functions = paragon_core::scripting::delivery::functions(world);
    functions.game.scripts = Some(&mut scripts);
    functions.game.tables = &data;
    let answer = call(&mut functions);
    for line in functions.game.take_printed() {
        debug!("script: {line}");
    }
    answer
}

/// Where the dispatcher finds scripts: the install's `.ncs`, decoded by core (DAOLib #166) and
/// taken by the machine, each once; one that does not read or decode is named in the log once.
pub(super) struct InstallScripts<'a> {
    pub(super) install: &'a paragon_assets::Index,
    pub(super) cache: &'a CachedScripts,
}

impl InstallScripts<'_> {
    /// `load`, a failure reported at `level` (a list script's absence is expected: `load_list_script`).
    fn load_reporting(&self, name: &str, quiet: bool) -> Option<Arc<paragon_core::scripting::machine::Script>> {
        let mut cache = self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(found) = cache.get(name) {
            return found.clone();
        }
        let key = name.to_ascii_lowercase();
        if let Some(found) = cache.get(&key) {
            return found.clone();
        }
        let made = load_script(self.install, &key);
        if let Err(e) = &made {
            if quiet {
                debug!("script {key}: {e}");
            } else {
                warn!("script {key}: {e}");
            }
        }
        let made = made.ok().map(Arc::new);
        cache.insert(key, made.clone());
        made
    }
}

impl paragon_core::scripting::events::Scripts for InstallScripts<'_> {
    fn load(&mut self, name: &str) -> Option<Arc<paragon_core::scripting::machine::Script>> {
        self.load_reporting(name, false)
    }

    fn load_list_script(&mut self, name: &str) -> Option<Arc<paragon_core::scripting::machine::Script>> {
        self.load_reporting(name, true)
    }
}

/// The party leaves its area: the controlled creature's EXIT to the area it is in, delivered at once, before the area
/// is written (`paragon_core::scripting::events::controlled_exits_area`: 0x0068B050, reached from the area-list swap's
/// first step and from a transition within the list's arrival alike). Exclusive: the event runs on the whole world.
pub(crate) fn exit_area(world: &mut bevy::ecs::world::World) {
    let Some(done) = rules::with_scripts(world, |rules, install, cache, talks| {
        let mut scripts = InstallScripts {
            install,
            cache: &cache.0,
        };
        let data = InstallData::new(install, talks);
        paragon_core::scripting::events::controlled_exits_area(rules, &mut scripts, &data)
    }) else {
        return;
    };
    for line in done.log {
        debug!("script: {line}");
    }
    let now = world.resource::<WorldClock>().now;
    let mut trace = world.get_resource_mut::<ScriptTrace>();
    trace_ran(trace.as_deref_mut(), now, done.ran);
}

#[test]
fn immediate_ui_event_reaches_campaign_then_add_ins_with_no_target() {
    use paragon_core::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_TARGET, OBJECT_TO_STRING, PRINT_STRING,
    };
    use paragon_core::scripting::machine::{Op, Script};
    use paragon_core::scripting::value::Value;

    let install = paragon_assets::Index::build(&std::env::temp_dir().join("ui_event_scripts"), None, None).unwrap();
    let mut world = World::default();
    let module = world.module();
    world.script_state_mut(module).unwrap().script = "base".into();
    world.module_lists_mut().add_in_scripts = vec!["addon".into()];
    let cache = ScriptCache::default();
    let action = |command, args| Op::Action { command, args };
    for name in ["base", "addon"] {
        let script = Script::assemble(
            name,
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::String(name.into())),
                action(PRINT_STRING, 2),
                Op::Const(Value::Int(0)),
                action(GET_CURRENT_EVENT, 0),
                action(GET_EVENT_TARGET, 1),
                action(OBJECT_TO_STRING, 1),
                action(PRINT_STRING, 2),
                Op::Retn,
            ],
        );
        cache.0.lock().unwrap().insert(name.into(), Some(Arc::new(script)));
    }
    let event =
        paragon_core::gui::adjacent_character::gui_character_record_on_show(&world, Some(world.hero())).unwrap();
    let lines = event_now(&mut world, &install, &cache, None, module, event).unwrap();
    assert_eq!(lines, ["base", "-1", "addon", "-1"]);
}

/// `RunScript` (0x00A31E70) finds its script without case and runs it under the name it was handed (`LoadScript`
/// 0x00A2DC10), and its third argument, not the id, is whether OBJECT_SELF counts as valid: a conversation's script
/// has a self with no owner (1 at 0x007EEE37), a cutscene's end script has none (0 at 0x006925DC).
#[test]
fn a_run_keeps_the_name_it_was_given_and_takes_self_validity_apart_from_the_id() {
    use paragon_core::scripting::commands::names::GET_PC_SPEAKER;
    use paragon_core::scripting::machine::{Op, Pair, Script};
    use paragon_core::scripting::value::{OBJECT_INVALID, Value};

    let install = paragon_assets::Index::build(&std::env::temp_dir().join("run_now_names"), None, None).unwrap();
    let mut world = World::default();
    let hero = world.hero();
    let cache = ScriptCache::default();
    let action = |command, args| Op::Action { command, args };
    let scripts = [
        // Fails, so that the run's error names the script as it ran.
        Script::assemble(
            "fails_named",
            vec![
                Op::Const(Value::Int(1)),
                Op::Const(Value::Int(0)),
                Op::Div(Pair::IntInt),
                Op::Retn,
            ],
        ),
        // Whether GetPCSpeaker (0x00661870) answers a creature, which it does in a run with a valid self alone.
        Script::assemble(
            "asks_self",
            vec![
                Op::Const(Value::Object(OBJECT_INVALID)),
                action(GET_PC_SPEAKER, 0),
                Op::NotEqual(Pair::ObjectObject),
                Op::Retn,
            ],
        ),
    ];
    for script in scripts {
        cache
            .0
            .lock()
            .unwrap()
            .insert(script.name.clone(), Some(Arc::new(script)));
    }

    let named = |world: &mut World, name| run_now_in(world, &install, &cache, None, name, hero);
    for name in ["Fails_Named", "fails_named", "FAILS_NAMED"] {
        let failed = named(&mut world, name).unwrap_err();
        assert!(failed.starts_with(&format!("{name} at ")), "{failed}");
    }

    let with_self =
        |world: &mut World, caller, valid| run_script_in(world, &install, &cache, None, "asks_self", caller, valid);
    let no_owner_valid = with_self(&mut world, OBJECT_INVALID, true);
    assert_eq!(no_owner_valid, Ok(Some(1)), "no owner, a valid self");
    let end_script = with_self(&mut world, OBJECT_INVALID, false);
    assert_eq!(end_script, Ok(Some(0)), "an end script");
    assert_eq!(with_self(&mut world, hero, false), Ok(Some(0)), "an id is not validity");
    let no_caller = run_now_in(&mut world, &install, &cache, None, "asks_self", OBJECT_INVALID);
    assert_eq!(no_caller, Ok(Some(0)), "run_now_in with no caller has no self");
    assert_eq!(named(&mut world, "asks_self"), Ok(Some(1)), "and with one has it");
}
