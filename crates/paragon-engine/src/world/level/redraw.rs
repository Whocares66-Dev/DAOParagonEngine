//! A creature drawn again where it stands: an appearance changed, a cut's clothes, the hero's looks.

use crate::scripting::objects::Draws;
use crate::world::level::Install;
use crate::world::level::creature_spawn::{ClipTree, DrawnAs};
use crate::world::level::hero::{Player, Walker, spawn_character};
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::items::ItemData;
use paragon_core::game::items::list_item_location::Holdings;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object_table::{ObjectId, Objects};

/// A creature whose appearance the scripts changed (a shape taken, SetAppearanceType) let go, for
/// draw_made to draw again from its appearance; the hero is redrawn in place (redraw_hero). A frame in which no object
/// and no object's model state changed is skipped.
pub fn redraw_changed(
    mut commands: Commands,
    objects: Query<(&Object, &ModelState)>,
    changed: Query<(), Or<(Changed<Object>, Changed<ModelState>)>>,
    creatures: Query<(Entity, &Draws, &DrawnAs), Without<Player>>,
) {
    if changed.is_empty() {
        return;
    }
    for (entity, object, drawn) in &creatures {
        if let Ok((o, m)) = objects.get(object.0)
            && m.appearance > 0
            && m.appearance != drawn.0
        {
            info!("{} changes shape: appearance {} to {}", o.tag, drawn.0, m.appearance);
            commands.entity(entity).despawn();
        }
    }
}

/// The inventory byte of the cut a creature is drawn for (`CreatureData::cut_worn`); absent for one drawn in
/// everything.
#[derive(Component)]
pub struct DrawnWorn(Option<i32>);

/// The items in a creature's weapon hands (slots 0 and 1 of its active set) as its figure was drawn: its animation set,
/// swing events and draw clips are the weapon style's tree's (`ChooseWeaponSetRecord` 0x007C3500 from
/// `RefreshWeaponStyleTrees` 0x006B8D40), so a creature whose hands hold others than these is drawn again
/// (`redraw_worn`), as `OnItemEquipped` rebuilds the model and the trees (0x006C16E0).
#[derive(Component, PartialEq, Eq)]
pub struct DrawnHands([Option<u32>; 2]);

/// A creature to be drawn again where it stands (`redraw_worn`), its entity kept, as a cut holds it: `draw_figures`
/// dresses it, in these looks.
#[derive(Component)]
pub struct Redress(pub(super) paragon_assets::Look);

/// A creature other than the hero whose cut changed what it wears, drawn again in place where that changes its looks
/// (Actor::Bind's IsDifferentFrom 0x00747EF0, then SetAppearance; a bareheaded creature in a cut that takes helmets off
/// stays as it is). The hero's is `redraw_hero`. Its looks are core's read of the creature's equipment over the rules'
/// world ([`crate::creature::character::worn_items`]); its writes are commands. A frame in which no object changed,
/// neither its own fields nor its creature's (a cut's worn set) nor its model state (an appearance) nor what it holds
/// and wears (an equip, a weapon switch), is skipped.
pub fn redraw_worn(
    mut commands: Commands,
    install: Res<Install>,
    objects: Query<(&Object, &ModelState, &Holdings, Option<&CreatureData>)>,
    table: Res<Objects>,
    items: Query<(&Object, &ItemData)>,
    changed: Query<
        (),
        Or<(
            Changed<Object>,
            Changed<CreatureData>,
            Changed<ModelState>,
            Changed<Holdings>,
        )>,
    >,
    creatures: Query<(Entity, &Draws, Option<&DrawnWorn>, Option<&DrawnHands>), (With<DrawnAs>, Without<Player>)>,
) {
    use crate::creature::character::template_look;
    use paragon_core::animation::character::{cut_keeps, wears_otherwise};
    if changed.is_empty() {
        return;
    }
    for (entity, object, drawn, hands) in &creatures {
        let Ok((o, model, worn, creature)) = objects.get(object.0) else {
            continue;
        };
        let now = creature.and_then(|c| c.cut_worn);
        let was = drawn.and_then(|d| d.0);
        let held = DrawnHands([0, 1].map(|slot| worn.equipped.get(&slot).copied()));
        // The first look at a creature takes the hands it was drawn with; a change after that is a weapon switch or an
        // equip.
        let rearmed = hands.is_some_and(|drawn| *drawn != held);
        if hands.is_none() || rearmed {
            commands.entity(entity).insert(held);
        }
        if now == was && !rearmed {
            continue;
        }
        commands.entity(entity).insert(DrawnWorn(now));
        // Its template in what it has equipped, whatever way it is drawn; a shape taken (no template's looks) is not
        // touched.
        let equipment = worn
            .equipped
            .iter()
            .filter_map(|(slot, id)| {
                let (object, item) = items.get(table.entity(*id)?).ok()?;
                (!item.no_template).then(|| paragon_assets::LookItem {
                    slot: *slot,
                    template: object.resref.clone(),
                    base_item: item.base_item,
                    variation: item.variation,
                    material: item.material,
                    heraldry: item.heraldry,
                })
            })
            .collect();
        let Some(mut look) = template_look(&install.0, &o.resref, equipment) else {
            continue;
        };
        if model.appearance > 0 && model.appearance != look.appearance {
            continue;
        }
        if !rearmed && !wears_otherwise(look.equipment.iter().map(|item| item.slot), now, was) {
            continue;
        }
        look.equipment
            .retain(|item| now.is_none_or(|i| cut_keeps(i, item.slot)));
        info!(
            "{} wears otherwise (a cut, or other weapons in hand): drawn again",
            o.tag
        );
        commands
            .entity(entity)
            .despawn_related::<Children>()
            .remove::<crate::creature::figure::Animation>()
            .insert(Redress(look));
    }
}

