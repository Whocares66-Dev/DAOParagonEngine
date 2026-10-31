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

use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::{Player, Walker};
use bevy::prelude::*;

/// A formation spot on free ground (`paragon_script::Ground`): the engine's cleanup takes the spot if it is free (IsFree
/// 0x00A46FC0, `WalkGrid::is_free`), else the nearest free ground within 2 m back toward the leader (NearestFree
/// 0x0073E7F0, `WalkGrid::nearest_free`), and makes no reachability test: its mover then finds a way, as
/// `WalkGrid::find_route_on` does for this host's (RequestPath's ends). None where nothing is free within 2 m. On
/// the grid's height.
pub fn free_toward(grid: &crate::movement::walkgrid::WalkGrid, spot: [f32; 3], toward: [f32; 3]) -> Option<[f32; 3]> {
    let (from, to) = (Vec2::new(spot[0], spot[1]), Vec2::new(toward[0], toward[1]));
    let mover = crate::movement::walkgrid::Mover::default();
    let at = if grid.is_free(from, mover.size) {
        from
    } else {
        grid.nearest_free(from, to - from, crate::movement::walkgrid::GOAL_REACH, mover)?
    };
    // The spot's z as the engine puts a creature there (SetPosition's snap, 0x006B1790): GroundHeight,
    // seeded by the grid's height as GetSafeLocation seeds its candidates; never the grid's alone
    // (lib-agent-2, #72).
    let seed = [at.x, at.y, grid.ground(at)];
    Some(crate::movement::ground::current().map_or(seed, |g| [at.x, at.y, g.height(seed)]))
}

pub struct FollowPlugin;

impl Plugin for FollowPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (party_keys, mark_controlled, follow_party).chain());
    }
}

/// The party's keys, as keymap.gda binds them by default (DAOLib dev/GUI.md, the table of bindings; #34):
///
/// - F1 to F4, `SelectPartyMember1..4`: `SelectPartyMemberIndexMessage` (0x00639FB0) selects the party bar's slot
///   (CCParty+0xC8, the active party's first four in its order, 0x00635B60; `members_in_order`) as a click does
///   (`Party::Select` 0x00639E50: control passes to it, ON_SELECT), Shift (the "Inclusive" bindings, the message's add
///   byte, inferred) adding it to the selection instead;
/// - `=` (Button_Equals) or Control+A, `ToggleFullPartySelect` (0x00636E40): select all, or back to the first selected;
/// - H, `ToggleHoldParty` (0x0062F1F0): the party's HoldPositions;
/// - the keypad's `/` (Divide), `ToggleRunWalk` (0x0062EC60): the party's run/walk toggle.
///
/// The keys are the player's (keymap.rs: keymap.gda with KeyBindings.ini over it), Shift+F1 being its own binding
/// (`SelectPartyMember1Inclusive`, mapped to `SelectPartyMemberIndexMessage 0 1` by `Input::RegisterActions`
/// 0x006E30D0). Taken in the explore and combat modes, whose input contexts allow these messages
/// (`Input::RegisterInputMessages` 0x006DC900).
fn party_keys(input: crate::input::keymap::Inputs, mut world: ResMut<ScriptWorld>) {
    if !crate::input::keymap::in_play(&world.0) {
        return;
    }
    let w = &mut world.0;
    for i in 0..4 {
        let plain = input.pressed(&format!("SelectPartyMember{}", i + 1));
        let inclusive = input.pressed(&format!("SelectPartyMember{}Inclusive", i + 1));
        if (plain || inclusive)
            && let Some(&member) = paragon_script::members_in_order(w).get(i)
        {
            paragon_script::select(w, member, inclusive);
        }
    }
    if input.pressed("ToggleFullPartySelect") {
        paragon_script::select_all(w);
    }
    if input.pressed("ToggleHoldParty") {
        w.party_state.hold = !w.party_state.hold;
    }
    if input.pressed("ToggleRunWalk") {
        w.party_state.run = !w.party_state.run;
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
    mut game: ResMut<crate::input::camera::GameCamera>,
    creatures: Query<(Entity, &ScriptObject, &InheritedVisibility), With<Walker>>,
    players: Query<Entity, With<Player>>,
    marked: Query<(Entity, &Transform), With<Controlled>>,
) {
    let controlled = paragon_script::controlled(&world.0);
    // Nobody controlled (the engine's -1: a load's saved none, SetControllable(false) leaving none):
    // nothing is the one the camera follows or the orders move.
    if controlled == paragon_script::OBJECT_INVALID {
        for (e, _) in &marked {
            commands.entity(e).remove::<Controlled>();
        }
        return;
    }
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
    grid: Option<Res<crate::movement::walk::Grid>>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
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
            .insert_resource(crate::input::camera::GameCamera::default())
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
