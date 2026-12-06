//! Placeables in the app: each state's look played on its model, the areas of effect's counts on the walk grid kept up
//! once a frame, a placeable's use spot over the level's scene, a door's fade. A state's walk patch is stamped by the
//! world inside the call that changes the state (`paragon_core::world::objects::walk_patch`).
//!
//! Each state's look is its animations, as lib-agent-2 read them (DAOLib dev/PLACEABLES.md): the
//! placeable's type's BlendTree (placeable_types; PRB_door.anb) gives its clips, found by the
//! Animations table's names with no Replacement; its StateController table (statecnt_door, ...)
//! names in cell [from][to] the clip from one state to the next and in [s][s] the state's idle. A
//! state's change plays the transition, then the idle; a placeable drawn plays its state's idle at
//! once. The clips move the model's nodes rigidly (a door's leaf about its hinge).

use crate::render::material_fade::{CameraFaded, FadeAssets, FadeMode};
use crate::render::render_path::PathMaterials;
use crate::scripting::{Draws, rules};
use crate::vector::{ToCore, ToGlam};
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::world::doors::{facing_direction, patch_index};
#[cfg(test)]
use paragon_data::tables::Tables;

pub struct DoorsPlugin;

impl Plugin for DoorsPlugin {
    fn build(&self, app: &mut App) {
        // A state the world pass set is played in its frame (`ForScript_SetPlaceableState` 0x0074F9D0 plays at once).
        app.add_systems(
            Update,
            placeable_looks
                .after(crate::frame::WorldPassSet)
                .before(crate::frame::ModeUpdateSet),
        );
    }
}

/// A placeable's nodes' rest translations, by name in lower case: what its clips' translations are
/// offsets from.
#[derive(Component)]
pub struct PlaceableRest(pub HashMap<String, Vec3>);

/// The look a placeable's model plays (the count of the core's ask, `Placeable::look`), and the idle that follows a
/// transition under way.
#[derive(Component)]
struct Shown {
    asked: u32,
    idle: Option<AnimationNodeIndex>,
    transition: Option<AnimationNodeIndex>,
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
    let clip = paragon_data::animation_clips::read_clip(install, &file).ok()?;
    let mut made = crate::creature::anim::bevy_clip(&clip, rest);
    if sounds {
        crate::audio::creature_sound::add_placeable_events(install, &file, &mut made);
    }
    Some(made)
}

/// Each drawn placeable plays what its state machine asks (`paragon_core::world::objects::placeable::Look`, the play calls
/// of `ForScript_SetPlaceableState` 0x0074F9D0): a transition then the state's idle, or the idle at once. The end of a
/// transition is told back (`OnAnimEventAnimationDone` 0x0074D200). Exclusive: the end told back is a rule over the whole
/// world, run after the looks are played.
fn placeable_looks(world: &mut World, looks: &mut SystemState<Looks>) {
    let Ok(Looks {
        mut commands,
        install,
        rules,
        mut clips,
        mut graphs,
        mut placeables,
        mut kinds,
    }) = looks.get_mut(world)
    else {
        return;
    };
    // The placeables whose animation ended this frame: `CCPlaceable::OnAnimEventAnimationDone` (0x0074D200) runs for each.
    let mut ended: Vec<u32> = Vec::new();
    for (entity, drawn, rest, shown, player) in &mut placeables {
        let (Some(o), Some(appearance)) = (rules.drawn(drawn), rules.drawn_model_state(drawn).map(|m| m.appearance))
        else {
            continue;
        };
        let object = o.id;
        let Some(placeable) = rules.drawn_placeable(drawn) else {
            continue;
        };
        let Some((asked, look)) = placeable.look() else {
            continue;
        };
        let first = shown.is_none();
        // The ask already played: a transition played out goes on to the idle it leads to.
        if let (Some(mut shown), Some(mut player)) = (shown, player)
            && shown.asked == asked
        {
            if let (Some(transition), Some(idle)) = (shown.transition, shown.idle)
                && player.animation(transition).is_none_or(|a| a.is_finished())
            {
                player.stop(transition);
                player.play(idle).repeat();
                shown.transition = None;
                ended.push(object);
            }
            continue;
        }
        let Some((controller, tree)) = kinds
            .entry(appearance)
            .or_insert_with(|| paragon_data::placeable_types::controller_of(&install.0, appearance))
            .clone()
        else {
            continue;
        };
        let state = placeable.state();
        let mut graph = AnimationGraph::new();
        let mut add = |animation: Option<i32>, sounds: bool| {
            animation
                .and_then(|a| clip_of(&install.0, &tree, a, &rest.0, sounds))
                .map(|clip| graph.add_clip(clips.add(clip), 1.0, graph.root))
        };
        let idle = add(
            paragon_data::placeable_types::animation_of(&install.0, &controller, state, state),
            false,
        );
        // A model drawn for the first time shows its state's idle at once, whatever was asked before it was drawn.
        let from = match look {
            paragon_core::world::objects::placeable::Look::Transition { from, .. } if !first => Some(from),
            _ => None,
        };
        let transition = from.and_then(|from| {
            add(
                paragon_data::placeable_types::animation_of(&install.0, &controller, from, state),
                true,
            )
        });
        let mut player = AnimationPlayer::default();
        match (transition, idle) {
            (Some(t), _) => _ = player.play(t),
            (_, Some(i)) => _ = player.play(i).repeat(),
            _ => {}
        }
        // A state with no transition clip has none to end (INFERRED, #169: the exe reaches the done handler through the state's
        // own animation's end events, which this host does not raise), so the change itself is taken as its end.
        if from.is_some() && transition.is_none() {
            ended.push(object);
        }
        // A state change made before the placeable was first drawn plays no transition here, so its transition byte (+0x6CC) is
        // cleared as the animation's end would (0x0074D200) rather than left to keep the placeable from being picked.
        if first && placeable.transition_playing() {
            ended.push(object);
        }
        commands.entity(entity).insert((
            player,
            AnimationGraphHandle(graphs.add(graph)),
            Shown {
                asked,
                idle,
                transition,
            },
        ));
    }
    let install = install.0.clone();
    looks.apply(world);
    if !ended.is_empty() {
        let data = crate::scripting::install_data::InstallData::new(&install, None);
        for o in ended {
            paragon_core::world::objects::placeable::placeable_animation_done(rules::rules_mut(world), Some(&data), o);
        }
    }
}

