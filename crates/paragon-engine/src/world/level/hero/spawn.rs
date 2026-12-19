use super::{HeroDraw, Player};
use crate::movement::ground::Ground;
use crate::scripting::performer::Performer;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::creature_spawn::spawn_creature;
use crate::world::level::drawing::{BodyOptions, build_creature_body};
use crate::world::level::lights::ObjectLighting;
use crate::world::level::redraw::{HeroDrawnFrom, keep_through_redress};
use crate::world::level::{ShownArea, StartAt};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::ai::pathfinding::area_grids::AreaGrids;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::ActiveHero;
use paragon_core::world::state::{movement_controller::Placed, object::place::Place, object_table::Objects};

/// Where a saved game's load has the hero standing in `area`, the area shown, and the angle it faces: the place the
/// rules hold, which the party's placement kept from the save (core's `place_party`, PlaceParty 0x006C73C0: under the
/// loading state's from-a-save byte +0x68 each creature keeps its own position, all three axes, and its orientation,
/// with no search for a safe place) and which the area's load steps after it may have changed (AreaLoadSteps
/// 0x006C8EF0 raises the area's AREALOADSAVE_SPECIAL, whose script can place or turn the hero). None for every other
/// load, whose hero the host puts at a start, and for a hero in no area or in another.
fn loaded_stand(w: &paragon_core::world::World, hero: u32, area: u32) -> Option<(paragon_core::math::Vec3, f32)> {
    if !w.save_marks().loaded_from_save() {
        return None;
    }
    let place = w.place(hero).filter(|place| place.area == area)?;
    Some((place.position, place.facing()))
}

