//! The game's behaviour, Paragon's side (dev/plan.md, workstreams 4 to 6): the script world
//! (`paragon-script`'s `World`) kept as a resource beside the entities, its events dispatched each
//! frame, and each creature's current command carried out on its entity: an animation played
//! from its clips for its length and loops, a wait waited. A command Paragon cannot carry out yet
//! ends at once as failed (`COMMAND_FAILED`), so a queue never stalls on it.
//!
//! The scripts are the install's, decoded by core (DAOLib #166); while the script functions they
//! call are being filled in (#11), the ambient stand-in (`ambient.rs`) gives the commands the
//! ambient system would.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_script::{
    ATTACK, CommandData, JUMP_TO_LOCATION, JUMP_TO_OBJECT, MOVE_AWAY_FROM_OBJECT, MOVE_TO_LOCATION, MOVE_TO_OBJECT,
    MOVE_TO_POINTS, PLAY_ANIMATION, SHEATHING, START_CONVERSATION, SUCCESSFUL, SWITCH_WEAPON_SETS, TURN, WAIT, World,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// script.ldf's `COMMAND_FAILED`.
const FAILED: i32 = -1;

/// The world as the scripts see it.
#[derive(Resource, Default)]
pub struct ScriptWorld(pub World);

/// The script world of a new game: its module takes the campaign's script and variables (the
/// single player campaign's `modules/single player/singleplayer.cif`, core's campaign::CampaignOf,
/// DAOLib #168): sp_module, which MODULE_LOAD and MODULE_START go to.
pub fn world_of_campaign(game: &std::path::Path, install: &daolib_sys::Index) -> World {
    let mut world = World::default();
    // The hero is the engine's player creature, default_player.utc's (its event script
    // player_core and its variables), which character creation then changes in place.
    let hero = world.hero();
    if let (Some(h), Some(t)) = (
        world.get_mut(hero),
        crate::area::template_script(install, "default_player.utc"),
    ) {
        h.script = t.script;
        h.locals = t.locals;
    }
    let file = game.join("modules").join("single player").join("singleplayer.cif");
    let campaign = std::fs::read(&file)
        .map_err(|e| e.to_string())
        .and_then(|b| daolib_sys::Campaign::parse(&b).map_err(|e| e.to_string()));
    match campaign {
        Ok(campaign) => {
            let module = world.module();
            if let Some(m) = world.get_mut(module) {
                m.script = campaign.script.clone();
                for (name, kind, value) in campaign.variables {
                    use daolib_sys::CampaignValue as V;
                    match (kind, value) {
                        (1, V::Int(i)) => _ = m.locals.ints.insert(name, i),
                        (1, _) => _ = m.locals.ints.insert(name, 0),
                        (2, V::Float(f)) => _ = m.locals.floats.insert(name, f),
                        (2, _) => _ = m.locals.floats.insert(name, 0.0),
                        (3 | 12, V::Text(t)) => _ = m.locals.strings.insert(name, t),
                        (3 | 12, _) => _ = m.locals.strings.insert(name, String::new()),
                        _ => {}
                    }
                }
            }
            info!(
                "campaign: module script {}, starts in {}",
                campaign.script, campaign.entry_area
            );
        }
        Err(e) => warn!("{}: {e}", file.display()),
    }
    world
}

/// What the scripts did lately, numbered from 1: events delivered and commands begun and ended,
/// the last thousand kept (for the remote control's `paragon/trace`).
#[derive(Resource, Default)]
pub struct ScriptTrace {
    lines: std::collections::VecDeque<(u64, String)>,
    next: u64,
}

// Read by the remote control alone (remote.rs).
#[cfg_attr(not(feature = "remote"), allow(dead_code))]
impl ScriptTrace {
    pub fn push(&mut self, line: String) {
        self.next += 1;
        self.lines.push_back((self.next, line));
        if self.lines.len() > 1000 {
            self.lines.pop_front();
        }
    }

    /// The lines after the `after`th.
    pub fn since(&self, after: u64) -> impl Iterator<Item = (u64, &str)> {
        self.lines
            .iter()
            .filter(move |(n, _)| *n > after)
            .map(|(n, l)| (*n, l.as_str()))
    }

    pub fn last(&self) -> u64 {
        self.next
    }
}

/// The scripts read so far, by name, shared by the event dispatcher and the conversations.
#[derive(Resource, Default)]
pub struct ScriptCache(HashMap<String, Option<Arc<paragon_script::Script>>>);

/// Runs a script at once for `caller` (`OBJECT_SELF`), as the engine's RunScript does for a
/// conversation's condition or action (0x00A31E70): the int it returns, if it returns one.
pub fn run_now(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::dialogue::Talks>,
    name: &str,
    caller: u32,
) -> Result<Option<i32>, String> {
    use paragon_script::Scripts as _;
    let stem = name.strip_suffix(".ncs").unwrap_or(name);
    let mut scripts = InstallScripts {
        install,
        cache: &mut cache.0,
    };
    let script = scripts.load(stem).ok_or_else(|| format!("no script {stem}"))?;
    let data = InstallData::new(install, talks);
    let mut functions = paragon_script::Functions::new(&mut world.0);
    functions.scripts = Some(&mut scripts);
    functions.data = Some(&data);
    let mut machine = paragon_script::Machine::default();
    machine.caller = caller;
    let result = machine.run(&script, &mut functions);
    for line in functions.log.drain(..) {
        info!("script: {line}");
    }
    result.map_err(|e| e.to_string())?;
    Ok(machine.stack().first().and_then(paragon_script::Value::int))
}

