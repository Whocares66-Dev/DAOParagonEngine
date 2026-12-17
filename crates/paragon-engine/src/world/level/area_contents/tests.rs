use super::*;
use crate::test_support::fixture::{F, gff3};
use paragon_core::world::state::object::ObjectType;

/// The estate of #580, whose kitchen door (`genip_door_fer_lrg2`, a `genip_door_fer_lrg` of appearance 7) a
/// restored game's hero could not walk through once opened.
const ESTATE: &str = "den211ar_arl_eamon_estate_1";
const KITCHEN_DOOR: &str = "genip_door_fer_lrg2";
/// The id the restored kitchen door is saved under in these tests: any id the area's own objects do not take.
const SAVED_DOOR_ID: u32 = 0x0007_0001;
/// StateCnt_Door's row 2, Open (BlockVis 0), the state the door is saved in.
const DOOR_OPEN: i32 = 2;
/// The door's health as saved: placeable_types' Health of its type (row 7), whole.
const DOOR_HEALTH: f32 = 100.0;

#[test]
fn spawning_without_load_resources_is_a_noop() {
    let mut world = World::new();
    world.run_system_cached(spawn_area).unwrap();
    assert!(!world.contains_resource::<ShownArea>());
}

#[test]
fn installing_outlines_replaces_the_walked_triggers_immediately() {
    let mut world = World::new();
    world.init_resource::<Objects>();
    let old = world.spawn(TriggerOutline::new(Vec::new())).id();
    let new = world
        .spawn(paragon_core::world::state::object_table::ObjectId(400))
        .id();
    let outline = vec![paragon_core::math::Vec2::new(1.0, 2.0)];

    let area = 500;
    let mut kept = KeptAreas::default();
    kept.0.insert(
        area,
        crate::world::area::KeptArea {
            area: Area::default(),
            outlines: vec![(400, outline.clone()), (401, outline.clone())],
            sounds: Vec::new(),
        },
    );
    world.insert_resource(kept);
    world.run_system_cached_with(install_outlines, area).unwrap();

    assert!(world.get::<TriggerOutline>(old).is_none());
    assert_eq!(world.get::<TriggerOutline>(new).unwrap().points(), outline.as_slice());
}

fn area_world(install: &Arc<Index>, area: &Area) -> paragon_core::world::World {
    let mut world = paragon_core::world::World::default();
    let area_object = make_area_object(&mut world, area);
    let looks = creature_looks_of(install, area);
    let models = placeable_models(install, area);
    let cache = ScriptCache::default();
    let env = ContentsEnv {
        install,
        script_cache: &cache,
        area_object,
    };
    make_area_contents(&mut world, &env, area, &looks, &models, None);
    world
}

#[test]
fn trade_quarter_captive_faces_the_open_side_of_his_cage() {
    let Some(game) = crate::test_support::game() else {
        return;
    };
    if !game.join("packages/core_ep1/data/2da.erf").exists() {
        return;
    }
    let install = Arc::new(Index::build_for_campaign(&game, None, None, "dao_prc_ep_1").unwrap());
    let mut area = Area::read(&install, "ltl400ar_kal_hirol_smith").unwrap();
    area.creatures.retain(|c| c.tag == "ltl400cr_steafan");
    let world = area_world(&install, &area);
    let captive = world
        .ids()
        .into_iter()
        .find(|&id| world.get(id).is_some_and(|o| o.tag == "ltl400cr_steafan"))
        .unwrap();
    let place = world.place(captive).unwrap();
    // StartConversation walks to a point in front of the speaker. The ramp is west of the cage.
    assert_eq!(place.interaction_radius, 1.0);
    assert!(place.orientation.x < -0.99, "unexpected facing {:?}", place.orientation);
}

/// The ids of `area`'s placeables, made in a world of their own as the area's load makes them
/// ([`make_area_contents`], none drawn), whose type is a door (`placeable_types` BaseType 1).
fn doors_made(install: &Arc<Index>, area: &Area) -> (paragon_core::world::World, Vec<u32>) {
    let world = area_world(install, area);
    let doors = world
        .ids()
        .into_iter()
        .filter(|&id| {
            world.get(id).is_some_and(|o| o.kind == ObjectType::Placeable)
                && world.model_state(id).is_some_and(|m| {
                    paragon_data::placeable_types::base_type(install, m.appearance)
                        == Some(paragon_core::world::objects::door::DOOR_BASE_TYPE)
                })
        })
        .collect();
    (world, doors)
}

