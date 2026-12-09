use super::*;

/// A scripts double that runs nothing when a bind delivers EVENT_TYPE_CREATURE_ENTERS_DIALOGUE.
/// (`BindLookAt` 0x007F2460 at 0x007F25A7), whose handler is no part of `GetAppearanceRecord` (0x007CE5A0).
struct NoScripts;

impl paragon_core::conversation::Scripts for NoScripts {
    fn run(&mut self, _: &mut paragon_core::world::World, _: &str, _: u32) -> Result<Option<i32>, String> {
        Ok(None)
    }

    fn plot_flag(&mut self, _: &mut paragon_core::world::World, _: &str, _: i32, _: u32) -> bool {
        false
    }

    fn set_plot_flag(&mut self, _: &mut paragon_core::world::World, _: &str, _: i32, _: bool, _: u32) {}

    fn release_look_at(
        &mut self,
        _: &mut paragon_core::world::World,
        _: u32,
    ) -> Option<paragon_core::conversation::scene_objects::ReleaseShown> {
        None
    }

    fn deliver_now(
        &mut self,
        _: &mut paragon_core::world::World,
        _: u32,
        _: paragon_core::scripting::events::EventData,
    ) {
    }
}

/// Fixture: the mapped creature's appearance row, which only its own entity carries.
const FIXTURE_CREATURE_APPEARANCE: i32 = 41;
/// Fixture: the mapped creature's gender.
const FIXTURE_CREATURE_GENDER: i32 = 2;
/// Fixture: the model an actor's own figure is drawn from.
const FIXTURE_OWN_MODEL: &str = "own_model";

/// What a bound cut's actors' appearances are read from, as `EC::Cutscene::Actor::GetAppearanceRecord` (0x007CE5A0)
/// picks them. The cut has three actors: one mapped to the area's creature (and naming a model of its own besides),
/// one unmapped with a model that plays, one unmapped with nothing to draw. Each actor answers the appearance its
/// entity carries ([`crate::world::level::ClipTree`], which `prepare` reads its height from), the template its own
/// figure is drawn from, and whether it has an entity at all; the last value is the creature's entity.
fn bound_appearances() -> (Vec<(Option<(i32, i32)>, Option<String>, Option<Entity>)>, Entity) {
    let mut ecs = World::new();
    let mut world = paragon_core::world::World::default();
    let area = area_of(&mut world, "area");
    let object = world.add(ObjectType::Creature, "guard", "guard", area, Vec3::ZERO.core());
    crate::scripting::rules::rules_into(&mut ecs, world);
    let creature = crate::scripting::objects::spawn_drawing(
        &mut ecs,
        object,
        (
            Transform::default(),
            crate::world::level::ClipTree {
                appearance: FIXTURE_CREATURE_APPEARANCE,
                gender: FIXTURE_CREATURE_GENDER,
            },
        ),
    );
    let plays = || vec![timed(blank_kind(ANIMATION), 0.0, 1.0)];
    let mut playing = play(cut_of(
        0.0,
        vec![
            Actor {
                id: 1,
                name: "guard".into(),
                mapping_tag: "guard".into(),
                model: FIXTURE_OWN_MODEL.into(),
                actions: plays(),
                ..blank_actor()
            },
            Actor {
                id: 2,
                model: FIXTURE_OWN_MODEL.into(),
                actions: plays(),
                ..blank_actor()
            },
            Actor { id: 3, ..blank_actor() },
        ],
    ));
    // LoadCutscene's pair for the actor named "guard".
    let mut paired = vec![rules::player::Paired::default(); playing.cut.actors.len()];
    let names: Vec<&str> = playing.cut.actors.iter().map(|a| a.name.as_str()).collect();
    rules::player::bind_object_id_to_actor_by_tag(
        crate::scripting::rules::rules(&ecs),
        &names,
        "guard",
        object,
        &mut paired,
    );
    playing.paired = paired;
    bind_over(&mut ecs, &mut playing);
    let answers = playing
        .actors
        .iter()
        .map(|acted| {
            let entity = acted.entity;
            let tree = entity
                .and_then(|e| ecs.get::<crate::world::level::ClipTree>(e))
                .map(|t| (t.appearance, t.gender));
            let own = entity.and_then(|e| ecs.get::<Figure>(e)).map(|f| f.template.clone());
            (tree, own, entity)
        })
        .collect();
    (answers, creature)
}

