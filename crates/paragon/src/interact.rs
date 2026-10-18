//! Using the world (issue #18): placeables used, triggers entered and left. A placeable is used
//! with E (the nearest within 2.5 m of the creature walked, or of the camera with none), and its
//! script is sent EVENT_TYPE_USE (14) with the hero as creator; how the engine raises it (its
//! action, the walk to the placeable, its animation) is not read yet. A trigger is an outline
//! on the ground: a creature stepping inside sends the trigger's script EVENT_TYPE_ENTER (8),
//! stepping out EVENT_TYPE_EXIT (9), the creature the creator, as the scripts read them
//! (GetEventCreator in the .utt scripts); its height is not looked at.

use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::platform::collections::HashSet;
use bevy::prelude::*;

/// A placeable's place, for E.
#[derive(Component)]
pub struct Usable;

/// The area's triggers: each object and its outline on the ground, in the game's x and y.
#[derive(Resource, Default)]
pub struct Triggers(pub Vec<(u32, Vec<Vec2>)>);

pub struct InteractPlugin;

impl Plugin for InteractPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Triggers>()
            .add_systems(Update, (use_key, cross_triggers));
    }
}

/// Whether a point is inside an outline (the crossing rule).
fn inside(p: Vec2, outline: &[Vec2]) -> bool {
    let mut odd = false;
    let n = outline.len();
    for i in 0..n {
        let (a, b) = (outline[i], outline[(i + n - 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            odd = !odd;
        }
    }
    odd
}

/// Each creature's crossing of each trigger's outline, as ENTER and EXIT to the trigger.
fn cross_triggers(
    triggers: Res<Triggers>,
    mut world: ResMut<ScriptWorld>,
    mut within: Local<HashSet<(u32, u32)>>,
    creatures: Query<&ScriptObject>,
) {
    if triggers.is_changed() {
        within.clear();
    }
    let movers: Vec<(u32, Vec2)> = creatures
        .iter()
        .filter_map(|o| world.0.get(o.0).map(|w| (o.0, Vec2::new(w.position[0], w.position[1]))))
        .collect();
    for (trigger, outline) in &triggers.0 {
        if !world.0.get(*trigger).is_some_and(|t| t.active) {
            continue;
        }
        for &(creature, at) in &movers {
            let now = inside(at, outline);
            let was = within.contains(&(*trigger, creature));
            if now == was {
                continue;
            }
            if now {
                within.insert((*trigger, creature));
            } else {
                within.remove(&(*trigger, creature));
            }
            let mut e = paragon_script::EventData::new(if now { 8 } else { 9 });
            e.target = *trigger;
            e.creator = creature;
            let at = world.0.now;
            world.0.queue(paragon_script::Queued {
                at,
                event: e,
                script: None,
            });
        }
    }
}

/// E: the nearest placeable within 2.5 m is used.
fn use_key(
    keys: Res<ButtonInput<KeyCode>>,
    mut world: ResMut<ScriptWorld>,
    usable: Query<&ScriptObject, With<Usable>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
) {
    if !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    let hero = world.0.hero();
    // The creature walked, else the camera (Bevy's (x, y, z) is the game's (x, -z, y)).
    let from = world
        .0
        .get(hero)
        .map(|h| Vec2::new(h.position[0], h.position[1]))
        .or_else(|| {
            cameras
                .iter()
                .next()
                .map(|c| Vec2::new(c.translation().x, -c.translation().z))
        });
    let Some(from) = from else { return };
    let nearest = usable
        .iter()
        .filter_map(|o| {
            world
                .0
                .get(o.0)
                .map(|p| (o.0, Vec2::new(p.position[0], p.position[1]).distance(from)))
        })
        .filter(|(_, d)| *d < 2.5)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    match nearest {
        Some((object, _)) => use_object(&mut world, object, hero),
        None => info!("nothing to use within 2.5 m"),
    }
}

/// A placeable used by `user`: EVENT_TYPE_USE to its script.
pub fn use_object(world: &mut ScriptWorld, object: u32, user: u32) {
    let mut e = paragon_script::EventData::new(14);
    e.target = object;
    e.creator = user;
    let at = world.0.now;
    world.0.queue(paragon_script::Queued {
        at,
        event: e,
        script: None,
    });
    info!("use {}", world.0.get(object).map_or("?", |o| o.tag.as_str()));
}
