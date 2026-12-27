use super::binding::*;
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A conversation's cut puts the party's followers on its stage: the actors `HENCHMAN <n>` and `HENCH:<tag>` bind
/// the party's members (`Conversation::ResolveObjectTag` 0x007F2D80), none of them the conversation's owner, so the
/// party stands with the hero for the talk and not behind a door the hero was set past (#406).
#[test]
fn a_cut_binds_the_party_members_its_henchman_actors_name() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
    let hero = world.hero();
    let mut follower = |tag: &str| {
        let o = world.add(ObjectType::Creature, tag, tag, area, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut world, o, 1);
        o
    };
    let (first, second) = (follower("gen00fl_alistair"), follower("gen00fl_wynne"));
    let owner = [("OWNER".to_owned(), 999)];
    // The cut's HENCHMAN actors take the party's members in turn, whatever their numbers say, and a tag that names
    // one is no second's (Actor::Bind 0x007E3751).
    let mut cut = Henchmen::default();
    assert_eq!(bound_object(&world, "HENCHMAN 2", &owner, &mut cut), Some(first));
    assert_eq!(bound_object(&world, "HENCHMAN 9", &owner, &mut cut), Some(second));
    assert_eq!(
        bound_object(&world, "HENCHMAN 3", &owner, &mut cut),
        None,
        "past the party's end"
    );
    let mut cut = Henchmen::default();
    assert_eq!(
        bound_object(&world, "HENCH:gen00fl_wynne", &owner, &mut cut),
        Some(second)
    );
    assert_eq!(
        bound_object(&world, "HENCH:gen00fl_wynne", &owner, &mut cut),
        None,
        "bound already"
    );
    assert_eq!(
        bound_object(&world, "HENCHMAN 1", &owner, &mut cut),
        Some(first),
        "the next of the party for the one the tag named"
    );
    // The hero's own place in the list is not a henchman's.
    let by_tag = bound_object(&world, "HENCH:gen00fl_alistair", &owner, &mut Henchmen::default());
    assert_ne!(by_tag, Some(hero));
    // A member who owns the conversation is not its own henchman.
    let owned = [("OWNER".to_owned(), first)];
    assert_eq!(
        bound_object(&world, "HENCHMAN 1", &owned, &mut Henchmen::default()),
        None
    );
    // PLAYER is the leader only in capitals (ResolveObjectTag's exact compare, 0x007F2DDF); "Player" is an ordinary
    // tag, and no object here has it.
    assert_eq!(
        bound_object(&world, "PLAYER", &owner, &mut Henchmen::default()),
        Some(crate::game::party::membership::leader(world.party_state()))
    );
    assert_eq!(bound_object(&world, "Player", &owner, &mut Henchmen::default()), None);
    // A tag of another case is no party tag: an ordinary one, and no object here has it.
    assert_eq!(
        resolve_tag(&world, "henchman 1", &owner, 0),
        None,
        "the tests are exact (std::wstring::compare)"
    );
}

/// A world with two creatures in an area, for LoadCutscene's pairs: (world, area, a, b).
fn pair_world() -> (World, u32, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
    let hero = world.hero();
    world.put_in_area(hero, area);
    if let Some(h) = world.place_mut(hero) {
        h.position = Vec3::ZERO;
    }
    let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    (world, area, a, b)
}

/// An actor a pair mapped to the creature `c` and no more.
fn mapped_to(c: u32) -> Paired {
    Paired {
        creature: Some(c),
        ..Default::default()
    }
}

/// An actor a pair only made a null model of.
fn nulled() -> Paired {
    Paired {
        null_model: true,
        ..Default::default()
    }
}

/// `FindActorByTag` (0x007D0510) compares the tag with the actor's own name (+0) by `std::operator==` (0x004C0DE0,
/// a `wstring::compare`): exact, with case, and never with the mapping tag.
#[test]
fn bind_object_id_to_actor_by_tag_0x007e3390_names_the_actor_exactly() {
    let (mut world, _, a, _) = pair_world();
    let names = ["guard", "Captain"];
    let mut paired = [Paired::default(); 2];
    assert!(bind_object_id_to_actor_by_tag(
        &mut world,
        &names,
        "Captain",
        a,
        &mut paired
    ));
    assert_eq!(paired, [Paired::default(), mapped_to(a)]);
    let mut paired = [Paired::default(); 2];
    for tag in ["captain", "CAPTAIN", "Guard", " guard", "guard "] {
        assert!(
            !bind_object_id_to_actor_by_tag(&mut world, &names, tag, a, &mut paired),
            "{tag}"
        );
    }
    assert_eq!(paired, [Paired::default(); 2]);
}