/// A creature drawn again with a performer and walker already made for the new figure (`animate_creature`): the old
/// ones take the new figure's clips and cycles (`refigure`), keeping its commands, its walk and its combat stance, and
/// its new player starts in the pause it should be in.
pub(super) fn keep_through_redress(
    world: &mut World,
    entity: Entity,
    old: crate::scripting::performer::Performer,
    old_walk: Walker,
) {
    let install = world.get_resource::<Install>().cloned();
    let Ok(mut e) = world.get_entity_mut(entity) else {
        return;
    };
    let tree = e.get::<ClipTree>().copied();
    let Some(mut performer) = e.get_mut::<crate::scripting::performer::Performer>() else {
        return;
    };
    let new = std::mem::replace(&mut *performer, old);
    // The rows the animation set's list finds in the files, for the clips the figure made to be the list's.
    let shape_changed = performer.refigure(new, |set, row| {
        install
            .as_ref()
            .zip(tree.as_ref())
            .and_then(|(i, t)| crate::scripting::performer::clips::tree_file(&i.0, *t, set, row))
    });
    let stance = performer.in_combat().then_some(performer.fighting).flatten();
    if let Some(to) = stance {
        performer.pause = to.pause;
        if performer.walk.is_some() {
            performer.walk = to.walk;
            performer.run = to.run;
        }
    }
    let mut pause = performer.pause;
    // `BuildModel` ends with `SetupMovementPath` (0x006BE2C7): the controller takes the model's level now.
    let level = e
        .get::<Draws>()
        .map(|draws| draws.0)
        .filter(|&object| {
            e.world().contains_resource::<paragon_core::world::ActiveModule>()
                && e.world().get::<ObjectId>(object).is_some()
        })
        .map(|object| {
            let band = e
                .world()
                .get::<CreatureData>(object)
                .and_then(|creature| creature.model_levels.level);
            paragon_core::rendering::model_node::lod_of_band(band) as i32
        });
    if let Some(mut walker) = e.get_mut::<Walker>() {
        let new = std::mem::replace(&mut *walker, old_walk);
        walker.refigure(new);
        walker.model_lod = level;
        if let Some(to) = stance {
            pause = to.pause;
            walker.walk = to.walk.map(|(node, _)| node);
            walker.run = to.run.map(|(node, _)| node);
            walker.pause = Some(to.pause);
            walker.walk_speed = to.speed;
            walker.clip_speed = to.clip_speed;
            walker.run_speed = to.run_speed;
            walker.run_clip_speed = to.run_clip_speed;
        }
    }
    // A new appearance row stops the movement controller hard (`SetAppearanceType` 0x00A63D10 → `HardStop` 0x00A63AF0);
    // a cut's clothes or other weapons keep the row, and the walk goes on.
    if shape_changed {
        if let Ok((_, mut walker)) =
            e.get_components_mut::<(&mut crate::scripting::performer::Performer, &mut Walker)>()
        {
            crate::scripting::performer::stops::stop_controller_hard(&mut walker);
        }
        let entity = e.id();
        e.world_scope(|world| {
            crate::creature::root_motion::write_record(
                world,
                entity,
                paragon_core::ai::movement::root_motion::Record::reset,
            );
        });
    }
    let mut player = AnimationPlayer::default();
    let mut transitions = install
        .as_ref()
        .map_or_else(crate::creature::clipset::ClipSet::new, |i| {
            crate::creature::clipset::ClipSet::of_install(&i.0)
        });
    // The new figure's body begins its rows (`AnimBase::AnimBase` 0x00A60B50), with the trees the performer's clips are
    // found in (the set it kept, or the new figure's), which the set brings to the creature's object.
    let mut rows = paragon_core::animation::playing::PlayingRows::default();
    if let Some(performer) = e.get::<crate::scripting::performer::Performer>() {
        *rows.trees_mut() = performer.clips.trees().clone();
    }
    transitions
        .play(
            &mut rows,
            &mut player,
            crate::creature::clipset::PAUSE_ROW,
            pause,
            std::time::Duration::ZERO,
        )
        .repeat();
    e.insert((player, transitions, rows));
}