/// `CCPlaceable::ReadFields` (0x00750370) writes the BaseType byte (+0x638) at the template's load, the area's
/// placeables and a save's restored ones alike (`LoadFromAreaInstance` 0x0074EFE0 loads the template before the
/// save's struct), so every door of the area answers the door test on the byte alone, with no tables
/// (`door::is_door` with none, as the walk grid's `ApplyWalkPatch` 0x0074DBA0 asks it). #580: an opened door that
/// was no door to a test without the tables kept its `.phy` mask and held the walk at its doorway; a byte lost on
/// the load fails here, not in a play.
#[test]
fn an_areas_doors_and_its_restored_doors_hold_their_base_type_byte() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let area = crate::world::area::Area::read(&install, ESTATE).expect("the estate");
    let (world, doors) = doors_made(&install, &area);
    assert!(!doors.is_empty(), "the estate has doors");
    for id in &doors {
        assert!(
            paragon_core::world::objects::door::is_door(&world, &paragon_core::game::NO_TABLES, *id),
            "the area's door {} holds its byte",
            world.get(*id).map_or("?", |o| o.tag.as_str())
        );
    }
    // The kitchen door restored from a save, opened (state 2), as a save's area struct gives it.
    let door = area
        .placeables
        .iter()
        .find(|p| p.tag == KITCHEN_DOOR)
        .expect("the kitchen door");
    let mut restored = area.clone();
    let saved = paragon_formats::save::SavedArea {
        tag: area.tag.clone(),
        placeables: vec![paragon_formats::save::SavedPlaceable {
            id: Some(SAVED_DOOR_ID),
            template: Some(format!("{}.utp", door.template)),
            tag: Some(door.tag.clone()),
            position: Some(door.at.to_array()),
            orientation: Some(door.turn.to_array()),
            state: Some(DOOR_OPEN),
            useable: Some(true),
            active: Some(true),
            health: Some(DOOR_HEALTH as i32),
            max_health: Some(DOOR_HEALTH as i32),
            event_script: Some("placeable_core".to_owned()),
            ..Default::default()
        }],
        ..Default::default()
    };
    crate::save::savegame::area_overlay::overlay_area(&mut restored, &saved, 0);
    let (world, doors) = doors_made(&install, &restored);
    assert_eq!(doors, [SAVED_DOOR_ID], "the restored kitchen door, under its saved id");
    assert!(
        paragon_core::world::objects::door::is_door(&world, &paragon_core::game::NO_TABLES, SAVED_DOOR_ID),
        "the restored kitchen door holds its byte"
    );
}

#[test]
fn kept_trigger_swap_does_not_cross_stationary_npc() {
    use paragon_core::math::{Vec2, Vec3};
    use paragon_core::world::properties::PropertyValue;
    let mut app = App::new();
    crate::world::interact::register(&mut app);
    let mut w = RulesWorld::default();
    let mut kept = KeptAreas::default();
    let mut make = |tag: &str| {
        let id = w.add(ObjectType::Area, tag, tag, w.module(), Vec3::ZERO);
        let trigger = w.add(ObjectType::Trigger, tag, "", id, Vec3::ZERO);
        let polygon = vec![Vec2::ZERO, Vec2::new(2., 0.), Vec2::new(2., 2.), Vec2::new(0., 2.)];
        kept.0.insert(
            id,
            crate::world::area::KeptArea {
                area: Area {
                    tag: tag.into(),
                    ..default()
                },
                outlines: vec![(trigger, polygon)],
                sounds: vec![],
            },
        );
        (id, trigger)
    };
    let (a, trigger) = make("a");
    let (b, _) = make("b");
    w.set_area_lists([("a".into(), "list".into()), ("b".into(), "list".into())]);
    let npc = w.add(ObjectType::Creature, "npc", "", a, Vec3::new(1., 1., 0.));
    w.store_property(npc, paragon_core::game::combat::HEALTH, PropertyValue::Current, 5.);
    w.activity_mut(npc).unwrap().active = true;
    w.move_into(app.world_mut());
    app.insert_resource(kept).init_resource::<ShownArea>();
    let mut visit = |id| {
        let world = app.world_mut();
        world.run_system_cached_with(install_outlines, id).unwrap();
        world.run_system_cached_with(show_area, id).unwrap();
        core_area::enter_area(RulesWorld::from_ecs_mut(world), id);
        app.update();
        let w = RulesWorld::from_ecs_mut(app.world_mut());
        let edges = std::iter::from_fn(|| w.next_due_to())
            .filter(|(to, q)| *to == trigger && q.event.creator == npc)
            .map(|(_, q)| q.event.kind)
            .collect::<Vec<_>>();
        (w.creature(npc).unwrap().regions.clone(), edges)
    };
    assert_eq!(visit(a), (vec![trigger], vec![8]));
    assert_eq!([visit(b), visit(a)], [(vec![trigger], vec![]), (vec![trigger], vec![])]);
}