/// Runs an object's script on an event at once (not queued), as the engine does for the character
/// creation screen's events (CScriptEvent run on the module, DAOLib dev/CHARGEN.md): the log the
/// scripts wrote. Events they queue in turn are left for the dispatcher.
pub fn event_now(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::dialogue::Talks>,
    target: u32,
    event: paragon_script::EventData,
) -> Result<Vec<String>, String> {
    use paragon_script::Scripts as _;
    let name = world.0.get(target).map(|o| o.script.clone()).unwrap_or_default();
    if name.is_empty() {
        return Err(format!("object {target} has no script"));
    }
    let mut scripts = InstallScripts {
        install,
        cache: &mut cache.0,
    };
    let script = scripts.load(&name).ok_or_else(|| format!("no script {name}"))?;
    let data = InstallData::new(install, talks);
    let mut functions = paragon_script::Functions::new(&mut world.0);
    functions.scripts = Some(&mut scripts);
    functions.data = Some(&data);
    let result = paragon_script::run_event(&mut functions, &script, target, event);
    let log = std::mem::take(&mut functions.log);
    result.map_err(|e| e.to_string())?;
    Ok(log)
}

/// A character made as the character creation screen makes one (DAOLib dev/CHARGEN.md, lib-agent-2's
/// reading of GUICharGen): each choice an event run at once on the module, the module its creator
/// and the hero object 0, in the screen's order: start, gender, race, class, background, voice,
/// attributes, abilities, name, end. sys_chargen (through sp_module and module_core) applies each
/// to the hero; its end sends the module MODULE_CHARGEN_DONE, whose Campaign_ChargenDone asks for the
/// origin's area (World.area_transition) once the dispatcher delivers it.
pub struct Chargen {
    pub gender: i32,
    /// RACE_*: 1 dwarf, 2 elf, 3 human.
    pub race: i32,
    /// CLASS_*: 1 warrior, 2 wizard, 3 rogue.
    pub class: i32,
    /// BACKGROUND_*: 1 Dalish, 2 commoner, 3 city, 4 magi, 5 noble.
    pub background: i32,
    /// A playersoundsets resource; empty for none chosen.
    pub sound_set: String,
    /// Points spent per attribute (PROPERTY_*: 1 Str, 2 Dex, 3 Will, 4 Mag, 5 Int, 6 Con).
    pub attributes: Vec<(i32, i32)>,
    /// Abilities taken (talents, spells, skills).
    pub abilities: Vec<i32>,
    pub name: String,
}

pub fn make_character(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::dialogue::Talks>,
    c: &Chargen,
) -> Result<Vec<String>, String> {
    let module = world.0.module();
    let hero = world.0.hero();
    let event = |kind: i32, ints: Vec<i32>, strings: Vec<String>| {
        let mut e = paragon_script::EventData::new(kind);
        e.creator = module;
        e.target = module;
        e.objects = vec![hero];
        e.ints = ints;
        e.strings = strings;
        e
    };
    let mut steps = vec![
        event(44, vec![0], vec![]),
        event(54, vec![c.gender], vec![]),
        event(46, vec![c.race, 1], vec![]),
        event(47, vec![c.class, 1], vec![]),
        event(55, vec![c.background, 1], vec![]),
    ];
    if !c.sound_set.is_empty() {
        steps.push(event(48, vec![], vec![c.sound_set.clone()]));
    }
    steps.extend(c.attributes.iter().map(|(a, p)| event(50, vec![*a, *p], vec![])));
    steps.extend(c.abilities.iter().map(|a| event(51, vec![*a, 1], vec![])));
    let name = if c.name.is_empty() {
        "Hero".to_owned()
    } else {
        c.name.clone()
    };
    steps.push(event(49, vec![], vec![name]));
    // CHARGEN_END: create mode, a normal start (1).
    steps.push(event(59, vec![0, 1], vec![]));
    let mut log = Vec::new();
    for step in steps {
        let kind = step.kind;
        log.extend(event_now(world, install, cache, talks, module, step).map_err(|e| format!("event {kind}: {e}"))?);
    }
    Ok(log)
}

/// A plot's flag as the engine reads it for a conversation's condition (0x007F0D30, the plot's
/// script always called): a stored flag as kept, a defined one (128 and up) the plot script's
/// answer, the script run as the hero with `owner` as the event's object 0 (paragon-script's
/// plots.rs, after DAOLib dev/PLOTS.md).
pub fn plot_flag(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::dialogue::Talks>,
    plot: &str,
    flag: i32,
    owner: u32,
) -> bool {
    with_functions(world, install, cache, talks, |f| f.plot_flag(plot, flag, owner, true))
}

/// A plot's flag set as the engine sets it for a conversation's action (0x007F0560): the plot's
/// script told first, then a stored flag kept.
#[allow(clippy::too_many_arguments)]
pub fn set_plot_flag(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::dialogue::Talks>,
    plot: &str,
    flag: i32,
    value: bool,
    owner: u32,
) {
    with_functions(world, install, cache, talks, |f| {
        f.set_plot_flag(plot, flag, value, owner, true)
    });
}