/// What the placeables' looks read and play: the install's clips, the objects' asks, the drawn placeables and the kinds'
/// state controllers read so far.
#[derive(SystemParam)]
struct Looks<'w, 's> {
    commands: Commands<'w, 's>,
    install: Res<'w, crate::world::level::Install>,
    rules: rules::Rules<'w, 's>,
    clips: ResMut<'w, Assets<AnimationClip>>,
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    placeables: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static PlaceableRest,
            Option<&'static mut Shown>,
            Option<&'static mut AnimationPlayer>,
        ),
    >,
    kinds: Local<'s, HashMap<i32, Option<(String, String)>>>,
}

/// Where `user` walks to to use a placeable: its melee-ring spot (`WalkGrid::melee_ring_spot`, 0x0074F240 over
/// 0x0074DFB0, DAOLib dev/PLACEABLES.md (a)), from its patch for its state, its facing, the user's PersonalSpace, its
/// InteractRadius, its circle where the patch gives no spot (`paragon_core::world::doors::use_circle_radius`) and, for
/// a door, its extra and its line of sight to each spot (the level's collision `ground`, `Ground::attack_sight`; none
/// where the area has no collision); `probe` is the user's, for IsLocationSafe's ray over `ground`; `target` is the
/// placeable's id in `world`, whose place, model state and placeable's part the spot reads. None where no spot is found
/// (`COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`, -5), and where the target has no place or model.
pub fn use_spot(
    install: &daolib_sys::Index,
    grid: &paragon_core::ai::pathfinding::grid::WalkGrid,
    world: &paragon_core::world::World,
    target: u32,
    ground: Option<&crate::movement::ground::Ground>,
    user: Vec3,
    personal_space: f32,
    eye: f32,
    retry: bool,
    probe: &paragon_core::world::placement::SafeProbe,
) -> Option<Vec2> {
    let (target_place, target_model) = (world.place(target)?, world.model_state(target)?);
    // Its InteractRadius (`GetInteractionRadius` 0x006953D0, +0x3CC): the .are instance's where it has one (no .utp has the
    // field), else the constructor's 0.
    let interact = target_place.interaction_radius;
    let data = crate::scripting::install_data::InstallData::new(install, None);
    let door = paragon_core::world::objects::door::is_door(world, Some(&data), target);
    let ring = paragon_core::ai::pathfinding::UseRing {
        personal_space,
        interact,
        door,
        area_transition: paragon_core::game::combat::attack::line_of_sight::has_los_mask(world, target),
        retry,
        circle: paragon_core::world::doors::use_circle_radius(Some(&data), world.placeable(target), personal_space),
    };
    let facing = facing_direction(target_place.facing());
    let state = world.placeable(target).map_or(0, |p| p.state());
    // Combat::LineOfSight (0x0067C750) from a spot to the placeable, the spot given as its start (0x0074F240 with the spot's
    // ground height, `GetGridHeightAt`; the walk grid's cell height): raised by the user's `GetHeight(1)` (`eye`, the head
    // node's height, 1.75 with none: 0x006A1A30, 0x006A1AF6, `paragon_core::game::combat::attack::line_of_sight::head_height`) to the placeable's slot 29 point
    // (`CCPlaceable::GetStrikePoint` 0x0074D580), mask 4 or 0x24 for an area transition (`paragon_core::game::combat::attack::line_of_sight::sight_ray_from`).
    let sees = |p: paragon_core::math::Vec2| {
        let Some(ground) = ground else { return true };
        let (row, column) = grid.cell_of(p);
        let Some(ray) = paragon_core::game::combat::attack::line_of_sight::sight_ray_from(
            world,
            p.extend(grid.height(row, column) + eye),
            target,
        ) else {
            return true;
        };
        ground.attack_sight(
            ray.from.to_array(),
            ray.to.to_array(),
            target,
            ray.end.to_array(),
            ray.mask,
        )
    };
    let patch = paragon_data::placeable_types::patches_of(install, target_model.appearance)
        .and_then(|p| patch_index(state).and_then(|i| p.get(i).cloned()));
    let scene = crate::movement::walkgrid::SceneOf(ground);
    grid.melee_ring_spot(
        patch.as_ref(),
        target_place.position,
        facing,
        user.core(),
        ring,
        &sees,
        Some(&scene),
        probe,
    )
    .glam()
}

