use super::{HeroDraw, Player, Walker, animation::animate_hero};
use crate::movement::ground::Ground;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::creature_spawn::spawn_creature;
use crate::world::level::lights::ObjectLighting;
use crate::world::level::redraw::HeroDrawnFrom;
use crate::world::level::{ShownArea, StartAt};
use bevy::prelude::*;
use paragon_core::ai::pathfinding::area_grids::AreaGrids;
use paragon_core::game::combat::CreatureData;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::ActiveHero;
use paragon_core::world::state::{movement_controller::Placed, object::place::Place, object_table::Objects};

/// A creature to walk the level with, at the start: PARAGON_CHARACTER's model (a man in heavy
/// armour, hm_arm_hvya_0, unless said), at PARAGON_START ("x,y" in the level) or the walkable cell
/// nearest the grid's middle, with PARAGON_WALK's clip as its walk cycle (mov.walkf.ani, the
/// humanoid walk, unless said; the ogre's own are in enciphered add-in archives).
pub fn spawn_character(
    mut params: ParamSet<(&World, Option<HeroDraw>)>,
    hero: Option<Res<ActiveHero>>,
    shown: Option<Res<ShownArea>>,
    grids: Option<Res<AreaGrids>>,
    start_at: Option<Res<StartAt>>,
    settings: Option<Res<crate::settings::Settings>>,
    ground: Option<Res<Ground>>,
    table: Option<Res<Objects>>,
    creatures: Query<&CreatureData>,
) {
    // What the rules give the drawing, read first: the walk grid of the area shown and the start on it, the hero, its
    // looks and its model's level.
    let (Some(hero), Some(grids), Some(table)) = (hero, grids, table) else {
        return;
    };
    let area = shown.and_then(|area| area.0).unwrap_or(OBJECT_INVALID);
    let Some(grid) = grids.get(area) else { return };
    let _phase = paragon_assets::profile::phase("spawn_character (self)");
    let startup = settings.as_ref().map(|s| &s.startup);
    let start_at = start_at.as_deref();
    let turn = start_at.and_then(|s| s.1);
    let start = start_at.and_then(|s| s.0).or_else(|| {
        startup.and_then(|s| s.position).or_else(|| {
            let middle = (grid.rows / 2, grid.columns / 2);
            (0..grid.rows)
                .flat_map(|r| (0..grid.columns).map(move |c| (r, c)))
                .filter(|&(r, c)| grid.walkable(r, c))
                .min_by_key(|&(r, c)| (r - middle.0).pow(2) + (c - middle.1).pow(2))
                .map(|(r, c)| grid.centre(r, c).xy().glam())
        })
    });
    let Some(start) = start else { return };
    let (row, column) = grid.cell_of(start.core());
    let mut at = start.extend(grid.height(row, column));
    if let Some(ground) = ground.as_deref().and_then(Ground::walk) {
        at.z = ground.height(at.to_array());
    }
    let hero = hero.0;
    let w = paragon_core::world::World::from_ecs(params.p0());
    let current_look = crate::creature::character::hero_look(w);
    // `BuildModel` ends with `SetupMovementPath` (0x006BE2C7): a figure drawn again gives its controller the model's
    // level.
    let band = table
        .entity(hero)
        .and_then(|entity| creatures.get(entity).ok())
        .and_then(|creature| creature.model_levels.level);
    let model_lod = paragon_core::rendering::model_node::lod_of_band(band) as i32;
    let (mut commands, started) = {
        let Some(HeroDraw {
            mut commands,
            install,
            definitions,
            defaults,
            area,
            look,
            roots,
            mut assets,
            level_lights,
            mut bindposes,
            mut clips,
            mut graphs,
            redraw,
            mut drawn,
        }) = params.p1()
        else {
            return;
        };
        let Ok(root) = roots.single() else {
            return;
        };
        let redraw = redraw.map(|r| r.0);
        // Drawn again where it stands.
        let (kept_performer, kept_walker) =
            redraw
                .and_then(|entity| drawn.get_mut(entity).ok())
                .map_or((None, None), |(placed, performer, walker)| {
                    at = placed.translation;
                    (performer, walker)
                });
        // PARAGON_CHARACTER's model or template, else the hero as character creation made it, else a
        // placeholder model.
        let chosen = startup.and_then(|s| s.character.as_deref());
        let hero_look = chosen.is_none().then_some(current_look.as_ref()).flatten();
        let file = chosen.unwrap_or(if hero_look.is_some() { "hero" } else { "hm_arm_hvya_0" });
        let walk_file = startup.and_then(|s| s.walk.as_deref()).unwrap_or("mov.walkf.ani");
        let walk = paragon_data::animation_clips::read_clip(&install.0, walk_file);
        let (mut loader, fills_from) =
            assets.loader(&install.0, &definitions.0, &defaults, *look, level_lights.as_deref());
        // Stream hero assets non-blockingly during initial area/save loads (`redraw.is_none()`);
        // drain synchronously on mid-gameplay equipment redraws (`redraw.is_some()`) to avoid T-pose pops.
        loader.stream_async = redraw.is_none();
        let walker = match redraw {
            Some(entity) => {
                commands.entity(entity).insert(Name::new(format!("character {file}")));
                entity
            }
            None => commands
                .spawn((
                    Name::new(format!("character {file}")),
                    Player,
                    Transform::from_translation(at),
                    Visibility::default(),
                    ChildOf(root),
                ))
                .id(),
        };
        // The creature walked is the scripts' hero (GetHero, the party, the player conversations speak
        // to), its place theirs.
        commands
            .entity(walker)
            .queue(crate::scripting::objects::drawing_of(hero));
        let lighting = match &level_lights {
            Some(lights) => lights.for_figure(at + Vec3::Z, area.ambient, fills_from),
            None => ObjectLighting {
                lamps: Vec::new(),
                figure_roles: Vec::new(),
                ambient: area.ambient,
                probe: None,
                owner_prop: false,
            },
        };
        let built = spawn_creature(
            &mut loader,
            &mut commands,
            &mut bindposes,
            walker,
            file,
            hero_look,
            &lighting,
            Some(walker),
        );
        commands.entity(walker).insert(HeroDrawnFrom(current_look));
        let mut state = Walker::default();
        // Turned as the waypoint it arrives at is, as a creature an area places is (not one drawn again: it keeps its
        // turn).
        if let Some(turn) = turn.filter(|_| redraw.is_none()) {
            state.orientation = crate::vector::orientation_of(turn);
            commands
                .entity(walker)
                .insert(Transform::from_translation(at).with_rotation(crate::vector::yaw_rotation(state.orientation)));
        }
        // PARAGON_FACING: the game's facing in degrees (0 along -y, 90 along -x, as Eluvian reads a
        // creature's); the model looks along its +y at a bearing of 0, so the bearing is 180 less it.
        if let Some(facing) = startup.and_then(|s| s.facing) {
            state.orientation = paragon_core::math::Vec3::from_angle(paragon_core::math::angle::HALF_TURN - facing);
            commands
                .entity(walker)
                .insert(Transform::from_translation(at).with_rotation(crate::vector::yaw_rotation(state.orientation)));
        }

        let (models, meshes) = (built.models.len(), built.drawn);
        let (shape_changed, kept_stance) = animate_hero(
            &mut commands,
            &install.0,
            &mut clips,
            &mut graphs,
            walker,
            built,
            &mut state,
            walk_file,
            walk,
            kept_performer,
            startup.and_then(|s| s.appearance),
        );
        let orientation = state.orientation;
        match kept_walker {
            Some(mut kept) => {
                kept.refigure(state);
                // `BuildModel` ends with `SetupMovementPath` (0x006BE2C7): the controller takes the model's level now.
                kept.model_lod = Some(model_lod);
                if let Some(to) = kept_stance {
                    kept.walk = to.walk.map(|(node, _)| node);
                    kept.run = to.run.map(|(node, _)| node);
                    kept.pause = Some(to.pause);
                    kept.walk_speed = to.speed;
                    kept.clip_speed = to.clip_speed;
                    kept.run_speed = to.run_speed;
                    kept.run_clip_speed = to.run_clip_speed;
                }
                // A new appearance row stops the movement controller hard (`SetAppearanceType` 0x00A63D10 → `HardStop`
                // 0x00A63AF0): a shape taken ends the walk; a new figure of the same row walks on.
                if shape_changed {
                    crate::scripting::performer::stops::hard_stop(&mut commands, walker, &mut kept);
                }
            }
            _ => {
                commands.entity(walker).insert(state);
            }
        }

        info!("character {file} at {at:?}: {models} models, {meshes} meshes");
        (commands, redraw.is_none().then_some((at, orientation)))
    };
    // The start's place becomes authoritative once the drawing exists. A redrawn hero keeps its place.
    if let Some((at, orientation)) = started {
        commands.run_system_cached_with(place_hero, (at.core(), orientation.to_angle()));
    }
}

fn place_hero(
    In((position, facing)): In<(paragon_core::math::Vec3, f32)>,
    hero: Res<ActiveHero>,
    table: Res<Objects>,
    mut placed: ResMut<Messages<Placed>>,
    mut places: Query<&mut Place>,
) {
    let pending: Vec<_> = placed.drain().filter(|message| message.object != hero.0).collect();
    placed.write_batch(pending);
    if let Some(entity) = table.entity(hero.0)
        && let Ok(mut place) = places.get_mut(entity)
    {
        place.position = position;
        place.set_facing(facing);
    }
}
