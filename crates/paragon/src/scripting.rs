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
use paragon_script::{CommandData, PLAY_ANIMATION, SUCCESSFUL, WAIT, World};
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
pub fn world_of_campaign(game: &std::path::Path) -> World {
    let mut world = World::default();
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

/// The object an entity is in the script world.
#[derive(Component, Clone, Copy)]
pub struct ScriptObject(pub u32);

/// A creature's animations for its commands: its pause, and each animation it has a clip for
/// by its row of the animation tables (graph node, seconds); and when what it is doing ends.
#[derive(Component)]
pub struct Performer {
    pub pause: AnimationNodeIndex,
    pub clips: HashMap<i32, (AnimationNodeIndex, f32)>,
    until: Option<f32>,
}

impl Performer {
    pub fn new(pause: AnimationNodeIndex, clips: HashMap<i32, (AnimationNodeIndex, f32)>) -> Self {
        Self {
            pause,
            clips,
            until: None,
        }
    }
}

/// The blend from one animation into the next (not read from the engine).
const BLEND: Duration = Duration::from_millis(250);

pub struct ScriptPlugin;

impl Plugin for ScriptPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ScriptWorld>()
            .add_systems(Update, (ambient_continue, run_scripts, carry_out).chain());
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
/// group's file named is not told apart yet).
struct InstallData<'a>(&'a daolib_sys::Index);

impl paragon_script::Data for InstallData<'_> {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
        self.0
            .worksheet_cell(table, row, column)
            .ok()?
            .number()
            .map(|n| n as i32)
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<f32> {
        self.0
            .worksheet_cell(table, row, column)
            .ok()?
            .number()
            .map(|n| n as f32)
    }

    fn m2da_string(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<String> {
        self.0
            .worksheet_cell(table, row, column)
            .ok()?
            .text()
            .map(str::to_owned)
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
) {
    let hero = world.0.hero();
    // Bevy's (x, y, z) is the game's (x, -z, y).
    if let Some(camera) = cameras.iter().next() {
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
    mut cache: Local<HashMap<String, Option<Arc<paragon_script::Script>>>>,
) {
    world.0.now = time.elapsed_secs_f64();
    let mut scripts = InstallScripts {
        install: &install.0,
        cache: &mut cache,
    };
    let data = InstallData(&install.0);
    let done = paragon_script::dispatch(&mut world.0, &mut scripts, Some(&data));
    for line in done.log {
        info!("script: {line}");
    }
    for (name, target, kind, result) in done.ran {
        if let Err(e) = result {
            warn!("script {name} on event {kind} of {target}: {e}");
        }
    }
}

/// Each creature's current command carried out: ended when its time is up (and the next taken),
/// begun when there is one and nothing under way.
fn carry_out(
    time: Res<Time>,
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
    )>,
) {
    let now = time.elapsed_secs();
    let trace = std::env::var_os("PARAGON_SCRIPT_TRACE").is_some();
    for (object, mut performer, mut player, mut transitions) in &mut creatures {
        if let Some(until) = performer.until {
            if now < until {
                continue;
            }
            performer.until = None;
            world.0.complete(object.0, SUCCESSFUL);
            if trace {
                info!("{now:.2} s: object {} completes its command", object.0);
            }
            let pause = performer.pause;
            transitions.play(&mut player, pause, BLEND).repeat();
        }
        let Some(command) = world.0.start_next(object.0).cloned() else {
            continue;
        };
        if trace {
            info!(
                "{now:.2} s: object {} begins command {} {:?} {:?}",
                object.0, command.kind, command.ints, command.floats
            );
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