/// A one-actor cut whose actor's mapping tag is `tag`, at model level `lod`, bound over a world holding one object
/// of `kind` with that tag, drawn by an entity of its own; `paired` has LoadCutscene's pair give the actor that
/// object before the bind. Answers the cut as played, the world (the rules' in it) and the object.
fn bind_tagged(kind: ObjectType, tag: &str, lod: i32, paired: bool) -> (Playing, World, u32) {
    let mut ecs = World::new();
    let mut world = paragon_core::world::World::default();
    let area = area_of(&mut world, "area");
    // The tag is resolved nearest the hero, in the hero's area.
    let hero = world.hero();
    world.put_in_area(hero, area);
    let object = world.add(kind, tag, tag, area, Vec3::X.core());
    crate::scripting::rules::rules_into(&mut ecs, world);
    crate::scripting::objects::spawn_drawing(&mut ecs, object, Transform::default());
    let cut = Cutscene {
        actors: vec![Actor {
            id: 1,
            mapping_tag: tag.into(),
            lod,
            scale: 1.0,
            // The cut keeps every slot but the head's on.
            inventory: 0x37,
            ..blank_actor()
        }],
        ..blank_cut()
    };
    let mut playing = play(cut);
    if paired {
        let mut pair = rules::player::Paired::default();
        rules::player::bind_object_to_actor(crate::scripting::rules::rules(&ecs), object, &mut pair);
        playing.paired = vec![pair];
    }
    bind_over(&mut ecs, &mut playing);
    (playing, ecs, object)
}

/// `playing` bound with no scripts over the rules' world in `ecs`, drawn there (the drawings read first, the app's
/// writes applied after), as a script's cut is.
fn bind_over(ecs: &mut World, playing: &mut Playing) {
    use bevy::ecs::system::RunSystemOnce;
    let drawn = ecs.run_system_once(|drawings: Drawings| drawings.places()).unwrap();
    let ids = ecs.entity_allocator().build_remote_allocator();
    let mut queue = bevy::ecs::world::CommandQueue::default();
    let world = paragon_core::world::World::from_ecs_mut(ecs);
    bind(&mut queue, &ids, playing, world, &mut NoScripts, &[], &drawn, None);
    queue.apply(ecs);
}

/// `EC::Cutscene::Actor::Bind` (0x007E36B0): an actor LoadCutscene's pair mapped a creature (+0x1C0 not -1, the JNZ
/// at 0x007E3716) does not resolve its mapping tag: its creature is bound, and nothing goes into the bound list
/// (which only the resolution fills, 0x007E385D).
#[test]
fn actor_bind_0x007e36b0_a_paired_actor_does_not_resolve_its_tag() {
    let (playing, _, guard) = bind_tagged(ObjectType::Creature, "guard", 0, true);
    assert_eq!(playing.actors[0].object, Some(guard));
    assert!(playing.henchmen.bound.is_empty());
    let (playing, _, guard) = bind_tagged(ObjectType::Creature, "guard", 0, false);
    assert_eq!(playing.actors[0].object, Some(guard));
    assert_eq!(playing.henchmen.bound, [guard]);
}

/// `EC::Cutscene::Actor::Bind` (0x007E36B0): the bound creature's model is forced to the actor's level
/// (`ForceModelLevel` 0x007CD160 at 0x007E39C6) before `BindObject` (0x007E3A00), whose `SaveLodState` therefore
/// keeps the forced levels.
#[test]
fn actor_bind_0x007e36b0_forces_the_level_before_the_bind_saves_it() {
    /// Fixture: the actor's model level (CutsceneActorLod).
    const LOD: i32 = 2;
    let (_, world, guard) = bind_tagged(ObjectType::Creature, "guard", LOD, false);
    let o = crate::scripting::rules::rules(&world).model_state(guard).unwrap();
    assert_eq!(
        o.unavailable_levels,
        paragon_core::rendering::model_lod_level::forced_unavailable_levels(LOD)
    );
    assert_eq!(
        o.saved_unavailable_levels,
        paragon_core::rendering::model_lod_level::forced_unavailable_levels(LOD)
    );
}

