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
pub(crate) fn run_now_in(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    name: &str,
    caller: u32,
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
    let result = machine.run(&script, &mut functions);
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

/// [`event_now`] for an event with its own script (the wstring at the event's +0x2C, which the engine runs in place of
/// the object's own where the event has one: `RunEventScript` 0x00698960, DAOLib dev/script_commands/events.md; no row
/// of engineevents.gda names a script for the numbers the scripts' own events have). Over a bare world, as the aim's
/// target event is run through the seam (scripting/rules.rs).
pub fn event_now_with(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    target: u32,
    event: paragon_core::scripting::events::EventData,
    own: Option<&str>,
) -> Result<Vec<String>, String> {
    use paragon_core::scripting::events::Scripts as _;
    let name = own
        .filter(|s| !s.is_empty())
        .or_else(|| world.script_state(target).map(|o| o.script.as_str()))
        .unwrap_or_default();
    if name.is_empty() {
        return Err(format!("object {target} has no script"));
    }
    let mut scripts = InstallScripts {
        install,
        cache: &cache.0,
    };
    let script = scripts.load(name).ok_or_else(|| format!("no script {name}"))?;
    let data = InstallData::new(install, talks);
    let mut functions = paragon_core::scripting::delivery::functions(world);
    functions.game.scripts = Some(&mut scripts);
    functions.game.tables = &data;
    let result = paragon_core::scripting::events::run_event(&mut functions, &script, target, event);
    let log = functions.game.take_printed();
    result.map_err(|e| e.to_string())?;
    Ok(log)
}

/// The player's order to use an ability queued as `QueuePlayerCommand` does (0x0073D060), with QueueCommand's modal
/// check run at once inside it (0x0073CEF3): a mode of the ability's condition group is switched off, its DEACTIVATE
/// event delivered, before this returns. What the scripts print is logged. The remote control's orders are its only
/// caller.
#[cfg(feature = "remote")]
pub(crate) fn queue_player_order(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    object: u32,
    command: paragon_core::game::commands::CommandData,
) -> bool {
    let mut scripts = InstallScripts {
        install,
        cache: &cache.0,
    };
    let data = InstallData::new(install, talks);
    let (queued, log) =
        paragon_core::game::combat::modal::queue_player_command_now(world, &mut scripts, &data, object, command);
    for line in log {
        debug!("script: {line}");
    }
    queued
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
    if let Some(mut trace) = world.get_resource_mut::<ScriptTrace>() {
        trace_ran(&mut trace, now, done.ran);
    }
}