/// The script functions over the world with the install's scripts and data, for one call; what
/// the scripts print, logged.
fn with_functions<T>(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::dialogue::Talks>,
    call: impl FnOnce(&mut paragon_script::Functions<'_>) -> T,
) -> T {
    let mut scripts = InstallScripts {
        install,
        cache: &mut cache.0,
    };
    let data = InstallData::new(install, talks);
    let mut functions = paragon_script::Functions::new(&mut world.0);
    functions.scripts = Some(&mut scripts);
    functions.data = Some(&data);
    let answer = call(&mut functions);
    for line in functions.log.drain(..) {
        info!("script: {line}");
    }
    answer
}

/// The object an entity is in the script world.
#[derive(Component, Clone, Copy)]
pub struct ScriptObject(pub u32);

/// A creature's animations for its commands: its pause, and each animation it has a clip for
/// by its row of the animation tables (graph node, seconds); and when what it is doing ends.
#[derive(Component)]
pub struct Performer {
    pub pause: AnimationNodeIndex,
    pub clips: HashMap<i32, (AnimationNodeIndex, f32)>,
    /// Its walk cycle and the rate it plays at (its walking speed over the cycle's).
    pub walk: Option<(AnimationNodeIndex, f32)>,
    until: Option<f32>,
    /// Whether what it is doing is a move along its walker's path, done when the path is.
    moving: bool,
    /// Its attack command under way (S5, `Attacking::carry_out`).
    attack: Option<AttackState>,
}

impl Performer {
    pub fn new(pause: AnimationNodeIndex, clips: HashMap<i32, (AnimationNodeIndex, f32)>) -> Self {
        Self {
            pause,
            clips,
            walk: None,
            until: None,
            moving: false,
            attack: None,
        }
    }
}

/// The blend from one animation into the next (not read from the engine).
const BLEND: Duration = Duration::from_millis(250);

pub struct ScriptPlugin;

impl Plugin for ScriptPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ScriptWorld>()
            .init_resource::<ScriptCache>()
            .init_resource::<ScriptTrace>()
            .add_systems(
                Update,
                (ambient_continue, run_scripts, carry_out, places_to_world).chain(),
            )
            .add_systems(Update, (test_move, new_game, show_active));
    }
}

/// Where the dispatcher finds scripts: the install's `.ncs`, decoded by core (DAOLib #166) and
/// taken by the machine, each once; one that does not read or decode is named in the log once.
struct InstallScripts<'a> {
    install: &'a daolib_sys::Index,
    cache: &'a mut HashMap<String, Option<Arc<paragon_script::Script>>>,
}

impl paragon_script::Scripts for InstallScripts<'_> {
    fn load(&mut self, name: &str) -> Option<Arc<paragon_script::Script>> {
        let key = name.to_ascii_lowercase();
        if let Some(found) = self.cache.get(&key) {
            return found.clone();
        }
        let made = load_script(self.install, &key);
        if let Err(e) = &made {
            warn!("script {key}: {e}");
        }
        let made = made.ok().map(Arc::new);
        self.cache.insert(key, made.clone());
        made
    }
}

/// A script from the install: its instructions decoded and each taken as the machine's.
fn load_script(install: &daolib_sys::Index, name: &str) -> Result<paragon_script::Script, String> {
    let ncs = install
        .read(&format!("{name}.ncs"))
        .and_then(|b| daolib_sys::Ncs::parse(&b))
        .map_err(|e| e.to_string())?;
    if !ncs.whole {
        return Err(format!("decoded only to {}", ncs.stopped));
    }
    let code = ncs
        .code
        .iter()
        .map(|i| {
            let fields = paragon_script::Fields {
                opcode: i.opcode,
                kind: i.kind,
                value: i.value,
                second: i.second,
                third: i.third,
                real: i.real,
                text: &i.text,
            };
            paragon_script::op_of(&fields)
                .map(|op| paragon_script::Instruction { offset: i.offset, op })
                .map_err(|e| format!("at 0x{:x}: {e}", i.offset))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(paragon_script::Script::new(name, code))
}

/// The data tables as `GetM2DA*` read them: core's merged tables by their m2da_base number (a
/// group's file named, the table -1, is not read yet); and the talk tables.
struct InstallData<'a> {
    install: &'a daolib_sys::Index,
    talks: Option<&'a crate::dialogue::Talks>,
    /// Each table's row IDs in order, as asked for (`GetM2DARowIdFromRowIndex` walks a table
    /// index by index).
    rows: RefCell<HashMap<i32, Option<Rc<[i32]>>>>,
}

/// script.ldf's `GENDER_FEMALE`.
const GENDER_FEMALE: i32 = 2;

impl<'a> InstallData<'a> {
    fn new(install: &'a daolib_sys::Index, talks: Option<&'a crate::dialogue::Talks>) -> Self {
        Self {
            install,
            talks,
            rows: RefCell::default(),
        }
    }

    fn rows_of(&self, table: i32) -> Option<Rc<[i32]>> {
        self.rows
            .borrow_mut()
            .entry(table)
            .or_insert_with(|| self.install.worksheet_rows(table).ok().map(Rc::from))
            .clone()
    }
}

impl paragon_script::Data for InstallData<'_> {
    fn plot(&self, plot: &str) -> Option<Arc<paragon_script::PlotData>> {
        crate::plots::plot(self.install, plot)
    }

    fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
        self.install
            .worksheet_cell(table, row, column)
            .ok()?
            .number()
            .map(|n| n as i32)
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<f32> {
        self.install
            .worksheet_cell(table, row, column)
            .ok()?
            .number()
            .map(|n| n as f32)
    }

    fn m2da_string(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<String> {
        self.install
            .worksheet_cell(table, row, column)
            .ok()?
            .text()
            .map(str::to_owned)
    }

    fn string(&self, id: i32) -> Option<String> {
        self.talks?.string(u32::try_from(id).ok()?)
    }

    fn string_of_gender(&self, id: i32, gender: i32) -> Option<String> {
        if gender != GENDER_FEMALE {
            return None;
        }
        self.talks?.string_female(u32::try_from(id).ok()?)
    }

    fn m2da_rows(&self, table: i32, _file: &str) -> Option<i32> {
        i32::try_from(self.rows_of(table)?.len()).ok()
    }

    fn m2da_row_id(&self, table: i32, index: i32, _file: &str) -> Option<i32> {
        self.rows_of(table)?.get(usize::try_from(index).ok()?).copied()
    }

    /// The row is the row's ID, as `GetM2DAInt`'s is, whatever script.ldf says ("the 0 based index
    /// of the row"): the command calls the same getter of the table (its slot 10, 0x00654700 as
    /// 0x006544F0), and ai_main_h_2 asks the AI packages' tactics 1 to `GetM2DARows`.
    fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
        self.install
            .worksheet_cell_hashed(table, row, column_hash as u32)
            .ok()?
            .number()
            .map(|n| n as i32)
    }

    fn m2da_columns(&self, table: i32) -> Option<i32> {
        i32::try_from(self.install.worksheet_columns(table).ok()?.len()).ok()
    }
}

