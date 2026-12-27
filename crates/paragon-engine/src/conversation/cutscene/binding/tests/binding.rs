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
        world: &mut paragon_core::world::World,
        creature: u32,
    ) -> Option<paragon_core::conversation::scene_objects::ReleaseShown> {
        paragon_core::conversation::scene_objects::release_look_at(
            &mut paragon_core::scripting::delivery::functions(world).game,
            creature,
            None,
        )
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
        crate::scripting::rules::rules_mut(&mut ecs),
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
    ecs.init_resource::<Messages<crate::world::rooms::AiUpdateNow>>();
    let drawing = crate::scripting::objects::spawn_drawing(&mut ecs, object, Transform::default());
    if kind == ObjectType::Placeable {
        let mut player = AnimationPlayer::default();
        player.play(AnimationNodeIndex::new(1));
        ecs.entity_mut(drawing)
            .insert((AnimationGraphHandle::default(), player));
    }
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
        rules::player::bind_object_to_actor(crate::scripting::rules::rules_mut(&mut ecs), object, &mut pair);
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

/// BindObjectToActor (0x007E30B0) records an object without a drawing. Actor::Bind
/// (0x007E36B0) still binds that object and a mapped creature suppresses the template figure.
#[test]
fn undrawn_objects_are_held_and_restored_by_the_cut() {
    for kind in [ObjectType::Creature, ObjectType::Placeable] {
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let area = area_of(&mut world, "area");
        let hero = world.hero();
        world.put_in_area(hero, area);
        let object = world.add(kind, "guard", "guard", area, BOUND_AT.core());
        crate::scripting::rules::rules_into(&mut ecs, world);
        ecs.init_resource::<Messages<crate::world::rooms::AiUpdateNow>>();
        let mut actor = blank_actor();
        actor.id = 1;
        actor.mapping_tag = "guard".into();
        if kind == ObjectType::Creature {
            actor.creature = "template".into();
        }
        let mut playing = play(cut_of(0.0, vec![actor]));
        bind_over(&mut ecs, &mut playing);
        assert_eq!(playing.actors[0].object, Some(object));
        assert_eq!(playing.actors[0].entity, None);
        assert!(!playing.actors[0].figure);
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let rules = crate::scripting::rules::rules_mut(&mut ecs);
        assert!(rules.is_frozen(object));
        rules.place_mut(object).unwrap().position = FINAL_AT.core();
        release(&mut queue, playing, rules, None, None);
        assert!(!rules.is_frozen(object));
        assert_eq!(rules.place(object).unwrap().position, BOUND_AT.core());
        queue.apply(&mut ecs);
    }
}

/// Improvement over the exe: `EC::Cutscene::Actor::Bind` (0x007E36B0) calls `ForceModelLevel` (0x007CD160, at
/// 0x007E39C6) before `BindObject` (0x007E3A00, `SaveLodState` 0x006952A0), so the exe saves the forced levels and its
/// release (`RestoreLodState` 0x006952C0) leaves the creature at the cut's LOD (#467). Paragon saves first: while bound
/// the creature uses the actor's forced LOD, and the release restores its pre-cut state. The pin of protected
/// improvement A07.
#[test]
fn actor_bind_saves_pre_cut_lod_before_forcing_and_restores_on_release() {
    use paragon_core::rendering::model_lod_level::{LEVEL_1_UNAVAILABLE, NO_MODEL_LEVEL, forced_unavailable_levels};

    for cut_lod in [-1, 2] {
        let (playing, mut world, guard) = bind_tagged(ObjectType::Creature, "guard", cut_lod, false);
        {
            let o = crate::scripting::rules::rules(&world).model_state(guard).unwrap();
            assert_eq!(
                o.unavailable_levels,
                forced_unavailable_levels(cut_lod),
                "cut lod {cut_lod} is forced while bound"
            );
            assert_eq!(
                o.saved_unavailable_levels, LEVEL_1_UNAVAILABLE,
                "pre-cut unavailable levels are saved before ForceModelLevel for cut lod {cut_lod}"
            );
        }
        let mut queue = bevy::ecs::world::CommandQueue::default();
        {
            let rules = paragon_core::world::World::from_ecs_mut(&mut world);
            let mut release_from_scene = |w: &mut paragon_core::world::World, object: u32, row_before: Option<i32>| {
                paragon_core::conversation::scene_objects::release_look_at(
                    &mut paragon_core::scripting::delivery::functions(w).game,
                    object,
                    row_before,
                );
            };
            release(&mut queue, playing, rules, None, Some(&mut release_from_scene));
        }
        queue.apply(&mut world);
        let o = crate::scripting::rules::rules(&world).model_state(guard).unwrap();
        assert_eq!(
            o.unavailable_levels, LEVEL_1_UNAVAILABLE,
            "release restores pre-cut unavailable levels for cut lod {cut_lod}"
        );
        assert_eq!(o.saved_unavailable_levels, 0);
        assert_eq!(o.saved_model_level, NO_MODEL_LEVEL);
    }
}

/// Improvement over the exe: across consecutive conversation line cuts sharing a participant, the exe's
/// `Actor::Bind` (0x007E36B0) forces line 1's LOD before `BindParticipant` (0x007F1E90) saves it, so the end of the
/// conversation restores the first forced LOD (#467). Paragon's first bind saves the pre-cut state, the second line's
/// bind changes the forced LOD without clobbering it, and the final release restores the pre-cut state. A07's pin.
#[test]
fn consecutive_line_cuts_preserve_pre_cut_lod_across_rebinds() {
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::conversation::participants::{Participants, release_effects};
    use paragon_core::rendering::model_lod_level::{LEVEL_1_UNAVAILABLE, forced_unavailable_levels};

    let mut ecs = World::new();
    let mut world = paragon_core::world::World::default();
    let area = area_of(&mut world, "area");
    let hero = world.hero();
    world.put_in_area(hero, area);
    let guard = world.add(ObjectType::Creature, "guard", "guard", area, Vec3::X.core());
    world.insert_model_level(guard, 3);
    crate::scripting::rules::rules_into(&mut ecs, world);
    crate::scripting::objects::spawn_drawing(&mut ecs, guard, Transform::default());

    let line_cut = |lod: i32, line: u32| {
        Playing::new(
            format!("line {line}"),
            cut_of(
                1.0,
                vec![Actor {
                    id: 1,
                    mapping_tag: "guard".into(),
                    lod,
                    scale: 1.0,
                    ..blank_actor()
                }],
            ),
            (Vec3::ZERO, Quat::IDENTITY),
            Some(a_line()),
        )
    };

    let mut participants = Participants::default();
    let mut first = line_cut(2, 0);
    let drawn = ecs.run_system_once(|drawings: Drawings| drawings.places()).unwrap();
    let ids = ecs.entity_allocator().build_remote_allocator();
    let mut queue = bevy::ecs::world::CommandQueue::default();
    {
        let rules = paragon_core::world::World::from_ecs_mut(&mut ecs);
        bind(
            &mut queue,
            &ids,
            &mut first,
            rules,
            &mut NoScripts,
            &[],
            &drawn,
            Some(&mut participants),
        );
    }
    queue.apply(&mut ecs);
    {
        let o = crate::scripting::rules::rules(&ecs).model_state(guard).unwrap();
        assert_eq!(o.unavailable_levels, forced_unavailable_levels(2));
        assert_eq!(o.saved_unavailable_levels, LEVEL_1_UNAVAILABLE);
        assert_eq!(o.saved_model_level, 3);
    }

    let mut second = line_cut(-1, 1);
    {
        let rules = paragon_core::world::World::from_ecs_mut(&mut ecs);
        release(&mut queue, first, rules, Some(&mut participants), None);
        bind(
            &mut queue,
            &ids,
            &mut second,
            rules,
            &mut NoScripts,
            &[],
            &drawn,
            Some(&mut participants),
        );
    }
    queue.apply(&mut ecs);
    {
        let o = crate::scripting::rules::rules(&ecs).model_state(guard).unwrap();
        assert_eq!(o.unavailable_levels, forced_unavailable_levels(-1));
        assert_eq!(o.saved_unavailable_levels, LEVEL_1_UNAVAILABLE);
        assert_eq!(o.saved_model_level, 3);
    }

    // End the conversation: release all participants and verify pre-cut LOD state is restored.
    {
        let rules = paragon_core::world::World::from_ecs_mut(&mut ecs);
        release(&mut queue, second, rules, Some(&mut participants), None);
        let released = participants.release_all(false);
        release_effects(rules, &mut NoScripts, &released);
    }
    queue.apply(&mut ecs);
    let rules = crate::scripting::rules::rules(&ecs);
    let o = rules.model_state(guard).unwrap();
    assert_eq!(o.unavailable_levels, LEVEL_1_UNAVAILABLE);
    assert_eq!(o.saved_unavailable_levels, 0);
    assert_eq!(paragon_core::rendering::lod_band::band(rules, guard), Some(3));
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

/// GetAppearanceRecord (0x007CE5A0) prefers the mapped creature, then the actor's own figure.
#[test]
fn bound_actors_use_the_mapped_appearance_then_their_own() {
    let (answers, creature) = bound_appearances();
    let mapped = Some((FIXTURE_CREATURE_APPEARANCE, FIXTURE_CREATURE_GENDER));
    assert_eq!(answers[0], (mapped, None, Some(creature)));
    let (tree, own, entity) = &answers[1];
    assert!(entity.is_some_and(|e| e != creature));
    assert_eq!(own.as_deref(), Some(FIXTURE_OWN_MODEL));
    assert_ne!(*tree, mapped);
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
            Some(a_line()),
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

/// `Actor::Bind` (0x007E36B0) has no `"fx"` prefix exclusion: bare cutscene effect models (`fx*`, `vfx_height_fog_p`)
/// and light models (`base_light`) bind as `Figure { bare_model: true }`, crust actors (`crust_target`) resolve their
/// target actor regardless of order in `cut.actors` (omitting missing targets per 0x007E38CE), and releasing the cut
/// despawns all of them while leaving mapped creatures alive.
#[test]
fn fx_and_light_bare_models_bind_and_crusts_resolve_targets_out_of_order() {
    let mut ecs = World::new();
    let mut world = paragon_core::world::World::default();
    let area = area_of(&mut world, "area");
    let hero = world.hero();
    world.put_in_area(hero, area);
    let mage = world.add(ObjectType::Creature, "mage", "mage", area, Vec3::ZERO.core());
    crate::scripting::rules::rules_into(&mut ecs, world);
    let mage_entity = crate::scripting::objects::spawn_drawing(&mut ecs, mage, Transform::default());

    let mut playing = play(cut_of(
        5.0,
        vec![
            // Crust actor listed BEFORE its target actor (id 10) to verify out-of-order resolution.
            Actor {
                id: 1,
                name: "VFX crust".into(),
                model: "fxa_ent_conj_aoe_c.mmh".into(),
                crust_target: Some(10),
                scale: 1.25,
                ..blank_actor()
            },
            // Crust actor with a missing target actor id -> must be omitted.
            Actor {
                id: 2,
                name: "VFX orphan crust".into(),
                model: "fxa_ent_conj_aoe_c".into(),
                crust_target: Some(999),
                scale: 1.0,
                ..blank_actor()
            },
            // Standalone fx* bare model with scale.
            Actor {
                id: 3,
                name: "VFX 1".into(),
                model: "fxa_ice_con_c".into(),
                scale: 1.5,
                ..blank_actor()
            },
            // Cutscene point light bare model.
            Actor {
                id: 4,
                name: "Light 1".into(),
                model: "base_light".into(),
                scale: 1.0,
                ..blank_actor()
            },
            // Mapped creature target for actor 1's crust.
            Actor {
                id: 10,
                name: "mage".into(),
                mapping_tag: "mage".into(),
                scale: 1.0,
                ..blank_actor()
            },
        ],
    ));

    bind_over(&mut ecs, &mut playing);

    let crust_entity = playing.actors[0].entity.expect("valid crust actor binds");
    assert!(playing.actors[0].figure);
    let crust = ecs
        .get::<crate::render::vfx::CutsceneEffect>(crust_entity)
        .expect("crust actor carries CutsceneEffect");
    assert_eq!(crust.model, "fxa_ent_conj_aoe_c");
    assert_eq!(crust.scale, 1.25);
    assert_eq!(crust.crust_target, Some(mage_entity));
    assert!(
        ecs.entity(crust_entity)
            .contains::<crate::render::vfx::CutsceneVfxDrive>()
    );

    assert_eq!(playing.actors[1].entity, None, "orphan crust target is omitted");

    let fx_entity = playing.actors[2].entity.expect("fx* bare model binds");
    assert!(playing.actors[2].figure);
    let fx_figure = ecs.get::<Figure>(fx_entity).expect("fx* spawns Figure");
    assert_eq!(fx_figure.template, "fxa_ice_con_c");
    assert!(fx_figure.bare_model);
    assert_eq!(fx_figure.scale, Some(1.5));

    let light_entity = playing.actors[3].entity.expect("base_light binds");
    let light_figure = ecs.get::<Figure>(light_entity).expect("base_light spawns Figure");
    assert_eq!(light_figure.template, "base_light");
    assert!(light_figure.bare_model);

    // Release despawns all cutscene figures/crusts while preserving the mapped target creature.
    let mut queue = bevy::ecs::world::CommandQueue::default();
    {
        let rules = paragon_core::world::World::from_ecs_mut(&mut ecs);
        release(&mut queue, playing, rules, None, None);
    }
    queue.apply(&mut ecs);
    assert!(
        ecs.get_entity(crust_entity).is_err(),
        "crust actor despawned on release"
    );
    assert!(ecs.get_entity(fx_entity).is_err(), "fx* actor despawned on release");
    assert!(ecs.get_entity(light_entity).is_err(), "base_light despawned on release");
    assert!(
        ecs.get_entity(mage_entity).is_ok(),
        "mapped target creature survives release"
    );
}

/// Actor::Bind 0x007E36B0 makes a model for every named actor, then a crust over the target's handle.
#[test]
fn crust_binds_over_a_null_camera_or_master() {
    for (master, model) in [(false, "tools_null"), (true, "base_light"), (false, "")] {
        let mut ecs = World::new();
        crate::scripting::rules::rules_into(&mut ecs, paragon_core::world::World::default());
        let mut playing = play(cut_of(
            5.0,
            vec![
                Actor {
                    id: 7,
                    master,
                    model: model.into(),
                    ..blank_actor()
                },
                Actor {
                    id: 8,
                    model: "fx_x".into(),
                    crust_target: Some(7),
                    ..blank_actor()
                },
            ],
        ));
        bind_over(&mut ecs, &mut playing);
        let crust = playing.actors[1].entity.expect("target actor exists");
        let effect = ecs.get::<crate::render::vfx::CutsceneEffect>(crust).unwrap();
        assert_eq!(effect.crust_target, playing.actors[0].entity);
        if !model.is_empty() {
            assert!(effect.crust_target.is_some());
        }
    }
}

/// A script cut's state 2 (`CutscenePlayer::Update` 0x007E3D30) runs each bound placeable's `AIUpdate(0)`
/// (`CCPlaceable::AIUpdate` 0x0074D8C0) after showing every bound object; `BindLookAt` (0x007F2460) takes the
/// placeable model's trees off (`RemoveAllAnimationTrees` 0x0054D4A0), which `BindObjectToActor` (0x007E30B0) kept by
/// name, and the teardown (`~CutscenePlayer` 0x007E10A0) puts them back.
#[test]
fn a_script_cut_updates_a_bound_placeable_and_gives_back_its_trees() {
    let (playing, mut world, chest) = bind_tagged(ObjectType::Placeable, "chest", 0, false);
    let asked: Vec<u32> = world
        .resource_mut::<Messages<crate::world::rooms::AiUpdateNow>>()
        .drain()
        .map(|a| a.0)
        .collect();
    assert_eq!(asked, [chest], "its AIUpdate asked at once");
    let entity = playing.actors[0].entity.unwrap();
    let own = AnimationNodeIndex::new(1);
    assert!(
        !world.get::<AnimationPlayer>(entity).unwrap().is_playing_animation(own),
        "its trees off"
    );
    let mut queue = bevy::ecs::world::CommandQueue::default();
    release(
        &mut queue,
        playing,
        crate::scripting::rules::rules_mut(&mut world),
        None,
        None,
    );
    queue.apply(&mut world);
    assert!(
        world.get::<AnimationPlayer>(entity).unwrap().is_playing_animation(own),
        "its trees back"
    );
    assert_eq!(world.get::<AnimationGraphHandle>(entity).unwrap().0, Handle::default());
}

/// The Human Noble bedroom door is already playing the closed loop when the
/// cut takes its trees. Removing that player must not signal AnimationDone.
#[test]
fn bedroom_door_plays_its_cut_track_then_returns_to_the_same_idle() {
    use crate::conversation::cutscene::{Cutscenes, loading};
    use crate::creature::clipset::{ClipSet, finish_world_clips};
    use crate::world::doors::{self, PlaceableRest};
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::animation::playing::PlayingRows;
    use paragon_core::world::objects::placeables::on_model_ready;

    let Some(install) = crate::test_support::install() else {
        return;
    };
    let tag = "bhn200ip_door_pc";
    let mut cut = loading::read_cut(&install, "168740").unwrap();
    cut.actors.retain(|a| a.mapping_tag == tag);
    let mut playing = play(cut);

    let mut app = App::new();
    doors::register(&mut app);
    let ecs = app.world_mut();
    let world = paragon_core::world::World::install(ecs);
    let area = area_of(world, "bhn200ar_castle_after_siege");
    world.put_in_area(world.hero(), area);
    let door = world.add(ObjectType::Placeable, tag, tag, area, Vec3::X.core());
    world.model_state_mut(door).unwrap().appearance = 7;
    crate::scripting::install_data::with_install_data(world, &install, |f| on_model_ready(&mut f.game, door, false));
    let object = world.entity_of(door).unwrap();
    let drawing = crate::scripting::objects::spawn_drawing(ecs, door, (Transform::IDENTITY, PlaceableRest(default())));
    ecs.insert_resource(crate::world::level::Install(install));
    ecs.init_resource::<Time>();
    ecs.init_resource::<Assets<AnimationGraph>>();
    ecs.init_resource::<Assets<AnimationClip>>();
    ecs.init_resource::<crate::audio::creature_sound::ClipNames>();
    ecs.init_resource::<crate::creature::anim::ClipCache>();
    ecs.init_resource::<crate::conversation::dialogue::open_conversation::Dialogue>();
    ecs.init_resource::<Messages<crate::world::rooms::AiUpdateNow>>();
    ecs.run_schedule(Update);
    let idle = ecs.get::<ClipSet>(drawing).unwrap().main().unwrap();
    let plays = ecs.get::<PlayingRows>(object).unwrap().plays();

    bind_over(ecs, &mut playing);
    assert_eq!(playing.actors[0].entity, Some(drawing));
    ecs.insert_resource(Cutscenes {
        playing: Some(playing),
        ..default()
    });
    ecs.run_system_once(loading::prepare).unwrap();
    ecs.run_system_once(finish_world_clips).unwrap();
    ecs.insert_resource(crate::world::level::AreaToShow(None));
    ecs.insert_resource(crate::audio::Voices(std::sync::Arc::new(crate::audio::Silent)));
    ecs.init_resource::<crate::scripting::ScriptCache>();
    ecs.init_resource::<crate::ui::video::Movies>();
    ecs.init_resource::<Messages<crate::audio::Speak>>();
    ecs.init_resource::<Messages<crate::audio::creature_sound::ClipSound>>();
    ecs.init_resource::<Messages<crate::conversation::cutscene::CutsceneSound>>();
    let mut clock = Time::<crate::frame::Frame>::default();
    clock.advance_by(std::time::Duration::from_millis(220));
    ecs.insert_resource(clock);
    // After the clock's two warm-up frames, step into the opening track (0.09 to 0.79 s).
    for _ in 0..4 {
        ecs.run_system_once(crate::conversation::cutscene::frame_update::update)
            .unwrap();
    }
    let playing = ecs.resource_mut::<Cutscenes>().playing.take().unwrap();
    let player = ecs.get::<AnimationPlayer>(drawing).unwrap();
    assert!((0.09..0.79).contains(&playing.stepped), "cut time {}", playing.stepped);
    assert!(
        playing.actors[0].clips.values().any(|clip| {
            player
                .animation(clip.node)
                .is_some_and(|a| a.weight() > 0.0 && a.seek_time() > 0.0 && a.seek_time() < clip.length)
        }),
        "the door's opening track was skipped"
    );
    assert_eq!(ecs.get::<PlayingRows>(object).unwrap().plays(), plays);

    let mut queue = bevy::ecs::world::CommandQueue::default();
    release(&mut queue, playing, crate::scripting::rules::rules_mut(ecs), None, None);
    queue.apply(ecs);
    assert_eq!(ecs.get::<ClipSet>(drawing).unwrap().main(), Some(idle));
    assert!(ecs.get::<AnimationPlayer>(drawing).unwrap().is_playing_animation(idle));
}

#[test]
fn a_placeable_brought_into_view_by_a_cut_resumes_its_gameplay_player() {
    use paragon_core::world::objects::scene::Scene;
    use paragon_core::world::state::object::model_state::ModelState;

    let mut app = App::new();
    crate::creature::pose_gate::register(&mut app);
    let world = app.world_mut();
    let object = world.spawn(ModelState::default()).id();
    world.get_mut::<ModelState>(object).unwrap().scene = Scene::gone();
    let idle = AnimationNodeIndex::new(1);
    let mut player = AnimationPlayer::default();
    player.play(idle).repeat();
    let drawing = world
        .spawn((crate::scripting::Draws(object), AnimationGraphHandle::default(), player))
        .id();
    let paused = |world: &World| {
        world
            .get::<AnimationPlayer>(drawing)
            .unwrap()
            .animation(idle)
            .unwrap()
            .is_paused()
    };

    world.run_schedule(PostUpdate);
    assert!(paused(world));
    world.get_mut::<ModelState>(object).unwrap().scene = Scene::default();
    take_drawing(Transform::IDENTITY, 1.0, true)(world.entity_mut(drawing));
    world.run_schedule(PostUpdate);
    bind::give_back_trees(&mut world.entity_mut(drawing));
    world.entity_mut(drawing).remove::<Acting>();
    world.run_schedule(PostUpdate);
    assert!(
        !paused(world),
        "visible placeable kept its distance pause after release"
    );
}