/// `FindActorByTag` (0x007D0510) answers the first actor of the name (the return at 0x007D056D): only it is paired.
#[test]
fn bind_object_id_to_actor_by_tag_0x007e3390_maps_the_first_actor_of_the_name() {
    let (mut world, _, a, _) = pair_world();
    let mut paired = [Paired::default(); 3];
    assert!(bind_object_id_to_actor_by_tag(
        &mut world,
        &["x", "twin", "twin"],
        "twin",
        a,
        &mut paired
    ));
    assert_eq!(paired, [Paired::default(), mapped_to(a), Paired::default()]);
}

/// No actor of the name: `JZ` at 0x007E339F to `XOR AL,AL` at 0x007E33BA, false and nothing changed, for -1 as for
/// a creature (the id is not looked at).
#[test]
fn bind_object_id_to_actor_by_tag_0x007e3390_a_tag_no_actor_has_maps_nothing() {
    let (mut world, _, a, _) = pair_world();
    let mut paired = [Paired::default(); 1];
    for object in [a, crate::scripting::value::OBJECT_INVALID] {
        assert!(!bind_object_id_to_actor_by_tag(
            &mut world,
            &["guard"],
            "nobody",
            object,
            &mut paired
        ));
        assert!(!bind_object_id_to_actor_by_tag(
            &mut world,
            &[],
            "guard",
            object,
            &mut []
        ));
    }
    assert_eq!(paired, [Paired::default()]);
}

/// A creature (the object's slot 0x10) is the actor's mapped object (`SetMappedObject` 0x007CD140 at 0x007E3196),
/// true. LoadCutscene's loop (0x0066D493..0x0066D4EA) takes the pairs in order: a later creature for the same actor
/// is in the earlier one's place, each other actor its own.
#[test]
fn bind_object_id_to_actor_by_tag_0x007e3390_the_last_creature_for_an_actor_wins() {
    let (mut world, _, a, b) = pair_world();
    let names = ["first", "second"];
    let mut paired = [Paired::default(); 2];
    for (tag, o) in [("first", a), ("second", a), ("first", b)] {
        assert!(bind_object_id_to_actor_by_tag(&mut world, &names, tag, o, &mut paired));
    }
    assert_eq!(paired, [mapped_to(b), mapped_to(a)]);
    assert_eq!(paired[0].object(), Some(b));
}

/// An id that is no object: one nothing has (`GetGameObjectById` 0x005D5840 null, the `JZ` at 0x007E334E) and an
/// area or the module (slot 0x18 null, the `JZ` at 0x007E335B) answer false (0x007E3373) and change nothing, an
/// earlier pair's work kept.
#[test]
fn bind_object_id_to_actor_by_tag_0x007e3390_an_id_of_no_object_changes_nothing() {
    let (mut world, area, a, _) = pair_world();
    let names = ["guard", "fresh"];
    let mut paired = [Paired::default(); 2];
    assert!(bind_object_id_to_actor_by_tag(
        &mut world,
        &names,
        "guard",
        a,
        &mut paired
    ));
    let module = world.module();
    for id in [9999, area, module] {
        for tag in names {
            assert!(
                !bind_object_id_to_actor_by_tag(&mut world, &names, tag, id, &mut paired),
                "{tag} {id}"
            );
        }
    }
    assert_eq!(paired, [mapped_to(a), Paired::default()]);
}