/// script events_h's `EVENT_TYPE_AMBIENT_CONTINUE`, and sys_ambient_h's state bits.
const AMBIENT_CONTINUE: i32 = 1026;
const AMBIENT_ENABLED: i32 = 0x01;
const AMBIENT_RUNNING: i32 = 0x40;

/// Each creature's accumulator for the engine's `EVENT_TYPE_AMBIENT_CONTINUE` check, in
/// milliseconds (CCCreature +0xC84).
#[derive(Component, Default)]
pub struct AmbientClock(f32);

/// The engine's `EVENT_TYPE_AMBIENT_CONTINUE`, as lib-agent-2 read it (CCCreature::Update, the
/// event at 0x006BE68E): each creature not a follower adds the frame's milliseconds to its own
/// clock and, past 3000, starts it again and checks: its AMBIENT_SYSTEM_STATE has ENABLED (0x01)
/// and not RUNNING (0x40), and a party member is within 50 m in x and y (0x00630120, the first
/// in the party's order). Then its script runs with the event, creator and target itself, object
/// 0 that member (delivered at once in the engine; queued for now, which this frame's dispatch
/// delivers). The party is the hero, who stands where the camera is until the player is placed.
fn ambient_continue(
    time: Res<Time>,
    mut world: ResMut<ScriptWorld>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut creatures: Query<(&ScriptObject, &mut AmbientClock)>,
    player: Query<(), With<crate::level::Player>>,
) {
    let hero = world.0.hero();
    // With no creature walked, the hero stands where the camera is (Bevy's (x, y, z) is the
    // game's (x, -z, y)); with one, it is that creature (places_to_world).
    if player.is_empty()
        && let Some(camera) = cameras.iter().next()
    {
        let at = camera.translation();
        if let Some(h) = world.0.get_mut(hero) {
            h.position = [at.x, -at.z, at.y];
        }
    }
    let Some(party) = world.0.get(hero).map(|h| h.position) else {
        return;
    };
    let dt = time.delta_secs() * 1000.0;
    for (object, mut clock) in &mut creatures {
        clock.0 += dt;
        if clock.0 <= 3000.0 {
            continue;
        }
        clock.0 = 0.0;
        let Some(o) = world.0.get(object.0) else { continue };
        let state = o.locals.ints.get("AMBIENT_SYSTEM_STATE").copied().unwrap_or(0);
        let near = (o.position[0] - party[0]).powi(2) + (o.position[1] - party[1]).powi(2) < 2500.0;
        if state & AMBIENT_ENABLED == 0 || state & AMBIENT_RUNNING != 0 || !near {
            continue;
        }
        let mut event = paragon_script::EventData::new(AMBIENT_CONTINUE);
        event.target = object.0;
        event.creator = object.0;
        event.objects = vec![hero];
        let at = world.0.now;
        world.0.queue(paragon_script::Queued {
            at,
            event,
            script: None,
        });
    }
}

/// The world's clock to the game's, and every event due delivered.
fn run_scripts(
    time: Res<Time>,
    install: Res<crate::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    mut trace: ResMut<ScriptTrace>,
    talks: Option<Res<crate::dialogue::Talks>>,
) {
    world.0.now = time.elapsed_secs_f64();
    // Perception, each frame while exploring or fighting, over the places places_to_world mirrored
    // last frame: what each creature perceives, APPEAR and DISAPPEAR queued for this dispatch.
    // Line of sight is answered yes: the level's ray test isn't wired; the host can give it later.
    paragon_script::perceive(&mut world.0, &|_, _, _| true);
    let mut scripts = InstallScripts {
        install: &install.0,
        cache: &mut cache.0,
    };
    let data = InstallData::new(&install.0, talks.as_deref());
    let done = paragon_script::dispatch(&mut world.0, &mut scripts, Some(&data));
    for line in done.log {
        info!("script: {line}");
    }
    // The temporary effects whose time is up, each with its REMOVE_EFFECT, and the deaths left to
    // the default (no death animation is played yet): the host's to ask for each frame.
    let mut functions = paragon_script::Functions::new(&mut world.0);
    functions.scripts = Some(&mut scripts);
    functions.data = Some(&data);
    paragon_script::expire_effects(&mut functions);
    for line in functions.log.drain(..) {
        info!("script: {line}");
    }
    for (name, target, kind, result) in done.ran {
        let now = world.0.now;
        match result {
            Ok(()) => trace.push(format!("{now:.2} s: event {kind} to {target}: {name}")),
            Err(e) => {
                trace.push(format!("{now:.2} s: event {kind} to {target}: {name} failed: {e}"));
                warn!("script {name} on event {kind} of {target}: {e}");
            }
        }
    }
}

