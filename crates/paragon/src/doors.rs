//! Placeables' walk-grid patches (issue #18): each placeable's patch for its state stamped into the
//! level's walk grid, and taken out and the new one stamped when its state changes, as the engine
//! does on SetPlaceableState (lib-agent-2's reading, DAOLib dev/PLACEABLES.md and #176): a closed
//! door blocks the way and an open one does not. A placeable's patches are its placeable_types row's
//! ModelName and the row's number, `<model>_<appearance>.pwk`, one a state; a state past them has
//! none.
//!
//! Each state's look is its animations, as lib-agent-2 read them (DAOLib dev/PLACEABLES.md): the
//! placeable's type's BlendTree (placeable_types; PRB_door.anb) gives its clips, found by the
//! Animations table's names with no Replacement; its StateController table (statecnt_door, ...)
//! names in cell [from][to] the clip from one state to the next and in [s][s] the state's idle. A
//! state's change plays the transition, then the idle; a placeable drawn plays its state's idle at
//! once. The clips move the model's nodes rigidly (a door's leaf about its hinge).

use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::sync::Arc;

pub struct DoorsPlugin;

impl Plugin for DoorsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (placeable_patches, placeable_looks));
    }
}

/// A placeable's nodes' rest translations, by name in lower case: what its clips' translations are
/// offsets from.
#[derive(Component)]
pub struct PlaceableRest(pub HashMap<String, Vec3>);

/// The state a placeable is shown in, and the idle that follows a transition under way.
#[derive(Component)]
struct Shown {
    state: i32,
    idle: Option<AnimationNodeIndex>,
    transition: Option<AnimationNodeIndex>,
}

/// A placeable's type's state controller table and blend tree, by its appearance.
fn controller_of(install: &daolib_sys::Index, appearance: i32) -> Option<(String, String)> {
    let text = |column: &str| {
        install
            .table_cell("placeable_types.gda", appearance, column)
            .ok()?
            .text()
            .map(str::to_ascii_lowercase)
            .filter(|t| !t.is_empty())
    };
    Some((text("StateController")?, text("BlendTree")?))
}

/// The animation of cell [from][to] of a state controller table: its state columns are named by
/// its rows' labels, in row order.
fn animation_of(install: &daolib_sys::Index, controller: &str, from: i32, to: i32) -> Option<i32> {
    let table = format!("{controller}.gda");
    let column = install.table_cell(&table, to, "Label").ok()?.text()?.to_owned();
    let id = install.table_cell(&table, from, &column).ok()?.number()? as i32;
    (id > 0).then_some(id)
}

/// A placeable's clip for an animation, as Bevy's against its nodes' rest.
fn clip_of(
    install: &daolib_sys::Index,
    tree: &str,
    animation: i32,
    rest: &HashMap<String, Vec3>,
) -> Option<AnimationClip> {
    let tree = if tree.ends_with(".anb") {
        tree.to_owned()
    } else {
        format!("{tree}.anb")
    };
    let file = install.anim_clip_in_tree(&tree, animation)?;
    let clip = crate::anim::read_clip(install, &file).ok()?;
    Some(crate::anim::bevy_clip(&clip, rest).0)
}

/// Each drawn placeable shown in its state: the state's idle at once when drawn, the transition then
/// the idle when its state changes.
#[allow(clippy::type_complexity)]
fn placeable_looks(
    mut commands: Commands,
    install: Res<crate::level::Install>,
    world: Res<ScriptWorld>,
    mut clips: ResMut<Assets<AnimationClip>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut placeables: Query<(
        Entity,
        &ScriptObject,
        &PlaceableRest,
        Option<&mut Shown>,
        Option<&mut AnimationPlayer>,
    )>,
    mut kinds: Local<HashMap<i32, Option<(String, String)>>>,
) {
    for (entity, object, rest, shown, player) in &mut placeables {
        let Some(o) = world.0.get(object.0) else { continue };
        let state = o.state.get(paragon_script::PLACEABLE_STATE).copied().unwrap_or(0);
        let seen = shown.is_some();
        // A transition played out: the idle it leads to.
        if let (Some(mut shown), Some(mut player)) = (shown, player)
            && shown.state == state
        {
            if let (Some(transition), Some(idle)) = (shown.transition, shown.idle)
                && player.animation(transition).is_none_or(|a| a.is_finished())
            {
                player.stop(transition);
                player.play(idle).repeat();
                shown.transition = None;
            }
            continue;
        }
        let Some((controller, tree)) = kinds
            .entry(o.appearance)
            .or_insert_with(|| controller_of(&install.0, o.appearance))
            .clone()
        else {
            continue;
        };
        let before = o.state.get(paragon_script::PLACEABLE_STATE_BEFORE).copied();
        let mut graph = AnimationGraph::new();
        let mut add = |animation: Option<i32>| {
            animation
                .and_then(|a| clip_of(&install.0, &tree, a, &rest.0))
                .map(|clip| graph.add_clip(clips.add(clip), 1.0, graph.root))
        };
        let idle = add(animation_of(&install.0, &controller, state, state));
        // A change seen (not the first look, which shows the state's idle at once): the transition
        // from the state it left.
        let first = !seen || before.is_none();
        let transition = before
            .filter(|b| *b != state)
            .and_then(|b| add(animation_of(&install.0, &controller, b, state)));
        let mut player = AnimationPlayer::default();
        match (transition, idle) {
            (Some(t), _) if !first => _ = player.play(t),
            (_, Some(i)) => _ = player.play(i).repeat(),
            _ => {}
        }
        commands.entity(entity).insert((
            player,
            AnimationGraphHandle(graphs.add(graph)),
            Shown {
                state,
                idle,
                transition: transition.filter(|_| !first),
            },
        ));
    }
}

