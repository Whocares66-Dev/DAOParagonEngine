//! Cross the rules-to-scene boundary with the shipped impact and duration clips.
use super::*;
use crate::creature::figure::{FigureOf, take_away};
use crate::render::material::{
    distortion::DaoDistortion,
    effects::{DaoVfx, DaoVfxMesh},
};
use crate::render::vfx::{
    asset::EffectLibrary,
    playing::{advance_effects, follow_owners},
};
use crate::scripting::install_data::with_install_data;
use crate::world::level::{Install, MaterialDefinitions, ShownArea};
use paragon_core::game::effects::{
    DURATION_TEMPORARY,
    engine_adds::{remove_mod_visual_effect, spawn_mod_visual_effect},
};
use paragon_core::rendering::visual_effect::phases::Phase;
use paragon_core::world::state::object::ObjectType;

const ROW: i32 = 1018;
const TAG: i32 = 781;

fn scene() -> Option<(App, u32, Entity)> {
    let install = crate::test_support::install()?;
    let definitions = paragon_assets::Materials::open(&crate::test_support::game()?).unwrap();
    let mut world = paragon_core::world::World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "area", "", world.module(), default());
    world.put_in_area(hero, area);
    let mut app = App::new();
    rules::rules_into(app.world_mut(), world);
    app.add_message::<VisualOrder>()
        .insert_resource(ShownArea(Some(area)))
        .insert_resource(Install(install))
        .insert_resource(MaterialDefinitions(Arc::new(definitions)))
        .init_resource::<Time<crate::frame::Animation>>()
        .init_resource::<MoveMarkers>()
        .init_resource::<EffectLibrary>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<DaoVfx>>()
        .init_resource::<Assets<DaoVfxMesh>>()
        .init_resource::<Assets<DaoDistortion>>()
        .add_systems(
            Update,
            (
                take_effect_orders.pipe(plan_effects).pipe(start_effects),
                advance_effects,
                follow_owners,
            )
                .chain(),
        );
    let owner = draw_level(app.world_mut(), hero);
    app.update();
    Some((app, hero, owner))
}

fn draw_level(world: &mut World, hero: u32) -> Entity {
    let root = world.spawn((LevelRoot, Transform::IDENTITY)).id();
    let owner = crate::scripting::objects::spawn_drawing(
        world,
        hero,
        (crate::world::level::Player, Transform::IDENTITY, ChildOf(root)),
    );
    world.spawn((FigureOf(owner), ChildOf(owner)));
    owner
}

fn picture(world: &mut World) -> (Entity, &VisualEffect) {
    world
        .query::<(Entity, &VisualEffect)>()
        .single(world)
        .expect("one picture")
}

fn remove(app: &mut App, hero: u32, entity: Entity) {
    let world = rules::rules_mut(app.world_mut());
    remove_mod_visual_effect(&mut paragon_core::game::Game::bare(world), hero, ROW, Some(TAG));
    app.update();
    assert!(
        app.world().get::<VisualEffect>(entity).is_none_or(|fx| fx.removed),
        "original effect stopped"
    );
}

#[test]
fn fitted_instant_stops_by_id_with_or_without_a_redraw() {
    for redraw in [true, false] {
        fitted_instant(redraw);
    }
}

fn fitted_instant(redraw: bool) {
    let Some((mut app, hero, owner)) = scene() else { return };
    let install = app.world().resource::<Install>().0.clone();
    let id = with_install_data(rules::rules_mut(app.world_mut()), &install, |f| {
        let id = spawn_mod_visual_effect(&mut f.game, hero, ROW, None, None, TAG);
        paragon_core::frame::update_out_of_turn(&mut f.game, hero);
        paragon_core::frame::update_creatures(&mut f.game, 16.0, false, &paragon_core::frame::OpenHost, &mut |_, _| {});
        id
    });
    let held = rules::rules(app.world()).effects(hero).unwrap().valid_of(id).unwrap();
    assert_eq!((held.duration_type, held.duration_ms), (DURATION_TEMPORARY, 2500));
    app.update();
    let (entity, visual) = picture(app.world_mut());
    let root = visual.root;
    assert_eq!(visual.stop_after, Some(2.5));
    crate::frame::step_animation_clock(
        &mut app.world_mut().resource_mut::<Time<crate::frame::Animation>>(),
        0.0625,
        1.0,
        false,
    );
    for _ in 0..12 {
        app.update();
    }
    if redraw {
        take_away(app.world_mut(), owner);
        app.world_mut().spawn((FigureOf(owner), ChildOf(owner)));
        app.update();
        let (survivor, visual) = picture(app.world_mut());
        assert_eq!((survivor, visual.root), (entity, root));
        assert_eq!((visual.life.phase(), visual.time), (Phase::Duration, 0.3125));
    }
    remove(&mut app, hero, entity);
}

/// Returning to the same area keeps the rules objects and rebuilds their drawings.
/// Each held effect must appear once on the new level.
#[test]
fn repeated_level_swaps_rebuild_only_one_picture_per_held_effect() {
    use crate::render::vfx::playing::PartOf;
    let Some((mut app, hero, mut owner)) = scene() else {
        return;
    };
    let game = &mut paragon_core::game::Game::bare(rules::rules_mut(app.world_mut()));
    let area = game.world.area(hero).unwrap();
    let attached = spawn_mod_visual_effect(game, hero, ROW, Some(0.0), None, TAG);
    let located = spawn_mod_visual_effect(game, hero, ROW, Some(0.0), Some(Vec3::X.core()), TAG);
    for _ in 0..4 {
        app.update();
        let world = app.world_mut();
        let mut pictures = world.query::<&VisualEffect>();
        assert_eq!(pictures.iter(world).count(), 2);
        assert!(
            pictures
                .iter(world)
                .any(|fx| fx.key == Some((hero, attached)) && fx.owner == owner)
        );
        assert!(
            pictures
                .iter(world)
                .any(|fx| fx.key == Some((area, located)) && fx.anchor.is_some())
        );
        crate::world::transition::despawn_level(world);
        assert!(world.get_entity(owner).is_err());
        assert_eq!(pictures.iter(world).count(), 0);
        assert_eq!(world.query::<&PartOf>().iter(world).count(), 0);
        owner = draw_level(world, hero);
    }
}

#[test]
fn mod_location_stays_fixed_and_removes_by_target_tag() {
    let Some((mut app, hero, owner)) = scene() else { return };
    let at = Vec3::new(10.0, 5.0, 0.0);
    let world = rules::rules_mut(app.world_mut());
    let area = world.area(hero).unwrap();
    let id = spawn_mod_visual_effect(
        &mut paragon_core::game::Game::bare(world),
        hero,
        ROW,
        Some(0.0),
        Some(at.core()),
        TAG,
    );
    app.update();
    let (entity, visual) = picture(app.world_mut());
    let anchor = visual.anchor.expect("world-space effect needs an anchor");
    assert_eq!(visual.key, Some((area, id)));
    assert_eq!(visual.follows, None);
    assert_eq!(app.world().get::<Transform>(anchor).unwrap().translation, at);
    app.world_mut().get_mut::<Transform>(owner).unwrap().translation = Vec3::X;
    app.update();
    assert_eq!(app.world().get::<Transform>(anchor).unwrap().translation, at);
    remove(&mut app, hero, entity);
    assert!(rules::rules(app.world()).effects(area).unwrap().valid_of(id).is_none());
}