/// What the scripts made active (SetObjectActive) is drawn, the inactive hidden.
fn show_active(world: Res<ScriptWorld>, mut objects: Query<(&ScriptObject, &mut Visibility)>) {
    if !world.is_changed() {
        return;
    }
    for (object, mut visibility) in &mut objects {
        let Some(o) = world.0.get(object.0) else { continue };
        let wanted = if o.active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
}

/// Each creature's current command carried out: ended when its time is up (and the next taken),
/// begun when there is one and nothing under way.
#[allow(clippy::too_many_arguments)]
fn carry_out(
    time: Res<Time>,
    grid: Option<Res<crate::walk::Grid>>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::level::Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::dialogue::Talks>>,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &mut Transform,
        &mut crate::level::Walker,
    )>,
    dialogs: Query<(&ScriptObject, &crate::dialogue::Dialog)>,
    mut conversations: MessageWriter<crate::dialogue::StartConversation>,
    mut trace_lines: ResMut<ScriptTrace>,
) {
    let now = time.elapsed_secs();
    let trace = std::env::var_os("PARAGON_SCRIPT_TRACE").is_some();
    for (object, mut performer, mut player, mut transitions, mut at, mut walker) in &mut creatures {
        // S5: an attack under way goes on.
        if performer.attack.is_some() {
            let mut attack = Attacking {
                now,
                grid: grid.as_deref(),
                world: &mut world,
                install: &install.0,
                cache: &mut cache,
                talks: talks.as_deref(),
                trace: &mut trace_lines,
                log: trace,
            };
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            attack.carry_out(object.0, &mut body);
            continue;
        }
        // A move is done when its path is walked and the creature has stopped.
        if performer.moving {
            if walker.next < walker.path.len() || walker.speed > 0.01 {
                continue;
            }
            performer.moving = false;
            world.0.complete(object.0, SUCCESSFUL);
            trace_lines.push(format!("{now:.2} s: object {} arrives", object.0));
            if trace {
                info!("{now:.2} s: object {} arrives", object.0);
            }
            let pause = performer.pause;
            transitions.play(&mut player, pause, BLEND).repeat();
        }
        if let Some(until) = performer.until {
            if now < until {
                continue;
            }
            performer.until = None;
            world.0.complete(object.0, SUCCESSFUL);
            trace_lines.push(format!("{now:.2} s: object {} completes its command", object.0));
            if trace {
                info!("{now:.2} s: object {} completes its command", object.0);
            }
            let pause = performer.pause;
            transitions.play(&mut player, pause, BLEND).repeat();
        }
        let Some(command) = world.0.start_next(object.0).cloned() else {
            continue;
        };
        trace_lines.push(format!(
            "{now:.2} s: object {} begins command {} {:?} {:?}",
            object.0, command.kind, command.ints, command.floats
        ));
        if trace {
            info!(
                "{now:.2} s: object {} begins command {} {:?} {:?}",
                object.0, command.kind, command.ints, command.floats
            );
        }
        // S5: an attack, begun here and carried out each frame by `Attacking::carry_out`.
        if command.kind == ATTACK {
            let target = command
                .objects
                .first()
                .copied()
                .unwrap_or(paragon_script::OBJECT_INVALID);
            let reach = with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                paragon_script::reach(f, object.0, target)
            });
            performer.attack = Some(AttackState {
                command: command.id,
                target,
                reach,
                started: now,
                goal: None,
                swing: None,
            });
            let mut attack = Attacking {
                now,
                grid: grid.as_deref(),
                world: &mut world,
                install: &install.0,
                cache: &mut cache,
                talks: talks.as_deref(),
                trace: &mut trace_lines,
                log: trace,
            };
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            attack.carry_out(object.0, &mut body);
            continue;
        }
        // A conversation: the dialog named, else the target's own, its owner the one whose it is.
        if command.kind == START_CONVERSATION {
            let target = command
                .objects
                .first()
                .copied()
                .unwrap_or(paragon_script::OBJECT_INVALID);
            let named = command.strings.first().filter(|s| !s.is_empty()).cloned();
            let (owner, file) = match named {
                Some(file) => (object.0, Some(file)),
                None => (
                    target,
                    dialogs.iter().find(|(o, _)| o.0 == target).map(|(_, d)| d.0.clone()),
                ),
            };
            match file {
                Some(file) => {
                    let tag = world.0.get(owner).map(|o| o.tag.clone()).unwrap_or_default();
                    conversations.write(crate::dialogue::StartConversation { owner, tag, file });
                    world.0.complete(object.0, SUCCESSFUL);
                }
                None => world.0.complete(object.0, FAILED),
            }
            continue;
        }
        // A turn to a facing (the game's degrees, as GetFacing gives them); sheathing and weapon
        // switches succeed at once, the weapons not being moved yet.
        if command.kind == TURN {
            walker.facing = command.floats.first().copied().unwrap_or(0.0).to_radians();
            at.rotation = Quat::from_rotation_z(walker.facing);
            world.0.complete(object.0, SUCCESSFUL);
            continue;
        }
        if matches!(command.kind, SHEATHING | SWITCH_WEAPON_SETS) {
            world.0.complete(object.0, SUCCESSFUL);
            continue;
        }
        // A move through several places, from the one asked (looping is not done), or away from
        // an object by a distance: a path over the grid through each.
        if matches!(command.kind, MOVE_TO_POINTS | MOVE_AWAY_FROM_OBJECT) {
            let here = at.translation.truncate();
            let goals: Vec<Vec2> = if command.kind == MOVE_TO_POINTS {
                let first = command.ints.get(1).copied().unwrap_or(0).max(0) as usize;
                command
                    .locations
                    .iter()
                    .skip(first)
                    .map(|l| Vec2::new(l.position[0], l.position[1]))
                    .collect()
            } else {
                let from = command
                    .objects
                    .first()
                    .and_then(|o| world.0.get(*o))
                    .map(|o| o.position);
                let away = command.floats.first().copied().unwrap_or(0.0);
                from.map(|p| {
                    let d = (here - Vec2::new(p[0], p[1])).normalize_or(Vec2::X);
                    vec![here + d * away]
                })
                .unwrap_or_default()
            };
            let mut path: Vec<Vec3> = Vec::new();
            let mut from = here;
            let mut whole = true;
            for goal in goals {
                match grid.as_ref().and_then(|g| g.0.find_path(from, goal)) {
                    Some(leg) => {
                        path.extend(leg.into_iter().skip(usize::from(!path.is_empty())));
                        from = goal;
                    }
                    None => whole = false,
                }
            }
            if !whole || path.len() < 2 {
                world.0.complete(object.0, if whole { SUCCESSFUL } else { -4 });
                continue;
            }
            walker.path = path;
            walker.next = 1;
            performer.moving = true;
            if let Some((walk, rate)) = performer.walk {
                transitions.play(&mut player, walk, BLEND).repeat().set_speed(rate);
            }
            continue;
        }
        // Moves and jumps: to a location's place, or to an object's.
        if matches!(
            command.kind,
            MOVE_TO_LOCATION | MOVE_TO_OBJECT | JUMP_TO_LOCATION | JUMP_TO_OBJECT
        ) {
            let target = match command.kind {
                MOVE_TO_LOCATION | JUMP_TO_LOCATION => command.location.map(|l| l.position),
                _ => command
                    .objects
                    .first()
                    .and_then(|o| world.0.get(*o))
                    .map(|o| o.position),
            };
            let Some(target) = target.map(Vec3::from_array) else {
                world.0.complete(object.0, FAILED);
                continue;
            };
            if matches!(command.kind, JUMP_TO_LOCATION | JUMP_TO_OBJECT) {
                at.translation = target;
                walker.path.clear();
                walker.next = 0;
                world.0.complete(object.0, SUCCESSFUL);
                continue;
            }
            let path = grid
                .as_ref()
                .and_then(|g| g.0.find_path(at.translation.truncate(), target.truncate()));
            match path {
                Some(path) if path.len() >= 2 => {
                    walker.path = path;
                    walker.next = 1;
                    performer.moving = true;
                    if let Some((walk, rate)) = performer.walk {
                        transitions.play(&mut player, walk, BLEND).repeat().set_speed(rate);
                    }
                }
                // Already there.
                Some(_) => world.0.complete(object.0, SUCCESSFUL),
                // COMMAND_FAILED_INVALID_PATH (-4).
                None => world.0.complete(object.0, -4),
            }
            continue;
        }
        match begin(&command, &performer, now) {
            Some((until, node)) => {
                if let Some(node) = node {
                    transitions.play(&mut player, node, BLEND).repeat();
                }
                performer.until = Some(until);
            }
            None => world.0.complete(object.0, FAILED),
        }
    }
}