/// A placeable's patches by its appearance (placeable_types' row), read once.
fn patches_of(install: &daolib_sys::Index, appearance: i32) -> Option<Arc<Vec<daolib_sys::WalkPatch>>> {
    let model = install
        .table_cell("placeable_types.gda", appearance, "ModelName")
        .ok()?
        .text()?
        .to_ascii_lowercase();
    if model.is_empty() {
        return None;
    }
    let bytes = install.read(&format!("{model}_{appearance}.pwk")).ok()?;
    daolib_sys::walk_patches(&bytes).ok().map(Arc::new)
}

/// Each drawn placeable's patch for its state, stamped once and swapped as its state changes; all
/// again when the walk grid is new (an area entered). Only an active placeable has its patch on the grid:
/// `CCPlaceable::SetActive` (0x0074F200) stamps the state's patch as it activates and takes it out as it
/// deactivates (0x0074DBA0 with remove = !active; DAOLib dev/PARTY.md, "Active"). So Ostagar's tower gate,
/// swapped by the beacon plot for its open model (SetObjectActive on both), no longer bars the way.
#[allow(clippy::type_complexity)]
fn placeable_patches(
    install: Res<crate::level::Install>,
    world: Res<ScriptWorld>,
    grid: Option<ResMut<crate::walk::Grid>>,
    placeables: Query<&ScriptObject, With<crate::interact::Usable>>,
    mut stamped: Local<HashMap<u32, (i32, Vec2, Vec2)>>,
    mut files: Local<HashMap<i32, Option<Arc<Vec<daolib_sys::WalkPatch>>>>>,
) {
    let Some(mut grid) = grid else { return };
    if grid.is_added() {
        stamped.clear();
    }
    let mut changed = 0;
    let walkable_before = grid.0.walkable_count();
    for object in &placeables {
        let Some(o) = world.0.get(object.0) else { continue };
        if o.appearance <= 0 {
            continue;
        }
        let state = o.state.get(paragon_script::PLACEABLE_STATE).copied().unwrap_or(0);
        let before = stamped.get(&object.0).copied();
        let at = Vec2::new(o.position[0], o.position[1]);
        // Its facing as a direction: GetFacing's degrees, 0 along +y turned as the models are.
        let turn = o.facing.to_radians();
        let facing = Vec2::new(-turn.sin(), turn.cos());
        // Stamped again when its place or facing changes too (the area's placeables are added to the script world
        // before their facings are set, issue #80: a door stamped square to the grid blocked the wrong cells).
        let wanted = o.active.then_some((state, at, facing));
        if before == wanted {
            continue;
        }
        let Some(patches) = files
            .entry(o.appearance)
            .or_insert_with(|| patches_of(&install.0, o.appearance))
            .clone()
        else {
            continue;
        };
        if let Some((old, old_at, old_facing)) = before
            && let Some(patch) = usize::try_from(old).ok().and_then(|i| patches.get(i))
        {
            grid.0.unstamp(object.0, patch, old_at, old_facing);
        }
        if let Some((state, at, facing)) = wanted {
            if let Some(patch) = usize::try_from(state).ok().and_then(|i| patches.get(i)) {
                grid.0.stamp(object.0, patch, at, facing);
            }
            stamped.insert(object.0, (state, at, facing));
        } else {
            stamped.remove(&object.0);
        }
        changed += 1;
    }
    if changed > 0 {
        debug!(
            "{changed} placeables' walk-grid patches stamped: {} walkable cells, were {walkable_before}",
            grid.0.walkable_count()
        );
    }
}

