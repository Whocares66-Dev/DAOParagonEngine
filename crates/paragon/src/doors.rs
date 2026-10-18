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
    let clip = install.read(&file).and_then(|b| daolib_sys::Clip::parse(&b)).ok()?;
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
/// again when the walk grid is new (an area entered).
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
        if before.is_some_and(|(s, _, _)| s == state) {
            continue;
        }
        let Some(patches) = files
            .entry(o.appearance)
            .or_insert_with(|| patches_of(&install.0, o.appearance))
            .clone()
        else {
            continue;
        };
        let at = Vec2::new(o.position[0], o.position[1]);
        // Its facing as a direction: GetFacing's degrees, 0 along +y turned as the models are.
        let turn = o.facing.to_radians();
        let facing = Vec2::new(-turn.sin(), turn.cos());
        if let Some((old, old_at, old_facing)) = before
            && let Some(patch) = usize::try_from(old).ok().and_then(|i| patches.get(i))
        {
            grid.0.unstamp(patch, old_at, old_facing);
        }
        if let Some(patch) = usize::try_from(state).ok().and_then(|i| patches.get(i)) {
            grid.0.stamp(patch, at, facing);
        }
        stamped.insert(object.0, (state, at, facing));
        changed += 1;
    }
    if changed > 0 {
        debug!(
            "{changed} placeables' walk-grid patches stamped: {} walkable cells, were {walkable_before}",
            grid.0.walkable_count()
        );
    }
}