/// PARAGON_NEW_GAME="race,gender,class,background[,name]": the hero made as character creation
/// makes one (make_character), a second in, its origin's area then asked for by the scripts.
fn new_game(
    time: Res<Time>,
    mut done: Local<bool>,
    install: Res<crate::level::Install>,
    talks: Option<Res<crate::dialogue::Talks>>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
) {
    if *done || time.elapsed_secs() < 1.0 {
        return;
    }
    *done = true;
    let Ok(spec) = std::env::var("PARAGON_NEW_GAME") else {
        return;
    };
    let parts: Vec<&str> = spec.split(',').map(str::trim).collect();
    let int = |i: usize, default: i32| parts.get(i).and_then(|v| v.parse().ok()).unwrap_or(default);
    let c = Chargen {
        race: int(0, 3),
        gender: int(1, 1),
        class: int(2, 2),
        background: int(3, 4),
        sound_set: String::new(),
        attributes: Vec::new(),
        abilities: Vec::new(),
        name: parts.get(4).map_or(String::new(), |n| (*n).to_owned()),
    };
    match make_character(&mut world, &install.0, &mut cache, talks.as_deref(), &c) {
        Ok(_) => info!(
            "new game: race {}, class {}, background {} made",
            c.race, c.class, c.background
        ),
        Err(e) => warn!("new game: {e}"),
    }
}

// ---------------------------------------------------------------------------------------------
// S5: the attack command (DAOLib dev/COMBAT.md, "The attack command"; dev/TURN_BASED.md, "How
// close a melee attack strikes from"). One command is one swing: the attacker walks into reach
// of its target, turns to face it, the scripts resolve the blow in COMMAND_PENDING
// (`paragon_script::attack_pending`), the swing plays, its impact sends the attacker
// ATTACK_IMPACT per hand (`paragon_script::attack_impact`), and the command ends with
// COMMAND_SUCCESSFUL, after which the AI queues the next. Stand-ins, each marked below: every
// attacker is melee (a ranged weapon's bitm_base Range needs items, which Paragon does not equip
// yet); reach is the distance between centres alone (the engine's place on the target's melee
// ring, within 1.25 m of which the attacker must also stand, is not kept); the turn to face is at
// once (the engine turns to within a degree); the swing is anim_combat's Attack v1 or Miss v1 (the
// engine's pick by the results, 0x0069F530, is not read); and the impact comes at a fixed
// fraction of the swing (the engine's is the clip's animation event 1, which Paragon's clips do
// not carry yet).
// ---------------------------------------------------------------------------------------------