/// The id -1 (`CMP EAX,-1`, the `JZ` at 0x007E3344 to 0x007E3379) is `BindObjectToActor` with no object: the
/// actor's model made "tools_null" (0x007E32F8), nothing mapped, and the answer true (`MOV AL,1` at 0x007E3305). A
/// creature an earlier pair mapped stays (+0x1C0 is not written).
#[test]
fn bind_object_id_to_actor_by_tag_0x007e3390_no_object_nulls_the_model_and_answers_true() {
    let (mut world, _, a, _) = pair_world();
    let names = ["guard", "mapped"];
    let mut paired = [Paired::default(); 2];
    assert!(bind_object_id_to_actor_by_tag(
        &mut world,
        &names,
        "mapped",
        a,
        &mut paired
    ));
    for tag in names {
        assert!(bind_object_id_to_actor_by_tag(
            &mut world,
            &names,
            tag,
            crate::scripting::value::OBJECT_INVALID,
            &mut paired
        ));
    }
    assert_eq!(paired[0], nulled());
    assert_eq!(paired[0].object(), None);
    assert_eq!(
        paired[1],
        Paired {
            null_model: true,
            ..mapped_to(a)
        }
    );
    assert_eq!(paired[1].object(), Some(a));
}

/// An object that is neither a creature nor a placeable (slots 0x10 and 0x24 both null, the `JZ` at 0x007E312D)
/// goes the way of no object: the null model, nothing mapped, true.
#[test]
fn bind_object_id_to_actor_by_tag_0x007e3390_an_object_of_another_kind_nulls_the_model() {
    let (mut world, area, _, _) = pair_world();
    let names = ["guard"];
    for kind in [ObjectType::Item, ObjectType::Waypoint, ObjectType::Trigger] {
        let other = world.add(kind, "other", "other", area, Vec3::ZERO);
        let mut paired = [Paired::default(); 1];
        assert!(
            bind_object_id_to_actor_by_tag(&mut world, &names, "guard", other, &mut paired),
            "{kind:?}"
        );
        assert_eq!(paired, [nulled()], "{kind:?}");
    }
}

/// A placeable (slot 0x24, with no creature at slot 0x10) is the bind record's object and gives the actor its model
/// (+0x1BC at 0x007E31E4), true; the mapped creature (+0x1C0) is another field, which `Actor::Bind` (0x007E36B0)
/// reads first: a creature paired before or after it is the one bound.
#[test]
fn bind_object_id_to_actor_by_tag_0x007e3390_a_placeable_is_bound_where_no_creature_is_mapped() {
    let (mut world, area, a, _) = pair_world();
    let chest = world.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    let names = ["prop", "before", "after"];
    let mut paired = [Paired::default(); 3];
    for (tag, o) in [
        ("prop", chest),
        ("before", a),
        ("before", chest),
        ("after", chest),
        ("after", a),
    ] {
        assert!(bind_object_id_to_actor_by_tag(&mut world, &names, tag, o, &mut paired));
    }
    let placed = Paired {
        placeable: Some(chest),
        ..Default::default()
    };
    assert_eq!(paired[0], placed);
    assert_eq!(paired[0].object(), Some(chest));
    let both = Paired {
        creature: Some(a),
        ..placed
    };
    assert_eq!(paired[1..], [both, both]);
    assert_eq!(paired[1].object(), Some(a));
}

/// The mapped creature is the actor's, whatever its mapping tag names (`Actor::Bind` 0x007E36B0 looks the tag up
/// only while +0x1C0 is -1), and it joins no list of bound objects (only the lookup's 0x007E3831 adds): another
/// actor whose mapping tag names it still finds it. An actor whose pair failed, or only nulled its model, is still
/// looked up.
#[test]
fn bind_object_id_to_actor_by_tag_0x007e3390_a_mapped_object_is_kept_out_of_the_bound_list() {
    let (mut world, _, a, b) = pair_world();
    let names = ["hero_actor", "other", "failed", "nulled"];
    let mut paired = [Paired::default(); 4];
    // Actor 0 (mapping tag "a") is mapped to b by its name.
    assert!(bind_object_id_to_actor_by_tag(
        &mut world,
        &names,
        "hero_actor",
        b,
        &mut paired
    ));
    assert!(!bind_object_id_to_actor_by_tag(
        &mut world,
        &names,
        "failed",
        9999,
        &mut paired
    ));
    assert!(bind_object_id_to_actor_by_tag(
        &mut world,
        &names,
        "nulled",
        crate::scripting::value::OBJECT_INVALID,
        &mut paired
    ));
    assert_eq!(paired[0].object(), Some(b));
    let mut taken = Henchmen::default();
    // Actor 1, mapping tag "b", unpaired: its lookup finds b, bound by actor 0's pair but in no list.
    assert_eq!(paired[1].object(), None);
    assert_eq!(bound_object(&world, "b", &[], &mut taken), Some(b));
    assert_eq!(taken.bound, [b]);
    // Actors 2 and 3, mapping tag "a": no object of their own, so the tag is resolved.
    assert_eq!(paired[2].object(), None);
    assert_eq!(paired[3].object(), None);
    assert_eq!(bound_object(&world, "a", &[], &mut taken), Some(a));
}

