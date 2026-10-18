//! The game's behaviour, Paragon's side (dev/plan.md, workstreams 4 to 6): the script world
//! (`paragon-script`'s `World`) kept as a resource beside the entities, its events dispatched each
//! frame, and each creature's current command carried out on its entity: an animation played
//! from its clips for its length and loops, a wait waited. A command Paragon cannot carry out yet
//! ends at once as failed (`COMMAND_FAILED`), so a queue never stalls on it.
//!
//! The scripts themselves run once core reads them (#8); until then the events find no script
//! and the ambient stand-in (`ambient.rs`) gives the commands the ambient system would.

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
            .add_systems(Update, (run_scripts, carry_out).chain());
    }
}

/// Where the dispatcher finds scripts: none until core decodes them (#8); a script asked for is
/// named in the log once.
#[derive(Default)]
struct NoScripts {
    asked: bevy::platform::collections::HashSet<String>,
}

impl paragon_script::Scripts for NoScripts {
    fn load(&mut self, name: &str) -> Option<Arc<paragon_script::Script>> {
        if self.asked.insert(name.to_owned()) {
            info!("script {name}: not run yet (core's .ncs reader, #8)");
        }
        None
    }
}

/// The world's clock to the game's, and every event due delivered.
fn run_scripts(time: Res<Time>, mut world: ResMut<ScriptWorld>, mut scripts: Local<NoScripts>) {
    world.0.now = time.elapsed_secs_f64();
    let done = paragon_script::dispatch(&mut world.0, &mut *scripts);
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