/// The hero redrawn where it stands when its looks change: its appearance (a shape taken) or what
/// it has equipped.
pub fn redraw_hero(
    mut commands: Commands,
    hero: Option<Res<paragon_core::world::ActiveHero>>,
    table: Option<Res<Objects>>,
    hero_parts: Query<(&Object, Option<&CreatureData>, Option<&ModelState>, Option<&Holdings>)>,
    items: Query<(&Object, &ItemData)>,
    walked: Query<(Entity, Option<&Draws>, Option<&HeroDrawnFrom>), With<Player>>,
) {
    let Some(hero) = hero else { return };
    // A hero made again or a loaded hero under the same id can have a new object entity.
    let hero = hero.0;
    let object = table.as_deref().and_then(|table| table.entity(hero));
    for (entity, draws, _) in &walked {
        if draws.map(|d| d.0) != object {
            commands
                .entity(entity)
                .queue(crate::scripting::objects::drawing_of(hero));
        }
    }
    let Some((entity, _, drawn)) = walked.iter().next() else {
        return;
    };
    let look = object
        .and_then(|e| hero_parts.get(e).ok())
        .and_then(|(_, creature, model, holdings)| {
            let creature = creature?;
            let appearance = model?.appearance;
            let equipment = match (table.as_deref(), holdings) {
                (Some(table), Some(held)) => held
                    .equipped
                    .iter()
                    .filter_map(|(&slot, &id)| {
                        let (object, item) = items.get(table.entity(id)?).ok()?;
                        if item.no_template {
                            return None;
                        }
                        Some(paragon_assets::LookItem {
                            slot,
                            template: object.resref.clone(),
                            base_item: item.base_item,
                            variation: item.variation,
                            material: item.material,
                            heraldry: item.heraldry,
                        })
                    })
                    .collect(),
                _ => Vec::new(),
            };
            crate::creature::character::hero_look_from_parts(creature, appearance, equipment)
        });
    if !hero_needs_redraw(drawn.and_then(|d| d.0.as_ref()), look.as_ref()) {
        return;
    }
    info!("the hero's looks change: drawn again");
    // Remove the figure after rebinding the drawing. Its own entity keeps its commands, walk and pose.
    commands.queue(move |world: &mut World| {
        crate::creature::figure::take_away(world, entity);
        world.insert_resource(Redraw(entity));
        if let Err(e) = world.run_system_cached(spawn_character) {
            warn!("the hero drawn again: {e}");
        }
        world.remove_resource::<Redraw>();
    });
}

/// The hero being drawn again (`redraw_hero`): spawn_character dresses this entity instead of making one.
#[derive(Resource)]
pub struct Redraw(pub(super) Entity);