/// The cut's henchman tag in these tests, and a creature's tag that is it.
const DOG: &str = "gen00fl_dog";

/// 0x007E319B..0x007E31CF: a creature whose tag (+0xB8) is the cut's henchman tag (+0x210) exactly
/// (`std::operator==` 0x004C0DE0), while the cut names one (+0x224) and the player has no henchman actor (+0x22C),
/// takes it.
#[test]
fn bind_object_to_actor_0x007e30b0_a_creature_of_the_henchman_tag_takes_the_henchman_actor() {
    assert!(bind_object_to_actor_takes_henchman(
        None,
        DOG,
        ObjectType::Creature,
        DOG
    ));
    let refused = [
        // The `JZ` at 0x007E31C5: a `wstring::compare`, so a tag that differs in case alone, is longer, or is only
        // the tag's beginning does not take it.
        ("GEN00FL_DOG", None, DOG, ObjectType::Creature),
        ("Gen00fl_dog", None, DOG, ObjectType::Creature),
        ("gen00fl_dog2", None, DOG, ObjectType::Creature),
        ("gen00fl", None, DOG, ObjectType::Creature),
        ("", None, DOG, ObjectType::Creature),
        ("other", None, DOG, ObjectType::Creature),
        // The `JZ` at 0x007E31A2: a cut that names no henchman tag (+0x224 zero) has none, the empty tag included.
        ("", None, "", ObjectType::Creature),
        (DOG, None, "", ObjectType::Creature),
        // The `JNZ` at 0x007E31AF: a henchman actor already held (+0x22C not zero) is kept.
        (DOG, Some(0), DOG, ObjectType::Creature),
        (DOG, Some(3), DOG, ObjectType::Creature),
        // 0x007E3189: the test is on the creature branch alone; a placeable (0x007E31D6) or another kind (the null
        // model at 0x007E32F8) never takes it.
        (DOG, None, DOG, ObjectType::Placeable),
        (DOG, None, DOG, ObjectType::Waypoint),
    ];
    for (tag, held, henchman_tag, kind) in refused {
        assert!(
            !bind_object_to_actor_takes_henchman(held, henchman_tag, kind, tag),
            "{tag:?} {held:?} {henchman_tag:?} {kind:?}"
        );
    }
}

/// 0x007E3196: a creature (the object's slot 0x10) is the actor's mapped object (`SetMappedObject` 0x007CD140), in
/// the place of a creature mapped before, and the answer is true (0x007E32F4).
#[test]
fn bind_object_to_actor_0x007e30b0_a_creature_becomes_the_mapped_object() {
    let (mut world, _, a, b) = pair_world();
    let mut actor = Paired::default();
    assert!(bind_object_to_actor(&mut world, a, &mut actor));
    assert_eq!(actor, mapped_to(a));
    assert!(bind_object_to_actor(&mut world, b, &mut actor));
    assert_eq!(actor, mapped_to(b));
    assert_eq!(actor.object(), Some(b));
}

/// 0x007E30E1: `BindObjectToActor` resets the object's fade (`CCObject::ResetFade` 0x006951D0), so an object
/// caught mid-fade-in (e.g. activated right before `LoadCutscene`) or near-faded renders opaque in the cut.
#[test]
fn bind_object_to_actor_0x007e30b0_resets_fade_to_opaque() {
    use crate::world::objects::scene::{Scene, draw_alpha, set_fade, set_visible};

    let (mut world, _, a, b) = pair_world();
    world.model_state_mut(a).unwrap().scene = Scene::gone();
    set_visible(
        &mut crate::scripting::delivery::functions(&mut world).game,
        a,
        true,
        0.008,
    );
    assert!(draw_alpha(&world, a) < 0.05);

    let mut actor = Paired::default();
    assert!(bind_object_to_actor(&mut world, a, &mut actor));
    assert_eq!(draw_alpha(&world, a), 1.0);
    assert!(world.model_state(a).unwrap().scene.fade_target());

    // Also through LoadCutscene's pair path (`BindObjectIdToActorByTag` 0x007E3390).
    set_fade(&mut world, b, 0.05);
    let mut paired = [Paired::default(); 1];
    assert!(bind_object_id_to_actor_by_tag(&mut world, &["b"], "b", b, &mut paired));
    assert_eq!(draw_alpha(&world, b), 1.0);
}