/// The doors written again as a conversation or a cutscene begins or ends (`GameModeController::ShowRoofsForScene`
/// 0x006403F0, which the two modes' entry and leaving call): core's `show_doors_for_scene` at each edge of the game mode's
/// being a conversation or a cutscene. Exclusive: the doors' write is a rule over the whole world.
pub(crate) fn show_doors_for_scene(world: &mut World, mut in_scene: Local<bool>) {
    if !rules::has_rules(world) {
        return;
    }
    let Some(install) = world
        .get_resource::<crate::world::level::Install>()
        .map(|i| i.0.clone())
    else {
        return;
    };
    let now = matches!(
        rules::rules(world).game_mode_controller().mode(),
        paragon_core::gui::GameMode::Dialog | paragon_core::gui::GameMode::Cutscene
    );
    if std::mem::replace(&mut *in_scene, now) == now {
        return;
    }
    crate::scripting::install_data::with_install_data(rules::rules_mut(world), &install, |f| {
        f.show_doors_for_scene(!now)
    });
}

/// Each drawn placeable's alpha read from the rules ([`fade_placeables`] gives it to the meshes): the scene's fade times the
/// object's one fade scale, which the door's open alpha and the alpha effects both write. The model's alpha, `UpdateFade`
/// 0x00695A90 times the fade scale `SetFadeScale` (0x00699F60) keeps, which `UpdateDoorCollision` (0x0074E850) writes
/// through slot 0x5C.
pub(crate) fn placeable_alphas(
    world: &World,
    placeables: Query<(Entity, &Draws), With<PlaceableRest>>,
) -> Vec<(Entity, f32)> {
    if !rules::has_rules(world) {
        return Vec::new();
    }
    let w = rules::rules(world);
    placeables
        .iter()
        // slot 0x5C CALL at 0x0074E8A9
        .filter_map(|(entity, object)| {
            Some((
                entity,
                paragon_core::world::objects::scene::draw_alpha(w, object.id(world)?),
            ))
        })
        .collect()
}