#[derive(SystemParam)]
pub struct HeroSpawnParams<'w, 's> {
    params: ParamSet<'w, 's, (&'w World, Option<HeroDraw<'w, 's>>)>,
    hero: Option<Res<'w, ActiveHero>>,
    shown: Option<Res<'w, ShownArea>>,
    grids: Option<Res<'w, AreaGrids>>,
    start_at: Option<Res<'w, StartAt>>,
    settings: Option<Res<'w, crate::settings::Settings>>,
    ground: Option<Res<'w, Ground>>,
}

/// A creature to walk the level with: PARAGON_CHARACTER's model (a man in heavy armour, hm_arm_hvya_0, unless said).
/// A saved game's hero is drawn where the rules have it and turned as they have it ([`loaded_stand`]), nothing
/// written back. Any other is put at a start, which becomes its place ([`place_hero`]): the one asked ([`StartAt`], an
/// arrival's waypoint), else PARAGON_START ("x,y" in the level), else the walkable cell nearest the grid's middle, on
/// the ground there. PARAGON_WALK can override the appearance's walk cycle.
pub fn spawn_character(inputs: HeroSpawnParams) {
    spawn_character_inner(None, inputs);
}

/// Redraws the hero in place on `entity` after equipment or appearance changes (`redraw_hero`).
pub(crate) fn redraw_character(In(entity): In<Entity>, inputs: HeroSpawnParams) {
    spawn_character_inner(Some(entity), inputs);
}

fn spawn_character_inner(redraw: Option<Entity>, inputs: HeroSpawnParams) {
    let HeroSpawnParams {
        mut params,
        hero,
        shown,
        grids,
        start_at,
        settings,
        ground,
    } = inputs;
    // What the rules give the drawing, read first: the walk grid of the area shown and the start on it, the hero and
    // its looks.
    let (Some(hero), Some(grids)) = (hero, grids) else {
        return;
    };
    if !params.p0().contains_resource::<Objects>() {
        return;
    }
    let area = shown.and_then(|area| area.0).unwrap_or(OBJECT_INVALID);
    let Some(grid) = grids.get(area) else { return };
    let _phase = paragon_assets::profile::phase("spawn_character (self)");
    let startup = settings.as_ref().map(|s| &s.startup);
    let start_at = start_at.as_deref();
    let hero = hero.0;
    let w = paragon_core::world::World::from_ecs(params.p0());
    let stands = loaded_stand(w, hero, area);
    let mut at = if let Some((position, _)) = stands {
        position.glam()
    } else {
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
        if let Some(ground) = ground.as_deref() {
            at.z = ground.height(at.to_array());
        }
        at
    };
    // The way a hero drawn anew faces: as the rules have a saved game's, else as the start asked is turned.
    let turned = match stands {
        Some((_, facing)) => Some(paragon_core::math::Vec3::from_angle(facing)),
        None => start_at.and_then(|s| s.1).map(crate::vector::orientation_of),
    };
    let current_look = crate::creature::character::hero_look(w);
    let Some(HeroDraw {
        mut batch,
        install,
        roots,
        mut drawn,
    }) = params.p1()
    else {
        return;
    };
    let Ok(root) = roots.single() else {
        return;
    };
    // Turned as the waypoint it arrives at is, as a creature an area places is, or as its saved game has it (not one
    // drawn again: it keeps its turn).
    let mut turn = turned
        .filter(|_| redraw.is_none())
        .map_or(Quat::IDENTITY, crate::vector::yaw_rotation);
    // Drawn again where it stands.
    let kept = redraw.and_then(|entity| {
        let (placed, performer, walker) = drawn.get_mut(entity).ok()?;
        at = placed.translation;
        turn = placed.rotation;
        let (Some(mut performer), Some(mut walker)) = (performer, walker) else {
            return None;
        };
        Some((
            std::mem::replace(&mut *performer, Performer::new(AnimationNodeIndex::new(0), default())),
            std::mem::take(&mut *walker),
        ))
    });
    // PARAGON_FACING: the game's facing in degrees (0 along -y, 90 along -x, as Eluvian reads a
    // creature's); the model looks along its +y at a bearing of 0, so the bearing is 180 less it.
    let facing_override = startup.and_then(|s| s.facing);
    if let Some(facing) = facing_override {
        let orientation = paragon_core::math::Vec3::from_angle(paragon_core::math::angle::HALF_TURN - facing);
        turn = crate::vector::yaw_rotation(orientation);
    }
    // PARAGON_CHARACTER's model or template, else the hero as character creation made it, else a
    // placeholder model.
    let chosen = startup.and_then(|s| s.character.as_deref());
    let file = chosen.unwrap_or(if current_look.is_some() {
        "hero"
    } else {
        "hm_arm_hvya_0"
    });
    let (models, meshes, orientation) = batch.with_drawing(&install.0, root, |d| {
        let hero_look = chosen.is_none().then_some(current_look.as_ref()).flatten();
        // Stream hero assets non-blockingly during initial area/save loads (`redraw.is_none()`);
        // drain synchronously on mid-gameplay equipment redraws (`redraw.is_some()`) to avoid T-pose pops.
        d.loader.stream_async = redraw.is_none();
        let walker = match redraw {
            Some(entity) => {
                d.commands.entity(entity).insert(Name::new(format!("character {file}")));
                if facing_override.is_some() {
                    d.commands
                        .entity(entity)
                        .insert(Transform::from_translation(at).with_rotation(turn));
                }
                entity
            }
            None => d
                .commands
                .spawn((
                    Name::new(format!("character {file}")),
                    Player,
                    Transform::from_translation(at).with_rotation(turn),
                    Visibility::default(),
                    ChildOf(root),
                ))
                .id(),
        };
        // The creature walked is the scripts' hero (GetHero, the party, the player conversations speak
        // to), its place theirs.
        d.commands
            .entity(walker)
            .queue(crate::scripting::objects::drawing_of(hero));
        let lighting = match d.lights {
            Some(lights) => lights.for_figure(d.ground, at + Vec3::Z, d.ambient, d.fills_from),
            None => ObjectLighting {
                ambient: d.ambient,
                ..default()
            },
        };
        let built = spawn_creature(
            d.loader,
            d.commands,
            d.bindposes,
            walker,
            file,
            hero_look,
            &lighting,
            Some(walker),
        );
        d.commands.entity(walker).insert(HeroDrawnFrom(current_look));
        let (models, meshes) = (built.models.len(), built.drawn);
        let body = build_creature_body(
            d,
            &built,
            BodyOptions {
                turn,
                walk_override: startup.and_then(|s| s.walk.as_deref()),
                appearance_override: startup.and_then(|s| s.appearance),
                allow_missing_pause: true,
                start: None,
            },
        )
        .expect("allow_missing_pause always builds a body");
        let orientation = body.walker.orientation;
        body.insert_onto(d.commands, walker, &built, false);
        if let Some((old_performer, old_walker)) = kept {
            d.commands.queue(move |world: &mut World| {
                keep_through_redress(world, walker, old_performer, old_walker);
            });
        }
        (models, meshes, orientation)
    });
    info!("character {file} at {at:?}: {models} models, {meshes} meshes");
    // The start's place becomes authoritative once the drawing exists. A redrawn hero keeps its place, and so does a
    // saved game's, which only PARAGON_FACING turns.
    if redraw.is_none() {
        let position = stands.is_none().then(|| at.core());
        if position.is_some() || facing_override.is_some() {
            batch
                .commands
                .run_system_cached_with(place_hero, (position, orientation.to_angle()));
        }
    }
}

/// The rules' place given what the host chose for a hero drawn anew: the start it was put at (`position`; none for a
/// hero left where its saved game has it) and the angle it faces. A start stands over every placing of the hero the
/// rules told before its drawing was made, so those are taken back, the other objects' kept; with no start the rules'
/// place and what they told of it stand.
fn place_hero(
    In((position, facing)): In<(Option<paragon_core::math::Vec3>, f32)>,
    hero: Res<ActiveHero>,
    table: Res<Objects>,
    mut placed: ResMut<Messages<Placed>>,
    mut places: Query<&mut Place>,
) {
    if position.is_some() {
        let pending: Vec<_> = placed.drain().filter(|message| message.object != hero.0).collect();
        placed.write_batch(pending);
    }
    if let Some(entity) = table.entity(hero.0)
        && let Ok(mut place) = places.get_mut(entity)
    {
        if let Some(position) = position {
            place.position = position;
        }
        place.set_facing(facing);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::math::Vec3 as CoreVec3;
    use paragon_core::world::state::object::ObjectType;

    /// A rules' world with its hero in an area at (3, 4, 7.5), a floor above the ground, facing 90 degrees, as a saved
    /// game's load leaves it; the area's id and the hero's.
    fn hero_in_an_area() -> (paragon_core::world::World, u32, u32) {
        let mut w = paragon_core::world::World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), CoreVec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, area);
        let place = w.place_mut(hero).expect("the hero has a place");
        place.position = CoreVec3::new(3.0, 4.0, 7.5);
        place.set_facing(90.0);
        (w, area, hero)
    }