#[test]
fn changed_placement_counts_keep_geometry_but_rebuild_looks_and_models() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let mut area = Area::read(&install, ESTATE).unwrap();
    let door = area.placeables.iter().find(|p| p.tag == KITCHEN_DOOR).unwrap().clone();
    area.placeables = vec![door];
    area.creatures.truncate(1);
    assert_eq!(area.creatures.len(), 1);
    let models = placeable_models(&install, &area);
    let model = models[0].clone().unwrap();
    for (creatures, placeables) in [(0, 1), (1, 0)] {
        let mut world = World::new();
        world.init_resource::<AreaRenderCache>();
        world.insert_resource(PreparsedAreaAssets {
            area_tag: area.tag.to_ascii_uppercase(),
            creature_looks: vec![None; creatures],
            placeable_models: vec![None; placeables],
            placeables_batch: prepare_model_batch(&install, None, [(model.clone(), ModelChunkFlags::PLAIN)], true),
            creatures_batch: default(),
        });
        let (looks, rebuilt) = placement_assets(&mut world, &install, &area);
        assert_eq!(looks, [None]);
        assert_eq!(rebuilt, models);
        let prepared = &world.resource::<AreaRenderCache>().cache.prepared;
        assert!(prepared.models[&model.to_ascii_lowercase()].is_ok());
        assert!(!prepared.meshes.is_empty());
    }
}

/// Howe's estate, whose load event puts Anora in Howe's guard disguise once Howe is dead (den510ar_arl_estate's script,
/// EquipItem at 0x0649, 0x0670, 0x0697 and 0x06be), which runs when the area is entered again from the dungeon, built
/// from the save tree.
const HOWES_ESTATE: &str = "den510ar_arl_estate";
const ANORA: &str = "den510cr_anora";
/// The gown the save tree keeps her in.
const GOWN: &str = "gen_im_cth_nob_c00";
/// The ids she and her gown are saved under in this test: any the area's own objects do not take.
const SAVED_ANORA_ID: u32 = 0x0007_0002;
const SAVED_GOWN_ID: u32 = 0x0007_0003;