/// anim_combat's Attack v1 and Miss v1: the swings an attack plays, for a hit and a miss.
const ATTACK_SWING: i32 = 107;
const MISS_SWING: i32 = 105;
/// The swings a creature is given clips for (level.rs).
pub const SWINGS: [i32; 2] = [ATTACK_SWING, MISS_SWING];
/// A swing's length when neither the scripts (SetAttackDuration) nor a clip gives one.
const SWING_SECONDS: f32 = 1.5;
/// Stand-in: the impact at this fraction of the swing (the engine's is the clip's event 1).
const IMPACT_AT: f32 = 0.5;
/// How far the target may move from where the approach was walking before a new path is found.
const REPATH: f32 = 0.5;
/// How long an approach may take before it fails as `COMMAND_FAILED_TIMEOUT` (-10; the engine's
/// limit is not read).
const APPROACH_SECONDS: f32 = 30.0;
const TIMEOUT: i32 = -10;
/// `COMMAND_FAILED_INVALID_PATH`.
const NO_PATH: i32 = -4;

/// A creature's attack command under way.
struct AttackState {
    /// The command's id, to see it has not been cleared under the attack.
    command: u64,
    target: u32,
    /// The distance between centres it strikes from (`paragon_script::reach`).
    reach: f32,
    started: f32,
    /// Where the approach is walking to (the target's place when the path was found).
    goal: Option<Vec2>,
    swing: Option<SwingState>,
}

/// The swing played: the scripts' results, when it lands and when it ends.
struct SwingState {
    swing: paragon_script::Swing,
    impact_at: f32,
    impacted: bool,
    until: f32,
}

/// What an attack needs of the frame besides the attacker's own components.
struct Attacking<'a> {
    now: f32,
    grid: Option<&'a crate::walk::Grid>,
    world: &'a mut ScriptWorld,
    install: &'a daolib_sys::Index,
    cache: &'a mut ScriptCache,
    talks: Option<&'a crate::dialogue::Talks>,
    trace: &'a mut ScriptTrace,
    log: bool,
}

impl Attacking<'_> {
    fn say(&mut self, line: String) {
        if self.log {
            info!("{line}");
        }
        self.trace.push(line);
    }

    /// The attack ends with a status: the command completed (if it is still the one under way),
    /// the creature stopped and standing.
    fn end(&mut self, object: u32, status: i32, body: &mut Body<'_>) {
        let command = body.performer.attack.take().map(|a| a.command);
        let current = self.world.0.get(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
        if command.is_some() && command == current {
            self.world.0.complete(object, status);
        }
        body.stand();
        let now = self.now;
        self.say(format!("{now:.2} s: object {object} ends its attack: {status}"));
    }

    /// One frame of a creature's attack: its approach, its swing, or its end.
    fn carry_out(&mut self, object: u32, body: &mut Body<'_>) {
        let now = self.now;
        let Some(state) = body.performer.attack.as_mut() else {
            return;
        };
        let target = state.target;
        // Cleared under it (ClearAllCommands, a deathblow put in front): nothing more to do.
        let current = self.world.0.get(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
        if current != Some(state.command) {
            body.performer.attack = None;
            body.stand();
            self.say(format!("{now:.2} s: object {object}'s attack is cleared"));
            return;
        }
        // The swing: its impact (stand-in: at a fixed fraction of it), then its end.
        if let Some(s) = state.swing.as_mut() {
            if !s.impacted && now >= s.impact_at {
                s.impacted = true;
                paragon_script::attack_impact(&mut self.world.0, object, target, &s.swing);
                let results: Vec<i32> = s.swing.hands.iter().map(|h| h.result).collect();
                self.say(format!("{now:.2} s: object {object} strikes {target}: {results:?}"));
            }
            if now >= s.until {
                self.end(object, SUCCESSFUL, body);
            }
            return;
        }
        // The target gone or dead: COMMAND_FAILED_TARGET_DESTROYED.
        let Some(there) = self
            .world
            .0
            .get(target)
            .filter(|o| !o.dead)
            .map(|o| Vec3::from_array(o.position))
        else {
            self.end(object, paragon_script::TARGET_DESTROYED, body);
            return;
        };
        let here = body.at.translation;
        // The approach: toward the target over the grid until within reach, found again when the
        // target has moved from where it was or the path is walked. Stand-in: every attacker is
        // melee (ranged weapons need items), and the melee ring's place is not kept.
        if here.distance(there) > state.reach {
            if now - state.started > APPROACH_SECONDS {
                self.end(object, TIMEOUT, body);
                return;
            }
            let walked = body.walker.next >= body.walker.path.len();
            let moved = state.goal.is_none_or(|g| g.distance(there.truncate()) > REPATH);
            if walked || moved {
                let path = self.grid.and_then(|g| g.0.find_path(here.truncate(), there.truncate()));
                match path {
                    Some(path) if path.len() >= 2 => {
                        if state.goal.is_none()
                            && let Some((walk, rate)) = body.performer.walk
                        {
                            body.transitions.play(body.player, walk, BLEND).repeat().set_speed(rate);
                        }
                        state.goal = Some(there.truncate());
                        body.walker.path = path;
                        body.walker.next = 1;
                    }
                    _ => self.end(object, NO_PATH, body),
                }
            }
            return;
        }
        // In reach: stop, face the target (stand-in: at once), and let the scripts resolve the
        // blow.
        body.walker.path.clear();
        body.walker.next = 0;
        let way = there.truncate() - here.truncate();
        if way.length_squared() > 1e-6 {
            body.walker.facing = f32::atan2(-way.x, way.y);
        }
        let resolved = with_functions(self.world, self.install, self.cache, self.talks, |f| {
            paragon_script::attack_pending(f, object, target)
        });
        let swing = match resolved {
            Ok(swing) => swing,
            Err(status) => {
                self.end(object, status, body);
                return;
            }
        };
        // The swing's clip (stand-in: Attack v1, or Miss v1 when every hand misses) and length:
        // the scripts' SetAttackDuration for a humanoid (taken as armed: weapons are not equipped
        // yet), else the clip's own less a fifth, else a default.
        let row = if swing.missed() { MISS_SWING } else { ATTACK_SWING };
        let clips = &body.performer.clips;
        let clip = clips.get(&row).or_else(|| clips.get(&ATTACK_SWING)).copied();
        let humanoid = self
            .world
            .0
            .get(object)
            .and_then(|o| o.state.get("humanoid"))
            .is_some_and(|h| *h != 0);
        let seconds = match (swing.duration.filter(|d| *d > 0.0), clip) {
            (Some(d), _) if humanoid => d,
            (_, Some((_, length))) => length * 0.8,
            (Some(d), None) => d,
            (None, None) => SWING_SECONDS,
        };
        let pause = body.performer.pause;
        match clip {
            Some((node, _)) => _ = body.transitions.play(body.player, node, BLEND),
            None => _ = body.transitions.play(body.player, pause, BLEND).repeat(),
        }
        let results: Vec<i32> = swing.hands.iter().map(|h| h.result).collect();
        self.say(format!(
            "{now:.2} s: object {object} swings at {target}: {results:?} for {seconds:.2} s"
        ));
        if let Some(state) = body.performer.attack.as_mut() {
            state.swing = Some(SwingState {
                swing,
                impact_at: now + seconds * IMPACT_AT,
                impacted: false,
                until: now + seconds,
            });
        }
    }
}

/// An attacker's own components for the frame.
struct Body<'a> {
    performer: &'a mut Performer,
    player: &'a mut AnimationPlayer,
    transitions: &'a mut AnimationTransitions,
    at: &'a Transform,
    walker: &'a mut crate::level::Walker,
}