/// The looks the hero was drawn from: none where it was drawn before the scripts made it (a game begun directly in an
/// area is made a second in, after the level's stand-in figure, which has no appearance and so no pause clip: a
/// creature the scripts' commands cannot move, issue #129).
#[derive(Component)]
pub struct HeroDrawnFrom(pub Option<paragon_assets::Look>);

/// Whether the hero is drawn again: its looks now are not what it was drawn from (a stand-in, a shape taken, an
/// item changed). Never for no looks (a level shown without scripts keeps its figure).
fn hero_needs_redraw(drawn: Option<&paragon_assets::Look>, now: Option<&paragon_assets::Look>) -> bool {
    now.is_some() && drawn != now
}

#[cfg(test)]
mod hero_redraw_tests {
    use super::hero_needs_redraw;
    use paragon_assets::Look;

    fn look(appearance: i32) -> Look {
        Look {
            appearance,
            gender: 1,
            head_morph: String::new(),
            hair_color: 0,
            skin_tint: 0,
            eyes_color: 0,
            body_tint: 0,
            body_tint_mask: 0,
            tattoo_tint: 0,
            tattoo: 0,
            head_rows: [1, 1, 1, 0xFF, 0xFF, 0xFF],
            equipment: Vec::new(),
        }
    }

    /// Issue #129: a hero drawn as the level's stand-in (no looks) before the scripts made it is drawn again once they
    /// have; one drawn from its looks is not, until they change; a level with no scripts keeps its figure.
    #[test]
    fn the_hero_is_redrawn_when_its_looks_differ_from_what_it_was_drawn_from() {
        let made = look(15);
        assert!(
            hero_needs_redraw(None, Some(&made)),
            "a stand-in gives way to the made hero"
        );
        assert!(
            !hero_needs_redraw(Some(&made), Some(&made)),
            "drawn from these looks already"
        );
        assert!(hero_needs_redraw(Some(&made), Some(&look(16))), "a shape taken");
        assert!(!hero_needs_redraw(None, None), "no scripts, no looks");
    }
}

#[cfg(test)]
mod redraw_changed_tests {
    use super::redraw_changed;
    use crate::world::level::creature_spawn::DrawnAs;
    use bevy::prelude::*;
    use paragon_core::world::state::object::ObjectType;
    use paragon_core::world::state::object::model_state::ModelState;
    use paragon_core::world::state::object_table::Objects;

    /// The appearance a creature was drawn as, and the one the scripts give it after.
    const DRAWN: i32 = 1;
    const TAKEN: i32 = 2;

    /// A creature drawn as its appearance, and a first frame that saw it so.
    fn drawn_creature() -> (App, u32, Entity) {
        let mut app = App::new();
        let mut rules = paragon_core::world::World::default();
        let here = rules.place(rules.hero()).unwrap().area;
        let object = rules.add(ObjectType::Creature, "shifter", "", here, Default::default());
        rules.model_state_mut(object).unwrap().appearance = DRAWN;
        rules.move_into(app.world_mut());
        app.add_systems(Update, redraw_changed);
        let entity = crate::scripting::objects::spawn_drawing(app.world_mut(), object, DrawnAs(DRAWN));
        app.update();
        assert!(app.world().get_entity(entity).is_ok(), "drawn as its appearance: kept");
        (app, object, entity)
    }

    /// When no object changed in a frame, the redraw shall let no creature go, even one drawn otherwise than its
    /// object now is; when a script changed a creature's appearance in a frame, the creature drawn otherwise shall be
    /// let go in that frame.
    #[test]
    fn a_frame_with_no_object_changed_redraws_none_and_one_with_an_appearance_changed_does() {
        let (mut app, object, entity) = drawn_creature();
        // Its appearance made to differ from its figure's with no change marked: no object changed since the last
        // frame.
        let held = app.world().resource::<Objects>().entity(object).unwrap();
        app.world_mut()
            .get_mut::<ModelState>(held)
            .unwrap()
            .bypass_change_detection()
            .appearance = TAKEN;
        app.update();
        assert!(
            app.world().get_entity(entity).is_ok(),
            "a frame with no object changed lets none go"
        );
        // A script sets its appearance (SetAppearanceType's write through core): the object changed in this frame.
        app.world_mut().get_mut::<ModelState>(held).unwrap().appearance = TAKEN;
        app.update();
        assert!(
            app.world().get_entity(entity).is_err(),
            "let go in the frame its appearance changed"
        );
    }
}