/// When an area is made from the save tree (a load, or an area left before and entered again), a creature it restores
/// is drawn as saved, and the area's load event can equip it otherwise before its figure's first frame, as it can one
/// made from its template (the exe's equip tells the appearance at once, `OnItemEquipped` 0x006C16E0). So the drawing
/// shall be given what the restored creature was restored in ([`crate::world::level::redraw::DrawnIn`]), for
/// `redraw_worn`'s first snapshot to compare with what it wears by then. Anora was drawn in her gown, though her area's
/// load had equipped the disguise, until a reload.
#[test]
fn a_creature_the_save_tree_restores_gives_its_figure_what_it_was_restored_in() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let area = Area::read(&install, HOWES_ESTATE).expect("Howe's estate");
    let anora = area.creatures.iter().find(|c| c.tag == ANORA).expect("Anora").clone();
    let saved = paragon_formats::save::SavedArea {
        tag: area.tag.clone(),
        creatures: vec![paragon_formats::save::SavedCreature {
            id: Some(SAVED_ANORA_ID),
            template: Some(format!("{}.utc", anora.template)),
            tag: Some(anora.tag.clone()),
            position: Some(anora.at.to_array()),
            orientation: Some(anora.turn.to_array()),
            active: Some(true),
            // Kept by the save tree's creature list at any detail (`CreatureSelection::keeps_saved`).
            importance: Some(1),
            equipment: Some(vec![paragon_formats::save::SavedItem {
                id: Some(SAVED_GOWN_ID),
                template: Some(GOWN.to_owned()),
                tag: Some(GOWN.to_owned()),
                position: Some([paragon_core::game::items::SLOT_CHEST as f32, 0.0, 0.0]),
                stack: Some(1),
                ..Default::default()
            }]),
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut restored = area;
    area_overlay::overlay_area(&mut restored, &saved, 0);
    restored.creatures.retain(|c| c.saved.is_some());
    restored.placeables.clear();
    assert_eq!(restored.creatures.len(), 1, "Anora alone, as the save tree keeps her");
    let mut world = paragon_core::world::World::default();
    let area_object = make_area_object(&mut world, &restored);
    let looks = creature_looks_of(&install, &restored);
    let cache = ScriptCache::default();
    let env = ContentsEnv {
        install: &install,
        script_cache: &cache,
        area_object,
    };
    // Her figure, as the drawing reserves it before her object is made.
    let figure = crate::world::level::creature_spawn::Creature {
        figure: Entity::PLACEHOLDER,
        models: Vec::new(),
        appearance: looks[0].as_ref().map(|l| l.appearance),
        gender: 0,
        drawn: 0,
        rest: default(),
        rest_rotations: default(),
        animation_scale: Vec3::ONE,
        bind: default(),
        record: default(),
        arrangements: default(),
        look_bones: default(),
        face: None,
    };
    let drawn = drawing::AreaDrawn {
        placeables: Vec::new(),
        creatures: vec![Some((Entity::PLACEHOLDER, figure))],
        drawn: 0,
    };
    let models = placeable_models(&install, &restored);
    let (_, finish) = make_area_contents(&mut world, &env, &restored, &looks, &models, Some(&drawn));
    // LoadTemplate (0x006A27B0) read Anora's .utc once, even though the saved resref carries its suffix.
    let object = world.get(SAVED_ANORA_ID).unwrap();
    assert_eq!(object.resref, format!("{}.utc", anora.template));
    let row = looks[0].as_ref().unwrap().appearance;
    assert_eq!(world.creature(SAVED_ANORA_ID).unwrap().first_appearance, Some(row));
    let look = crate::world::level::creature_spawn::creature_look(&install, &world, SAVED_ANORA_ID).unwrap();
    assert_eq!(look.appearance, row);
    assert!(look.equipment.iter().any(|item| item.template == GOWN));
    let worn = finish
        .iter()
        .find_map(|f| match f {
            drawing::Finish::Creature { object, worn, .. } if *object == SAVED_ANORA_ID => Some(worn.clone()),
            _ => None,
        })
        .expect("her figure is finished");
    let worn = worn.expect("what she was restored in, for her figure's first frame");
    assert_eq!(
        worn.iter().map(|item| item.template.as_str()).collect::<Vec<_>>(),
        [GOWN],
        "her gown, as saved"
    );
    assert_eq!(worn, crate::creature::character::worn_items(&world, SAVED_ANORA_ID));
}

/// When an area's placeable has no model, its load shall make it all the same: it is in the area under its tag, its
/// state applied at once (its state's idle asked), and it hears SPAWN at its first entry. [CCPlaceable::LoadFromAreaInstance
/// 0x0074EFE0; CCPlaceable::FinishLoad 0x007528D0: `ForScript_SetPlaceableState(state, 1)` where no model is loading;
/// CCArea::ReadPlaceableList]
#[test]
fn an_areas_placeable_with_no_model_is_made_and_takes_its_state_at_once() {
    use paragon_core::world::objects::placeable::Look;
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let mut gate = Area::read(&install, ESTATE)
        .unwrap()
        .placeables
        .into_iter()
        .find(|p| p.tag == KITCHEN_DOOR)
        .unwrap();
    // The body bag's template, whose appearance names no model.
    gate.template = "gen_ip_bodybag".into();
    gate.tag = "gate".into();
    let mut world = RulesWorld::default();
    let area_object = make_area_object(
        &mut world,
        &Area {
            tag: "yard".into(),
            ..default()
        },
    );
    let cache = ScriptCache::default();
    let env = ContentsEnv {
        install: &install,
        script_cache: &cache,
        area_object,
    };
    let models = placeable_models(
        &install,
        &Area {
            placeables: vec![gate.clone()],
            ..default()
        },
    );
    assert_eq!(models, [None]);
    placeables::make_placeables(&mut world, &env, &[gate], &models, None, None, &mut Vec::new());
    world.enter_waiting_objects(&[area_object], &InstallData::new(&install, None));
    let gate = world.by_tag("gate", 0).expect("the placeable is made");
    let placeable = world.placeable(gate).unwrap();
    assert!(placeable.no_model);
    assert!(
        matches!(placeable.look(), Some((_, Look::Idle { .. }))),
        "{:?}",
        placeable.look()
    );
    let spawn = paragon_core::scripting::event_types::spawn::KIND;
    assert!(std::iter::from_fn(|| world.next_due_to()).any(|(to, q)| to == gate && q.event.kind == spawn));
}

/// An area of the fixtures' own install: its `.are` of `fields` (its Layout and Tag added) and the files given.
fn fixture_area(files: Vec<(&str, Vec<u8>)>, mut fields: Vec<(&'static str, F)>) -> (Arc<Index>, Area) {
    let dir = std::env::temp_dir().join(format!("paragon-area-fixtures-{}", std::process::id()));
    let install = Arc::new(Index::build(&dir, None, None).unwrap());
    fields.extend([("Layout", F::Str("yard")), ("Tag", F::Str("yard"))]);
    install.add_virtual_file("fixtures", "yard.are", gff3(*b"ARE ", fields));
    for (name, bytes) in files {
        install.add_virtual_file("fixtures", name, bytes);
    }
    let area = Area::read(&install, "yard").unwrap();
    (install, area)
}

/// An area's own sound object shall be made under the id its SoundList entry carries as a DWORD, and one whose id is
/// none or not a DWORD under a new one. [CCArea::ReadSoundList 0x0067DA40: `ReadFieldDWORD` 0x00A36FE0 with the
/// default 0xFFFFFFFF, the id `CCSoundObject`'s constructor takes]
#[test]
fn an_areas_sound_objects_take_the_dword_ids_their_entries_carry() {
    const ID: u32 = 0x0004_0009;
    const INT_ID: i32 = 0x0005_0000;
    let sound = |tag, id| {
        let mut fields = vec![("Tag", F::Str(tag)), ("Sound", F::Str("amb_wind"))];
        fields.extend(id);
        fields
    };
    let list = F::List(vec![
        sound("wind", Some(("ObjectId", F::Dword(ID)))),
        sound("rain", Some(("ObjectId", F::Int(INT_ID)))),
        sound("hail", None),
    ]);
    let (install, area) = fixture_area(Vec::new(), vec![("SoundList", list)]);
    let world = area_world(&install, &area);
    assert_eq!(world.by_tag("wind", 0), Some(ID));
    for tag in ["rain", "hail"] {
        let made = world.by_tag(tag, 0).expect("made under a new id");
        assert!(made != ID && made != INT_ID as u32, "{tag}: {made:#x}");
    }
}

/// When an area is made, fresh or from a save's struct, its object shall take its file's EventScripts: each
/// EnabledEvents' EventId switched off on it, each EventListeners' record listening to it. [CCArea::ReadFromSave
/// 0x006882C0: EnabledEvents into the switched-off set, EventListeners pushed, before ReadWaypointList]
#[test]
fn an_area_takes_its_files_switched_off_events_and_listeners() {
    const ENTER: i32 = 8;
    const HEARD: i32 = 9;
    const LISTENER: u32 = 77;
    let listener = vec![
        ("EventType", F::Int(HEARD)),
        ("OjbectList", F::List(vec![vec![("ObjectId", F::Int(LISTENER as i32))]])),
    ];
    let scripts = F::Struct(vec![
        ("EnabledEvents", F::List(vec![vec![("EventId", F::Int(ENTER))]])),
        ("EventListeners", F::List(vec![listener])),
    ]);
    let (_, mut area) = fixture_area(Vec::new(), vec![("EventScripts", scripts)]);
    for saved in [None, Some(0x0007_0004)] {
        area.saved_id = saved;
        let mut world = RulesWorld::default();
        let id = make_area_object(&mut world, &area);
        assert!(
            world.script_state(id).unwrap().disabled_events.contains(&ENTER),
            "{saved:?}"
        );
        assert_eq!(world.listeners_of(id, HEARD), [LISTENER], "{saved:?}");
    }
}

/// When an area's waypoint is made, its instance's VarTable shall be set over its variables, as any object's.
/// [CCWayPoint::Load 0x007C4520: `CCObject::ReadFields` 0x0069AAD0 with flags 2, `ScriptVariableTable::ReadFromGff3`
/// 0x00704240]
#[test]
fn a_waypoint_takes_its_instances_variables() {
    let route = vec![("Name", F::Str("ROUTE")), ("Type", F::Byte(1)), ("Value", F::Int(7))];
    let waypoint = vec![
        ("Tag", F::Str("fork")),
        ("XPosition", F::Float(1.0)),
        ("VarTable", F::List(vec![route])),
    ];
    let (install, area) = fixture_area(Vec::new(), vec![("WaypointList", F::List(vec![waypoint]))]);
    let world = area_world(&install, &area);
    let fork = world.by_tag("fork", 0).expect("the waypoint is made");
    assert_eq!(world.script_state(fork).unwrap().locals.ints.get("ROUTE"), Some(&7));
}

/// When an area's trigger has a Type and a template, it shall be made of its Type's class and take its template's
/// script. [CCTrigger::Create 0x0067A690: case 2 a CCTriggerTrap; CCTrigger::Load 0x0079A1D0: the TemplateResRef
/// loaded whatever the class]
#[test]
fn a_typed_trigger_is_its_types_class_and_takes_its_template() {
    const TRAP: i32 = 2;
    let template = gff3(*b"UTT ", vec![("EventScript", F::ResRef("alarm"))]);
    let wire = vec![
        ("Type", F::Int(TRAP)),
        ("Tag", F::Str("tripwire")),
        ("TemplateResRef", F::ResRef("wire")),
    ];
    let (install, area) = fixture_area(vec![("wire.utt", template)], vec![("TriggerList", F::List(vec![wire]))]);
    let world = area_world(&install, &area);
    let id = world.by_tag("tripwire", 0).expect("the trigger is made");
    assert_eq!(world.trigger(id).unwrap().class.kind(), TRAP);
    assert_eq!(world.script_state(id).unwrap().script, "alarm");
}

/// When an area's store is made, its StoreList struct shall be read over its template's by the same reader: each
/// number it has replaces the template's, each row it lists is appended. [Store::LoadFromAreaStruct 0x007EB7F0:
/// ReadFields with flags 2; Store::ReadFields 0x007EBDD0: MarkDown, MarkUp, StoreGold, MaxBuyPrice, WillNotBuy,
/// WillOnlyBuy, StoreList]
#[test]
fn an_areas_store_reads_its_own_fields_over_its_templates() {
    let base_item = |n| vec![vec![("BaseItem", F::Int(n))]];
    let template = gff3(
        *b"UTM ",
        vec![
            ("MarkUp", F::Int(100)),
            ("MarkDown", F::Int(25)),
            ("WillNotBuy", F::List(base_item(1))),
        ],
    );
    let merchant = vec![
        ("Tag", F::Str("seller")),
        ("TemplateResRef", F::ResRef("merchant")),
        ("MarkUp", F::Int(150)),
        ("StoreGold", F::Int(250)),
        ("MaxBuyPrice", F::Int(75)),
        ("WillNotBuy", F::List(base_item(3))),
    ];
    let (install, area) = fixture_area(
        vec![("merchant.utm", template)],
        vec![("StoreList", F::List(vec![merchant]))],
    );
    let world = area_world(&install, &area);
    let store = world
        .store(world.by_tag("seller", 0).expect("the store is made"))
        .unwrap();
    let want = paragon_core::game::store::StoreFields {
        markup: Some(150),
        markdown: Some(25),
        money: Some(250),
        max_buy_price: Some(75),
        will_not_buy: vec![1, 3],
        will_only_buy: Vec::new(),
    };
    assert_eq!(store.fields(), want);
}
