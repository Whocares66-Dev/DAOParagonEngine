//! The party following its controlled creature (#34; issue #22 before it), the host's side of the
//! engine's rule. paragon-script's follow.rs is the rule, as lib-agent-2 read the exe: every 0.5 s
//! each member and non-party follower is given (or has retargeted) a MoveToLocation, run, to its
//! slot of the walking formation, or a jump when the controlled creature no longer perceives it;
//! `carry_out` (scripting.rs) carries those out as any command. Here, each frame:
//!
//! - the creatures walking a path give the script world their movement (`Motion`: the path's end
//!   and the way), which turns the formation and sets the start distance;
//! - the follow's clock is moved on (`party_follow`), with the walk grid's nearest walkable ground
//!   as the free-cell cleanup;
//! - at a conversation's end, the members out of reach are put on their slots;
//! - the controlled creature (the selection's first) carries `Controlled`, which the camera follows
//!   and the clicks and keys order (the exe's observer 0x00637220 focuses the camera on it: eased
//!   over max(0.3, 0.6 (1 - d / 15)) s within 15 m, cut beyond; camera.rs).
//!
//! This replaced paragon-agent's stand-in, which walked followers directly to 2 m of the leader.
//! A move that runs (the follow's always; a click's as the party's run/walk toggle says) runs at
//! the appearance's Game_RunSpeed with its runf cycle (walk.rs, scripting.rs's `runs`).

use crate::level::{Player, Walker};
use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::prelude::*;

/// The step back toward the leader a slot's ground is looked for at, metres.
const STEP: f32 = 0.25;

/// A formation spot on free ground (`paragon_script::Ground`): the engine's cleanup takes the
/// nearest free cell within 2 m back toward the leader (0x0073E7F0) and makes no reachability
/// test, its mover then finding a way (the arrival adds a straight-walk test, 0xA626F0); this
/// host's mover fails a move it finds no way for, so the spot is stepped back toward the leader,
/// 0.25 m at a time, to the first walkable point with a straight walkable line to the leader, the
/// leader's own place at the last. On the grid's height. A departure for the walk (the straight
/// line and the reach past 2 m are the arrival's), kept until the walk grid answers what the
/// engine's IsFree does.
pub fn free_toward(grid: &crate::walkgrid::WalkGrid, spot: [f32; 3], toward: [f32; 3]) -> Option<[f32; 3]> {
    let (from, to) = (Vec2::new(spot[0], spot[1]), Vec2::new(toward[0], toward[1]));
    let walkable = |p: Vec2| {
        let (row, column) = grid.cell_of(p);
        grid.walkable(row, column)
    };
    let straight = |p: Vec2| {
        let n = (p.distance(to) / (grid.cell * 0.5)).ceil().max(1.0) as usize;
        (0..=n).all(|i| walkable(p.lerp(to, i as f32 / n as f32)))
    };
    let length = from.distance(to);
    let steps = (length / STEP).ceil() as usize;
    let at = (0..=steps)
        .map(|i| from.lerp(to, (i as f32 * STEP / length.max(1e-3)).min(1.0)))
        .find(|&p| walkable(p) && straight(p))?;
    let (row, column) = grid.cell_of(at);
    Some([at.x, at.y, grid.height(row, column)])
}

pub struct FollowPlugin;

impl Plugin for FollowPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (mark_controlled, follow_party).chain());
    }
}

/// The creature the player controls: what the camera follows and the player's orders move. The
/// script world's controlled creature where it is drawn, else the creature walked from clicks
/// (`Player`, a level shown without scripts).
#[derive(Component)]
pub struct Controlled;

fn mark_controlled(
    mut commands: Commands,
    world: Res<ScriptWorld>,
    mut game: ResMut<crate::camera::GameCamera>,
    creatures: Query<(Entity, &ScriptObject, &InheritedVisibility), With<Walker>>,
    players: Query<Entity, With<Player>>,
    marked: Query<(Entity, &Transform), With<Controlled>>,
) {
    let controlled = paragon_script::controlled(&world.0);
    // Its drawing in the area shown: the walked one (`Player`) where that is it, else the one marked,
    // else one shown; an area left keeps its creatures' entities, the hero's among them.
    let mut drawn: Vec<(Entity, bool)> = creatures
        .iter()
        .filter(|(_, o, _)| o.0 == controlled)
        .map(|(e, _, seen)| (e, seen.get()))
        .collect();
    // The one already marked before one merely shown (the dialogue camera hides the controlled).
    drawn.sort_by_key(|(e, seen)| (!players.contains(*e), !marked.contains(*e), !*seen));
    let Some(entity) = drawn.first().map(|(e, _)| *e).or_else(|| players.iter().next()) else {
        return;
    };
    let mut was = None;
    for (e, at) in &marked {
        if e != entity {
            commands.entity(e).remove::<Controlled>();
            was = Some(at.translation);
        }
    }
    if marked.get(entity).is_err() {
        commands.entity(entity).insert(Controlled);
        // A switch of control, not an area entered: the camera moves to it from where it was.
        if let Some(from) = was {
            game.focus_from(from);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn follow_party(
    time: Res<Time>,
    grid: Option<Res<crate::walk::Grid>>,
    dialogue: Res<crate::dialogue::Dialogue>,
    install: Res<crate::level::Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Option<Res<crate::dialogue::Talks>>,
    mut world: ResMut<ScriptWorld>,
    walkers: Query<(&ScriptObject, &Transform, &Walker)>,
    mut talking: Local<bool>,
) {
    // The movement of each creature walking a path of more than one point: its end and the way to
    // its next point.
    let motion = &mut world.0.party_state.motion;
    motion.clear();
    for (object, at, walker) in &walkers {
        if walker.path.len() < 2 || walker.next >= walker.path.len() {
            continue;
        }
        let end = walker.path[walker.path.len() - 1];
        let way = (walker.path[walker.next] - at.translation)
            .truncate()
            .normalize_or_zero();
        motion.insert(
            object.0,
            paragon_script::Motion {
                destination: end.to_array(),
                direction: way.to_array(),
            },
        );
    }
    let ground = |spot: [f32; 3], toward: [f32; 3]| free_toward(&grid.as_ref()?.0, spot, toward);
    let ground: paragon_script::Ground = &ground;
    let playing = dialogue.is_playing();
    if *talking && !playing {
        paragon_script::party_after_conversation(&mut world.0, Some(ground));
    }
    *talking = playing;
    let seconds = time.delta_secs();
    crate::scripting::with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
        paragon_script::party_follow(f, seconds, Some(ground));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hero drawn twice after a transition: the area left's stale drawing, marked and unseen,
    /// and the one walked in the area entered (`Player`): the mark moves to the walked one.
    #[test]
    fn the_mark_goes_to_the_drawing_seen() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>()
            .insert_resource(crate::camera::GameCamera::default())
            .add_systems(Update, mark_controlled);
        let hero = app.world().resource::<ScriptWorld>().0.hero();
        let stale = app
            .world_mut()
            .spawn((
                ScriptObject(hero),
                Walker::default(),
                Controlled,
                InheritedVisibility::HIDDEN,
                Transform::default(),
            ))
            .id();
        let fresh = app
            .world_mut()
            .spawn((
                ScriptObject(hero),
                Walker::default(),
                Player,
                InheritedVisibility::VISIBLE,
                Transform::default(),
            ))
            .id();
        app.update();
        assert!(app.world().get::<Controlled>(fresh).is_some());
        assert!(app.world().get::<Controlled>(stale).is_none());
    }
}