/// Each drawn placeable's alpha ([`placeable_alphas`]) given to its meshes where it changed.
pub(crate) fn fade_placeables(
    In(alphas): In<Vec<(Entity, f32)>>,
    mut commands: Commands,
    children: Query<&Children>,
    mut meshes: Query<(&mut PathMaterials, Option<&CameraFaded>)>,
    mut assets: FadeAssets,
    mut given: Local<HashMap<Entity, f32>>,
) {
    for (entity, alpha) in alphas {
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

/// A placeable's patches where its appearance is ever put on the walk grid: a door, or a model whose physics object's groups
/// mask leaves bit 0 (Items) clear (`ApplyWalkPatch` 0x0074DBA0's test of the mask `AddToScene` 0x0074F7A0 takes).
#[cfg(test)]
fn grid_patches_of(
    install: &daolib_sys::Index,
    appearance: i32,
) -> Option<std::sync::Arc<Vec<paragon_core::ai::pathfinding::placeable_patch::WalkPatch>>> {
    let door = paragon_data::placeable_types::base_type(install, appearance)
        == Some(paragon_core::world::objects::door::DOOR_BASE_TYPE);
    let stamps =
        door || paragon_data::placeable_types::groups_mask(install, appearance).is_some_and(|mask| mask & 1 == 0);
    paragon_data::placeable_types::patches_of(install, appearance).filter(|_| stamps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::ai::pathfinding::Mover;
    use paragon_core::ai::pathfinding::grid::WalkGrid;

    /// Issue #80: Ishal's first floor with every placeable stamped as at the area's load. The doors on the way (ambush_door_02 at
    /// (29, -7), the one at (34, -19.7)) are shut (kind 7), the way from the chest room to the stairs goes through them: RequestPath answers 6 (a barred
    /// route naming the door) and the use of the stairs walks to its melee-ring spot, which is free ground.
    #[test]
    fn the_shut_door_bars_the_way_to_the_stairs_and_the_stairs_have_a_spot() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let area = crate::world::area::Area::read(&install, "pre410ar_tower_level_1").expect("area");
        let mut grid = crate::movement::walkgrid::read(&install.read("ost001d.arl").expect("arl")).expect("grid");
        let bare = grid.clone();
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
                grid.stamp(patch, Vec2::new(p.at.x, p.at.y).core(), facing.core());
            }
            if p.tag == "pre410ip_to_tower2" {
                stairs = Some((p.clone(), appearance, z));
            }
            if p.tag.contains("door") && p.state == 0 {
                doors.push(id as u32);
            }
        }
        let (stairs, appearance, z) = stairs.expect("stairs");
        let mut world = paragon_core::world::World::default();
        let id = world.add(
            paragon_core::world::state::object::ObjectType::Placeable,
            &stairs.tag,
            &stairs.template,
            0,
            stairs.at.core(),
        );
        world.model_state_mut(id).expect("object").appearance = appearance;
        world.place_mut(id).expect("object").set_facing(z.to_degrees());
        let from = Vec2::new(16.0, -8.0);
        let spot = use_spot(
            &install,
            &grid,
            &world,
            id,
            None,
            from.extend(stairs.at.z),
            0.35,
            paragon_core::game::combat::attack::line_of_sight::DEFAULT_HEAD,
            false,
            &paragon_core::world::placement::SafeProbe::default(),
        )
        .expect("a spot");
        assert!(grid.is_free(spot.core(), Mover::default().stamp_radius()));
        let route = grid
            .find_route(from.core(), spot.core(), Mover::default())
            .expect("an answer");
        let barred = route.barred.expect("answer 6");
        let (r, c) = grid.cell_of(barred);
        // The first shut door on the way (ambush_door_02, then the first floor's own at (34, -19.7)).
        assert!(
            doors
                .iter()
                .any(|&d| shuts(&install, &area.placeables[d as usize], &bare, (r, c))),
            "{barred:?}"
        );
    }

    /// Whether the area's placeable `p`, its patch in the state the area gives it stamped alone on `bare` where the area
    /// places it, shuts the cell `(r, c)` (kind 7 or more where the bare grid has it open): the door that bars a walk
    /// there. The grid keeps kinds alone (`StampPatch` 0x00A46CC0 notes no owner), so the stamp is made again to ask.
    fn shuts(install: &daolib_sys::Index, p: &crate::world::area::Placed, bare: &WalkGrid, (r, c): (i32, i32)) -> bool {
        let Some(patch) = crate::world::area::placeable_appearance(install, &p.template)
            .and_then(|appearance| grid_patches_of(install, appearance))
            .and_then(|patches| patches.get(p.state as usize).cloned())
        else {
            return false;
        };
        let (_, _, z) = p.turn.to_euler(EulerRot::XYZ);
        let mut alone = bare.clone();
        alone.stamp(&patch, p.at.truncate().core(), Vec2::new(-z.sin(), z.cos()).core());
        bare.kind(r, c) < 7 && alone.kind(r, c) >= 7
    }

    /// An area's walk grid with every placeable stamped as at the area's load (the survey below).
    fn stamped_grid(area_name: &str) -> Option<WalkGrid> {
        let install = crate::test_support::install()?;
        let area = crate::world::area::Area::read(&install, area_name).expect("area");
        let mut grid = crate::movement::walkgrid::read(&install.read(&format!("{}.arl", area.layout)).expect("arl"))
            .expect("grid");
        for p in &area.placeables {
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
                grid.stamp(&patch, p.at.truncate().core(), Vec2::new(-z.sin(), z.cos()).core());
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
                    .and_then(|b| {
                        paragon_formats::template::Template::parse(&b)
                            .ok()?
                            .creature()
                            .appearance_data()?
                            .appearance_type()
                    })
                    .unwrap_or(0);
                grid.place_creature(
                    1_000_000 + id as u32,
                    paragon_core::ai::pathfinding::CreatureStamp {
                        position: c.at.truncate().core(),
                        personal_space: paragon_core::game::combat::attack::reach::per_space_of(&data, appearance),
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
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let area = crate::world::area::Area::read(&install, "pre430ar_tower_level_3").expect("area");
        let grid = stamped_grid("pre430ar_tower_level_3").expect("grid");
        let ground = crate::movement::ground::Ground::read(&install, &area.layout)
            .walk()
            .cloned();
        let from = Vec2::new(7.9, -7.9);
        let bare = crate::movement::walkgrid::read(&install.read(&format!("{}.arl", area.layout)).expect("arl"))
            .expect("grid");
        let p = area
            .placeables
            .iter()
            .find(|p| (p.at.x + 20.4).abs() < 0.1 && (p.at.y - 35.3).abs() < 0.1)
            .expect("the door");
        let appearance = crate::world::area::placeable_appearance(&install, &p.template).expect("appearance");
        let (_, _, z) = p.turn.to_euler(EulerRot::XYZ);
        let mut world = paragon_core::world::World::default();
        let id = world.add(
            paragon_core::world::state::object::ObjectType::Placeable,
            &p.tag,
            &p.template,
            0,
            p.at.core(),
        );
        world.model_state_mut(id).expect("object").appearance = appearance;
        world.place_mut(id).expect("object").set_facing(z.to_degrees());
        let spot = |retry| {
            use_spot(
                &install,
                &grid,
                &world,
                id,
                ground.as_ref(),
                from.extend(0.0),
                0.35,
                paragon_core::game::combat::attack::line_of_sight::DEFAULT_HEAD,
                retry,
                &paragon_core::world::placement::SafeProbe::default(),
            )
            .expect("a spot")
        };
        let (near, far) = (spot(false), spot(true));
        let bar = grid
            .find_route(from.core(), near.core(), Mover::default())
            .and_then(|r| r.barred)
            .expect("the near spot is barred");
        let (r, c) = grid.cell_of(bar);
        assert!(shuts(&install, p, &bare, (r, c)), "the door itself bars it");
        let route = grid
            .find_route(from.core(), far.core(), Mover::default())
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
        let (low, high) = (
            grid.cell_of(Vec2::new(v[0], v[1]).core()),
            grid.cell_of(Vec2::new(v[2], v[3]).core()),
        );
        let mut cells = Vec::new();
        for row in low.0..=high.0 {
            for column in low.1..=high.1 {
                let m = grid.centre(row, column).xy();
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
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let layout = crate::world::area::Area::read(&install, "arl210ar_castle_dungeon")
            .expect("area")
            .layout;
        let scene = crate::movement::ground::Ground::read(&install, &layout);
        assert!(grid.clearance > 0.0, "the layout's AreaGridClearance");
        let (from, to) = (Vec2::new(-15.4, 44.5), Vec2::new(3.9, 8.0));
        assert!(
            grid.find_route_on(
                from.core(),
                to.core(),
                Mover::default(),
                Some(&crate::movement::walkgrid::SceneOf(Some(&scene))),
                &mut Default::default()
            )
            .is_none()
        );
        // The ends are within 0.5 m of a height, so it is the line that refuses the fallback.
        let z = |p: Vec2| scene.height([p.x, p.y, grid.ground(p.core())]);
        assert!((z(from) - z(to)).abs() <= 0.5);
        assert!(!scene.walk_line(
            from.extend(z(from)),
            to.extend(z(to)),
            Mover::default().stamp_radius(),
            paragon_core::ai::pathfinding::placement::WALK_SEGMENT_LIFT,
            grid.clearance
        ));
        let bare = grid
            .find_route_on(from.core(), to.core(), Mover::default(), None, &mut Default::default())
            .expect("the line");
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
            crate::movement::ground::Ground::read(&std::sync::Arc::new(install), &layout)
                .walk()
                .cloned()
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
                        let (r, c) = grid.cell_of(Vec2::new(x, y).core());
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
                    from.core(),
                    to.core(),
                    mover,
                    std::env::var("PARAGON_SURVEY_RAW").is_err(),
                    Some(&crate::movement::walkgrid::SceneOf(scene.as_ref())),
                    &mut Default::default(),
                );
                let (class, end, length) = match &route {
                    None => ("none".to_owned(), None, 0.0),
                    Some(r) if r.barred.is_some() => ("barred".to_owned(), r.barred.glam(), 0.0),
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

    /// An area's placeables in a script world, in an area whose walk grid is the bare grid of its layout, each with its
    /// appearance (its template's), state, activity and facing as the area places them, its model entered into the scene
    /// (`OnModelReady` 0x00751FB0 with `AddToScene` 0x0074F7A0: its collision mask taken and its patch stamped). Returns the
    /// app, the bare grid and the placeables' ids by tag (the last of a tag); none without the install.
    pub(super) fn area_on_grid(name: &str) -> Option<(App, WalkGrid, HashMap<String, u32>)> {
        let install = crate::test_support::install()?;
        let area = crate::world::area::Area::read(&install, name).expect("area");
        let bare = crate::movement::walkgrid::read(&install.read(&format!("{}.arl", area.layout)).expect("arl"))
            .expect("grid");
        let mut world = paragon_core::world::World::default();
        let module = world.module();
        let area_object = world.add(
            paragon_core::world::state::object::ObjectType::Area,
            name,
            name,
            module,
            paragon_core::math::Vec3::ZERO,
        );
        let mut level = crate::movement::walk::LevelGrid(Some(bare.clone()));
        crate::movement::walk::install_level_grid(&mut world, &mut level, &install, Some(area_object));
        let mut ids = HashMap::default();
        for p in &area.placeables {
            let id = world.add(
                paragon_core::world::state::object::ObjectType::Placeable,
                &p.tag,
                &p.template,
                paragon_core::scripting::value::OBJECT_INVALID,
                p.at.core(),
            );
            world.activity_mut(id).expect("object").active = p.active;
            world.model_state_mut(id).unwrap().appearance =
                crate::world::area::placeable_appearance(&install, &p.template).unwrap_or(0);
            world.get_mut(id).expect("object");
            world.placeable_mut(id).unwrap().load(p.state);
            world
                .place_mut(id)
                .unwrap()
                .set_facing(p.turn.to_euler(EulerRot::XYZ).2.to_degrees());
            world.put_in_area(id, area_object);
            crate::scripting::install_data::with_install_data(&mut world, &install, |f| f.on_model_ready(id, false));
            ids.insert(p.tag.clone(), id);
        }
        let mut app = App::new();
        app.insert_resource(crate::world::level::Install(install))
            .insert_resource(crate::world::level::ShownArea(Some(area_object)));
        rules::rules_into(app.world_mut(), world);
        Some((app, bare, ids))
    }

    /// The world's walk grid of the area shown.
    pub(super) fn grid(app: &App) -> &WalkGrid {
        crate::movement::walk::shown_grid_in(app.world()).expect("the area's grid")
    }

    /// Whether a placeable's patch has changed a cell's kind within 2 m of it, against the bare grid.
    fn stamped_near(app: &App, grid: &WalkGrid, bare: &WalkGrid, id: u32) -> bool {
        /// How far about the placeable its patch's cells are sought, in cells (2 m of half-metre cells).
        const REACH: i32 = 4;
        let at = rules::rules(app.world()).place(id).expect("the placeable").position;
        let (row, column) = grid.cell_of(at.xy());
        (row - REACH..=row + REACH)
            .any(|r| (column - REACH..=column + REACH).any(|c| grid.kind(r, c) != bare.kind(r, c)))
    }

    /// The grid read again as `walk::read_grid` reads it on an area returned to or a save loaded into the area shown: a new
    /// grid handed to the world for the area, the same objects in the same states and places in it, which stamp it.
    fn read_again(app: &mut App, bare: &WalkGrid) {
        let install = app.world().resource::<crate::world::level::Install>().0.clone();
        let area = app.world().resource::<crate::world::level::ShownArea>().0;
        let mut level = crate::movement::walk::LevelGrid(Some(bare.clone()));
        let world = rules::rules_mut(app.world_mut());
        crate::movement::walk::install_level_grid(world, &mut level, &install, area);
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
                .find_route(Vec2::new(from, y).core(), Vec2::new(to, y).core(), Mover::default())
                .expect("an answer");
            route.points.last().is_some_and(|p| p.x < door)
        };
        for (tag, from, to, y) in doors {
            let id = ids[tag];
            let door = rules::rules(app.world()).place(id).expect("door").position.x;
            assert!(
                !holds(&bare, door, from, to, y),
                "{tag}: the bare grid lets the walker through"
            );
        }
        for pass in ["the area's grid", "the grid read again"] {
            if pass != "the area's grid" {
                read_again(&mut app, &bare);
            }
            let grid = grid(&app);
            for (tag, from, to, y) in doors {
                let id = ids[tag];
                assert!(stamped_near(&app, grid, &bare, id), "{pass}: {tag}");
                let door = rules::rules(app.world()).place(id).expect("door").position.x;
                assert!(holds(grid, door, from, to, y), "{pass}: {tag} lets the walker through");
            }
            let urn = grid
                .find_route(
                    Vec2::new(-50.0, -19.0).core(),
                    Vec2::new(190.0, -4.0).core(),
                    Mover::default(),
                )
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
        let at = {
            let world = rules::rules(app.world());
            let door = world
                .ids()
                .into_iter()
                .filter_map(|id| world.get(id).zip(world.place(id)))
                .find(|(o, place)| {
                    o.resref == "genip_door_tev_lrg"
                        && Vec2::new(place.position.x, place.position.y).distance(Vec2::new(-19.2, -12.0)) < 0.5
                })
                .expect("the door");
            Vec2::new(door.1.position.x, door.1.position.y)
        };
        let install = app.world().resource::<crate::world::level::Install>().0.clone();
        let area = crate::world::area::Area::read(&install, "bhm700ar_tower_basement").expect("area");
        let door = area
            .placeables
            .iter()
            .find(|p| p.template == "genip_door_tev_lrg" && Vec2::new(p.at.x, p.at.y).distance(at) < 0.5)
            .expect("the door as the area places it");
        let (from, to) = (Vec2::new(-19.2, -14.5), Vec2::new(-19.2, -9.5));
        assert!(
            bare.find_route(from.core(), to.core(), Mover::default())
                .expect("an answer")
                .barred
                .is_none()
        );
        for pass in ["the area's grid", "the grid read again"] {
            if pass != "the area's grid" {
                read_again(&mut app, &bare);
            }
            let grid = grid(&app);
            let barred = grid
                .find_route(from.core(), to.core(), Mover::default())
                .expect("an answer")
                .barred
                .unwrap_or_else(|| panic!("{pass}: the doorway walked through"));
            let (r, c) = grid.cell_of(barred);
            assert!(shuts(&install, door, &bare, (r, c)), "{pass}");
            assert!(barred.distance(at.core()) < 2.0, "{pass}: {barred:?}");
        }
    }

    /// Issue #96: Ostagar's camp at night, the Tower of Ishal's door (pre100ip_to_tower, a double Tevinter door whose
    /// patches are kind 8 in both states: it never opens) used from the courtyard at (648, 278). Returns the grid, the
    /// door's place and the spot the ring gives. Built once per process for the two tests that read it.
    fn tower_door_spot() -> Option<(WalkGrid, Vec3, Vec2)> {
        static SPOT: std::sync::OnceLock<Option<(WalkGrid, Vec3, Vec2)>> = std::sync::OnceLock::new();
        SPOT.get_or_init(build_tower_door_spot).clone()
    }

    fn build_tower_door_spot() -> Option<(WalkGrid, Vec3, Vec2)> {
        let install = crate::test_support::install()?;
        let area = crate::world::area::Area::read(&install, "pre100ar_kings_camp_night").expect("area");
        let mut grid = crate::movement::walkgrid::read(&install.read(&format!("{}.arl", area.layout)).expect("arl"))
            .expect("grid");
        let ground = crate::movement::ground::Ground::read(&install, &area.layout)
            .walk()
            .cloned();
        let mut world = paragon_core::world::World::default();
        let mut door = None;
        for p in &area.placeables {
            let Some(appearance) = crate::world::area::placeable_appearance(&install, &p.template) else {
                continue;
            };
            let (_, _, z) = p.turn.to_euler(EulerRot::XYZ);
            let id = world.add(
                paragon_core::world::state::object::ObjectType::Placeable,
                &p.tag,
                &p.template,
                0,
                p.at.core(),
            );
            world.model_state_mut(id).expect("object").appearance = appearance;
            world.place_mut(id).expect("object").set_facing(z.to_degrees());
            world.placeable_mut(id).expect("placeable").load(p.state);
            if let Some(patch) = grid_patches_of(&install, appearance).and_then(|v| v.get(p.state as usize).cloned()) {
                grid.stamp(&patch, p.at.truncate().core(), Vec2::new(-z.sin(), z.cos()).core());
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
                // As the shapes are put in (`ground::placeable_shapes`): a door's by `DoorBlocks`, any other's on.
                let data = crate::scripting::install_data::InstallData::new(&install, None);
                let on = !paragon_core::world::objects::door::is_door(&world, Some(&data), id)
                    || paragon_core::world::objects::door::door_blocks(&world, Some(&data), id);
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
        let door = door.expect("the tower door");
        let door_place = world.place(door).expect("object");
        let user = Vec3::new(648.0, 278.0, door_place.position.z);
        let spot = use_spot(
            &install,
            &grid,
            &world,
            door,
            ground.as_ref(),
            user,
            0.35,
            paragon_core::game::combat::attack::line_of_sight::DEFAULT_HEAD,
            false,
            &paragon_core::world::placement::SafeProbe::default(),
        )
        .expect("a spot");
        Some((grid, door_place.position.glam(), spot))
    }

    /// The ring as 0x0074F240 makes it for that door: the line from the user enters the rectangle at its west end, where the
    /// pushed spot (the door's extra of 2.5 m) is inside the wall, not free; so the near side's spot is taken, 1.3 m from
    /// the rectangle's centre along the facing, free and seen.
    #[test]
    fn the_tower_door_ring_tries_the_line_spot_then_the_near_side() {
        let Some((grid, door, spot)) = tower_door_spot() else {
            return;
        };
        assert!(grid.is_free(spot.core(), Mover::default().stamp_radius()), "{spot:?}");
        // Along the door's facing (-30 degrees, so (0.5, 0.866)) from the door, not along the line from the user.
        let along = (spot - door.truncate()).normalize();
        assert!(along.dot(Vec2::new(0.5, 0.866)) > 0.9, "{spot:?}");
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
        let route = grid
            .find_route(user.core(), spot.core(), Mover::default())
            .expect("a route");
        assert!(route.barred.is_none() && route.points.len() >= 2, "{spot:?} {route:?}");
        let end = route.points.last().expect("an end").xy();
        assert!(end.distance(door.truncate().core()) < 2.0, "{end:?} {door:?}");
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
            let grid = grid(app);
            let route = grid
                .find_route(hall.core(), landing.core(), Mover::default())
                .expect("an answer");
            assert!(route.barred.is_none(), "{route:?}");
            *route.points.last().expect("an end")
        };
        let short = end(&app);
        assert!(short.xy().distance(landing.core()) > 10.0, "{short:?}");
        let barriers: Vec<u32> = {
            let world = rules::rules(app.world());
            world
                .ids()
                .into_iter()
                .filter(|id| world.get(*id).is_some_and(|o| o.tag == "cir210ip_blood_mage_barrier"))
                .collect()
        };
        assert_eq!(barriers.len(), 2);
        for id in barriers {
            rules::with_tables(app.world_mut(), |game| {
                paragon_core::world::objects::script_commands::set_active(game, id, false)
            });
        }
        let reached = end(&app);
        assert!(reached.xy().distance(landing.core()) < 0.5, "{reached:?}");
        assert!(reached.z > 2.0, "the landing is 2.5 m up: {reached:?}");
    }

    /// #281: the install's tripwires (45, 490) and oil barrel (111) stamp, as a door (90) does; a dwarf's corpse (183) and
    /// a coin bag (139), whose shapes have the Items flag, do not, though each has a `.pwk`.
    #[test]
    fn tripwires_stamp_and_corpses_do_not() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        for appearance in [45, 490, 111, 90] {
            assert!(grid_patches_of(&install, appearance).is_some(), "{appearance}");
        }
        for appearance in [183, 139] {
            assert!(
                paragon_data::placeable_types::patches_of(&install, appearance).is_some(),
                "{appearance} has a .pwk"
            );
            assert!(grid_patches_of(&install, appearance).is_none(), "{appearance}");
        }
    }

    /// #281: Jarvia's inner room in the Carta hideout, its tripwires and their barrels stamped as the area places them:
    /// the way from the room (172, -97) to her locked door (197, -85) is open up to the door, past the wires, and the way
    /// back west ends at the shut entrance door (answer 6 naming it).
    #[test]
    fn jarvias_tripwires_leave_the_room_open() {
        let Some((app, bare, ids)) = area_on_grid("orz230ar_gangsters_hideout") else {
            return;
        };
        let grid = grid(&app);
        for tag in [
            "jarvia_tripwire_center",
            "jarvia_tripwire_left",
            "jarvia_widetripwire_left",
        ] {
            assert!(stamped_near(&app, grid, &bare, ids[tag]), "{tag}");
        }
        let from = Vec2::new(172.0, -97.0);
        let route = grid
            .find_route(from.core(), Vec2::new(196.9, -87.0).core(), Mover::default())
            .expect("a route");
        assert!(route.barred.is_none(), "{route:?}");
        let end = route.points.last().expect("an end").xy();
        assert!(end.distance(Vec2::new(196.9, -87.0).core()) < 1.0, "{end:?}");
        let out = grid
            .find_route(from.core(), Vec2::new(158.0, -97.0).core(), Mover::default())
            .expect("an answer");
        let (r, c) = grid.cell_of(out.barred.expect("the entrance door bars it"));
        let install = app.world().resource::<crate::world::level::Install>().0.clone();
        let area = crate::world::area::Area::read(&install, "orz230ar_gangsters_hideout").expect("area");
        let door = area
            .placeables
            .iter()
            .find(|p| p.tag == "orz230ip_jarvia_ent_door")
            .expect("the entrance door");
        assert!(shuts(&install, door, &bare, (r, c)));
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
        let Some(install) = crate::test_support::install() else {
            return;
        };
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
            let ground = crate::movement::ground::Ground::read(&install, &area.layout);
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
            let capsule = paragon_core::world::placement::Controller::new(1.8, 0.35);
            let mut slide = paragon_core::ai::movement::controller::Slide(0.0);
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
                    .feet
                    .to_array();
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
    use paragon_core::ai::pathfinding::Mover;

    /// Issue #284: Haven chantry's bricked doorway opened (state 1). Its Open idle (plc_bdoor01_0.mvd.ani) holds the
    /// wall's node, PLC_BDoor01_M, 2.85 m along the placeable's x, as its Open walk patch is the closed one moved so. The
    /// wall's box is kinematic (its cobj's MMHNodeCollisionObjType 1) and follows the node (#288, ground.rs
    /// `kinematic_shapes`): with the node put there, the hero's controller walks the grid's route from the nave through
    /// the doorway into Genitivi's room, to (-4.5, 12.5). With the node at rest, where the closed wall stands, it is held
    /// in the doorway.
    #[test]
    fn the_opened_doorways_wall_slides_aside_and_the_hero_walks_through() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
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
        let mut grid = crate::movement::walkgrid::read(&install.read(&format!("{}.arl", area.layout)).expect("arl"))
            .expect("grid");
        let patch = grid_patches_of(&install, 50)
            .and_then(|p| p.get(1).cloned())
            .expect("the Open patch");
        grid.stamp(
            &patch,
            placed.at.truncate().core(),
            Vec2::new(-facing.sin(), facing.cos()).core(),
        );
        let (from, to) = (Vec2::new(-12.0, 6.45), Vec2::new(-4.5, 12.5));
        let route = grid
            .find_route(from.core(), to.core(), Mover::default())
            .expect("an answer");
        assert!(route.barred.is_none(), "{route:?}");
        assert!(
            route.points.last().is_some_and(|p| p.xy().distance(to.core()) < 0.05),
            "{route:?}"
        );
        let walk = |shift: f32| {
            let ground = crate::movement::ground::Ground::read(&install, &area.layout);
            let (phy, mmh) = crate::movement::ground::model_shapes(&install, "plc_bdoor01_0").expect("shapes");
            let prop = ground
                .add_placeable(1, &phy, &mmh, placed.at.to_array(), turn.to_array(), true, false)
                .expect("the wall's prop");
            assert_eq!(
                ground.prop_nodes(prop),
                ["plc_bdoor01_m"],
                "the wall's box is kinematic"
            );
            let capsule = paragon_core::world::placement::Controller::new(1.8, 0.35);
            let mut slide = paragon_core::ai::movement::controller::Slide(0.0);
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
                let Some(waypoint) = route.points.get(next).map(|p| p.xy().glam()) else {
                    break;
                };
                let here = Vec2::new(feet[0], feet[1]);
                // A run's frame: 6 m/s for a thirtieth of a second; a waypoint is passed only on it (walk.rs's ARRIVED).
                let step = here + (waypoint - here).clamp_length_max(0.2);
                feet = ground
                    .controller_step(feet, step.to_array(), capsule, &[], &mut slide, 1.0 / 30.0)
                    .feet
                    .to_array();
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
    use super::tests::{area_on_grid, grid};
    use super::*;
    use paragon_core::ai::pathfinding::Mover;

    /// Issue #291: Haven's village (urn100ar_cultists_village): from the arrival at (334, 135), the routes to (300, 180) and to the
    /// chantry door (urn100ip_to_chantry) walked by the hero's controller through the level's shapes and the placeables',
    /// the waypoints passed as the path follower passes them ([`crate::movement::walk::follow`], AdvanceAlongPath 0x00A63F40). Both walks reach
    /// their route's end.
    #[test]
    fn the_hero_walks_from_havens_arrival_to_the_chantry() {
        let Some((app, _, ids)) = area_on_grid("urn100ar_cultists_village") else {
            return;
        };
        let install = &app.world().resource::<crate::world::level::Install>().0;
        let world = rules::rules(app.world());
        let grid = grid(&app);
        let area = crate::world::area::Area::read(install, "urn100ar_cultists_village").expect("area");
        let ground = crate::movement::ground::Ground::read(install, &area.layout);
        // The placeables' shapes, as ground.rs's `placeable_shapes` puts them in: a door's by its state, the rest on.
        for id in world.ids() {
            let (Some(o), Some(place), Some(appearance)) = (
                world.get(id),
                world.place(id),
                world.model_state(id).map(|m| m.appearance),
            ) else {
                continue;
            };
            if o.kind != paragon_core::world::state::object::ObjectType::Placeable
                || appearance <= 0
                || !world.activity(id).is_some_and(|a| a.active)
            {
                continue;
            }
            let Some((phy, mmh)) = install
                .table_cell("placeable_types.gda", appearance, "ModelName")
                .ok()
                .and_then(|c| c.text().map(str::to_ascii_lowercase))
                .and_then(|m| crate::movement::ground::model_shapes(install, &m))
            else {
                continue;
            };
            let data = crate::scripting::install_data::InstallData::new(install, None);
            let on = !paragon_core::world::objects::door::is_door(world, None, id)
                || paragon_core::world::objects::door::door_blocks(world, Some(&data), id);
            let half = place.facing().to_radians() * 0.5;
            ground.add_placeable(
                id,
                &phy,
                &mmh,
                place.position.to_array(),
                [0.0, 0.0, half.sin(), half.cos()],
                on,
                false,
            );
        }
        // A run's frames (6 m/s, a thirtieth of a second) along a route, the waypoints passed by `follow`; where the walk
        // ends.
        let walk = |points: &[Vec3]| {
            let capsule = paragon_core::world::placement::Controller::new(1.8, 0.35);
            let mut slide = paragon_core::ai::movement::controller::Slide(0.0);
            let mut feet = points[0].to_array();
            let mut next = 1;
            let flat: Vec<paragon_core::math::Vec2> = points.iter().map(|p| p.truncate().core()).collect();
            for _ in 0..3000 {
                if next >= points.len() {
                    break;
                }
                let here = Vec2::new(feet[0], feet[1]);
                let advance = paragon_core::ai::movement::aim_along_path(
                    here.core(),
                    &flat,
                    next,
                    0.0,
                    0.2,
                    Vec2::new(0.0, 0.0).core(),
                );
                feet = ground
                    .controller_step(
                        feet,
                        advance.position.glam().to_array(),
                        capsule,
                        &[],
                        &mut slide,
                        1.0 / 30.0,
                    )
                    .feet
                    .to_array();
                if advance.passed {
                    next += 1;
                }
            }
            Vec2::new(feet[0], feet[1])
        };
        let from = Vec2::new(334.0, 135.0);
        let door = world.place(ids["urn100ip_to_chantry"]).expect("the chantry door");
        for to in [Vec2::new(300.0, 180.0), Vec2::new(door.position.x, door.position.y)] {
            let route = grid
                .find_route(from.core(), to.core(), Mover::default())
                .expect("a route");
            assert!(route.barred.is_none(), "{route:?}");
            let end = route.points.last().expect("an end").xy();
            assert!(end.distance(to.core()) < 1.5, "{end:?}");
            let points = route.points.clone().glam();
            let walked = walk(&points);
            assert!(walked.distance(end.glam()) < 0.05, "to {to:?}: {walked:?}");
        }
    }
}
