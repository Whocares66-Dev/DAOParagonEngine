use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_core::world::doors::{facing_direction, patch_index};
use paragon_core::world::objects::placeable::Placeable;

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
