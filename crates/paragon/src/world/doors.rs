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
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::game::party::PartyData;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::world::doors::{facing_direction, patch_index};
use paragon_core::world::objects::placeable::Placeable;
use paragon_core::world::state::activity::Activity;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::{ObjectId, Objects};

pub struct DoorsPlugin;

impl Plugin for DoorsPlugin {
    fn build(&self, app: &mut App) {
        // A state the world pass set is played in its frame (`ForScript_SetPlaceableState` 0x0074F9D0 plays at once).
        app.add_systems(
            Update,
            placeable_looks
                .after(crate::frame::WorldPassSet)
                .before(crate::frame::ModeUpdateSet),
        )
        // The doors shown for the scene and the placeables' fades, among the camera's fades once the frame's transforms
        // are propagated.
        .add_systems(
            PostUpdate,
            (show_doors_for_scene, fade_placeables)
                .chain()
                .in_set(crate::camera::CameraFadeSystems)
                .after(TransformSystems::Propagate),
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
/// transition's: the state's idle loops, and a door's `open` idle names ClosedToOpened at 0 s as its `closetoopen`
/// does, so only the change sounds; inferred).
fn clip_of(
    install: &paragon_assets::Index,
    tree: &str,
    animation: i32,
    rest: &HashMap<String, Vec3>,
    sounds: bool,
) -> Option<AnimationClip> {
    let tree: std::borrow::Cow<'_, str> = if tree.ends_with(".anb") {
        tree.into()
    } else {
        format!("{tree}.anb").into()
    };
    let file = install.anim_clip_in_tree(&tree, animation)?;
    let clip = paragon_data::animation_clips::read_clip(install, &file).ok()?;
    let mut made = crate::creature::anim::bevy_clip(&clip, rest);
    if sounds {
        crate::audio::creature_sound::add_placeable_events(install, &file, &mut made);
    }
    Some(made)
}

/// Each drawn placeable plays what its state machine asks (`paragon_core::world::objects::placeable::Look`, the play
/// calls of `ForScript_SetPlaceableState` 0x0074F9D0): a transition then the state's idle, or the idle at once. The end
/// of a transition is told back (`OnAnimEventAnimationDone` 0x0074D200) after all looks have been played.
fn placeable_looks(
    Looks {
        mut commands,
        install,
        rules,
        mut clips,
        mut graphs,
        mut placeables,
        mut kinds,
        mut ended,
    }: Looks,
) {
    // The placeables whose animation ended this frame: `CCPlaceable::OnAnimEventAnimationDone` (0x0074D200) runs for
    // each.
    for (entity, drawn, rest, shown, player) in &mut placeables {
        let (Some(object), Some(model), Some(placeable)) = (
            rules.drawn(*drawn),
            rules.drawn_model_state(*drawn),
            rules.drawn_placeable(*drawn),
        ) else {
            continue;
        };
        let appearance = model.appearance;
        let object = object.id;
        let Some((asked, look)) = placeable.look() else {
            continue;
        };
        let first = shown.is_none();
        // The ask already played: a transition played out goes on to the idle it leads to.
        if let (Some(mut shown), Some(mut player)) = (shown, player)
            && shown.asked == asked
        {
            if let (Some(transition), Some(idle)) = (shown.transition, shown.idle)
                && player
                    .animation(transition)
                    .is_none_or(bevy::animation::ActiveAnimation::is_finished)
            {
                player.stop(transition);
                player.play(idle).repeat();
                shown.transition = None;
                ended.push(object);
            }
            continue;
        }
        // The state table is the type's StateController; a type with no blend tree (the area transitions', #586) has no
        // clip to play, so its changes end where they are made (below).
        let Some((controller, tree)) = kinds
            .entry(appearance)
            .or_insert_with(|| {
                paragon_data::placeable_types::state_controller_of(&install.0, appearance)
                    .map(|c| (c, paragon_data::placeable_types::blend_tree_of(&install.0, appearance)))
            })
            .as_ref()
        else {
            continue;
        };
        let state = placeable.state();
        let mut graph = AnimationGraph::new();
        let mut add = |animation: Option<i32>, sounds: bool| {
            animation
                .and_then(|a| clip_of(&install.0, tree.as_deref()?, a, &rest.0, sounds))
                .map(|clip| graph.add_clip(clips.add(clip), 1.0, graph.root))
        };
        let idle = add(
            paragon_data::placeable_types::animation_of(&install.0, controller, state, state),
            false,
        );
        // A model drawn for the first time shows its state's idle at once, whatever was asked before it was drawn.
        let from = match look {
            paragon_core::world::objects::placeable::Look::Transition { from, .. } if !first => Some(from),
            _ => None,
        };
        let transition = from.and_then(|from| {
            add(
                paragon_data::placeable_types::animation_of(&install.0, controller, from, state),
                true,
            )
        });
        let mut player = AnimationPlayer::default();
        match (transition, idle) {
            (Some(t), _) => _ = player.play(t),
            (_, Some(i)) => _ = player.play(i).repeat(),
            _ => {}
        }
        // A state with no transition clip has none to end (INFERRED, #169: the exe reaches the done handler through the
        // state's own animation's end events, which this host does not raise), so the change itself is taken as its
        // end.
        // A state change made before the placeable was first drawn plays no transition here, so its transition byte
        // (+0x6CC) is cleared as the animation's end would (0x0074D200) rather than left to keep the placeable from
        // being picked.
        if (from.is_some() && transition.is_none()) || (first && placeable.transition_playing()) {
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
    // The core completion rule clears private transition flags and can fade and queue a dead placeable for removal.
    for id in ended.drain(..) {
        let install = install.0.clone();
        commands.queue(move |world: &mut World| {
            let data = crate::scripting::install_data::InstallData::new(&install, None);
            paragon_core::world::objects::placeable::placeable_animation_done(rules::rules_mut(world), Some(&data), id);
        });
    }
}

/// What the placeables' looks read and play: the install's clips, the objects' asks, the drawn placeables and the
/// kinds' state controllers read so far.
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
    kinds: Local<'s, HashMap<i32, Option<(String, Option<String>)>>>,
    ended: Local<'s, Vec<u32>>,
}

/// Where `user` walks to to use a placeable: its melee-ring spot (`WalkGrid::melee_ring_spot`, 0x0074F240 over
/// 0x0074DFB0, DAOLib dev/PLACEABLES.md (a)), from its patch for its state, its facing, the user's PersonalSpace, its
/// InteractRadius, its circle where the patch gives no spot (`paragon_core::world::doors::use_circle_radius`) and, for
/// a door, its extra and its line of sight to each spot (the level's collision `ground`, `Ground::attack_sight`; none
/// where the area has no collision); `probe` is the user's, for IsLocationSafe's ray over `ground`; `target` is the
/// placeable's id in `world`, whose place, model state and placeable's part the spot reads. None where no spot is found
/// (`COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`, -5), and where the target has no place or model.
pub fn use_spot(
    install: &paragon_assets::Index,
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
    // Its InteractRadius (`GetInteractionRadius` 0x006953D0, +0x3CC): the .are instance's where it has one (no .utp has
    // the field), else the constructor's 0.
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
    let state = world.placeable(target).map_or(0, Placeable::state);
    // Combat::LineOfSight (0x0067C750) from a spot to the placeable, the spot given as its start (0x0074F240 with the
    // spot's ground height, `GetGridHeightAt`; the walk grid's cell height): raised by the user's `GetHeight(1)`
    // (`eye`, the head node's height, 1.75 with none: 0x006A1A30, 0x006A1AF6,
    // `paragon_core::game::combat::attack::line_of_sight::head_height`) to the placeable's slot 29 point
    // (`CCPlaceable::GetStrikePoint` 0x0074D580), mask 4 or 0x24 for an area transition
    // (`paragon_core::game::combat::attack::line_of_sight::sight_ray_from`).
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
    let patches = paragon_data::placeable_types::patches_of(install, target_model.appearance);
    let patch = patches.as_deref().and_then(|p| p.get(patch_index(state)?));
    let scene = crate::movement::walkgrid::SceneOf(ground);
    grid.melee_ring_spot(
        patch,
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
/// 0x006403F0, which the two modes' entry and leaving call): core's `show_doors_for_scene` at each edge of the game
/// mode's being a conversation or a cutscene.
pub(crate) fn show_doors_for_scene(
    install: Option<Res<crate::world::level::Install>>,
    mode: Option<Res<GameModeController>>,
    party: Option<Res<PartyData>>,
    table: Option<Res<Objects>>,
    objects: Query<&Object>,
    places: Query<&Place>,
    mut doors: Query<(&Object, &Place, &Placeable, Option<&Activity>, &mut ModelState)>,
    mut in_scene: Local<bool>,
) {
    use paragon_core::world::game::Data;
    use paragon_core::world::state::object::ObjectType;
    let (Some(install), Some(mode), Some(party), Some(table)) = (install, mode, party, table) else {
        return;
    };
    let now = matches!(
        mode.mode(),
        paragon_core::gui::GameMode::Dialog | paragon_core::gui::GameMode::Cutscene
    );
    if std::mem::replace(&mut *in_scene, now) == now {
        return;
    }
    let controlled = paragon_core::game::party::selection::controlled(&party);
    let Some(area) = table
        .entity(controlled)
        .and_then(|e| places.get(e).ok())
        .map(|p| p.area)
    else {
        return;
    };
    if table
        .entity(area)
        .and_then(|e| objects.get(e).ok())
        .is_none_or(|o| o.kind != ObjectType::Area)
    {
        return;
    }
    let data = crate::scripting::install_data::InstallData::new(&install.0, None);
    for (object, place, placeable, activity, mut model) in &mut doors {
        if place.area != area || object.kind != ObjectType::Placeable {
            continue;
        }
        let base_type = placeable
            .base_type
            .unwrap_or_else(|| paragon_core::tables::placeable_types::base_type(&data, model.appearance))
            & 0xFF;
        if base_type != paragon_core::world::objects::door::DOOR_BASE_TYPE {
            continue;
        }
        let blocks = activity.is_some_and(|a| a.active)
            && data
                .placeable_state(model.appearance, i32::from(placeable.state() as u16))
                .map(paragon_core::world::objects::placeable::StateRow::from_cells)
                .is_some_and(|row| row.blocks_sight());
        // At entry doors are opaque; at exit their state supplies the open-door alpha again.
        model.fade_scale = if !blocks && !now {
            paragon_core::world::objects::door::OPEN_DOOR_ALPHA
        } else {
            1.0
        };
    }
}

/// Each drawn placeable's alpha read from the rules ([`fade_placeables`] gives it to the meshes): the scene's fade
/// times the object's one fade scale, which the door's open alpha and the alpha effects both write. The model's alpha,
/// `UpdateFade` 0x00695A90 times the fade scale `SetFadeScale` (0x00699F60) keeps, which `UpdateDoorCollision`
/// (0x0074E850) writes through slot 0x5C.
pub(crate) fn placeable_alphas(
    world: &World,
    placeables: &Query<(Entity, &Draws), With<PlaceableRest>>,
    ids: &Query<&ObjectId>,
    alphas: &mut Vec<(Entity, f32)>,
) {
    if rules::has_rules(world) {
        let rules = rules::rules(world);
        alphas.extend(placeables.iter().filter_map(|(entity, drawn)| {
            let id = drawn.id_in(ids)?;
            let alpha = paragon_core::world::objects::scene::draw_alpha(rules, id);
            Some((entity, alpha))
        }));
    }
}

#[derive(SystemParam)]
pub(crate) struct FadePlaceables<'w, 's> {
    commands: Commands<'w, 's>,
    children: Query<'w, 's, &'static Children>,
    meshes: Query<'w, 's, (&'static mut PathMaterials, Option<&'static CameraFaded>)>,
    assets: FadeAssets<'w>,
    given: Local<'s, HashMap<Entity, f32>>,
}

/// Each drawn placeable's alpha ([`placeable_alphas`]) given to its meshes where it changed.
pub(crate) fn fade_placeables(
    mut access: ParamSet<(&World, FadePlaceables)>,
    placeables: Query<(Entity, &Draws), With<PlaceableRest>>,
    ids: Query<&ObjectId>,
    mut alphas: Local<Vec<(Entity, f32)>>,
) {
    placeable_alphas(access.p0(), &placeables, &ids, &mut alphas);
    let FadePlaceables {
        mut commands,
        children,
        mut meshes,
        mut assets,
        mut given,
    } = access.p1();
    for (entity, alpha) in alphas.drain(..) {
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
    use crate::movement::ground::Ground;
    use crate::world::area::{Area, Placed};
    use paragon_core::ai::movement::controller::Slide;
    use paragon_core::ai::pathfinding::Mover;
    use paragon_core::ai::pathfinding::grid::WalkGrid;
    use paragon_core::game::combat::attack::line_of_sight::DEFAULT_HEAD;
    use paragon_core::world::placement::{Controller, SafeProbe};
    use paragon_core::world::state::object::ObjectType;
    use paragon_data::tables::Tables;

    /// The walker's personal space and its controller capsule's radius in these tests.
    const WALKER_RADIUS: f32 = 0.35;

    /// A run's frame, a thirtieth of a second, and the step it takes at 6 m/s.
    const FRAME: f32 = 1.0 / 30.0;
    const RUN_STEP: f32 = 0.2;

    /// A placeable's patches where its appearance is ever put on the walk grid: a door, or a model whose physics
    /// object's groups mask leaves bit 0 (Items) clear (`ApplyWalkPatch` 0x0074DBA0's test of the mask `AddToScene`
    /// 0x0074F7A0 takes).
    fn grid_patches_of(
        install: &paragon_assets::Index,
        appearance: i32,
    ) -> Option<std::sync::Arc<Vec<paragon_core::ai::pathfinding::placeable_patch::WalkPatch>>> {
        let door = paragon_data::placeable_types::base_type(install, appearance)
            == Some(paragon_core::world::objects::door::DOOR_BASE_TYPE);
        let stamps =
            door || paragon_data::placeable_types::groups_mask(install, appearance).is_some_and(|mask| mask & 1 == 0);
        paragon_data::placeable_types::patches_of(install, appearance).filter(|_| stamps)
    }

    /// The bare walk grid of a layout, as the level reads it.
    fn bare_grid(install: &paragon_assets::Index, layout: &str) -> WalkGrid {
        crate::movement::walkgrid::read(&install.read(&format!("{layout}.arl")).expect("arl")).expect("grid")
    }

    /// The turn about z the area gives a placeable, and the facing it makes on the grid.
    fn turn_of(p: &Placed) -> (f32, Vec2) {
        let (_, _, z) = p.turn.to_euler(EulerRot::XYZ);
        (z, Vec2::new(-z.sin(), z.cos()))
    }

    /// The area's placeable `p`'s patch in `state` stamped on `grid` where the area places it; false where its
    /// appearance is never put on the grid or has no patch for the state.
    fn stamp_placed(install: &paragon_assets::Index, grid: &mut WalkGrid, p: &Placed, state: i32) -> bool {
        let Some(patch) = crate::world::area::placeable_appearance(install, &p.template)
            .and_then(|appearance| grid_patches_of(install, appearance))
            .and_then(|patches| patches.get(state as usize).cloned())
        else {
            return false;
        };
        grid.stamp(&patch, p.at.truncate().core(), turn_of(p).1.core());
        true
    }

    /// The area's placeable `p` added to `world` with its appearance, facing, and `area`.
    fn add_placed(world: &mut paragon_core::world::World, p: &Placed, appearance: i32, area: u32) -> u32 {
        let id = world.add(ObjectType::Placeable, &p.tag, &p.template, area, p.at.core());
        world.model_state_mut(id).expect("object").appearance = appearance;
        world
            .place_mut(id)
            .expect("object")
            .set_facing(turn_of(p).0.to_degrees());
        id
    }

    /// A default-mover route on `grid` from `from` to `to`.
    fn route(grid: &WalkGrid, from: Vec2, to: Vec2) -> Option<paragon_core::ai::pathfinding::request_path::Route> {
        grid.find_route(from.core(), to.core(), Mover::default())
    }

    /// Reads an environment variable parsed as `T`, falling back to `default`.
    fn env_parse<T: std::str::FromStr>(name: &str, default: T) -> T {
        std::env::var(name).ok().and_then(|s| s.parse().ok()).unwrap_or(default)
    }

    /// Adds a world placeable's collision shapes to `ground` when its model has shapes.
    fn add_placeable_shapes(
        install: &paragon_assets::Index,
        world: &paragon_core::world::World,
        ground: &Ground,
        id: u32,
        appearance: i32,
        sight_only: bool,
    ) {
        let Some(place) = world.place(id) else {
            return;
        };
        let Some((phy, mmh)) = install
            .table_cell("placeable_types.gda", appearance, "ModelName")
            .ok()
            .and_then(|c| c.text().map(str::to_ascii_lowercase))
            .and_then(|m| crate::movement::ground::model_shapes(install, &m))
        else {
            return;
        };
        let data = crate::scripting::install_data::InstallData::new(install, None);
        let on = !paragon_core::world::objects::door::is_door(world, Some(&data), id)
            || paragon_core::world::objects::door::door_blocks(world, Some(&data), id);
        ground.add_placeable(
            id,
            &phy,
            &mmh,
            place.position.to_array(),
            Quat::from_rotation_z(place.facing().to_radians()).to_array(),
            on,
            sight_only,
        );
    }

    /// The area's placeable of a tag.
    fn placed<'a>(area: &'a Area, tag: &str) -> &'a Placed {
        area.placeables.iter().find(|p| p.tag == tag).expect(tag)
    }

    /// [`use_spot`] for the walker of these tests (its personal space, the default head) from `user`.
    fn walker_spot(
        install: &paragon_assets::Index,
        grid: &WalkGrid,
        world: &paragon_core::world::World,
        target: u32,
        ground: Option<&Ground>,
        user: Vec3,
        retry: bool,
    ) -> Option<Vec2> {
        let probe = SafeProbe::default();
        use_spot(
            install,
            grid,
            world,
            target,
            ground,
            user,
            WALKER_RADIUS,
            DEFAULT_HEAD,
            retry,
            &probe,
        )
    }

    /// Steps the hero's controller one frame toward `target` over `ground`.
    fn step_feet(ground: &Ground, feet: [f32; 3], target: Vec2, slide: &mut Slide) -> [f32; 3] {
        ground
            .controller_step(feet, target.to_array(), capsule(), &[], slide, FRAME)
            .feet
            .to_array()
    }

    /// Reads `layout`'s ground and adds `plc_bdoor01_0` at `placed` with `turn`.
    fn bdoor_ground(
        install: &std::sync::Arc<paragon_assets::Index>,
        layout: &str,
        placed: &Placed,
        turn: Quat,
    ) -> (Ground, u32) {
        let ground = Ground::read(install, layout);
        let (phy, mmh) = crate::movement::ground::model_shapes(install, "plc_bdoor01_0").expect("shapes");
        let prop = ground
            .add_placeable(1, &phy, &mmh, placed.at.to_array(), turn.to_array(), true, false)
            .expect("the wall's prop");
        (ground, prop)
    }

    /// The hero's controller run over `ground` from `feet` along `path`, a run's frame at a time for at most `frames`,
    /// a waypoint passed only on it (walk.rs's ARRIVED), so one the controller holds short of is walked toward again,
    /// frame after frame: where the walk ends.
    fn run_along(ground: &Ground, mut feet: [f32; 3], path: &[Vec2], slide: &mut Slide, frames: usize) -> Vec2 {
        let mut next = 0;
        for _ in 0..frames {
            let Some(&waypoint) = path.get(next) else { break };
            let here = Vec2::new(feet[0], feet[1]);
            feet = step_feet(ground, feet, here + (waypoint - here).clamp_length_max(RUN_STEP), slide);
            if Vec2::new(feet[0], feet[1]).distance(waypoint) < 0.01 {
                next += 1;
            }
        }
        Vec2::new(feet[0], feet[1])
    }

    /// The hero's controller capsule.
    fn capsule() -> Controller {
        Controller::new(1.8, WALKER_RADIUS)
    }

    /// Issue #80: Ishal's first floor with every placeable stamped as at the area's load. The doors on the way
    /// (ambush_door_02 at (29, -7), the one at (34, -19.7)) are shut (kind 7), the way from the chest room to the
    /// stairs goes through them: RequestPath answers 6 (a barred route naming the door) and the use of the stairs walks
    /// to its melee-ring spot, which is free ground.
    #[test]
    fn the_shut_door_bars_the_way_to_the_stairs_and_the_stairs_have_a_spot() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let area = Area::read(&install, "pre410ar_tower_level_1").expect("area");
        let mut grid = bare_grid(&install, "ost001d");
        let bare = grid.clone();
        let mut doors = Vec::new();
        for (id, p) in area.placeables.iter().enumerate() {
            stamp_placed(&install, &mut grid, p, p.state);
            if p.tag.contains("door") && p.state == 0 {
                doors.push(id);
            }
        }
        let stairs = placed(&area, "pre410ip_to_tower2");
        let appearance = crate::world::area::placeable_appearance(&install, &stairs.template).expect("appearance");
        let mut world = paragon_core::world::World::default();
        let id = add_placed(&mut world, stairs, appearance, 0);
        let from = Vec2::new(16.0, -8.0);
        let spot = walker_spot(&install, &grid, &world, id, None, from.extend(stairs.at.z), false).expect("a spot");
        assert!(grid.is_free(spot.core(), Mover::default().stamp_radius()));
        let barred = route(&grid, from, spot).expect("an answer").barred.expect("answer 6");
        let (r, c) = grid.cell_of(barred);
        // The first shut door on the way (ambush_door_02, then the first floor's own at (34, -19.7)).
        assert!(
            doors
                .iter()
                .any(|&d| shuts(&install, &area.placeables[d], &bare, (r, c))),
            "{barred:?}"
        );
    }

    /// Whether the area's placeable `p`, its patch in the state the area gives it stamped alone on `bare` where the
    /// area places it, shuts the cell `(r, c)` (kind 7 or more where the bare grid has it open): the door that bars a
    /// walk there. The grid keeps kinds alone (`StampPatch` 0x00A46CC0 notes no owner), so the stamp is made again to
    /// ask.
    fn shuts(install: &paragon_assets::Index, p: &Placed, bare: &WalkGrid, (r, c): (i32, i32)) -> bool {
        let mut alone = bare.clone();
        stamp_placed(install, &mut alone, p, p.state) && bare.kind(r, c) < 7 && alone.kind(r, c) >= 7
    }

    /// An area's walk grid with every placeable stamped as at the area's load (the survey below).
    fn stamped_grid(area_name: &str) -> Option<WalkGrid> {
        let install = crate::test_support::install()?;
        let area = Area::read(&install, area_name).expect("area");
        let mut grid = bare_grid(&install, &area.layout);
        // The states the running game's saved placeables are in, where they are not the area file's:
        // `PARAGON_SURVEY_STATES="tag=state,tag=state"`.
        let states_env = std::env::var("PARAGON_SURVEY_STATES").ok();
        let overrides: HashMap<&str, i32> = states_env
            .as_deref()
            .into_iter()
            .flat_map(|l| l.split(','))
            .filter_map(|kv| kv.split_once('=').and_then(|(t, v)| Some((t, v.parse().ok()?))))
            .collect();
        for p in &area.placeables {
            let state = overrides.get(p.tag.as_str()).copied().unwrap_or(p.state);
            stamp_placed(&install, &mut grid, p, state);
        }
        // `PARAGON_SURVEY_CREATURES=1`: the area's creatures standing where it places them, stamped as the engine does
        // (#130), for the vanilla samples that were taken with creatures about.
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
    /// (-20.4, 35.3), a diagonal door the straight line from the hero meets along its length. The line puts the first
    /// spot beyond the door's end, on the side the hero cannot reach without crossing the door, so the walk to it is
    /// barred by the door itself (answer 6 naming it); ApproachMelee's second ask (`retry`, 0x0074F240's 5th argument)
    /// takes the far side's spot, which the hero reaches.
    #[test]
    fn a_door_that_bars_the_walk_to_its_near_spot_is_used_from_its_far_side() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let area = Area::read(&install, "pre430ar_tower_level_3").expect("area");
        let grid = stamped_grid("pre430ar_tower_level_3").expect("grid");
        let ground = Ground::read(&install, &area.layout).walk().cloned();
        let from = Vec2::new(7.9, -7.9);
        let bare = bare_grid(&install, &area.layout);
        let p = area
            .placeables
            .iter()
            .find(|p| (p.at.x + 20.4).abs() < 0.1 && (p.at.y - 35.3).abs() < 0.1)
            .expect("the door");
        let appearance = crate::world::area::placeable_appearance(&install, &p.template).expect("appearance");
        let mut world = paragon_core::world::World::default();
        let id = add_placed(&mut world, p, appearance, 0);
        let spot =
            |retry| walker_spot(&install, &grid, &world, id, ground.as_ref(), from.extend(0.0), retry).expect("a spot");
        let (near, far) = (spot(false), spot(true));
        let bar = route(&grid, from, near)
            .and_then(|r| r.barred)
            .expect("the near spot is barred");
        let (r, c) = grid.cell_of(bar);
        assert!(shuts(&install, p, &bare, (r, c)), "the door itself bars it");
        let far_route = route(&grid, from, far).expect("a route to the far side");
        assert!(far_route.barred.is_none() && far_route.points.len() >= 2, "{far:?}");
        assert!(near.distance(far) > 1.0, "{near:?} {far:?}");
    }

    /// Issue #96 survey of the engine's searches against ours, `PARAGON_SURVEY=<area>` with the rest of the switches in
    /// the test (`cargo test -p paragon path_survey -- --ignored --nocapture`): `PARAGON_SURVEY_DUMP=<json>` writes
    /// sample goals for Eluvian's `geometry` with `walk` to be asked (over the grid's free cells,
    /// `PARAGON_SURVEY_STRIDE` cells apart, from `PARAGON_SURVEY_FROM="x,y"`); `PARAGON_SURVEY_RAW` measures the
    /// search's cells, not the smoothed path (the engine's passes, walksmooth.rs); `PARAGON_SURVEY_SIZE` gives the
    /// walker's personal space, `PARAGON_SURVEY_MAP="x0,y0,x1,y1"` prints the kinds of a window and
    /// `PARAGON_SURVEY_POINTS` the points of each walk that differs; `PARAGON_SURVEY_ALL` also runs the first level
    /// alone and the flat search; `PARAGON_SURVEY_IN=<json>` reads what the engine answered (rows of `to`, `from`,
    /// `result`, `length`, `reached`) and prints each beside this search's route.
    /// `PARAGON_RING_DUMP=<area>,<out.json>,x0,y0,x1,y1`: the walk grid's kinds over a window (the area's placeables
    /// stamped as [`stamped_grid`] does), for rebuilding a melee ring offline at a recorded fight's positions (#213):
    /// the cell size, the base, and each cell's (row, column, middle, kind) whose middle is in the window.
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

    /// #266: Redcliffe castle's dungeon is two parts, no walkable cell between y 12 and 41. A move from Jowan's cells
    /// toward the courtyard door finds no route, and RequestPath's last fallback, WalkLine (0x00685920) through the
    /// level's shapes, meets the walls between: no path (answer 5). With no shapes the line is clear, as the engine's
    /// is with no physics world (0x006851D0), and the two points are the path.
    #[test]
    fn the_last_fallback_line_is_stopped_by_the_dungeon_walls() {
        let Some(grid) = stamped_grid("arl210ar_castle_dungeon") else {
            return;
        };
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let layout = Area::read(&install, "arl210ar_castle_dungeon").expect("area").layout;
        let scene = Ground::read(&install, &layout);
        assert!(grid.clearance > 0.0, "the layout's AreaGridClearance");
        let (from, to) = (Vec2::new(-15.4, 44.5), Vec2::new(3.9, 8.0));
        assert!(
            grid.find_route_with(
                from.core(),
                to.core(),
                Mover::default(),
                true,
                Some(&crate::movement::walkgrid::SceneOf(Some(&scene))),
                &mut Default::default()
            )
            .is_none()
        );
        // The ends are within 0.5 m of a height, so it is the line that refuses the fallback.
        let z = |p: Vec2| scene.height([p.x, p.y, grid.cell_height(p.core())]);
        assert!((z(from) - z(to)).abs() <= 0.5);
        assert!(!scene.walk_line(
            from.extend(z(from)),
            to.extend(z(to)),
            Mover::default().stamp_radius(),
            paragon_core::ai::pathfinding::placement::WALK_SEGMENT_LIFT,
            grid.clearance
        ));
        let bare = route(&grid, from, to).expect("the line");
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
            let install = crate::test_support::install().expect("the install");
            let layout = Area::read(&install, &name).expect("area").layout;
            Ground::read(&install, &layout).walk().cloned()
        };
        if let Ok(out) = std::env::var("PARAGON_SURVEY_DUMP") {
            let stride: i32 = env_parse("PARAGON_SURVEY_STRIDE", 40);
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
        let tolerance: f32 = env_parse("PARAGON_SURVEY_TOL", 0.1);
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
            size: env_parse("PARAGON_SURVEY_SIZE", Mover::default().size),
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
    /// appearance (its template's), state, activity and facing as the area places them, its model entered into the
    /// scene (`OnModelReady` 0x00751FB0 with `AddToScene` 0x0074F7A0: its collision mask taken and its patch stamped).
    /// Returns the app, the bare grid, the read area, and the placeables' ids by tag (the last of a tag); none without the install.
    fn area_on_grid(name: &str) -> Option<(App, WalkGrid, Area, HashMap<String, u32>)> {
        let install = crate::test_support::install()?;
        let area = Area::read(&install, name).expect("area");
        let bare = bare_grid(&install, &area.layout);
        let mut world = paragon_core::world::World::default();
        let module = world.module();
        let area_object = world.add(ObjectType::Area, name, name, module, paragon_core::math::Vec3::ZERO);
        let mut level = crate::movement::walk::LevelGrid(Some(bare.clone()));
        crate::movement::walk::install_level_grid(&mut world, &mut level, &install, Some(area_object));
        let mut ids = HashMap::default();
        for p in &area.placeables {
            let appearance = crate::world::area::placeable_appearance(&install, &p.template).unwrap_or(0);
            let id = add_placed(
                &mut world,
                p,
                appearance,
                paragon_core::scripting::value::OBJECT_INVALID,
            );
            world.activity_mut(id).expect("object").active = p.active;
            world.placeable_mut(id).unwrap().load(p.state);
            world.put_in_area(id, area_object);
            crate::scripting::install_data::with_install_data(&mut world, &install, |f| f.on_model_ready(id, false));
            ids.insert(p.tag.clone(), id);
        }
        let mut app = App::new();
        app.insert_resource(crate::world::level::Install(install))
            .insert_resource(crate::world::level::ShownArea(Some(area_object)));
        rules::rules_into(app.world_mut(), world);
        Some((app, bare, area, ids))
    }

    /// The world's walk grid of the area shown.
    fn grid(app: &App) -> &WalkGrid {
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

    /// The grid read again as `walk::read_grid` reads it on an area returned to or a save loaded into the area shown: a
    /// new grid handed to the world for the area, the same objects in the same states and places in it, which stamp it.
    fn read_again(app: &mut App, bare: &WalkGrid) {
        let install = app.world().resource::<crate::world::level::Install>().0.clone();
        let area = app.world().resource::<crate::world::level::ShownArea>().0;
        let mut level = crate::movement::walk::LevelGrid(Some(bare.clone()));
        let world = rules::rules_mut(app.world_mut());
        crate::movement::walk::install_level_grid(world, &mut level, &install, area);
    }

    /// Runs `check` on the area's grid and then on the grid read again ([`read_again`]).
    fn check_both_grids(app: &mut App, bare: &WalkGrid, mut check: impl FnMut(&str, &App, &WalkGrid)) {
        for pass in ["the area's grid", "the grid read again"] {
            if pass != "the area's grid" {
                read_again(app, bare);
            }
            check(pass, app, grid(app));
        }
    }

    /// Issue #248: the Gauntlet's three locked doors (state 1, Closed_Locked, whose patch is kind 8: the Guardian's
    /// door, the riddle door and the doppelganger's) hold a walker on the side it comes from, on the area's grid and
    /// again on a grid read again; on the bare grid it walks through. The hero's walk to the Urn ends at the first
    /// door.
    #[test]
    fn the_gauntlets_locked_doors_hold_on_a_grid_read_again() {
        let Some((mut app, bare, _, ids)) = area_on_grid("urn230ar_the_gauntlet") else {
            return;
        };
        let doors = [
            ("urn230ip_guantlet_door", -24.0, -15.0, -3.3),
            ("urn230ip_riddle_door", 31.0, 41.0, -4.0),
            ("urn230ip_dplg_door_2", 79.0, 89.0, -3.3),
        ];
        let holds = |grid: &WalkGrid, door: f32, from: f32, to: f32, y: f32| {
            route(grid, Vec2::new(from, y), Vec2::new(to, y))
                .expect("an answer")
                .points
                .last()
                .is_some_and(|p| p.x < door)
        };
        for (tag, from, to, y) in doors {
            let door = rules::rules(app.world()).place(ids[tag]).expect("door").position.x;
            assert!(
                !holds(&bare, door, from, to, y),
                "{tag}: the bare grid lets the walker through"
            );
        }
        check_both_grids(&mut app, &bare, |pass, app, grid| {
            for (tag, from, to, y) in doors {
                let id = ids[tag];
                assert!(stamped_near(app, grid, &bare, id), "{pass}: {tag}");
                let door = rules::rules(app.world()).place(id).expect("door").position.x;
                assert!(holds(grid, door, from, to, y), "{pass}: {tag} lets the walker through");
            }
            let urn = route(grid, Vec2::new(-50.0, -19.0), Vec2::new(190.0, -4.0)).expect("an answer");
            let end = urn.points.last().expect("an end");
            assert!(end.x < -19.0, "{pass}: the walk to the Urn ends at {end:?}");
        });
    }

    /// Issue #213: the Circle tower's basement, its shut door 0x4315d (genip_door_tev_lrg, appearance 94, rooms
    /// 1291/1278, at (-19.2, -12.0)) stamped with its closed patch (kind 7) on the area's grid and on a grid read
    /// again; a walk through the doorway answers 6 with the door's cell named (PATH_ACTION_REQUIRED, DAOLib
    /// dev/PATHFINDING.md:160, :236).
    #[test]
    fn the_basement_door_bars_the_way_on_a_grid_read_again() {
        let Some((mut app, bare, area, _)) = area_on_grid("bhm700ar_tower_basement") else {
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
        let door = area
            .placeables
            .iter()
            .find(|p| p.template == "genip_door_tev_lrg" && Vec2::new(p.at.x, p.at.y).distance(at) < 0.5)
            .expect("the door as the area places it");
        let (from, to) = (Vec2::new(-19.2, -14.5), Vec2::new(-19.2, -9.5));
        assert!(route(&bare, from, to).expect("an answer").barred.is_none());
        check_both_grids(&mut app, &bare, |pass, _, grid| {
            let barred = route(grid, from, to)
                .expect("an answer")
                .barred
                .unwrap_or_else(|| panic!("{pass}: the doorway walked through"));
            let (r, c) = grid.cell_of(barred);
            assert!(shuts(&install, door, &bare, (r, c)), "{pass}");
            assert!(barred.distance(at.core()) < 2.0, "{pass}: {barred:?}");
        });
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
        let area = Area::read(&install, "pre100ar_kings_camp_night").expect("area");
        let mut grid = bare_grid(&install, &area.layout);
        let ground = Ground::read(&install, &area.layout).walk().cloned();
        let mut world = paragon_core::world::World::default();
        let mut door = None;
        for p in &area.placeables {
            let Some(appearance) = crate::world::area::placeable_appearance(&install, &p.template) else {
                continue;
            };
            let id = add_placed(&mut world, p, appearance, 0);
            world.placeable_mut(id).expect("placeable").load(p.state);
            stamp_placed(&install, &mut grid, p, p.state);
            // The shapes a sight ray can meet: the placeables that block sight (doors and base type 8).
            if let Some(ground) = &ground
                && crate::movement::ground::blocks_sight(&install, appearance)
            {
                add_placeable_shapes(&install, &world, ground, id, appearance, true);
            }
            if p.tag == "pre100ip_to_tower" {
                door = Some(id);
            }
        }
        let door = door.expect("the tower door");
        let door_place = world.place(door).expect("object");
        let user = Vec3::new(648.0, 278.0, door_place.position.z);
        let spot = walker_spot(&install, &grid, &world, door, ground.as_ref(), user, false).expect("a spot");
        Some((grid, door_place.position.glam(), spot))
    }

    /// The ring as 0x0074F240 makes it for that door: the line from the user enters the rectangle at its west end,
    /// where the pushed spot (the door's extra of 2.5 m) is inside the wall, not free; so the near side's spot is
    /// taken, 1.3 m from the rectangle's centre along the facing, free and seen.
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
        let route = route(&grid, Vec2::new(648.0, 278.0), spot).expect("a route");
        assert!(route.barred.is_none() && route.points.len() >= 2, "{spot:?} {route:?}");
        let end = route.points.last().expect("an end").xy();
        assert!(end.distance(door.truncate().core()) < 2.0, "{end:?} {door:?}");
    }

    /// #268 again (the level 2 stairs, `cir210ip_to_level_3` at (5.2, -16.4, 2.5)): the landing's cells are on the grid
    /// (the stair strip climbs to 2.5 m from the southern hall), and the hall the hero arrives in reaches them only
    /// round through room 3297. That way is closed by the two blood mage barriers (`cir210ip_blood_mage_barrier`, team
    /// 134, active), the other by the Metal Door (`genip_door_tev_lrg_r`, Closed_Locked, its patch a strip of kind 8):
    /// DAOLib dev/PLACEABLES.md, "the Circle tower's level 2", where a move from the hall to the stairs fails in
    /// vanilla too until the blood mages' TEAM_DESTROYED makes the barriers inactive (`UT_TeamAppears(134, FALSE,
    /// ...)`, `cir210ar_tower_level_2.nss`:111-130), which takes their patches out (`CCPlaceable::SetActive`
    /// 0x0074F200). So the walk from the hall ends short with the barriers up and reaches the landing once they are
    /// down.
    #[test]
    fn the_level_2_landing_is_reached_from_the_hall_once_the_barriers_drop() {
        let Some((mut app, _, _, _)) = area_on_grid("cir210ar_tower_level_2") else {
            return;
        };
        let (hall, landing) = (Vec2::new(-3.1, 8.1), Vec2::new(4.6, -17.6));
        let end = |app: &App| {
            let route = route(grid(app), hall, landing).expect("an answer");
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
                paragon_core::world::objects::script_commands::set_active(game, id, false);
            });
        }
        let reached = end(&app);
        assert!(reached.xy().distance(landing.core()) < 0.5, "{reached:?}");
        assert!(reached.z > 2.0, "the landing is 2.5 m up: {reached:?}");
    }

    /// #281: the install's tripwires (45, 490) and oil barrel (111) stamp, as a door (90) does; a dwarf's corpse (183)
    /// and a coin bag (139), whose shapes have the Items flag, do not, though each has a `.pwk`.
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
    /// the way from the room (172, -97) to her locked door (197, -85) is open up to the door, past the wires, and the
    /// way back west ends at the shut entrance door (answer 6 naming it).
    #[test]
    fn jarvias_tripwires_leave_the_room_open() {
        let Some((app, bare, area, ids)) = area_on_grid("orz230ar_gangsters_hideout") else {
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
        let to_door = Vec2::new(196.9, -87.0);
        let door_route = route(grid, from, to_door).expect("a route");
        assert!(door_route.barred.is_none(), "{door_route:?}");
        let end = door_route.points.last().expect("an end").xy();
        assert!(end.distance(to_door.core()) < 1.0, "{end:?}");
        let out = route(grid, from, Vec2::new(158.0, -97.0)).expect("an answer");
        let (r, c) = grid.cell_of(out.barred.expect("the entrance door bars it"));
        let install = app.world().resource::<crate::world::level::Install>().0.clone();
        assert!(shuts(
            &install,
            placed(&area, "orz230ip_jarvia_ent_door"),
            &bare,
            (r, c)
        ));
    }

    /// Issue #284: Haven chantry's bricked doorway (urn110ip_doorway_bricked, appearance 50, at (-7.76, 6.43), facing
    /// -90: plc_bdoor01_0.phy's one box, 2.8 m wide and 0.32 thick under PLC_BDoor01_M). The hero's walk to its use
    /// spot, along the path the run gave it (the alcove's mouth at (-9.75, 6.57), then (-9.42, 6.46), (-9.09, 6.36),
    /// the spot at (-8.76, 6.25)), through the level's shapes and the doorway's. Turned by its facing, the box stands
    /// across the alcove's back and the walk reaches the spot; put in at facing 0 (its shapes added before the object
    /// had its facing, which level.rs now sets as the object is made), the box lies along the alcove and holds the hero
    /// at its mouth, at (-9.457, 6.464): the stand seen in play, which ended the use with "stood too long".
    #[test]
    fn the_doorways_box_turned_by_its_facing_leaves_the_way_to_its_spot() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let area = Area::read(&install, "urn110ar_chantry").expect("area");
        let placed = placed(&area, "urn110ip_doorway_bricked");
        // The facing as level.rs gives the object: -90.
        let facing = placed.turn.to_euler(EulerRot::ZYX).0.to_degrees();
        assert!((facing + 90.0).abs() < 0.01, "{facing}");
        let spot = Vec2::new(-8.7599, 6.2532);
        let walk = |degrees: f32| {
            let (ground, _) = bdoor_ground(
                &install,
                &area.layout,
                placed,
                Quat::from_rotation_z(degrees.to_radians()),
            );
            let path = [Vec2::new(-9.42, 6.4642), Vec2::new(-9.0899, 6.3587), spot];
            run_along(&ground, [-9.75, 6.5697, 0.0], &path, &mut Slide(0.0), 120)
        };
        let turned = walk(facing);
        assert!(turned.distance(spot) < 0.05, "turned by its facing: {turned:?}");
        let flat = walk(0.0);
        assert!(
            flat.x < -9.3,
            "at facing 0 the box holds the hero at the alcove's mouth: {flat:?}"
        );
    }

    /// Issue #284: Haven chantry's bricked doorway opened (state 1). Its Open idle (plc_bdoor01_0.mvd.ani) holds the
    /// wall's node, PLC_BDoor01_M, 2.85 m along the placeable's x, as its Open walk patch is the closed one moved so.
    /// The wall's box is kinematic (its cobj's MMHNodeCollisionObjType 1) and follows the node (#288, ground.rs
    /// `kinematic_shapes`): with the node put there, the hero's controller walks the grid's route from the nave through
    /// the doorway into Genitivi's room, to (-4.5, 12.5). With the node at rest, where the closed wall stands, it is
    /// held in the doorway.
    #[test]
    fn the_opened_doorways_wall_slides_aside_and_the_hero_walks_through() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        // The wall's node at rest in the model: its own pose under its parents' (none moves it but the Open idle).
        let nodes = paragon_assets::Model::parse(&install.read("plc_bdoor01_0.mmh").expect("mmh"))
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
        let area = Area::read(&install, "urn110ar_chantry").expect("area");
        let placed = placed(&area, "urn110ip_doorway_bricked");
        let turn = Quat::from_rotation_z(placed.turn.to_euler(EulerRot::ZYX).0);
        let mut grid = bare_grid(&install, &area.layout);
        assert!(stamp_placed(&install, &mut grid, placed, 1), "the Open patch");
        let (from, to) = (Vec2::new(-12.0, 6.45), Vec2::new(-4.5, 12.5));
        let route = route(&grid, from, to).expect("an answer");
        assert!(route.barred.is_none(), "{route:?}");
        assert!(
            route.points.last().is_some_and(|p| p.xy().distance(to.core()) < 0.05),
            "{route:?}"
        );
        let path: Vec<Vec2> = route.points[1..].iter().map(|p| p.xy().glam()).collect();
        let walk = |shift: f32| {
            let (ground, prop) = bdoor_ground(&install, &area.layout, placed, turn);
            let keys: Vec<String> = ground.kinematic_nodes(prop).into_iter().map(|n| n.key).collect();
            assert_eq!(keys, ["plc_bdoor01_m"], "the wall's box is kinematic");
            let mut slide = Slide(0.0);
            // The controller scene built first, with the wall closed: the slide then moves the wall's kinematic actor
            // in it, as the node's update does in the game, not a scene built again.
            step_feet(&ground, [from.x, from.y, 0.0], from, &mut slide);
            // The node slid along the placeable's x, as the Open idle holds it.
            let node = Transform::from_translation(Vec3::X * shift).mul_transform(rest);
            ground.set_node_pose(prop, "plc_bdoor01_m", node.rotation, node.translation);
            run_along(&ground, [from.x, from.y, 0.0], &path, &mut slide, 600)
        };
        let through = walk(2.85);
        assert!(through.distance(to) < 0.05, "the wall slid aside: {through:?}");
        let held = walk(0.0);
        assert!(
            held.distance(to) > 1.0,
            "the wall where the closed one stands: {held:?}"
        );
    }

    /// Issue #291: Haven's village (urn100ar_cultists_village): from the arrival at (334, 135), the routes to (300,
    /// 180) and to the chantry door (urn100ip_to_chantry) walked by the hero's controller through the level's shapes
    /// and the placeables', the waypoints passed as the path follower passes them ([`crate::movement::walk::follow`],
    /// AdvanceAlongPath 0x00A63F40). Both walks reach their route's end.
    #[test]
    fn the_hero_walks_from_havens_arrival_to_the_chantry() {
        let Some((app, _, area, ids)) = area_on_grid("urn100ar_cultists_village") else {
            return;
        };
        let install = &app.world().resource::<crate::world::level::Install>().0;
        let world = rules::rules(app.world());
        let grid = grid(&app);
        let ground = Ground::read(install, &area.layout);
        // The placeables' shapes, as ground.rs's `placeable_shapes` puts them in: a door's by its state, the rest on.
        for id in world.ids() {
            let (Some(o), Some(appearance)) = (world.get(id), world.model_state(id).map(|m| m.appearance)) else {
                continue;
            };
            if o.kind == ObjectType::Placeable && appearance > 0 && world.activity(id).is_some_and(|a| a.active) {
                add_placeable_shapes(install, world, &ground, id, appearance, false);
            }
        }
        // A run's frames along a route, the waypoints passed by `follow`; where the walk ends.
        let walk = |points: &[Vec3]| {
            let mut slide = Slide(0.0);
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
                    RUN_STEP,
                    Vec2::ZERO.core(),
                );
                feet = step_feet(&ground, feet, advance.position.glam(), &mut slide);
                if advance.passed {
                    next += 1;
                }
            }
            Vec2::new(feet[0], feet[1])
        };
        let from = Vec2::new(334.0, 135.0);
        let door = world.place(ids["urn100ip_to_chantry"]).expect("the chantry door");
        for to in [Vec2::new(300.0, 180.0), Vec2::new(door.position.x, door.position.y)] {
            let route = route(grid, from, to).expect("a route");
            assert!(route.barred.is_none(), "{route:?}");
            let end = route.points.last().expect("an end").xy();
            assert!(end.distance(to.core()) < 1.5, "{end:?}");
            let points = route.points.glam();
            let walked = walk(&points);
            assert!(walked.distance(end.glam()) < 0.05, "to {to:?}: {walked:?}");
        }
    }
}
