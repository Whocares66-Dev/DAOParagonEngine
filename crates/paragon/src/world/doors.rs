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

use crate::render::material_fade::{CameraFaded, FadeAssets, FadeMode};
use crate::render::render_path::PathMaterials;
use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::sync::Arc;

pub struct DoorsPlugin;

impl Plugin for DoorsPlugin {
    fn build(&self, app: &mut App) {
        // A state's patch is swapped as the state is set (SetPlaceableState 0x0074F9D0 stamps the new patch in the call,
        // DAOLib dev/PLACEABLES.md (b)): so after the event pass that runs the placeables' scripts (AIMaster::Update comes
        // first in the world pass, 0x0064B010) and before the creatures' commands step, whose path searches read it. A
        // door a use opened is open to the search of the command that follows the use on the next update (#263).
        app.add_systems(
            Update,
            (
                placeable_patches
                    .after(crate::scripting::run_scripts)
                    .before(crate::scripting::commands::carry_out),
                placeable_looks,
                trap_counts.after(placeable_patches),
            ),
        );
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

/// A placeable's clip for an animation, as Bevy's against its nodes' rest; with `sounds`, its PlaceableSound events (a
/// transition's: the state's idle loops, and a door's `open` idle names ClosedToOpened at 0 s as its `closetoopen` does, so
/// only the change sounds; inferred).
fn clip_of(
    install: &daolib_sys::Index,
    tree: &str,
    animation: i32,
    rest: &HashMap<String, Vec3>,
    sounds: bool,
) -> Option<AnimationClip> {
    let tree = if tree.ends_with(".anb") {
        tree.to_owned()
    } else {
        format!("{tree}.anb")
    };
    let file = install.anim_clip_in_tree(&tree, animation)?;
    let clip = crate::creature::anim::read_clip(install, &file).ok()?;
    let mut made = crate::creature::anim::bevy_clip(&clip, rest);
    if sounds {
        crate::audio::creature_sound::add_placeable_events(install, &file, &mut made);
    }
    Some(made)
}

/// Each drawn placeable shown in its state: the state's idle at once when drawn, the transition then
/// the idle when its state changes.
#[allow(clippy::type_complexity)]
fn placeable_looks(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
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
        let mut add = |animation: Option<i32>, sounds: bool| {
            animation
                .and_then(|a| clip_of(&install.0, &tree, a, &rest.0, sounds))
                .map(|clip| graph.add_clip(clips.add(clip), 1.0, graph.root))
        };
        let idle = add(animation_of(&install.0, &controller, state, state), false);
        // A change seen (not the first look, which shows the state's idle at once): the transition
        // from the state it left.
        let first = !seen || before.is_none();
        let transition = before
            .filter(|b| *b != state)
            .and_then(|b| add(animation_of(&install.0, &controller, b, state), true));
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

/// Whether the engine ever puts a placeable of this appearance on the walk grid: `CCPlaceable::ApplyWalkPatch`
/// (0x0074DBA0) does nothing when bit 0 (Items) of +0x6D8 is set and +0x638 (BaseType) is not 1, a door. +0x6D8 is -1
/// (bit 0 set) from creation; `CCPlaceable::AddToScene` (0x0074F7A0), while it is still -1, with the row's
/// EnableCollisionEvent read and the model's physics object there, sets it to the OR of the shapes' groups masks
/// (PhysicsObject slot 0x50; DAOLib dev/COLLISION.md section 2, dev/PLACEABLES.md) and stamps the state's patch
/// (0x0074F867, no active test: an inactive placeable is stamped then and `SetActive` 0x0074F200 takes it off, the end
/// that `placeable_patches` reaches by not stamping an inactive one). A non-door's is changed no more (only a door's
/// state rewrites its shapes' masks, 0x0074D350). So a model one of whose `.phy` shapes has `MMHShapeCollisionMaskItems`
/// (a corpse, a bone pile, a coin bag) never has its `.pwk` stamped, in any state, and a door always may. A tripwire's
/// posts and an oil barrel are Placeables and Nonwalkable (0x81000004) and stamp (#281). A model with no `.phy` has no
/// physics object, so +0x6D8 stays -1 and it never stamps (no appearance with a `.pwk` lacks a `.phy` in the install).
/// INFERRED: that a `.phy` whose shapes' masks are all 0 makes a physics object, and so stamps.
fn stamps(install: &daolib_sys::Index, appearance: i32) -> bool {
    if crate::movement::ground::is_door(install, appearance) {
        return true;
    }
    let Some(model) = install
        .table_cell("placeable_types.gda", appearance, "ModelName")
        .ok()
        .and_then(|c| c.text().map(str::to_ascii_lowercase))
    else {
        return false;
    };
    install
        .read(&format!("{model}.phy"))
        .ok()
        .is_some_and(|phy| stamps_with(daolib_sys::physics_shapes(&phy).iter().map(|s| s.mask)))
}

/// The test of [`stamps`] over a non-door's shapes' masks: +0x6D8, their OR, without bit 0 (Items).
fn stamps_with(masks: impl Iterator<Item = u32>) -> bool {
    masks.fold(0, |m, s| m | s) & 1 == 0
}

/// A placeable's patches as the grid gets them: [`patches_of`] where the appearance [`stamps`], none where it never does.
fn grid_patches_of(install: &daolib_sys::Index, appearance: i32) -> Option<Arc<Vec<daolib_sys::WalkPatch>>> {
    patches_of(install, appearance).filter(|_| stamps(install, appearance))
}

/// A detected trap's patch counted into the walk grid's placeable counter (bits 4-5), and taken off when it is undetected
/// (`CCPlaceable::ForScript_SetTrapDetected` 0x0074FBD0 -> 0x0074E5E0 / 0x0074E640 -> `StampPlaceablePatch` 0x00A46E60;
/// SETTRAPDETECTED 0x0065A740 calls it with force 0;). The count follows the "trap_detected"
/// state: made when it is set and the grid has none, lifted when it is clear. A grid read again has none, so a detected
/// trap is counted anew: slot 87 (0x007500D0) re-applies the flag with force 1, taken as run when the area's placeables
/// are put in (INFERRED, #169: its caller is unread). A sprung trap (`WalkGrid::spring_trap`) stays off until undetected.
/// The patch is the state's (+0x658); area-of-effect objects' counts (0x007E6375) are not made (one reading only).
fn trap_counts(
    install: Res<crate::world::level::Install>,
    world: Res<ScriptWorld>,
    grid: Option<ResMut<crate::movement::walk::Grid>>,
    placeables: Query<&ScriptObject, With<crate::world::interact::Usable>>,
    mut files: Local<HashMap<i32, Option<Arc<Vec<daolib_sys::WalkPatch>>>>>,
) {
    let Some(mut grid) = grid else { return };
    let mut patch_of = |appearance: i32, state: i32| {
        files
            .entry(appearance)
            .or_insert_with(|| grid_patches_of(&install.0, appearance))
            .as_ref()
            .and_then(|p| usize::try_from(state).ok().and_then(|i| p.get(i).cloned()))
    };
    for object in &placeables {
        let Some(o) = world.0.get(object.0) else { continue };
        let detected = o.state.get("trap_detected").copied().unwrap_or(0) != 0;
        let counted = grid.0.trap_count(object.0);
        if detected && counted.is_none() && !grid.0.trap_sprung(object.0) && o.appearance > 0 {
            let state = o.state.get(paragon_script::PLACEABLE_STATE).copied().unwrap_or(0);
            let Some(patch) = patch_of(o.appearance, state) else {
                continue;
            };
            let turn = o.facing.to_radians();
            let stamp = crate::movement::walkgrid::PlaceableStamp {
                appearance: o.appearance,
                state,
                at: Vec2::new(o.position[0], o.position[1]),
                facing: Vec2::new(-turn.sin(), turn.cos()),
            };
            grid.0.count_trap(object.0, stamp, &patch);
        } else if !detected && (counted.is_some() || grid.0.trap_sprung(object.0)) {
            let patch = counted.and_then(|c| patch_of(c.appearance, c.state));
            match patch {
                Some(patch) => grid.0.uncount_trap(object.0, &patch),
                None => grid.0.forget_trap(object.0),
            }
        }
    }
}

/// Whether a placeable's walk patch is taken out for being dead: `CCPlaceable::SetCurrentHealth` (slot 73) with health
/// at or below 0 and a type that is not RemoveWhenDead takes the state's patch out (ApplyWalkPatch flag 1;
/// one that is removed when dead keeps it until it is destroyed, `remove_when_dead_due`).
/// The engine acts on the call; here the state's health stands for it, and only a placeable with a maximum health
/// (the template's, `max_health`) can be dead, so that one whose template gives it none is not unstamped at spawn
/// (INFERRED, #169: `Placeable_HandleSpawned`'s raising of the maximum is read only as the area.rs comment has it).
fn patch_lost_dead(o: &paragon_script::Object, removed_when_dead: impl FnOnce() -> bool) -> bool {
    o.state.get("max_health").is_some_and(|&m| m >= 1)
        && o.state.get("health").copied().unwrap_or(0) < 1
        && !removed_when_dead()
}

/// Each drawn placeable's patch for its state, stamped once and swapped as its state changes; all
/// again when the walk grid is new (an area entered or returned to, a save loaded: the grid keeps the record of what is on it,
/// `WalkGrid::placeable_stamp`, so a grid read again has none, whatever Bevy's change ticks say of the resource; issues #213,
/// #248: the engine's placeable stamps its state's patch into the area it is put in, 0x00750B10 calling 0x0074DBA0(+0x658, 0)
/// when active). Only an active placeable has its patch on the grid:
/// `CCPlaceable::SetActive` (0x0074F200) stamps the state's patch as it activates and takes it out as it
/// deactivates (0x0074DBA0 with remove = !active; DAOLib dev/PARTY.md, "Active"). So Ostagar's tower gate,
/// swapped by the beacon plot for its open model (SetObjectActive on both), no longer bars the way. Only an appearance
/// that [`stamps`] is put on the grid at all (0x0074DBA0's +0x6D8 test).
#[allow(clippy::type_complexity)]
fn placeable_patches(
    install: Res<crate::world::level::Install>,
    world: Res<ScriptWorld>,
    grid: Option<ResMut<crate::movement::walk::Grid>>,
    placeables: Query<&ScriptObject, With<crate::world::interact::Usable>>,
    mut files: Local<HashMap<i32, Option<Arc<Vec<daolib_sys::WalkPatch>>>>>,
) {
    let Some(mut grid) = grid else { return };
    let mut patch_of = |appearance: i32, state: i32| {
        files
            .entry(appearance)
            .or_insert_with(|| grid_patches_of(&install.0, appearance))
            .clone()
            .map(|p| usize::try_from(state).ok().and_then(|i| p.get(i).cloned()))
    };
    let mut changed = 0;
    let walkable_before = grid.0.walkable_count();
    // A destroyed placeable (DestroyObject: the bhm700 brick wall the cannon breaks) leaves no patch on the
    // grid: DestroyObject -> event 0xB (0x00698A50) -> CCPlaceable +0xFC (0x00750A60), which takes the current
    // state's patch out (0x0074DBA0 with remove = 1, at 0x00750AB9) before the area's remove (DAOLib
    // dev/PLACEABLES.md:216). Taken here once the object is gone from the world, the stamp the grid kept being
    // the state it had. The guards (+0x6D8 bit 0 with +0x638 != 1; health <= 0 with 0x0074D1B0) and the
    // event's +0x2BC test are unread and not modelled; a state past the patch count, or with no patch,
    // does nothing, as there.
    let gone: Vec<u32> = grid
        .0
        .stamped_placeables()
        .filter(|id| world.0.get(*id).is_none())
        .collect();
    for id in gone {
        let old = grid
            .0
            .placeable_stamp(id)
            .and_then(|s| patch_of(s.appearance, s.state))
            .flatten();
        grid.0.unstamp_placeable(id, old.as_ref());
        changed += 1;
    }
    for object in &placeables {
        let Some(o) = world.0.get(object.0) else { continue };
        if o.appearance <= 0 {
            continue;
        }
        let state = o.state.get(paragon_script::PLACEABLE_STATE).copied().unwrap_or(0);
        let before = grid.0.placeable_stamp(object.0);
        let at = Vec2::new(o.position[0], o.position[1]);
        // Its facing as a direction: GetFacing's degrees, 0 along +y turned as the models are.
        let turn = o.facing.to_radians();
        let facing = Vec2::new(-turn.sin(), turn.cos());
        // Stamped again when its place or facing changes too (the area's placeables are added to the script world
        // before their facings are set, issue #80: a door stamped square to the grid blocked the wrong cells).
        // A dead placeable of a type that stays has its patch taken out (SetCurrentHealth, health <= 0: ApplyWalkPatch
        // flag 1, GOG 0x0074E640's removal), as an inactive one has.
        let dead = patch_lost_dead(o, || {
            install
                .0
                .table_number("placeable_types.gda", o.appearance, "RemoveWhenDead")
                .is_ok_and(|n| n != 0.0)
        });
        let wanted = (o.active && !dead).then_some(crate::movement::walkgrid::PlaceableStamp {
            appearance: o.appearance,
            state,
            at,
            facing,
        });
        if before == wanted {
            continue;
        }
        // A placeable whose appearance has no patches is never put on the grid.
        let Some(patch) = patch_of(o.appearance, state) else {
            continue;
        };
        if let Some(old) = before {
            let patch = patch_of(old.appearance, old.state).flatten();
            grid.0.unstamp_placeable(object.0, patch.as_ref());
        }
        if let Some(stamp) = wanted {
            grid.0.stamp_placeable(object.0, stamp, patch.as_ref());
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

/// A placeable's aim point, `CCPlaceable` slot 29 (`0x0074D580`, the point `Combat::LineOfSight` `0x0067C750` rays to; DAOLib
/// dev/PLACEABLES.md, "The placeable's aim point"): its place; but with a model whose node 1 exists, that node's carried origin
/// (the point (0, 0, 0, 1) through the node, `node`) divided by its w (`0x00452EF0`, `0x004D4650`) REPLACES the place, it is not
/// added to it. Which node node 1 is (the model tree's second) and whether its transform is world-space are [I]; the host keeps
/// no placeable's nodes for the script world, so the callers pass none.
pub fn aim_point(position: [f32; 3], node: Option<[f32; 4]>) -> [f32; 3] {
    match node {
        // The division is skipped when |w| is under a small constant (`0x00B190A4`, its value not read: tiny here).
        Some([x, y, z, w]) if w.abs() >= 1e-6 => [x / w, y / w, z / w],
        Some([x, y, z, _]) => [x, y, z],
        None => position,
    }
}

/// Where `user` walks to to use a placeable: its melee-ring spot (`WalkGrid::use_spot`, 0x0074F240 over 0x0074DFB0,
/// DAOLib dev/PLACEABLES.md (a)), from its patch for its state, its facing turned as the stamp is, the user's
/// PersonalSpace, the template's InteractRadius and, for a door, its extra and its line of sight to each spot (the
/// level's collision `ground`, `Ground::placeable_clear`; none where the area has no collision). A placeable with no patch
/// for its state has a circle of 4 times the user's PersonalSpace for the rectangle (read at 0x0074F240: the user
/// within that radius stays, else the spot is on the line from the centre to the user at that radius), the one spot
/// then tried (free, and seen for a door), then GetSafeLocation about the centre to 1.5 m + PersonalSpace +
/// InteractRadius (the patch's half diagonal, which sets this reach, is 0 with no patch). None where no spot is
/// found (`COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`, -5).
pub fn use_spot(
    install: &daolib_sys::Index,
    grid: &crate::movement::walkgrid::WalkGrid,
    target: &paragon_script::Object,
    ground: Option<&crate::movement::ground::Ground>,
    user: Vec3,
    personal_space: f32,
    retry: bool,
) -> Option<Vec2> {
    // The template's InteractRadius: in no .utp of the install (core's Placeable schema has no field for it, and
    // crates/daolib-sys/tests/templates.rs finds none), so 0.
    let interact = 0.0;
    // placeable_types.BaseType 1 is a door.
    let door = install
        .table_number("placeable_types.gda", target.appearance, "BaseType")
        .is_ok_and(|b| b as i32 == 1);
    let ring = crate::movement::walkgrid::UseRing {
        personal_space,
        interact,
        door,
        retry,
    };
    let at = Vec2::new(target.position[0], target.position[1]);
    let turn = target.facing.to_radians();
    let facing = Vec2::new(-turn.sin(), turn.cos());
    let state = target.state.get(paragon_script::PLACEABLE_STATE).copied().unwrap_or(0);
    let mover = crate::movement::walkgrid::Mover::default();
    // Combat::LineOfSight (0x0067C750) from a spot to the placeable: the user's eye over the spot's ground height (the
    // walk grid's cell height, 0x0073DE20) to the placeable's place. The user's eye is the head bone's height (1.75
    // with none, 0x006A1A30); the placeable's aim point is `CCPlaceable` slot 29 (0x0074D580, DAOLib dev/PLACEABLES.md,
    // "The placeable's aim point"): [`aim_point`], the host carrying no model node for a placeable, so its place.
    let aim = aim_point(target.position, None);
    let sees = |p: Vec2| {
        let Some(ground) = ground else { return true };
        let (row, column) = grid.cell_of(p);
        let from = [p.x, p.y, grid.height(row, column) + paragon_script::EYE_HEIGHT];
        ground.placeable_clear(from, aim, target.id)
    };
    let patch = patches_of(install, target.appearance)
        .and_then(|p| usize::try_from(state).ok().and_then(|i| p.get(i).cloned()));
    let user_at = user.truncate();
    match patch {
        Some(patch) => grid.use_spot(
            &patch,
            at,
            facing,
            user_at,
            user.z - target.position[2],
            ring,
            mover,
            &sees,
        ),
        None => {
            let radius = 4.0 * personal_space;
            let spot = if user_at.distance(at) <= radius {
                user_at
            } else {
                at + (user_at - at).normalize_or_zero() * radius
            };
            (!retry && grid.is_free(spot, mover.stamp_radius()) && (!door || sees(spot)))
                .then(|| grid.get_safe_location(spot, 0.0, if door { 1.5 } else { 3.0 }, mover, true))
                .flatten()
                .or_else(|| grid.get_safe_location(at, 0.0, 1.5 + personal_space + interact, mover, false))
        }
    }
}

/// An open door's opacity, the model's alpha 0x0074E850 gives it (GOG 1.05; DAOLib dev/PLACEABLES.md): only for a
/// placeable whose BaseType (+0x638) is 1, 1.0 while its state blocks (`DoorBlocks`, 0x0074BCC0) and 0.6 (0x00C0CBC8)
/// when it does not, unless the game mode is 4 or 5 (a conversation or a cutscene: 0x006403F0 hands it the mode's own
/// test as the argument and applies it to every placeable as one begins or ends), when it is 1.0. The slot called
/// (+0x5C of the model, +0x70) is inferred to be the model's opacity: the game's own draw of Redcliffe's open gate
/// (state 2) is a blended Prop1 with mml_fOpacityMultiplier 0.6, and 1.0 opaque with the gate shut (Eluvian's
/// frame_capture, 2026-10-24). Drawn as the cut-away meshes are (`FadeAssets`).
const OPEN_DOOR_ALPHA: f32 = 0.6;

#[allow(clippy::type_complexity)]
pub(crate) fn fade_doors(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    scene: crate::camera::Scene,
    placeables: Query<(Entity, &crate::scripting::ScriptObject), With<PlaceableRest>>,
    children: Query<&Children>,
    mut meshes: Query<(&mut PathMaterials, Option<&CameraFaded>)>,
    mut assets: FadeAssets,
    mut doors: Local<HashMap<i32, bool>>,
    mut given: Local<HashMap<Entity, f32>>,
) {
    let on = scene.on();
    for (entity, object) in &placeables {
        let Some(o) = scene.world.0.get(object.0) else { continue };
        let door = *doors
            .entry(o.appearance)
            .or_insert_with(|| crate::movement::ground::is_door(&install.0, o.appearance));
        if !door {
            continue;
        }
        let state = o.state.get(paragon_script::PLACEABLE_STATE).copied().unwrap_or(0);
        let blocks =
            o.active && crate::scripting::install_data::placeable_blocks(&install.0, o.appearance, state) == Some(true);
        let alpha = if blocks || on { 1.0 } else { OPEN_DOOR_ALPHA };
        if given.get(&entity).copied().unwrap_or(1.0) == alpha {
            continue;
        }
        for part in children.iter_descendants(entity) {
            if let Ok((mut materials, faded)) = meshes.get_mut(part) {
                assets.set(&mut commands, part, &mut materials, faded, alpha, FadeMode::Model);
            }
        }
        given.insert(entity, alpha);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movement::walkgrid::{Mover, WalkGrid};

    /// A placeable at 0 health whose type stays loses its patch (SetCurrentHealth); one removed when dead, one
    /// alive, and one with no maximum health (never a damageable) keep it.
    #[test]
    fn a_dead_placeable_that_stays_loses_its_patch() {
        let mut world = paragon_script::World::default();
        let id = world.add(paragon_script::ObjectType::Placeable, "p", "p", 0, [0.0; 3]);
        let o = world.get_mut(id).unwrap();
        o.state.insert("max_health", 10);
        o.state.insert("health", 0);
        assert!(patch_lost_dead(world.get(id).unwrap(), || false));
        assert!(!patch_lost_dead(world.get(id).unwrap(), || true));
        world.get_mut(id).unwrap().state.insert("health", 4);
        assert!(!patch_lost_dead(world.get(id).unwrap(), || false));
        let o = world.get_mut(id).unwrap();
        o.state.insert("health", 0);
        o.state.remove("max_health");
        assert!(!patch_lost_dead(world.get(id).unwrap(), || false));
    }

    /// On the real grid: the Circle tower basement's shut door (#213), killed, leaves the grid; detected as a trap, its
    /// cells are counted, and undetected they are not.
    #[test]
    fn a_killed_door_leaves_the_grid_and_a_detected_trap_is_counted() {
        let Some((mut app, _bare, _)) = area_on_grid("bhm700ar_tower_basement") else {
            return;
        };
        app.add_systems(Update, trap_counts.after(placeable_patches));
        let id = {
            let world = &app.world().resource::<ScriptWorld>().0;
            world
                .ids()
                .into_iter()
                .filter_map(|id| world.get(id))
                .find(|o| {
                    o.resref == "genip_door_tev_lrg"
                        && Vec2::new(o.position[0], o.position[1]).distance(Vec2::new(-19.2, -12.0)) < 0.5
                })
                .expect("the door")
                .id
        };
        let grid = |app: &App| app.world().resource::<crate::movement::walk::Grid>().0.clone();
        // Detected: counted; undetected: not.
        let set = |app: &mut App, key: &'static str, value: i32| {
            app.world_mut()
                .resource_mut::<ScriptWorld>()
                .0
                .get_mut(id)
                .unwrap()
                .state
                .insert(key, value);
            app.update();
        };
        set(&mut app, "trap_detected", 1);
        assert!(grid(&app).trap_count(id).is_some());
        set(&mut app, "trap_detected", 0);
        assert!(grid(&app).trap_count(id).is_none());
        // Dead and staying: the patch is out.
        let appearance = app.world().resource::<ScriptWorld>().0.get(id).unwrap().appearance;
        let install = app.world().resource::<crate::world::level::Install>().0.clone();
        if install
            .table_number("placeable_types.gda", appearance, "RemoveWhenDead")
            .is_ok_and(|n| n != 0.0)
        {
            return;
        }
        assert!(grid(&app).placeable_stamp(id).is_some());
        set(&mut app, "max_health", 10);
        set(&mut app, "health", 0);
        assert!(grid(&app).placeable_stamp(id).is_none());
    }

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
        let area = crate::world::area::Area::read(&install, "pre410ar_tower_level_1").expect("area");
        let mut grid = WalkGrid::read(&install.read("ost001d.arl").expect("arl")).expect("grid");
        let mut stairs = None;
        let mut doors = Vec::new();
        for (id, p) in area.placeables.iter().enumerate() {
            let Some(appearance) = crate::world::area::placeable_appearance(&install, &p.template) else {
                continue;
            };
            let Some(patches) = grid_patches_of(&install, appearance) else {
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
        let spot = use_spot(&install, &grid, object, None, from.extend(stairs.at.z), 0.35, false).expect("a spot");
        assert!(grid.is_free(spot, Mover::default().stamp_radius()));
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

    /// An area's walk grid with every placeable stamped as at the area's load (the survey below).
    fn stamped_grid(area_name: &str) -> Option<WalkGrid> {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        if !game.join("bin_ship").exists() {
            return None;
        }
        let install =
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let area = crate::world::area::Area::read(&install, area_name).expect("area");
        let mut grid = WalkGrid::read(&install.read(&format!("{}.arl", area.layout)).expect("arl")).expect("grid");
        for (id, p) in area.placeables.iter().enumerate() {
            let Some(appearance) = crate::world::area::placeable_appearance(&install, &p.template) else {
                continue;
            };
            let (_, _, z) = p.turn.to_euler(EulerRot::XYZ);
            // The states the running game's saved placeables are in, where they are not the area file's:
            // `PARAGON_SURVEY_STATES="tag=state,tag=state"`.
            let state = std::env::var("PARAGON_SURVEY_STATES")
                .ok()
                .and_then(|l| {
                    l.split(',')
                        .filter_map(|kv| kv.split_once('='))
                        .find(|(t, _)| *t == p.tag)
                        .and_then(|(_, v)| v.parse::<i32>().ok())
                })
                .unwrap_or(p.state);
            if let Some(patch) = grid_patches_of(&install, appearance).and_then(|v| v.get(state as usize).cloned()) {
                grid.stamp(id as u32, &patch, p.at.truncate(), Vec2::new(-z.sin(), z.cos()));
            }
        }
        // `PARAGON_SURVEY_CREATURES=1`: the area's creatures standing where it places them, stamped as the engine does (#130),
        // for the vanilla samples that were taken with creatures about.
        if std::env::var_os("PARAGON_SURVEY_CREATURES").is_some() {
            let data = crate::scripting::install_data::InstallData::new(&install, None);
            for (id, c) in area.creatures.iter().enumerate().filter(|(_, c)| c.active) {
                let appearance = install
                    .read(&format!("{}.utc", c.template))
                    .ok()
                    .and_then(|b| daolib_sys::Creature::parse(&b).ok())
                    .and_then(|f| f.int(daolib_sys::CreatureInt::AppearanceType))
                    .map_or(0, |a| a as i32);
                grid.place_creature(
                    1_000_000 + id as u32,
                    crate::movement::walkgrid::CreatureStamp {
                        position: c.at.truncate(),
                        personal_space: paragon_script::per_space_of(Some(&data), appearance),
                        ghost: false,
                        soft: false,
                    },
                );
            }
        }
        Some(grid)
    }

    /// Issue #98: Ishal's third floor, the hero arriving at (7.9, -7.9) in a part whose one way on is the shut door at
    /// (-20.4, 35.3), a diagonal door the straight line from the hero meets along its length. The line puts the first spot
    /// beyond the door's end, on the side the hero cannot reach without crossing the door, so the walk to it is barred by
    /// the door itself (answer 6 naming it); ApproachMelee's second ask (`retry`, 0x0074F240's 5th argument) takes the
    /// far side's spot, which the hero reaches.
    #[test]
    fn a_door_that_bars_the_walk_to_its_near_spot_is_used_from_its_far_side() {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        if !game.join("bin_ship").exists() {
            return;
        }
        let install =
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let area = crate::world::area::Area::read(&install, "pre430ar_tower_level_3").expect("area");
        let grid = stamped_grid("pre430ar_tower_level_3").expect("grid");
        let ground = crate::movement::ground::Ground::read(&install, &area.layout);
        let from = Vec2::new(7.9, -7.9);
        let (index, p) = area
            .placeables
            .iter()
            .enumerate()
            .find(|(_, p)| (p.at.x + 20.4).abs() < 0.1 && (p.at.y - 35.3).abs() < 0.1)
            .expect("the door");
        let appearance = crate::world::area::placeable_appearance(&install, &p.template).expect("appearance");
        let (_, _, z) = p.turn.to_euler(EulerRot::XYZ);
        let mut world = paragon_script::World::default();
        let id = world.add(
            paragon_script::ObjectType::Placeable,
            &p.tag,
            &p.template,
            0,
            p.at.to_array(),
        );
        let object = world.get_mut(id).expect("object");
        object.appearance = appearance;
        object.facing = z.to_degrees();
        let object = &*object;
        let spot =
            |retry| use_spot(&install, &grid, object, ground.as_ref(), from.extend(0.0), 0.35, retry).expect("a spot");
        let (near, far) = (spot(false), spot(true));
        let bar = grid
            .find_route(from, near, Mover::default())
            .and_then(|r| r.barred)
            .expect("the near spot is barred");
        let (r, c) = grid.cell_of(bar);
        assert_eq!(grid.stamper(r, c), Some(index as u32), "the door itself bars it");
        let route = grid
            .find_route(from, far, Mover::default())
            .expect("a route to the far side");
        assert!(route.barred.is_none() && route.points.len() >= 2, "{far:?}");
        assert!(near.distance(far) > 1.0, "{near:?} {far:?}");
    }

    /// Issue #96 survey of the engine's searches against ours, `PARAGON_SURVEY=<area>` with the rest of the switches in
    /// the test (`cargo test -p paragon path_survey -- --ignored --nocapture`): `PARAGON_SURVEY_DUMP=<json>` writes
    /// sample goals for Eluvian's `geometry` with `walk` to be asked (over the grid's free cells, `PARAGON_SURVEY_STRIDE`
    /// cells apart, from `PARAGON_SURVEY_FROM="x,y"`); `PARAGON_SURVEY_RAW` measures the search's cells, not the smoothed path (the engine's passes, walksmooth.rs);
    /// `PARAGON_SURVEY_SIZE` gives the walker's personal space, `PARAGON_SURVEY_MAP="x0,y0,x1,y1"` prints the kinds of a window and
    /// `PARAGON_SURVEY_POINTS` the points of each walk that differs; `PARAGON_SURVEY_ALL` also runs the first level alone and the flat search; `PARAGON_SURVEY_IN=<json>` reads what the engine answered (rows of
    /// `to`, `from`, `result`, `length`, `reached`) and prints each beside this search's route.
    /// `PARAGON_RING_DUMP=<area>,<out.json>,x0,y0,x1,y1`: the walk grid's kinds over a window (the area's placeables stamped as
    /// [`stamped_grid`] does), for rebuilding a melee ring offline at a recorded fight's positions (#213): the cell size, the
    /// base, and each cell's (row, column, middle, kind) whose middle is in the window.
    #[test]
    #[ignore = "reads the install and writes"]
    fn ring_grid_dump() {
        let Ok(spec) = std::env::var("PARAGON_RING_DUMP") else {
            return;
        };
        let parts: Vec<&str> = spec.split(',').collect();
        let Some(grid) = stamped_grid(parts[0]) else {
            return;
        };
        let v: Vec<f32> = parts[2..].iter().filter_map(|t| t.parse().ok()).collect();
        let (low, high) = (grid.cell_of(Vec2::new(v[0], v[1])), grid.cell_of(Vec2::new(v[2], v[3])));
        let mut cells = Vec::new();
        for row in low.0..=high.0 {
            for column in low.1..=high.1 {
                let m = grid.centre(row, column).truncate();
                cells.push(serde_json::json!([row, column, m.x, m.y, grid.kind(row, column)]));
            }
        }
        let out = serde_json::json!({ "cell": grid.cell, "base": [grid.base.x, grid.base.y], "cells": cells });
        std::fs::write(parts[1], out.to_string()).expect("write");
        println!("{} cells", cells.len());
    }

    /// #266: Redcliffe castle's dungeon is two parts, no walkable cell between y 12 and 41. A move from Jowan's cells toward
    /// the courtyard door finds no route, and RequestPath's last fallback, WalkLine (0x00685920) through the level's shapes,
    /// meets the walls between: no path (answer 5). With no shapes the line is clear, as the engine's is with no physics
    /// world (0x006851D0), and the two points are the path.
    #[test]
    fn the_last_fallback_line_is_stopped_by_the_dungeon_walls() {
        let Some(grid) = stamped_grid("arl210ar_castle_dungeon") else {
            return;
        };
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        let install =
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let layout = crate::world::area::Area::read(&install, "arl210ar_castle_dungeon")
            .expect("area")
            .layout;
        let scene = crate::movement::ground::Ground::read(&install, &layout).expect("scene");
        assert!(grid.clearance > 0.0, "the layout's AreaGridClearance");
        let (from, to) = (Vec2::new(-15.4, 44.5), Vec2::new(3.9, 8.0));
        assert!(grid.find_route_on(from, to, Mover::default(), Some(&scene)).is_none());
        // The ends are within 0.5 m of a height, so it is the line that refuses the fallback.
        let z = |p: Vec2| scene.height([p.x, p.y, grid.ground(p)]);
        assert!((z(from) - z(to)).abs() <= 0.5);
        assert!(!scene.walk_line(
            from.extend(z(from)),
            to.extend(z(to)),
            Mover::default().stamp_radius(),
            grid.clearance
        ));
        let bare = grid.find_route_on(from, to, Mover::default(), None).expect("the line");
        assert_eq!(bare.points.len(), 2);
    }

    #[test]
    #[ignore = "reads the install and prints"]
    fn path_survey() {
        let Ok(name) = std::env::var("PARAGON_SURVEY") else {
            return;
        };
        let Some(grid) = stamped_grid(&name) else {
            return;
        };
        // The level's own shapes for the last fallback's physics line (no placeable's shapes added).
        let scene = {
            let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
            let install = daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index")))
                .expect("index");
            let layout = crate::world::area::Area::read(&install, &name).expect("area").layout;
            crate::movement::ground::Ground::read(&install, &layout)
        };
        if let Ok(out) = std::env::var("PARAGON_SURVEY_DUMP") {
            let stride: i32 = std::env::var("PARAGON_SURVEY_STRIDE")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(40);
            let mut goals = Vec::new();
            for r in (0..grid.rows).step_by(stride as usize) {
                for c in (0..grid.columns).step_by(stride as usize) {
                    if grid.kind(r, c) < 5 {
                        let at = grid.centre(r, c);
                        goals.push([at.x, at.y, at.z]);
                    }
                }
            }
            std::fs::write(out, serde_json::to_string(&goals).expect("json")).expect("write");
            println!("{} goals", goals.len());
            return;
        }
        let rows: Vec<serde_json::Value> = serde_json::from_str(
            &std::fs::read_to_string(std::env::var("PARAGON_SURVEY_IN").expect("input")).expect("read"),
        )
        .expect("json");
        let xy = |v: &serde_json::Value| {
            Vec2::new(
                v["x"].as_f64().unwrap_or(0.0) as f32,
                v["y"].as_f64().unwrap_or(0.0) as f32,
            )
        };
        // The same grid with no coarse level: the search as one fine A* over the whole grid, for the comparison.
        let mut flat = grid.clone();
        std::sync::Arc::make_mut(&mut flat.levels).clear();
        // And with the first coarse level only, as the search was before the second level (#96).
        let mut first = grid.clone();
        std::sync::Arc::make_mut(&mut first.levels).truncate(1);
        // The length a found path may differ from the engine's by, as a fraction (`PARAGON_SURVEY_TOL`, 0.1).
        let tolerance: f32 = std::env::var("PARAGON_SURVEY_TOL")
            .ok()
            .and_then(|t| t.parse().ok())
            .unwrap_or(0.1);
        println!("levels: {} cell {} base {:?}", grid.levels.len(), grid.cell, grid.base);
        // PARAGON_SURVEY_ALL also runs the first level alone and the one flat search, for the comparison.
        let all = std::env::var("PARAGON_SURVEY_ALL").is_ok();
        // PARAGON_SURVEY_MAP="x0,y0,x1,y1" prints the kinds of the cells in that window, north first.
        if let Ok(w) = std::env::var("PARAGON_SURVEY_MAP") {
            let v: Vec<f32> = w.split(',').filter_map(|t| t.parse().ok()).collect();
            let mut y = v[3];
            while y >= v[1] {
                let line: String = (0..)
                    .map(|i| v[0] + i as f32 * 0.5)
                    .take_while(|&x| x <= v[2])
                    .map(|x| {
                        let (r, c) = grid.cell_of(Vec2::new(x, y));
                        char::from_digit(u32::from(grid.kind(r, c)), 16).unwrap_or('?')
                    })
                    .collect();
                println!("{y:7.2} {line}");
                y -= 0.5;
            }
        }
        // The sampled walker's personal space (`PARAGON_SURVEY_SIZE`), the stand-in's 0.5 by default.
        let mover = Mover {
            size: std::env::var("PARAGON_SURVEY_SIZE")
                .ok()
                .and_then(|t| t.parse().ok())
                .unwrap_or(Mover::default().size),
            ..Mover::default()
        };
        for (label, grid) in [
            ("coarse to fine", &grid),
            ("first coarse level only", &first),
            ("one fine search", &flat),
        ]
        .into_iter()
        .filter(|(label, _)| all || *label == "coarse to fine")
        {
            let mut tally = std::collections::BTreeMap::<String, u32>::new();
            for row in &rows {
                if row["to"].is_null() || row["result"].is_null() {
                    continue;
                }
                let (from, to) = (xy(&row["from"]), xy(&row["to"]));
                let vanilla = row["result"].as_str().unwrap_or("?");
                let route = grid.find_route_with(
                    from,
                    to,
                    mover,
                    std::env::var("PARAGON_SURVEY_RAW").is_err(),
                    scene.as_ref(),
                );
                let (class, end, length) = match &route {
                    None => ("none".to_owned(), None, 0.0),
                    Some(r) if r.barred.is_some() => ("barred".to_owned(), r.barred, 0.0),
                    Some(r) => {
                        let length: f32 = r.points.windows(2).map(|w| w[0].distance(w[1])).sum();
                        let end = r.points.last().map(|p| Vec2::new(p.x, p.y));
                        let near = end.is_some_and(|e| e.distance(to) < 2.5);
                        (if near { "found" } else { "gave up" }.to_owned(), end, length)
                    }
                };
                let v_class = match vanilla {
                    "found" => "found",
                    "something is in the way" => "barred",
                    "gave up part way" => "gave up",
                    "none" => "none",
                    _ => "no ground",
                };
                let reached = row.get("reached").filter(|r| !r.is_null()).map(xy);
                let agree = class == v_class
                    && match v_class {
                        "found" => {
                            let v = row["length"].as_f64().unwrap_or(0.0) as f32;
                            (length - v).abs() <= tolerance * v.max(1.0)
                        }
                        "barred" | "gave up" => reached.zip(end).is_none_or(|(a, b)| a.distance(b) < 1.5),
                        _ => true,
                    }
                    || (v_class == "no ground" && class == "none");
                *tally
                    .entry(format!("{v_class} -> {class}{}", if agree { " ok" } else { " DIFF" }))
                    .or_default() += 1;
                if !agree && label != "one fine search" {
                    println!(
                        "{label} {} {:?} to ({:.2},{:.2}): vanilla {vanilla} len {:?} reached {:?}; ours {class} end {:?} len {length:.1}",
                        row["tag"].as_str().unwrap_or(""),
                        (from.x, from.y),
                        to.x,
                        to.y,
                        row["length"].as_f64().map(|l| (l * 10.0).round() / 10.0),
                        reached.map(|r| (r.x, r.y)),
                        end.map(|e| (e.x, e.y)),
                    );
                    if std::env::var("PARAGON_SURVEY_POINTS").is_ok()
                        && let Some(r) = &route
                    {
                        println!("  points {:?}", r.points.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>());
                    }
                }
            }
            println!("{label}: {tally:#?}");
        }
    }

    /// An area's placeables in a script world, each with its appearance (its template's), state, activity and facing as the
    /// area places them, drawn (`Usable`) and stamped by `placeable_patches` on the bare grid of its layout. Returns the app,
    /// the bare grid and the placeables' ids by tag (the last of a tag); none without the install.
    pub(super) fn area_on_grid(name: &str) -> Option<(App, WalkGrid, HashMap<String, u32>)> {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        if !game.join("bin_ship").exists() {
            return None;
        }
        let install = Arc::new(
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index"),
        );
        let area = crate::world::area::Area::read(&install, name).expect("area");
        let bare = WalkGrid::read(&install.read(&format!("{}.arl", area.layout)).expect("arl")).expect("grid");
        let mut world = paragon_script::World::default();
        let mut ids = HashMap::default();
        let mut app = App::new();
        for p in &area.placeables {
            let id = world.add(
                paragon_script::ObjectType::Placeable,
                &p.tag,
                &p.template,
                0,
                p.at.to_array(),
            );
            let object = world.get_mut(id).expect("object");
            object.appearance = crate::world::area::placeable_appearance(&install, &p.template).unwrap_or(0);
            object.active = p.active;
            object.facing = p.turn.to_euler(EulerRot::XYZ).2.to_degrees();
            object.state.insert(paragon_script::PLACEABLE_STATE, p.state);
            ids.insert(p.tag.clone(), id);
            app.world_mut()
                .spawn((ScriptObject(id), crate::world::interact::Usable));
        }
        app.insert_resource(crate::world::level::Install(install))
            .insert_resource(ScriptWorld(world))
            .insert_resource(crate::movement::walk::Grid(bare.clone()))
            .add_systems(Update, placeable_patches);
        app.update();
        Some((app, bare, ids))
    }

    /// The grid read again as `walk::read_grid` reads it on an area returned to or a save loaded into the area shown: a new
    /// grid inserted over the resource there (Bevy marks it changed, not added), the same objects in the same states and
    /// places in the script world.
    fn read_again(app: &mut App, bare: &WalkGrid) {
        app.insert_resource(crate::movement::walk::Grid(bare.clone()));
        app.update();
    }

    /// Issue #248: the Gauntlet's three locked doors (state 1, Closed_Locked, whose patch is kind 8: the Guardian's door,
    /// the riddle door and the doppelganger's) hold a walker on the side it comes from, on the area's grid and again on a
    /// grid read again; on the bare grid it walks through. The hero's walk to the Urn ends at the first door.
    #[test]
    fn the_gauntlets_locked_doors_hold_on_a_grid_read_again() {
        let Some((mut app, bare, ids)) = area_on_grid("urn230ar_the_gauntlet") else {
            return;
        };
        let doors = [
            ("urn230ip_guantlet_door", -24.0, -15.0, -3.3),
            ("urn230ip_riddle_door", 31.0, 41.0, -4.0),
            ("urn230ip_dplg_door_2", 79.0, 89.0, -3.3),
        ];
        let holds = |grid: &WalkGrid, door: f32, from: f32, to: f32, y: f32| {
            let route = grid
                .find_route(Vec2::new(from, y), Vec2::new(to, y), Mover::default())
                .expect("an answer");
            route.points.last().is_some_and(|p| p.x < door)
        };
        for (tag, from, to, y) in doors {
            let id = ids[tag];
            let door = app.world().resource::<ScriptWorld>().0.get(id).expect("door").position[0];
            assert!(
                !holds(&bare, door, from, to, y),
                "{tag}: the bare grid lets the walker through"
            );
        }
        for pass in ["the area's grid", "the grid read again"] {
            if pass != "the area's grid" {
                read_again(&mut app, &bare);
            }
            let grid = &app.world().resource::<crate::movement::walk::Grid>().0;
            for (tag, from, to, y) in doors {
                let id = ids[tag];
                assert_eq!(grid.placeable_stamp(id).map(|s| s.state), Some(1), "{pass}: {tag}");
                let door = app.world().resource::<ScriptWorld>().0.get(id).expect("door").position[0];
                assert!(holds(grid, door, from, to, y), "{pass}: {tag} lets the walker through");
            }
            let urn = grid
                .find_route(Vec2::new(-50.0, -19.0), Vec2::new(190.0, -4.0), Mover::default())
                .expect("an answer");
            let end = urn.points.last().expect("an end");
            assert!(end.x < -19.0, "{pass}: the walk to the Urn ends at {end:?}");
        }
    }

    /// Issue #213: the Circle tower's basement, its shut door 0x4315d (genip_door_tev_lrg, appearance 94, rooms 1291/1278,
    /// at (-19.2, -12.0)) stamped with its closed patch (kind 7) on the area's grid and on a grid read again; a walk through
    /// the doorway answers 6 with the door's cell named (PATH_ACTION_REQUIRED, DAOLib dev/PATHFINDING.md:160, :236).
    #[test]
    fn the_basement_door_bars_the_way_on_a_grid_read_again() {
        let Some((mut app, bare, _)) = area_on_grid("bhm700ar_tower_basement") else {
            return;
        };
        let (id, at) = {
            let world = &app.world().resource::<ScriptWorld>().0;
            let door = world
                .ids()
                .into_iter()
                .filter_map(|id| world.get(id))
                .find(|o| {
                    o.resref == "genip_door_tev_lrg"
                        && Vec2::new(o.position[0], o.position[1]).distance(Vec2::new(-19.2, -12.0)) < 0.5
                })
                .expect("the door");
            (door.id, Vec2::new(door.position[0], door.position[1]))
        };
        let (from, to) = (Vec2::new(-19.2, -14.5), Vec2::new(-19.2, -9.5));
        assert!(
            bare.find_route(from, to, Mover::default())
                .expect("an answer")
                .barred
                .is_none()
        );
        for pass in ["the area's grid", "the grid read again"] {
            if pass != "the area's grid" {
                read_again(&mut app, &bare);
            }
            let grid = &app.world().resource::<crate::movement::walk::Grid>().0;
            assert_eq!(grid.placeable_stamp(id).map(|s| s.state), Some(0), "{pass}");
            let barred = grid
                .find_route(from, to, Mover::default())
                .expect("an answer")
                .barred
                .unwrap_or_else(|| panic!("{pass}: the doorway walked through"));
            let (r, c) = grid.cell_of(barred);
            assert_eq!(grid.stamper(r, c), Some(id), "{pass}");
            assert!(barred.distance(at) < 2.0, "{pass}: {barred:?}");
        }
    }

    /// Issue #96: Ostagar's camp at night, the Tower of Ishal's door (pre100ip_to_tower, a double Tevinter door whose
    /// patches are kind 8 in both states: it never opens) used from the courtyard at (648, 278). Returns the grid, the
    /// door's place and the spot the ring gives.
    fn tower_door_spot() -> Option<(WalkGrid, Vec3, Vec2)> {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        if !game.join("bin_ship").exists() {
            return None;
        }
        let install =
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let area = crate::world::area::Area::read(&install, "pre100ar_kings_camp_night").expect("area");
        let mut grid = WalkGrid::read(&install.read(&format!("{}.arl", area.layout)).expect("arl")).expect("grid");
        let ground = crate::movement::ground::Ground::read(&install, &area.layout);
        let mut world = paragon_script::World::default();
        let mut door = None;
        for p in &area.placeables {
            let Some(appearance) = crate::world::area::placeable_appearance(&install, &p.template) else {
                continue;
            };
            let (_, _, z) = p.turn.to_euler(EulerRot::XYZ);
            let id = world.add(
                paragon_script::ObjectType::Placeable,
                &p.tag,
                &p.template,
                0,
                p.at.to_array(),
            );
            let object = world.get_mut(id).expect("object");
            object.appearance = appearance;
            object.facing = z.to_degrees();
            if let Some(patch) = grid_patches_of(&install, appearance).and_then(|v| v.get(p.state as usize).cloned()) {
                grid.stamp(id, &patch, p.at.truncate(), Vec2::new(-z.sin(), z.cos()));
            }
            // The shapes a sight ray can meet: the placeables that block sight (doors and base type 8).
            if let Some(ground) = &ground
                && crate::movement::ground::blocks_sight(&install, appearance)
                && let Some((phy, mmh)) = install
                    .table_cell("placeable_types.gda", appearance, "ModelName")
                    .ok()
                    .and_then(|c| c.text().map(str::to_owned))
                    .and_then(|m| crate::movement::ground::model_shapes(&install, &m.to_ascii_lowercase()))
            {
                let half = z * 0.5;
                let on =
                    crate::scripting::install_data::placeable_blocks(&install, appearance, p.state).unwrap_or(true);
                ground.add_placeable(
                    id,
                    &phy,
                    &mmh,
                    p.at.to_array(),
                    [0.0, 0.0, half.sin(), half.cos()],
                    on,
                    true,
                );
            }
            if p.tag == "pre100ip_to_tower" {
                door = Some(id);
            }
        }
        let door = world.get(door.expect("the tower door")).expect("object");
        let user = Vec3::new(648.0, 278.0, door.position[2]);
        let spot = use_spot(&install, &grid, door, ground.as_ref(), user, 0.35, false).expect("a spot");
        Some((grid, Vec3::from_array(door.position), spot))
    }

    /// The ring as 0x0074F240 makes it for that door: the line from the user enters the rectangle at its west end, where the
    /// pushed spot (the door's extra of 2.5 m) is inside the wall, not free; so the near side's spot is taken, 1.3 m from
    /// the rectangle's centre along the facing, free and seen.
    #[test]
    fn the_tower_door_ring_tries_the_line_spot_then_the_near_side() {
        let Some((grid, door, spot)) = tower_door_spot() else {
            return;
        };
        assert!(grid.is_free(spot, Mover::default().stamp_radius()), "{spot:?}");
        // Along the door's facing (-30 degrees, so (0.5, 0.866)) from the door, not along the line from the user.
        let along = (spot - door.truncate()).normalize();
        assert!(along.dot(Vec2::new(0.5, 0.866)) > 0.9, "{spot:?}");
    }

    /// `CCPlaceable` slot 29 (0x0074D580): the place, or the node's carried origin over its w in its stead, not added to it.
    #[test]
    fn the_aim_point_is_the_node_in_place_of_the_position() {
        assert_eq!(aim_point([10.0, 20.0, 1.0], None), [10.0, 20.0, 1.0]);
        assert_eq!(
            aim_point([10.0, 20.0, 1.0], Some([1.0, 2.0, 0.5, 1.0])),
            [1.0, 2.0, 0.5]
        );
        assert_eq!(
            aim_point([10.0, 20.0, 1.0], Some([2.0, 4.0, 1.0, 2.0])),
            [1.0, 2.0, 0.5]
        );
    }

    /// Issue #96: the spot above is walled off from the courtyard (the door's patch is kind 8, which the fine search
    /// cannot step onto), and the engine's fine search ends a failed search at the nearest cell it reached
    /// (0x00A555B0, 0x00A4D1F0), so the route is a walk to the courtyard's side of the door: two points or more, not
    /// barred (no kind 7 cell), and ending within 2 m of the door.
    #[test]
    fn the_tower_door_is_walked_to_from_the_courtyard_as_near_as_the_ground_goes() {
        let Some((grid, door, spot)) = tower_door_spot() else {
            return;
        };
        let user = Vec2::new(648.0, 278.0);
        let route = grid.find_route(user, spot, Mover::default()).expect("a route");
        assert!(route.barred.is_none() && route.points.len() >= 2, "{spot:?} {route:?}");
        let end = route.points.last().expect("an end").truncate();
        assert!(end.distance(door.truncate()) < 2.0, "{end:?} {door:?}");
    }

    /// #268 again (the level 2 stairs, `cir210ip_to_level_3` at (5.2, -16.4, 2.5)): the landing's cells are on the grid (the
    /// stair strip climbs to 2.5 m from the southern hall), and the hall the hero arrives in reaches them only round through
    /// room 3297. That way is closed by the two blood mage barriers (`cir210ip_blood_mage_barrier`, team 134, active), the
    /// other by the Metal Door (`genip_door_tev_lrg_r`, Closed_Locked, its patch a strip of kind 8): DAOLib dev/PLACEABLES.md,
    /// "the Circle tower's level 2", where a move from the hall to the stairs fails in vanilla too until the blood mages'
    /// TEAM_DESTROYED makes the barriers inactive (`UT_TeamAppears(134, FALSE, ...)`, `cir210ar_tower_level_2.nss`:111-130),
    /// which takes their patches out (`CCPlaceable::SetActive` 0x0074F200). So the walk from the hall ends short with the
    /// barriers up and reaches the landing once they are down.
    #[test]
    fn the_level_2_landing_is_reached_from_the_hall_once_the_barriers_drop() {
        let Some((mut app, _, _)) = area_on_grid("cir210ar_tower_level_2") else {
            return;
        };
        let (hall, landing) = (Vec2::new(-3.1, 8.1), Vec2::new(4.6, -17.6));
        let end = |app: &App| {
            let grid = &app.world().resource::<crate::movement::walk::Grid>().0;
            let route = grid.find_route(hall, landing, Mover::default()).expect("an answer");
            assert!(route.barred.is_none(), "{route:?}");
            *route.points.last().expect("an end")
        };
        let short = end(&app);
        assert!(short.truncate().distance(landing) > 10.0, "{short:?}");
        let barriers: Vec<u32> = {
            let world = &app.world().resource::<ScriptWorld>().0;
            world
                .ids()
                .into_iter()
                .filter(|id| world.get(*id).is_some_and(|o| o.tag == "cir210ip_blood_mage_barrier"))
                .collect()
        };
        assert_eq!(barriers.len(), 2);
        for id in barriers {
            app.world_mut()
                .resource_mut::<ScriptWorld>()
                .0
                .get_mut(id)
                .expect("barrier")
                .active = false;
        }
        app.update();
        let reached = end(&app);
        assert!(reached.truncate().distance(landing) < 0.5, "{reached:?}");
        assert!(reached.z > 2.0, "the landing is 2.5 m up: {reached:?}");
    }

    /// #281: +0x6D8's bit 0 (Items) keeps a non-door off the grid (0x0074DBA0); Placeables | Nonwalkable does not.
    #[test]
    fn an_items_shape_keeps_a_placeable_off_the_grid() {
        assert!(stamps_with([0x8100_0004u32, 0x8100_0004].into_iter()));
        assert!(stamps_with(std::iter::empty()));
        assert!(!stamps_with([0x8100_0004u32, 0x8100_0001].into_iter()));
    }

    /// #281: the install's tripwires (45, 490) and oil barrel (111) stamp, as a door (90) does; a dwarf's corpse (183) and
    /// a coin bag (139), whose shapes have the Items flag, do not, though each has a `.pwk`.
    #[test]
    fn tripwires_stamp_and_corpses_do_not() {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        if !game.join("bin_ship").exists() {
            return;
        }
        let install =
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        for appearance in [45, 490, 111, 90] {
            assert!(grid_patches_of(&install, appearance).is_some(), "{appearance}");
        }
        for appearance in [183, 139] {
            assert!(patches_of(&install, appearance).is_some(), "{appearance} has a .pwk");
            assert!(grid_patches_of(&install, appearance).is_none(), "{appearance}");
        }
    }

    /// #281: Jarvia's inner room in the Carta hideout, its tripwires and their barrels stamped as the area places them:
    /// the way from the room (172, -97) to her locked door (197, -85) is open up to the door, past the wires, and the way
    /// back west ends at the shut entrance door (answer 6 naming it).
    #[test]
    fn jarvias_tripwires_leave_the_room_open() {
        let Some((app, _, ids)) = area_on_grid("orz230ar_gangsters_hideout") else {
            return;
        };
        let grid = &app.world().resource::<crate::movement::walk::Grid>().0;
        for tag in [
            "jarvia_tripwire_center",
            "jarvia_tripwire_left",
            "jarvia_widetripwire_left",
        ] {
            assert!(grid.placeable_stamp(ids[tag]).is_some(), "{tag}");
        }
        let from = Vec2::new(172.0, -97.0);
        let route = grid
            .find_route(from, Vec2::new(196.9, -87.0), Mover::default())
            .expect("a route");
        assert!(route.barred.is_none(), "{route:?}");
        let end = route.points.last().expect("an end").truncate();
        assert!(end.distance(Vec2::new(196.9, -87.0)) < 1.0, "{end:?}");
        let out = grid
            .find_route(from, Vec2::new(158.0, -97.0), Mover::default())
            .expect("an answer");
        let (r, c) = grid.cell_of(out.barred.expect("the entrance door bars it"));
        assert_eq!(grid.stamper(r, c), Some(ids["orz230ip_jarvia_ent_door"]));
    }
}

#[cfg(test)]
mod haven_doorway_tests {
    use super::*;

    /// Issue #284: Haven chantry's bricked doorway (urn110ip_doorway_bricked, appearance 50, at (-7.76, 6.43), facing -90:
    /// plc_bdoor01_0.phy's one box, 2.8 m wide and 0.32 thick under PLC_BDoor01_M). The hero's walk to its use spot, along
    /// the path the run gave it (the alcove's mouth at (-9.75, 6.57), then (-9.42, 6.46), (-9.09, 6.36), the spot at (-8.76,
    /// 6.25)), through the level's shapes and the doorway's. Turned by its facing, the box stands across the alcove's back
    /// and the walk reaches the spot; put in at facing 0 (its shapes added before the object had its facing, which
    /// level.rs now sets as the object is made), the box lies along the alcove and holds the hero at its mouth, at
    /// (-9.457, 6.464): the stand seen in play, which ended the use with "stood too long".
    #[test]
    fn the_doorways_box_turned_by_its_facing_leaves_the_way_to_its_spot() {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        if !game.join("bin_ship").exists() {
            return;
        }
        let install =
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let area = crate::world::area::Area::read(&install, "urn110ar_chantry").expect("area");
        let placed = area
            .placeables
            .iter()
            .find(|p| p.tag == "urn110ip_doorway_bricked")
            .expect("the doorway");
        // The facing as level.rs gives the object: -90.
        let facing = placed.turn.to_euler(EulerRot::ZYX).0.to_degrees();
        assert!((facing + 90.0).abs() < 0.01, "{facing}");
        let walk = |degrees: f32| {
            let ground = crate::movement::ground::Ground::read(&install, &area.layout).expect("ground");
            let (phy, mmh) = crate::movement::ground::model_shapes(&install, "plc_bdoor01_0").expect("shapes");
            let half = degrees.to_radians() * 0.5;
            ground.add_placeable(
                1,
                &phy,
                &mmh,
                placed.at.to_array(),
                [0.0, 0.0, half.sin(), half.cos()],
                true,
                false,
            );
            let capsule = paragon_script::Controller::new(1.8, 0.35);
            let mut slide = crate::movement::ground::controller::Slide(0.0);
            let mut feet = [-9.75f32, 6.5697, 0.0];
            // The walker passes a waypoint only on it (walk.rs's ARRIVED), so one the controller holds short of is walked
            // toward again, frame after frame.
            let path = [
                Vec2::new(-9.42, 6.4642),
                Vec2::new(-9.0899, 6.3587),
                Vec2::new(-8.7599, 6.2532),
            ];
            let mut next = 0;
            for _ in 0..120 {
                let Some(&waypoint) = path.get(next) else { break };
                let here = Vec2::new(feet[0], feet[1]);
                // A run's frame: 6 m/s for a thirtieth of a second.
                let step = here + (waypoint - here).clamp_length_max(0.2);
                feet = ground
                    .controller_step(feet, step.to_array(), capsule, &[], &mut slide, 1.0 / 30.0)
                    .feet;
                if Vec2::new(feet[0], feet[1]).distance(waypoint) < 0.01 {
                    next += 1;
                }
            }
            Vec2::new(feet[0], feet[1])
        };
        let spot = Vec2::new(-8.7599, 6.2532);
        let turned = walk(facing);
        assert!(turned.distance(spot) < 0.05, "turned by its facing: {turned:?}");
        let flat = walk(0.0);
        assert!(
            flat.x < -9.3,
            "at facing 0 the box holds the hero at the alcove's mouth: {flat:?}"
        );
    }
}

#[cfg(test)]
mod open_doorway_tests {
    use super::*;
    use crate::movement::walkgrid::{Mover, WalkGrid};

    /// Issue #284: Haven chantry's bricked doorway opened (state 1). Its Open idle (plc_bdoor01_0.mvd.ani) holds the
    /// wall's node, PLC_BDoor01_M, 2.85 m along the placeable's x, as its Open walk patch is the closed one moved so. The
    /// wall's box is kinematic (its cobj's MMHNodeCollisionObjType 1) and follows the node (#288, ground.rs
    /// `kinematic_shapes`): with the node put there, the hero's controller walks the grid's route from the nave through
    /// the doorway into Genitivi's room, to (-4.5, 12.5). With the node at rest, where the closed wall stands, it is held
    /// in the doorway.
    #[test]
    fn the_opened_doorways_wall_slides_aside_and_the_hero_walks_through() {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        if !game.join("bin_ship").exists() {
            return;
        }
        let install =
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        // The wall's node at rest in the model: its own pose under its parents' (none moves it but the Open idle).
        let nodes = daolib_sys::Model::parse(&install.read("plc_bdoor01_0.mmh").expect("mmh"))
            .expect("model")
            .nodes();
        let index = nodes
            .iter()
            .position(|n| n.name.eq_ignore_ascii_case("PLC_BDoor01_M"))
            .expect("the wall's node");
        let mut rest = Transform::IDENTITY;
        let mut at = Some(index);
        while let Some(i) = at {
            let n = &nodes[i];
            rest = Transform::from_translation(Vec3::from_array(n.translation))
                .with_rotation(Quat::from_array(n.rotation))
                .mul_transform(rest);
            at = n.parent;
        }
        let area = crate::world::area::Area::read(&install, "urn110ar_chantry").expect("area");
        let placed = area
            .placeables
            .iter()
            .find(|p| p.tag == "urn110ip_doorway_bricked")
            .expect("the doorway");
        let facing = placed.turn.to_euler(EulerRot::ZYX).0;
        let turn = Quat::from_rotation_z(facing);
        let mut grid = WalkGrid::read(&install.read(&format!("{}.arl", area.layout)).expect("arl")).expect("grid");
        let patch = grid_patches_of(&install, 50)
            .and_then(|p| p.get(1).cloned())
            .expect("the Open patch");
        grid.stamp(1, &patch, placed.at.truncate(), Vec2::new(-facing.sin(), facing.cos()));
        let (from, to) = (Vec2::new(-12.0, 6.45), Vec2::new(-4.5, 12.5));
        let route = grid.find_route(from, to, Mover::default()).expect("an answer");
        assert!(route.barred.is_none(), "{route:?}");
        assert!(
            route.points.last().is_some_and(|p| p.truncate().distance(to) < 0.05),
            "{route:?}"
        );
        let walk = |shift: f32| {
            let ground = crate::movement::ground::Ground::read(&install, &area.layout).expect("ground");
            let (phy, mmh) = crate::movement::ground::model_shapes(&install, "plc_bdoor01_0").expect("shapes");
            let prop = ground
                .add_placeable(1, &phy, &mmh, placed.at.to_array(), turn.to_array(), true, false)
                .expect("the wall's prop");
            assert_eq!(
                ground.prop_nodes(prop),
                ["plc_bdoor01_m"],
                "the wall's box is kinematic"
            );
            let capsule = paragon_script::Controller::new(1.8, 0.35);
            let mut slide = crate::movement::ground::controller::Slide(0.0);
            // The controller scene built first, with the wall closed: the slide then moves the wall's kinematic actor
            // in it, as the node's update does in the game, not a scene built again.
            ground.controller_step(
                [from.x, from.y, 0.0],
                from.to_array(),
                capsule,
                &[],
                &mut slide,
                1.0 / 30.0,
            );
            // The node slid along the placeable's x, as the Open idle holds it.
            let node = Transform::from_translation(Vec3::X * shift).mul_transform(rest);
            ground.set_node_pose(prop, "plc_bdoor01_m", node.rotation, node.translation);
            let mut feet = [from.x, from.y, 0.0];
            let mut next = 1;
            for _ in 0..600 {
                let Some(waypoint) = route.points.get(next).map(|p| p.truncate()) else {
                    break;
                };
                let here = Vec2::new(feet[0], feet[1]);
                // A run's frame: 6 m/s for a thirtieth of a second; a waypoint is passed only on it (walk.rs's ARRIVED).
                let step = here + (waypoint - here).clamp_length_max(0.2);
                feet = ground
                    .controller_step(feet, step.to_array(), capsule, &[], &mut slide, 1.0 / 30.0)
                    .feet;
                if Vec2::new(feet[0], feet[1]).distance(waypoint) < 0.01 {
                    next += 1;
                }
            }
            Vec2::new(feet[0], feet[1])
        };
        let through = walk(2.85);
        assert!(through.distance(to) < 0.05, "the wall slid aside: {through:?}");
        let held = walk(0.0);
        assert!(
            held.distance(to) > 1.0,
            "the wall where the closed one stands: {held:?}"
        );
    }
}

#[cfg(test)]
mod haven_walk_tests {
    use super::tests::area_on_grid;
    use super::*;
    use crate::movement::walkgrid::Mover;

    /// Issue #291: Haven's village (urn100ar_cultists_village): from the arrival at (334, 135), the routes to (300, 180) and to the
    /// chantry door (urn100ip_to_chantry) walked by the hero's controller through the level's shapes and the placeables',
    /// the waypoints passed as the path follower passes them ([`crate::movement::walk::follow`], AdvanceAlongPath 0x00A63F40). Both walks reach
    /// their route's end. The legacy-controller negative control passes only once stood on: it holds against the shapes
    /// at (321.0, 145.0), 0.09 m short of the 35th waypoint (#291). The modern SDK can slide past that old sticking point
    /// (#310), so the negative control is checked only with PARAGON_CONTROLLER=dao. Route completion is checked in both.
    #[test]
    fn the_hero_walks_from_havens_arrival_to_the_chantry() {
        let Some((app, _, ids)) = area_on_grid("urn100ar_cultists_village") else {
            return;
        };
        let install = &app.world().resource::<crate::world::level::Install>().0;
        let world = &app.world().resource::<ScriptWorld>().0;
        let grid = &app.world().resource::<crate::movement::walk::Grid>().0;
        let area = crate::world::area::Area::read(install, "urn100ar_cultists_village").expect("area");
        let ground = crate::movement::ground::Ground::read(install, &area.layout).expect("ground");
        // The placeables' shapes, as ground.rs's `placeable_shapes` puts them in: a door's by its state, the rest on.
        for id in world.ids() {
            let Some(o) = world.get(id) else { continue };
            if o.kind != paragon_script::ObjectType::Placeable || o.appearance <= 0 || !o.active {
                continue;
            }
            let Some((phy, mmh)) = install
                .table_cell("placeable_types.gda", o.appearance, "ModelName")
                .ok()
                .and_then(|c| c.text().map(str::to_ascii_lowercase))
                .and_then(|m| crate::movement::ground::model_shapes(install, &m))
            else {
                continue;
            };
            let state = o.state.get(paragon_script::PLACEABLE_STATE).copied().unwrap_or(0);
            let on = !crate::movement::ground::is_door(install, o.appearance)
                || crate::scripting::install_data::placeable_blocks(install, o.appearance, state) == Some(true);
            let half = o.facing.to_radians() * 0.5;
            ground.add_placeable(
                id,
                &phy,
                &mmh,
                o.position,
                [0.0, 0.0, half.sin(), half.cos()],
                on,
                false,
            );
        }
        // A run's frames (6 m/s, a thirtieth of a second) along a route, the waypoints passed by `follow` or only once
        // stood on; where the walk ends.
        let walk = |points: &[Vec3], on_it: bool| {
            let capsule = paragon_script::Controller::new(1.8, 0.35);
            let mut slide = crate::movement::ground::controller::Slide(0.0);
            let mut feet = points[0].to_array();
            let mut next = 1;
            for _ in 0..3000 {
                let Some(waypoint) = points.get(next).map(|p| p.truncate()) else {
                    break;
                };
                let here = Vec2::new(feet[0], feet[1]);
                let (target, passed) = crate::movement::walk::follow(here, waypoint - here, 0.2);
                feet = ground
                    .controller_step(feet, target.to_array(), capsule, &[], &mut slide, 1.0 / 30.0)
                    .feet;
                let stood = Vec2::new(feet[0], feet[1]).distance(waypoint) < 0.01;
                if if on_it { stood } else { passed } {
                    next += 1;
                }
            }
            Vec2::new(feet[0], feet[1])
        };
        let from = Vec2::new(334.0, 135.0);
        let door = world.get(ids["urn100ip_to_chantry"]).expect("the chantry door");
        for to in [Vec2::new(300.0, 180.0), Vec2::new(door.position[0], door.position[1])] {
            let route = grid.find_route(from, to, Mover::default()).expect("a route");
            assert!(route.barred.is_none(), "{route:?}");
            let end = route.points.last().expect("an end").truncate();
            assert!(end.distance(to) < 1.5, "{end:?}");
            let walked = walk(&route.points, false);
            assert!(walked.distance(end) < 0.05, "to {to:?}: {walked:?}");
            if ground.controller_backend() == "dao" {
                let held = walk(&route.points, true);
                assert!(
                    held.distance(Vec2::new(321.0, 145.0)) < 0.5,
                    "to {to:?}, passed on it: {held:?}"
                );
            }
        }
    }
}

#[cfg(test)]
mod kinematic_idle_tests {
    use super::*;

    /// #288's cost: a kinematic shape's node posed by a placeable's looping idle is sent every frame (ground.rs
    /// `kinematic_shapes`), which is why the shim moves its actor in the controller scene rather than building the scene
    /// again. For every placeable_types row with a kinematic `.phy` shape (cobj MMHNodeCollisionObjType 1), each state's
    /// idle (its controller's [s][s] cell, an `anim_placeables` row; Type & 1 loops, DAOLib dev/PLACEABLES.md) is read
    /// for whether it moves that node over its length. Thirteen do (2026-10-30): the pressure plates and panels'
    /// state-0 idle 1052, the cauldrons' 1067, a lever's 1017 and a barricade's 1032, all looping.
    #[test]
    fn looping_idles_move_kinematic_nodes() {
        let game = std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins");
        if !game.join("bin_ship").exists() {
            return;
        }
        let install =
            daolib_sys::Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let mut kinematic = 0;
        let mut moving = Vec::new();
        for appearance in install.table_rows("placeable_types.gda").expect("placeable_types") {
            let Some(model) = install
                .table_cell("placeable_types.gda", appearance, "ModelName")
                .ok()
                .and_then(|c| c.text().map(str::to_ascii_lowercase))
                .filter(|m| !m.is_empty())
            else {
                continue;
            };
            let Some((phy, mmh)) = crate::movement::ground::model_shapes(&install, &model) else {
                continue;
            };
            let mut collision = daolib_sys::Collision::new();
            let Some(prop) = collision.add_prop(&phy, &mmh, [0.0; 3], [0.0, 0.0, 0.0, 1.0]) else {
                continue;
            };
            let nodes = collision.prop_nodes(prop);
            if nodes.is_empty() {
                continue;
            }
            kinematic += 1;
            let Some((controller, tree)) = controller_of(&install, appearance) else {
                continue;
            };
            let tree = if tree.ends_with(".anb") {
                tree
            } else {
                format!("{tree}.anb")
            };
            for state in install.table_rows(&format!("{controller}.gda")).unwrap_or_default() {
                let Some(idle) = animation_of(&install, &controller, state, state) else {
                    continue;
                };
                let looping = install
                    .table_number("anim_placeables.gda", idle, "Type")
                    .is_ok_and(|t| t as i32 & 1 == 1);
                let Some(clip) = install
                    .anim_clip_in_tree(&tree, idle)
                    .and_then(|f| crate::creature::anim::read_clip(&install, &f).ok())
                else {
                    continue;
                };
                for node in &nodes {
                    let moves = clip
                        .channels
                        .iter()
                        .filter(|c| c.node.eq_ignore_ascii_case(node))
                        .any(|c| {
                            let first = c.keys.first().map(|k| k.1).unwrap_or_default();
                            c.keys.iter().any(|k| (0..4).any(|i| (k.1[i] - first[i]).abs() > 1e-4))
                        });
                    if moves {
                        moving.push(format!(
                            "{appearance} {model} {node} state {state} idle {idle} looping {looping}"
                        ));
                    }
                }
            }
        }
        println!("placeables with kinematic shapes: {kinematic}; idles moving them: {moving:#?}");
        assert!(kinematic > 0, "the doors' leaves are kinematic");
        assert!(
            moving
                .iter()
                .any(|m| m.starts_with("356 plc_pressure01_0 plate state 0 idle 1052 looping true")),
            "{moving:#?}"
        );
    }
}