/// 0x007E31E4: a placeable (slot 0x10 null, slot 0x24 not) is the actor's placeable (+0x1BC) and maps no creature;
/// true.
#[test]
fn bind_object_to_actor_0x007e30b0_a_placeable_becomes_the_actors_placeable() {
    let (mut world, area, _, _) = pair_world();
    let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let mut actor = Paired::default();
    assert!(bind_object_to_actor(&mut world, placeable, &mut actor));
    assert_eq!(
        actor,
        Paired {
            placeable: Some(placeable),
            ..Paired::default()
        }
    );
    assert_eq!(actor.object(), Some(placeable));
}

/// The `JZ` at 0x007E312D to 0x007E32F8: an object neither creature nor placeable, like no object at all (the `JZ`
/// at 0x007E30FE, the id -1 of `BindObjectIdToActor` 0x007E3330), makes the model the null one, maps nothing,
/// leaves what was mapped before and answers true (0x007E3305).
#[test]
fn bind_object_to_actor_0x007e30b0_any_other_object_nulls_the_model_and_keeps_what_was_mapped() {
    let (mut world, area, a, _) = pair_world();
    let waypoint = world.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
    let kept = Paired {
        creature: Some(a),
        null_model: true,
        ..Paired::default()
    };
    let mut actor = Paired::default();
    assert!(bind_object_to_actor(&mut world, waypoint, &mut actor));
    assert_eq!(actor, nulled());
    assert_eq!(actor.object(), None);
    let mut actor = mapped_to(a);
    assert!(bind_object_to_actor(&mut world, waypoint, &mut actor));
    assert_eq!(actor, kept);
    // No object: through the pair of the id -1.
    let mut paired = [mapped_to(a)];
    assert!(bind_object_id_to_actor_by_tag(
        &mut world,
        &["x"],
        "x",
        crate::scripting::value::OBJECT_INVALID,
        &mut paired
    ));
    assert_eq!(paired[0], kept);
}

/// `Actor::Bind` 0x007E36B0: an actor with no mapping tag (+0x58 zero, the JZ at 0x007E372D) resolves nothing, and
/// nothing goes into the bound list.
#[test]
fn actor_bind_0x007e36b0_an_empty_mapping_tag_resolves_nothing() {
    let (world, _, _, _) = resolve_world();
    let mut taken = Henchmen::default();
    assert_eq!(bound_object(&world, "", &[], &mut taken), None);
    assert!(taken.bound.is_empty());
    assert_eq!(taken.counter, 0);
}

/// 0x007E374E: a tag that is not `HENCHMAN` is resolved with index 0, the counter untouched; an object it finds
/// already in the bound list (`VectorContains` at 0x007E37D0) is not bound again, by the same actor or another.
#[test]
fn actor_bind_0x007e36b0_a_plain_tag_binds_its_object_once() {
    let (mut world, area, _, _) = resolve_world();
    let guard = world.add(ObjectType::Creature, "guard", "guard", area, Vec3::new(1.0, 0.0, 0.0));
    let mut taken = Henchmen::default();
    assert_eq!(bound_object(&world, "guard", &[], &mut taken), Some(guard));
    assert_eq!(taken.counter, 0);
    assert_eq!(bound_object(&world, "guard", &[], &mut taken), None);
    assert_eq!(taken.bound, [guard]);
}

/// 0x007E385D: the resolved object is pushed onto the bound list after `BindObjectToActor`, whatever its kind: a
/// waypoint that leaves its actor the null model is still taken, so no later actor binds it.
#[test]
fn actor_bind_0x007e36b0_any_resolved_object_goes_into_the_bound_list() {
    let (mut world, area, _, _) = resolve_world();
    let mark = world.add(ObjectType::Waypoint, "mark", "mark", area, Vec3::new(1.0, 0.0, 0.0));
    let mut taken = Henchmen::default();
    let found = bound_object(&world, "mark", &[], &mut taken);
    assert_eq!(found, Some(mark));
    let mut actor = Paired::default();
    bind_object_to_actor(&mut world, mark, &mut actor);
    assert!(actor.null_model);
    assert_eq!(taken.bound, [mark]);
    assert_eq!(bound_object(&world, "mark", &[], &mut taken), None);
}