/// `EC::Cutscene::Actor::Bind` (0x007E36B0): an actor bound a placeable has no model holder (`GetEntity` 0x007CF410
/// null, the JZ at 0x007E39C1) and no mapped creature (+0x1C0 is -1, the JZ at 0x007E3BDA): the placeable is the
/// actor's (`BindObject` for the record's object, 0x007E39ED), but its levels are not forced and no look is set on
/// it.
#[test]
fn actor_bind_0x007e36b0_a_placeable_is_bound_with_no_level_forced_and_no_look_set() {
    /// Fixture: the actor's model level (CutsceneActorLod).
    const LOD: i32 = 2;
    let (playing, world, chest) = bind_tagged(ObjectType::Placeable, "chest", LOD, false);
    assert_eq!(playing.actors[0].object, Some(chest));
    let w = crate::scripting::rules::rules(&world);
    assert_eq!(w.model_state(chest).unwrap().unavailable_levels, 0);
    assert!(w.creature(chest).is_none(), "a placeable has no look to keep");
}

/// `EC::Cutscene::Actor::Bind` (0x007E36B0, 0x007E3BD4..0x007E3C29): a mapped creature's look is cleared of the
/// slots the actor's inventory byte does not keep: the creature holds that byte for its look while the cut has it.
#[test]
fn actor_bind_0x007e36b0_a_mapped_creature_keeps_on_what_the_actors_inventory_byte_keeps() {
    let (_, world, guard) = bind_tagged(ObjectType::Creature, "guard", 0, false);
    let c = crate::scripting::rules::rules(&world).creature(guard).unwrap();
    assert_eq!(c.cut_worn, Some(0x37));
}

/// `EC::Cutscene::Actor::Bind` (0x007E36B0): a mapping tag that resolves to an object neither creature nor
/// placeable leaves the actor the null model (`BindObjectToActor` 0x007E30B0, 0x007E32F8) with no bind record, so
/// `BindObject` is not called (0x007E39DD): the object is not the actor's, not frozen, and nothing is drawn; it is
/// still taken (0x007E385D).
#[test]
fn actor_bind_0x007e36b0_a_resolved_waypoint_is_neither_drawn_nor_bound() {
    let (playing, _, mark) = bind_tagged(ObjectType::Waypoint, "mark", 0, false);
    assert_eq!(playing.actors[0].object, None);
    assert_eq!(playing.actors[0].entity, None);
    assert!(playing.froze.is_empty());
    assert_eq!(playing.henchmen.bound, [mark]);
}

/// `EC::Cutscene::Actor::GetAppearanceRecord` (0x007CE5A0): an actor mapped to an area's creature (+0x1C0 not -1)
/// answers that creature's appearance record (the creature's +0x7B0, 0x007CE5BB), never one of a figure of its own,
/// though its file names a model.
#[test]
fn get_appearance_record_0x007ce5a0_a_mapped_actor_answers_its_creatures_appearance() {
    let (answers, creature) = bound_appearances();
    let (tree, own, entity) = &answers[0];
    assert_eq!(*entity, Some(creature));
    assert_eq!(*tree, Some((FIXTURE_CREATURE_APPEARANCE, FIXTURE_CREATURE_GENDER)));
    assert_eq!(*own, None, "no figure of its own is made");
}

/// `EC::Cutscene::Actor::GetAppearanceRecord` (0x007CE5A0): an actor with no mapped creature (+0x1C0 is -1) that
/// has a figure of its own (+0x1E0 set) answers its own record (the actor's +0x1F0, 0x007CE5CB): the figure drawn
/// from its own model, not the area's creature.
#[test]
fn get_appearance_record_0x007ce5a0_an_unmapped_actor_answers_its_own_figures_appearance() {
    let (answers, creature) = bound_appearances();
    let (tree, own, entity) = &answers[1];
    assert!(entity.is_some_and(|e| e != creature));
    assert_eq!(own.as_deref(), Some(FIXTURE_OWN_MODEL));
    assert_ne!(*tree, Some((FIXTURE_CREATURE_APPEARANCE, FIXTURE_CREATURE_GENDER)));
}