impl Body<'_> {
    /// Stopped where it is, its pause playing.
    fn stand(&mut self) {
        self.walker.path.clear();
        self.walker.next = 0;
        let pause = self.performer.pause;
        self.transitions.play(self.player, pause, BLEND).repeat();
    }
}

/// PARAGON_MOVE="tag,x,y": the creature of that tag is given CommandMoveToLocation to (x, y) in the
/// game's coordinates once the area is up, for trying moves where no script asks for one.
fn test_move(mut world: ResMut<ScriptWorld>, time: Res<Time>, mut done: Local<bool>) {
    if *done || time.elapsed_secs() < 3.0 {
        return;
    }
    *done = true;
    let Ok(spec) = std::env::var("PARAGON_MOVE") else {
        return;
    };
    let parts: Vec<&str> = spec.split(',').collect();
    let (Some(tag), Some(x), Some(y)) = (
        parts.first(),
        parts.get(1).and_then(|v| v.trim().parse::<f32>().ok()),
        parts.get(2).and_then(|v| v.trim().parse::<f32>().ok()),
    ) else {
        warn!("PARAGON_MOVE wants \"tag,x,y\"");
        return;
    };
    let Some(object) = world.0.by_tag(tag, 0) else {
        warn!("PARAGON_MOVE: no object tagged {tag}");
        return;
    };
    let area = world.0.get(object).map_or(0, |o| o.area);
    if let Some(o) = world.0.get_mut(object) {
        o.commands.clear();
    }
    world.0.add_command(
        object,
        CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![0, 0],
            location: Some(paragon_script::Location {
                area,
                position: [x, y, 0.0],
                facing: 0.0,
            }),
            ..CommandData::default()
        },
    );
    info!("PARAGON_MOVE: {tag} (object {object}) to {x}, {y}");
}

/// Each creature's place and facing into the script world, as it moves (GetPosition, GetLocation,
/// the nearest objects).
fn places_to_world(mut world: ResMut<ScriptWorld>, creatures: Query<(&ScriptObject, &Transform)>) {
    for (object, at) in &creatures {
        if let Some(o) = world.0.get_mut(object.0) {
            o.position = at.translation.to_array();
            o.facing = at.rotation.to_euler(EulerRot::ZYX).0.to_degrees();
        }
    }
}

/// When a command ends and the animation it plays, or None for one not carried out: a
/// PlayAnimation's clip for its length times its loops (forever for -1); a Wait's seconds.
fn begin(command: &CommandData, performer: &Performer, now: f32) -> Option<(f32, Option<AnimationNodeIndex>)> {
    match command.kind {
        PLAY_ANIMATION => {
            let animation = *command.ints.first()?;
            let loops = command.ints.get(1).copied().unwrap_or(0);
            let &(node, seconds) = performer.clips.get(&animation)?;
            let until = if loops < 0 {
                f32::INFINITY
            } else {
                now + seconds * loops.max(1) as f32
            };
            Some((until, Some(node)))
        }
        WAIT => Some((now + command.floats.first().copied().unwrap_or(0.0), None)),
        _ => None,
    }
}