/// The CALL at 0x007E3847: what the mapping tag resolved goes through `BindObjectToActor` (0x007E30B0), which maps
/// a creature (0x007E3196), binds a placeable (0x007E31E4) and leaves any other kind the null model with nothing
/// bound (0x007E32F8).
#[test]
fn actor_bind_0x007e36b0_binds_what_its_tag_resolved_by_its_kind() {
    let (mut world, area, _, _) = resolve_world();
    let at = Vec3::new(1.0, 0.0, 0.0);
    let guard = world.add(ObjectType::Creature, "guard", "guard", area, at);
    let chest = world.add(ObjectType::Placeable, "chest", "chest", area, at);
    let mark = world.add(ObjectType::Waypoint, "mark", "mark", area, at);
    let mut taken = Henchmen::default();
    let mut bind = |tag: &str| {
        let mut actor = Paired::default();
        let found = bound_object(&world, tag, &[], &mut taken).unwrap();
        assert!(bind_object_to_actor(&mut world, found, &mut actor));
        actor
    };
    let actor = bind("guard");
    assert_eq!(
        (actor.creature, actor.placeable, actor.null_model),
        (Some(guard), None, false)
    );
    let actor = bind("chest");
    assert_eq!(
        (actor.creature, actor.placeable, actor.null_model),
        (None, Some(chest), false)
    );
    let actor = bind("mark");
    assert_eq!((actor.object(), actor.null_model), (None, true));
    assert_eq!(taken.bound, [guard, chest, mark]);
}

/// 0x007E3889 then 0x007E3902: an actor bound nothing that names a model has that model made, whatever template it
/// names too; only one that names no model has its template's figure, and one that names neither has nothing.
#[test]
fn actor_bind_0x007e36b0_a_named_model_is_made_before_the_template() {
    assert_eq!(bind_own_model("prop", ""), Some(OwnModel::Model));
    assert_eq!(bind_own_model("prop", "guard"), Some(OwnModel::Model));
    assert_eq!(bind_own_model("tools_null", "guard"), Some(OwnModel::Model));
    assert_eq!(bind_own_model("", "guard"), Some(OwnModel::Figure));
    assert_eq!(bind_own_model("", ""), None);
}

/// 0x007E3B35..0x007E3B5F: the model is given the actor's scale only where it is not exactly 1 (`FLD1`, `FCOMP`,
/// the `JNP` at 0x007E3B42); a scale of 1 leaves the model's scale as it was.
#[test]
fn actor_bind_0x007e36b0_scales_the_model_only_where_the_scale_is_not_one() {
    assert_eq!(bind_model_scale(1.0), None);
    assert_eq!(bind_model_scale(1.5), Some(1.5));
    assert_eq!(bind_model_scale(0.5), Some(0.5));
    assert_eq!(bind_model_scale(0.0), Some(0.0));
}

/// The digits of a `HENCHMAN` tag are read as the exe's `wcstol(s, 0, 0)` reads them (0x004C0950), which a script's
/// author may have meant otherwise but the game takes so: a leading 0 is octal, 0x hex, and nothing readable is 0.
#[test]
fn a_henchman_tags_digits_are_read_as_wcstol_reads_them() {
    // No number is index 0, the hero's place, and a negative one is past the end.
    let world = World::default();
    assert_eq!(
        resolve_tag(&world, "HENCHMAN abc", &[], 0),
        Some(world.hero()),
        "the party's first is the hero"
    );
    assert_eq!(resolve_tag(&world, "HENCHMAN -1", &[], 0), None);
    let (world, _, first, second) = resolve_world();
    assert_eq!(resolve_tag(&world, "HENCHMAN 0x2", &[], 0), Some(second));
    assert_eq!(resolve_tag(&world, "HENCHMAN 01", &[], 0), Some(first));
}