/// Where `user` walks to to use a placeable (`WalkGrid::use_spot`): its patch for its state, its facing turned as the
/// stamp is, the push from the user's PersonalSpace, the template's InteractRadius and a door's extra (0.25: DAOLib
/// dev/PLACEABLES.md (a), 0x0074DFB0). A placeable with no patch for its state has a circle of 4 times the user's
/// PersonalSpace for the rectangle (read in the same note; the spot on the line from the user is inferred to be that
/// radius and the push out). None where no spot is free (`COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`, -5).
pub fn use_spot(
    install: &daolib_sys::Index,
    grid: &crate::walkgrid::WalkGrid,
    target: &paragon_script::Object,
    user: Vec2,
    personal_space: f32,
) -> Option<Vec2> {
    let template = install
        .read(&format!("{}.utp", target.resref))
        .ok()
        .and_then(|b| daolib_sys::Gff3::parse(&b).ok());
    let interact = template
        .as_ref()
        .and_then(|t| t.float("InteractRadius"))
        .map_or(0.0, |r| r as f32);
    // placeable_types.BaseType 1 is a door.
    let door = install
        .table_number("placeable_types.gda", target.appearance, "BaseType")
        .is_ok_and(|b| b as i32 == 1);
    let push = personal_space + interact + if door { 0.25 } else { 0.0 };
    let at = Vec2::new(target.position[0], target.position[1]);
    let turn = target.facing.to_radians();
    let facing = Vec2::new(-turn.sin(), turn.cos());
    let state = target.state.get(paragon_script::PLACEABLE_STATE).copied().unwrap_or(0);
    let mover = crate::walkgrid::Mover::default();
    let patch = patches_of(install, target.appearance)
        .and_then(|p| usize::try_from(state).ok().and_then(|i| p.get(i).cloned()));
    match patch {
        Some(patch) => grid.use_spot(&patch, at, facing, user, push, mover),
        None => {
            let away = (user - at).normalize_or_zero();
            let spot = at + away * (4.0 * personal_space + push);
            [
                spot,
                at + facing * (4.0 * personal_space + push),
                at - facing * (4.0 * personal_space + push),
            ]
            .into_iter()
            .find(|p| grid.is_free(*p, mover.size))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walkgrid::{Mover, WalkGrid};

    /// Issue #80: Ishal's first floor with every placeable stamped as at the area's load. The doors on the way (ambush_door_02 at
    /// (29, -7), the one at (34, -19.7)) are shut (kind 7), the way from the chest room to the stairs goes through them: RequestPath answers 6 (a barred
    /// route naming the door) and the use of the stairs walks to its melee-ring spot, which is free ground.
    #[test]
    fn the_shut_door_bars_the_way_to_the_stairs_and_the_stairs_have_a_spot() {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        if !game.join("bin_ship").exists() {
            return;
        }
        let install =
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let area = crate::area::Area::read(&install, "pre410ar_tower_level_1").expect("area");
        let mut grid = WalkGrid::read(&install.read("ost001d.arl").expect("arl")).expect("grid");
        let mut stairs = None;
        let mut doors = Vec::new();
        for (id, p) in area.placeables.iter().enumerate() {
            let Some(file) = install
                .read(&format!("{}.utp", p.template))
                .ok()
                .and_then(|b| daolib_sys::Gff3::parse(&b).ok())
            else {
                continue;
            };
            let Some(appearance) = file.int("Appearance").map(|a| a as i32) else {
                continue;
            };
            let Some(patches) = patches_of(&install, appearance) else {
                continue;
            };
            let (_, _, z) = p.turn.to_euler(EulerRot::XYZ);
            let facing = Vec2::new(-z.sin(), z.cos());
            if let Some(patch) = patches.get(p.state as usize) {
                grid.stamp(id as u32, patch, Vec2::new(p.at.x, p.at.y), facing);
            }
            if p.tag == "pre410ip_to_tower2" {
                stairs = Some((p.clone(), appearance, z));
            }
            if p.tag.contains("door") && p.state == 0 {
                doors.push(id as u32);
            }
        }
        let (stairs, appearance, z) = stairs.expect("stairs");
        let mut world = paragon_script::World::default();
        let id = world.add(
            paragon_script::ObjectType::Placeable,
            &stairs.tag,
            &stairs.template,
            0,
            stairs.at.to_array(),
        );
        let object = world.get_mut(id).expect("object");
        object.appearance = appearance;
        object.facing = z.to_degrees();
        let object = &*object;
        let from = Vec2::new(16.0, -8.0);
        let spot = use_spot(&install, &grid, object, from, 0.35).expect("a spot");
        assert!(grid.is_free(spot, Mover::default().size));
        let route = grid.find_route(from, spot, Mover::default()).expect("an answer");
        let barred = route.barred.expect("answer 6");
        let (r, c) = grid.cell_of(barred);
        // The first shut door on the way (ambush_door_02, then the first floor's own at (34, -19.7)).
        assert!(
            grid.stamper(r, c).is_some_and(|d| doors.contains(&d)),
            "{:?}",
            grid.stamper(r, c)
        );
    }
}