#[cfg(test)]
mod redraw_worn_tests {
    use super::{DrawnHands, redraw_worn};
    use crate::world::level::creature_spawn::DrawnAs;
    use bevy::prelude::*;
    use paragon_core::game::items::SLOT_MAIN;
    use paragon_core::world::state::object::ObjectType;

    /// The appearance the creature is drawn as.
    const DRAWN: i32 = 1;

    /// The weapon hands a drawn creature's figure was last seen with, none before its first frame.
    fn hands(app: &App, entity: Entity) -> Option<[Option<u32>; 2]> {
        app.world().get::<DrawnHands>(entity).map(|hands| hands.0)
    }

    /// When a creature is given another item in its weapon hands in a frame in which none of its object's own fields
    /// changed (an equip writes only what it holds and wears), the redraw of what it wears shall see in that frame that
    /// its hands hold other items than its figure was drawn with.
    #[test]
    fn an_equip_alone_is_seen_by_the_redraw_of_what_a_creature_wears_in_its_frame() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = App::new();
        app.insert_resource(crate::world::level::Install(install));
        let mut rules = paragon_core::world::World::default();
        let here = rules.place(rules.hero()).unwrap().area;
        let creature = rules.add(ObjectType::Creature, "armed", "", here, Default::default());
        let sword = rules.add(ObjectType::Item, "sword", "", here, Default::default());
        rules.move_into(app.world_mut());
        app.add_systems(Update, redraw_worn);
        let entity = crate::scripting::objects::spawn_drawing(app.world_mut(), creature, DrawnAs(DRAWN));
        app.update();
        assert_eq!(hands(&app, entity), Some([None, None]), "drawn empty-handed");
        let creature = app.world().resource::<super::Objects>().entity(creature).unwrap();
        app.world_mut()
            .get_mut::<super::Holdings>(creature)
            .unwrap()
            .equipped
            .insert(SLOT_MAIN, sword);
        app.update();
        assert_eq!(
            hands(&app, entity),
            Some([Some(sword), None]),
            "the equip seen in its frame"
        );
    }
}

#[cfg(test)]
mod hero_made_again_tests {
    use super::redraw_hero;
    use crate::scripting::objects::{Draws, despawn_gone, drawing_in, mark_gone, spawn_drawing};
    use crate::world::level::Player;
    use bevy::prelude::*;
    use paragon_core::world::ActiveHero;

    /// The hero deleted and a new creature made the hero in its place, as character creation's reset does
    /// (`ResetForCharGen` 0x0069E120; `CCPlayer::CreateHero` 0x0069D910), its template laid over with nothing to
    /// change.
    fn make_the_hero_again(world: &mut World) {
        let w = paragon_core::world::World::from_ecs_mut(world);
        let old = w.hero();
        w.destroy(old);
        paragon_core::game::party::player::create_hero(w, |_, _| true);
    }

    /// When the hero is destroyed and made again in a frame, the drawing that walked the old hero shall walk the new
    /// one at that frame's end: the same entity, drawing the new hero, found by the new hero's id and by the old one's
    /// no longer.
    #[test]
    fn the_hero_made_again_is_walked_by_the_same_drawing() {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.add_observer(mark_gone)
            .add_systems(Update, (make_the_hero_again, redraw_hero).chain())
            .add_systems(Last, despawn_gone);
        let old = app.world().resource::<ActiveHero>().0;
        let walked = spawn_drawing(app.world_mut(), old, Player);
        app.update();
        let new = app.world().resource::<ActiveHero>().0;
        assert_ne!(new, old, "a new creature is the hero");
        let new_entity = app
            .world()
            .resource::<paragon_core::world::state::object_table::Objects>()
            .entity(new)
            .expect("the new hero's entity");
        assert_eq!(app.world().get::<Draws>(walked), Some(&Draws(new_entity)));
        assert_eq!(drawing_in(app.world(), new), Some(walked));
        assert_eq!(drawing_in(app.world(), old), None);
    }
}