/// A world for `CutscenePlayer::ResolveTag` (0x007CD0A0): the hero in an area at the origin, two followers after it
/// in the party (`first`, `second`). Answers (world, area, first, second).
fn resolve_world() -> (World, u32, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
    let hero = world.hero();
    world.put_in_area(hero, area);
    if let Some(h) = world.place_mut(hero) {
        h.position = Vec3::ZERO;
    }
    let mut follower = |tag: &str| {
        let o = world.add(ObjectType::Creature, tag, tag, area, Vec3::new(50.0, 0.0, 0.0));
        crate::game::party::membership::set_follower_state(&mut world, o, 1);
        o
    };
    let (first, second) = (follower("gen00fl_alistair"), follower("gen00fl_wynne"));
    (world, area, first, second)
}

/// ResolveTag 0x007CD0A0 hands the resolver the player's owner (+0x244), and its exact `OWNER` compare (0x007F2DC6)
/// answers that owner itself: a cut with no owner (-1 from the constructors) binds nothing, not an object tagged
/// `OWNER`.
#[test]
fn resolve_tag_owner_is_the_cuts_owner_and_none_without_one() {
    let (mut world, area, first, _) = resolve_world();
    let decoy = world.add(ObjectType::Creature, "OWNER", "decoy", area, Vec3::new(1.0, 0.0, 0.0));
    let owner = [("OWNER".to_owned(), first)];
    assert_eq!(resolve_tag(&world, "OWNER", &owner, 0), Some(first));
    assert_eq!(resolve_tag(&world, "OWNER", &[], 0), None);
    // The nearness branch would have found the decoy: the OWNER compare comes first.
    assert_eq!(
        crate::conversation::tags::nearest_by_tag_of_owner_or_leader(
            &world,
            "OWNER",
            crate::scripting::value::OBJECT_INVALID,
            false
        ),
        Some(decoy)
    );
    assert_eq!(bound_object(&world, "OWNER", &[], &mut Henchmen::default()), None);
}