/// `EC::Cutscene::Actor::GetAppearanceRecord` (0x007CE5A0): an actor with neither a mapped creature nor a figure of
/// its own answers no record (0x007CE5D2), and `GetHeight` (0x007CE5E0) then gives [`DEFAULT_HEIGHT`].
#[test]
fn get_appearance_record_0x007ce5a0_an_actor_with_neither_answers_no_record() {
    let (answers, _) = bound_appearances();
    assert_eq!(answers[2], (None, None, None));
    assert_eq!(
        paragon_core::conversation::cutscene::actor::get_height(Acted::default().height),
        DEFAULT_HEIGHT
    );
}

/// Transitioning from one line cut to the next in the same frame releases the old line cut (inserting [`Released`])
/// and immediately binds the next line cut to the same creature; the re-bind clears [`Released`] and keeps [`Acting`]
/// so `settle` does not overwrite the new cut's pose with `PAUSE_ROW` for one frame.
#[test]
fn rebinding_a_released_actor_in_the_same_frame_clears_released() {
    use bevy::ecs::system::RunSystemOnce;

    let mut ecs = World::new();
    let mut world = paragon_core::world::World::default();
    let area = area_of(&mut world, "area");
    let hero = world.hero();
    world.put_in_area(hero, area);
    let guard = world.add(ObjectType::Creature, "guard", "guard", area, Vec3::X.core());
    let bystander = world.add(ObjectType::Creature, "bystander", "bystander", area, Vec3::Y.core());
    crate::scripting::rules::rules_into(&mut ecs, world);
    let guard_entity = crate::scripting::objects::spawn_drawing(&mut ecs, guard, Transform::default());
    let bystander_entity = crate::scripting::objects::spawn_drawing(&mut ecs, bystander, Transform::default());

    let line_cut = |tags: &[&str], line: u32| {
        let actors = tags
            .iter()
            .enumerate()
            .map(|(idx, tag)| Actor {
                id: (idx + 1) as u32,
                mapping_tag: (*tag).to_owned(),
                scale: 1.0,
                ..blank_actor()
            })
            .collect();
        Playing::new(
            format!("line {line}"),
            cut_of(1.0, actors),
            (Vec3::ZERO, Quat::IDENTITY),
            Some(("conv".to_owned(), line)),
        )
    };

    let mut first = line_cut(&["guard", "bystander"], 0);
    bind_over(&mut ecs, &mut first);
    assert!(ecs.entity(guard_entity).contains::<Acting>());
    assert!(ecs.entity(bystander_entity).contains::<Acting>());

    // Release the first line cut and immediately bind the second (which only re-binds `guard`) on one CommandQueue,
    // matching `follow_dialogue`.
    let mut second = line_cut(&["guard"], 1);
    let drawn = ecs.run_system_once(|drawings: Drawings| drawings.places()).unwrap();
    let ids = ecs.entity_allocator().build_remote_allocator();
    let mut queue = bevy::ecs::world::CommandQueue::default();
    {
        let rules = paragon_core::world::World::from_ecs_mut(&mut ecs);
        release(&mut queue, first, rules, None, None);
        bind(&mut queue, &ids, &mut second, rules, &mut NoScripts, &[], &drawn, None);
    }
    queue.apply(&mut ecs);

    assert!(ecs.entity(guard_entity).contains::<Acting>(), "re-bound actor acts");
    assert!(
        !ecs.entity(guard_entity).contains::<Released>(),
        "re-bound actor must not carry stale Released into settle"
    );
    assert!(
        !ecs.entity(bystander_entity).contains::<Acting>(),
        "unrebound actor left the cut"
    );
    assert!(
        ecs.entity(bystander_entity).contains::<Released>(),
        "unrebound actor still settles"
    );
}