    /// When the load is a saved game's (the loading state's from-a-save byte +0x68), the hero shall be drawn at the
    /// place the rules hold after the party's placement and the area's load steps (PlaceParty 0x006C73C0 keeps
    /// `creature->position` whole, AreaLoadSteps 0x006C8EF0 runs after it): all three axes and the facing, in the area
    /// shown.
    #[test]
    fn a_saved_games_hero_stands_where_the_rules_have_it() {
        let (mut w, area, hero) = hero_in_an_area();
        w.save_marks_mut().mark_loaded_from_save();
        let (position, facing) = loaded_stand(&w, hero, area).expect("the save's place");
        assert_eq!(position, CoreVec3::new(3.0, 4.0, 7.5));
        assert!((facing - 90.0).abs() < 1e-3, "{facing}");

        // What the area's AREALOADSAVE_SPECIAL script did to the place is what is drawn.
        let place = w.place_mut(hero).unwrap();
        place.position = CoreVec3::new(-8.0, 2.0, 1.25);
        place.set_facing(135.0);
        let (position, facing) = loaded_stand(&w, hero, area).expect("the script's place");
        assert_eq!(position, CoreVec3::new(-8.0, 2.0, 1.25));
        assert!((facing - 135.0).abs() < 1e-3, "{facing}");
    }

    /// Any other load's hero is put at a start by the host: a load that is no saved game's has no stand, nor has a
    /// hero in another area than the one shown.
    #[test]
    fn only_a_saved_games_hero_in_the_area_shown_has_a_stand() {
        let (mut w, area, hero) = hero_in_an_area();
        assert_eq!(loaded_stand(&w, hero, area), None, "no saved game's load");
        w.save_marks_mut().mark_loaded_from_save();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), CoreVec3::ZERO);
        assert_eq!(loaded_stand(&w, hero, other), None, "the hero is in another area");
        assert!(loaded_stand(&w, hero, area).is_some());
    }

    fn told_of(world: &mut World) -> Vec<u32> {
        world
            .resource_mut::<Messages<Placed>>()
            .drain()
            .map(|message| message.object)
            .collect()
    }

    /// A hero left where its saved game has it keeps its place, height included, and what the rules told of its
    /// placing (a script's SetPosition in AREALOADSAVE_SPECIAL); only the facing given is written.
    #[test]
    fn a_hero_with_no_start_keeps_its_place_and_its_tellings() {
        let (w, _, hero) = hero_in_an_area();
        let mut world = World::new();
        crate::scripting::rules::rules_into(&mut world, w);
        told_of(&mut world);
        world.write_message(Placed { object: hero });
        world.run_system_once_with(place_hero, (None, 45.0)).unwrap();
        let place = crate::scripting::rules::rules(&world).place(hero).unwrap().clone();
        assert_eq!(place.position, CoreVec3::new(3.0, 4.0, 7.5));
        assert!((place.facing() - 45.0).abs() < 1e-3, "{}", place.facing());
        assert_eq!(told_of(&mut world), [hero]);
    }

    /// A hero put at a start takes the start as its place, and the placings told of it before are taken back; another
    /// object's stay.
    #[test]
    fn a_start_becomes_the_place_and_takes_back_the_heros_tellings() {
        let (mut w, area, hero) = hero_in_an_area();
        let other = w.add(ObjectType::Creature, "c", "c", area, CoreVec3::ZERO);
        let mut world = World::new();
        crate::scripting::rules::rules_into(&mut world, w);
        told_of(&mut world);
        world.write_message(Placed { object: hero });
        world.write_message(Placed { object: other });
        let start = CoreVec3::new(10.0, 20.0, 0.5);
        world.run_system_once_with(place_hero, (Some(start), 0.0)).unwrap();
        let place = crate::scripting::rules::rules(&world).place(hero).unwrap().clone();
        assert_eq!(place.position, start);
        assert_eq!(told_of(&mut world), [other]);
    }
}