/// 0x007F2DDF: `PLAYER` exactly is the party's leader; "Player" is an ordinary tag, found by nearness.
#[test]
fn resolve_tag_player_is_the_leader_only_in_capitals() {
    let (mut world, area, _, _) = resolve_world();
    assert_eq!(
        resolve_tag(&world, crate::conversation::tags::PLAYER_TAG, &[], 0),
        Some(crate::game::party::membership::leader(world.party_state()))
    );
    assert_eq!(resolve_tag(&world, "Player", &[], 0), None);
    // A party tag of another case is an ordinary tag too (the compares are `std::wstring::compare`).
    assert_eq!(resolve_tag(&world, "henchman 1", &[], 0), None);
    let named = world.add(ObjectType::Creature, "Player", "named", area, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(resolve_tag(&world, "Player", &[], 0), Some(named));
    assert_eq!(
        resolve_tag(&world, crate::conversation::tags::PLAYER_TAG, &[], 0),
        Some(crate::game::party::membership::leader(world.party_state()))
    );
}

/// 0x007CD0B4 pushes the caller's index as the resolver's; a non-zero one names the member at it: `TEST EDI, EDI;
/// JNZ` at 0x007F2F15 jumps past the substr and StringToInt of the tag's digits. Past the party's end, none.
#[test]
fn resolve_tag_index_overrides_the_tags_digits() {
    let (world, _, first, second) = resolve_world();
    let owner = [("OWNER".to_owned(), 999)];
    assert_eq!(resolve_tag(&world, "HENCHMAN_1", &owner, 2), Some(second));
    assert_eq!(resolve_tag(&world, "HENCHMAN_2", &owner, 1), Some(first));
    assert_eq!(resolve_tag(&world, "HENCHMAN_1", &owner, 3), None);
}

/// With index 0 (an ordinary actor, `PUSH 0` at 0x007E374E) the number is read from the tag's tenth unit on, and
/// `HENCH:<tag>` names the first member after the leader with that tag.
#[test]
fn resolve_tag_reads_the_tags_own_number_or_member_tag_with_no_index() {
    let (world, _, first, second) = resolve_world();
    let owner = [("OWNER".to_owned(), 999)];
    assert_eq!(resolve_tag(&world, "HENCHMAN_1", &owner, 0), Some(first));
    assert_eq!(resolve_tag(&world, "HENCHMAN_2", &owner, 0), Some(second));
    assert_eq!(resolve_tag(&world, "HENCH:gen00fl_wynne", &owner, 0), Some(second));
    assert_eq!(resolve_tag(&world, "HENCH:nobody_here", &owner, 0), None);
    // The `:` form is tried before the index is looked at (0x007F2E4D, the index at 0x007F2F11): an index changes
    // nothing.
    assert_eq!(resolve_tag(&world, "HENCH:gen00fl_alistair", &owner, 2), Some(first));
    assert_eq!(resolve_tag(&world, "HENCH:nobody_here", &owner, 1), None);
}

/// `Actor::Bind`'s `HENCHMAN` loop (0x007E3760) hands ResolveTag the player's counter, raised first: the actors
/// take the party's members in turn from place 1, one bound already by its tag is passed over, and the counter is
/// left where the last answer came from.
#[test]
fn resolve_tag_is_asked_with_the_counter_by_each_henchman_actor() {
    let (world, _, first, second) = resolve_world();
    let owner = [("OWNER".to_owned(), 999)];
    let mut cut = Henchmen::default();
    assert_eq!(
        bound_object(&world, "HENCH:gen00fl_alistair", &owner, &mut cut),
        Some(first)
    );
    assert_eq!(cut.counter, 0);
    // Place 1 is bound: round again, place 2.
    assert_eq!(bound_object(&world, "HENCHMAN_1", &owner, &mut cut), Some(second));
    assert_eq!(cut.counter, 2);
    // Place 3 is past the party's end: -1 leaves the loop (0x007E3789).
    assert_eq!(bound_object(&world, "HENCHMAN_1", &owner, &mut cut), None);
    assert_eq!(cut.counter, 3);
    assert_eq!(cut.bound, [first, second]);
}

/// A `HENCHMAN` tag under ten units is no party form (0x007F2DFF): the resolver finds it by nearness whatever the
/// counter (raised once all the same). A second actor of it is where the exe goes round for ever; here it binds
/// nothing.
#[test]
fn resolve_tag_finds_a_short_henchman_tag_by_nearness() {
    let (mut world, area, _, _) = resolve_world();
    let named = world.add(
        ObjectType::Creature,
        "HENCHMAN1",
        "named",
        area,
        Vec3::new(1.0, 0.0, 0.0),
    );
    assert_eq!(resolve_tag(&world, "HENCHMAN1", &[], 1), Some(named));
    let mut cut = Henchmen::default();
    assert_eq!(bound_object(&world, "HENCHMAN1", &[], &mut cut), Some(named));
    assert_eq!(cut.counter, 1);
    assert_eq!(bound_object(&world, "HENCHMAN1", &[], &mut cut), None);
    assert_eq!(cut.bound, [named]);
}

/// 0x007F2F66: a member at the index who is the owner the player passed (+0x244) answers none, by the tag's digits
/// or by the index.
#[test]
fn resolve_tag_answers_none_for_the_owner_as_a_henchman() {
    let (world, _, first, second) = resolve_world();
    let owned = [("OWNER".to_owned(), first)];
    assert_eq!(resolve_tag(&world, "HENCHMAN_1", &owned, 0), None);
    assert_eq!(resolve_tag(&world, "HENCHMAN_9", &owned, 1), None);
    assert_eq!(resolve_tag(&world, "HENCHMAN_9", &owned, 2), Some(second));
}

/// Any other tag: the nearest active object of it to the owner (`PUSH 0` at 0x007CD0B5, includeInactive), or to the
/// leader where the owner is no creature.
#[test]
fn resolve_tag_finds_the_nearest_active_object_to_the_owner_or_the_leader() {
    let (mut world, area, _, _) = resolve_world();
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::new(10.0, 0.0, 0.0));
    let by_owner = world.add(ObjectType::Creature, "guard", "g1", area, Vec3::new(11.0, 0.0, 0.0));
    let by_hero = world.add(ObjectType::Creature, "guard", "g2", area, Vec3::new(1.0, 0.0, 0.0));
    let owned = [("OWNER".to_owned(), owner)];
    assert_eq!(resolve_tag(&world, "guard", &owned, 0), Some(by_owner));
    // This branch does not look at the index.
    assert_eq!(resolve_tag(&world, "guard", &owned, 2), Some(by_owner));
    // No owner: measured from the leader, at the origin.
    assert_eq!(resolve_tag(&world, "guard", &[], 0), Some(by_hero));
    // The nearest one inactive is passed over.
    world.activity_mut(by_owner).unwrap().active = false;
    assert_eq!(resolve_tag(&world, "guard", &owned, 0), Some(by_hero));
}
