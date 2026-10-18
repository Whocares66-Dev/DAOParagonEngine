//! The party following its leader (issue #22): a member of the party other than the creature
//! controlled, or a follower outside it (AddNonPartyFollower: Mouse in the Fade), set to follow (SetFollowPartyLeader; area_core sets it on a follower joining), with
//! no command of its own, walks after the leader when it is farther than FAR, to NEAR of it. How
//! the engine keeps its party in formation is not read: this is a stand-in, its distances chosen.

use crate::scripting::{Performer, ScriptObject, ScriptWorld};
use bevy::animation::transition::AnimationTransitions;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::time::Duration;

/// Farther from the leader than this, a follower sets off; it stops this near.
const FAR: f32 = 4.0;
const NEAR: f32 = 2.0;
/// The leader moved this far from where a follower was heading: its way is found again.
const REPATH: f32 = 1.5;
const BLEND: Duration = Duration::from_millis(250);

pub struct FollowPlugin;

impl Plugin for FollowPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, follow_leader);
    }
}

fn follow_leader(
    world: Res<ScriptWorld>,
    grid: Option<Res<crate::walk::Grid>>,
    dialogue: Res<crate::dialogue::Dialogue>,
    mut heading: Local<HashMap<u32, Vec2>>,
    mut followers: Query<(
        &ScriptObject,
        &Transform,
        &mut crate::level::Walker,
        &Performer,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
    )>,
) {
    let Some(grid) = grid else { return };
    let w = &world.0;
    let leader = paragon_script::controlled(w);
    let Some(there) = w.get(leader).map(|l| Vec2::new(l.position[0], l.position[1])) else {
        return;
    };
    let mut members = paragon_script::party_members(w);
    members.extend(&w.party_state.non_party);
    for (object, at, mut walker, performer, mut player, mut transitions) in &mut followers {
        let id = object.0;
        let Some(o) = w.get(id) else { continue };
        let follows = id != leader
            && members.contains(&id)
            && o.active
            && !o.dead
            && o.state.get("follow_party_leader").is_none_or(|f| *f != 0)
            && o.current.is_none()
            && o.commands.is_empty()
            && !dialogue.is_playing();
        if !follows {
            if heading.remove(&id).is_some() {
                walker.path.clear();
                walker.next = 0;
                transitions.play(&mut player, performer.pause, BLEND).repeat();
            }
            continue;
        }
        let here = at.translation.truncate();
        let far = here.distance(there);
        let going = heading.get(&id).copied();
        let walked = walker.next >= walker.path.len();
        if let Some(goal) = going {
            if far <= NEAR || (walked && far <= FAR) {
                heading.remove(&id);
                walker.path.clear();
                walker.next = 0;
                transitions.play(&mut player, performer.pause, BLEND).repeat();
                continue;
            }
            if !walked && goal.distance(there) <= REPATH {
                continue;
            }
        } else if far <= FAR {
            continue;
        }
        // To NEAR of the leader, on the line from the follower.
        let goal = there + (here - there).normalize_or_zero() * NEAR;
        match grid.0.find_path(here, goal) {
            Some(path) if path.len() >= 2 => {
                if going.is_none()
                    && let Some((walk, rate)) = performer.walk
                {
                    transitions.play(&mut player, walk, BLEND).repeat().set_speed(rate);
                }
                heading.insert(id, there);
                walker.path = path;
                walker.next = 1;
            }
            _ => {
                heading.remove(&id);
            }
        }
    }
}
