//! Using the world (issue #18): placeables used, triggers entered and left. A placeable is used
//! with E (the nearest within 2.5 m of the creature controlled, or of the camera with none): a use
//! order to it, as a click gives one, which walks it to the placeable and sends its script
//! EVENT_TYPE_USE (14) with it as creator (scripting.rs, carry_out). A trigger is an outline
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
    install: Res<crate::level::Install>,
    mut world: ResMut<ScriptWorld>,
    usable: Query<&ScriptObject, With<Usable>>,
    cameras: Query<&GlobalTransform, With<crate::render_path::PathCamera>>,
) {
    if !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    // #34: the controlled creature, as the game's use goes to the first selected (0x00712830 case 8, `Orders::UseObject`
    // 0x007F6550), not the hero once control is switched; the hero where nobody is (a level without scripts).
    let hero = match paragon_script::controlled(&world.0) {
        paragon_script::OBJECT_INVALID => world.0.hero(),
        c => c,
    };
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
                // sf-objects: an inactive placeable (made hidden, level.rs) is not used, nor a
                // non-interactive one (still drawn).
                .filter(|p| p.active && interactive(p))
                .map(|p| (o.0, Vec2::new(p.position[0], p.position[1]).distance(from)))
        })
        .filter(|(_, d)| *d < 2.5)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    match nearest {
        Some((object, _)) => use_object(&mut world, &install.0, object, hero),
        None => info!("nothing to use within 2.5 m"),
    }
}

/// A placeable used by `user`: a use-object order, as a click gives it (what the user was doing
/// cleared), carried out by its walk to the placeable and EVENT_TYPE_USE to its script. The order's
/// action (the command's int 0, which GetPlaceableAction reads as the use begins) is the one the
/// placeable's state controller offers for its state (`placeable_action`).
pub fn use_object(world: &mut ScriptWorld, install: &daolib_sys::Index, object: u32, user: u32) {
    if !world.0.get(object).is_some_and(interactive) {
        info!(
            "not interactive: {}",
            world.0.get(object).map_or("?", |o| o.tag.as_str())
        );
        return;
    }
    let action = world
        .0
        .get(object)
        .and_then(|o| placeable_action(install, &o.resref, o.state.get("placeable_state").copied().unwrap_or(0)))
        .unwrap_or(0);
    // The order runs EVENT_TYPE_PLACEABLE_ONCLICK (78) at once on the user's own script (lib-agent-2's
    // reading of Orders::UseObject), the event's target the placeable and its creator the user:
    // player_core passes it on to its target (SignalEvent(GetEventTarget(ev), ev)).
    let mut click = paragon_script::EventData::new(78);
    click.target = object;
    click.creator = user;
    click.objects = vec![object];
    let at = world.0.now;
    world.0.queue_to(
        user,
        paragon_script::Queued {
            at,
            event: click,
            script: None,
        },
    );
    world.0.clear_all_commands(user);
    world.0.add_command(
        user,
        paragon_script::CommandData {
            kind: paragon_script::USE_OBJECT,
            ints: vec![action],
            objects: vec![object],
            ..paragon_script::CommandData::default()
        },
    );
    info!("use order: {}", world.0.get(object).map_or("?", |o| o.tag.as_str()));
}

/// Whether an object can be used or selected: SetObjectInteractive (676) off makes it neither, as
/// a placeable's state with no actions does (a door's Dead row), but leaves it drawn (lib-agent-2,
/// SetPlaceableState at 0x0074F9D0).
fn interactive(o: &paragon_script::Object) -> bool {
    o.state.get("interactive").copied().unwrap_or(1) != 0
}

/// A placeable's use action in a state, by its template (sf-objects; see `use_object`).
fn placeable_action(install: &daolib_sys::Index, resref: &str, state: i32) -> Option<i32> {
    // .utp/.utm: generic until DAOLib #258
    let file = install
        .read(&format!("{resref}.utp"))
        .and_then(|b| daolib_sys::Gff3::parse(&b))
        .ok()?;
    let appearance = file.int("Appearance")? as i32;
    let controller = install
        .table_cell("placeable_types.gda", appearance, "StateController")
        .ok()?
        .text()?
        .to_ascii_lowercase();
    install
        .table_number(&format!("{controller}.gda"), state, "Action0")
        .ok()
        .map(|a| a as i32)
}
