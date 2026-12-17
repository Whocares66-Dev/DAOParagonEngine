//! Object creation, template fields, and spawn scripts.

use super::{area_with, float, int, object, run_with, s};
use crate::math::Vec3;
use crate::scripting::commands::NO_PERM_DEATH_CLEAR;
use crate::scripting::commands::names::{CREATE_OBJECT, LOCATION as LOCATION_COMMAND};
use crate::scripting::machine::Op;
use crate::scripting::value::Value::Object as O;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::call;
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// A pool of two hurlocks parked and available (what `CreatePoolCreatures` 0x00687570 leaves), in an area.
fn pooled(w: &mut World) -> (u32, u32, u32) {
    let area = area_with(w);
    let ids: Vec<u32> = (0..2)
        .map(|i| {
            let id = w.add(
                ObjectType::Creature,
                &format!("pool_hurlock{i}"),
                "hurlock",
                area,
                crate::world::pool::PARKING,
            );
            w.activity_mut(id).unwrap().active = false;
            w.ensure_pool_ref(id, "hurlock");
            w.add_pooled_object(area, id);
            id
        })
        .collect();
    (area, ids[0], ids[1])
}

fn here(area: u32) -> crate::game::commands::Location {
    crate::game::commands::Location {
        area,
        position: Vec3::new(3.0, 4.0, 0.0),
        facing: 90.0,
        orientation: None,
    }
}

/// `CCObject::SetEventScript` (0x00651A90) as CreateObject's handler (0x00669550) calls it with the script asked: the
/// object's event script (+0x26C) becomes that name, replacing the one it held (a pooled creature's), and is what its
/// events run and its save writes (+0x288 set). A new object made without a template takes it the same.
#[test]
fn create_object_0x00651a90_sets_the_script_asked_over_the_one_held() {
    let mut w = World::default();
    let (area, first, _) = pooled(&mut w);
    w.script_state_mut(first).unwrap().script = "old_script".into();
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = &crate::test_support::EveryTemplate;
    let taken = crate::world::objects::create::create_object(
        &mut f.game,
        CREATURE_TYPE,
        "hurlock",
        here(area),
        "new_script",
        true,
        NO_PERM_DEATH_CLEAR,
    );
    assert_eq!(taken, first);
    assert_eq!(f.game.world.script_state(first).unwrap().script, "new_script");
    let made = crate::world::objects::create::create_object(
        &mut f.game,
        CREATURE_TYPE,
        "wolf",
        here(area),
        "wolf_script",
        true,
        NO_PERM_DEATH_CLEAR,
    );
    assert_ne!(made, OBJECT_INVALID);
    assert_eq!(f.game.world.script_state(made).unwrap().script, "wolf_script");
}

/// Fixture: `OBJECT_TYPE_CREATURE`, script constant 32 (the type argument of CreateObject).
const CREATURE_TYPE: i32 = 32;

/// Creature templates available to CreateObject.
struct Templates;

impl crate::world::game::Data for Templates {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        // The demon's two abilities are talents (abi_base AbilityType), which `AddAbility` files.
        (table == crate::TABLE_ABILITIES && column == "AbilityType" && matches!(row, 90081 | 90102)).then_some(1)
    }
    fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
        // A template whose DialogResRef the file spells with capitals.
        if resref == "silent.utc" {
            return Some(Default::default());
        }
        if resref == "talker.utc" {
            return Some(crate::world::game::ObjectTemplate {
                tag: "talker".into(),
                dialog: "PRE100_Talker_Main".into(),
                head_morph: "dm_talker.mor".into(),
                ..Default::default()
            });
        }
        (resref == "bhm600cr_demon.utc").then(|| {
            let mut locals = crate::world::state::script_variables::Locals::default();
            locals.ints.insert("CREATURE_SPAWNED".into(), 0);
            crate::world::game::ObjectTemplate {
                tag: "the_demon".into(),
                script: "demon_core".into(),
                locals,
                state: vec![
                    ("allegiance.group", 3),
                    ("allegiance.team", 2),
                    ("creature.profile.rank", 3),
                ],
                abilities: vec![90081, 90102],
                perception_range: Some(30.0),
                appearance: 27,
                dialog: "bhm600_demon_new".into(),
                sound_set: "ss_monster_demon_rage".into(),
                head_morph: String::new(),
            }
        })
    }
}

fn create(world: &mut World, area: u32, template: &str, script: &str, active: i32) -> u32 {
    #[rustfmt::skip]
    let ops = vec![
        int(0),
        int(active),
        s(script),
        float(0.0),
        float(1.0),
        float(2.0),
        float(0.0),
        object(area),
        Op::Action { command: LOCATION_COMMAND, args: 3 },
        Op::Const(Value::Resource(Arc::from(template))),
        int(CREATURE_TYPE),
        Op::Action { command: CREATE_OBJECT, args: 6 },
    ];
    let stack = run_with(world, Some(&Templates), area, ops);
    let [Value::Object(made)] = stack[..] else {
        panic!("{stack:?}")
    };
    made
}

/// CCCreature::ReadFields (0x006C06F0) lowercases DialogResRef. CAppearance::ReadFromGff3
/// (0x00748AE0) strips the HeadMorph extension before SaveToStruct (0x00748E90).
#[test]
fn created_creatures_keep_their_dialog_and_morph_names() {
    let mut world = World::default();
    let area = area_with(&mut world);
    for (template, conversation, has_dialog, morph) in [
        ("talker.utc", "pre100_talker_main", true, "dm_talker"),
        ("bhm600cr_demon.utc", "bhm600_demon_new", true, ""),
        ("silent.utc", "", false, ""),
    ] {
        let id = create(&mut world, area, template, "", 1);
        let dialog = &world.get(id).unwrap().dialog;
        assert_eq!(dialog.conversation, conversation, "{template}");
        assert_eq!(dialog.is_set(), has_dialog, "{template}");
        assert_eq!(world.creature_data(id).morph_name, morph, "{template}");
    }
}

/// 0x006C083B: the template's GroupId goes through the creature's SetGroupId (slot +0x170), which caches whether the
/// party's group is hostile to it (`OnGroupChanged` 0x006B8250) as the matrix stands at the load.
#[test]
fn read_fields_0x006c06f0_the_templates_group_caches_the_creatures_hostility() {
    let cached = |hostile: bool| {
        let mut world = World::default();
        let area = area_with(&mut world);
        // The demon's template is of group 3.
        world.set_group_hostility(crate::game::party::membership::PARTY_GROUP, 3, i32::from(hostile));
        let demon = create(&mut world, area, "bhm600cr_demon.utc", "", 1);
        world.creature_data(demon).hostility.is_hostile
    };
    assert!(cached(true));
    assert!(!cached(false));
}

#[test]
fn create_reads_its_template_and_spawns() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let waiting = world.queue_len();
    let demon = create(&mut world, area, "bhm600cr_demon.utc", "", 0);
    // CREATEOBJECT (0x00669550) passes the whole resource to LoadTemplate (0x006A27B0).
    // GetResRef (0x006594E0) reads it with the extension, as ToCString (0x00A29F40) left it.
    let answer = call(
        &mut world,
        demon,
        crate::scripting::commands::names::GET_RES_REF,
        &[O(demon)],
    );
    assert_eq!(answer, [Value::String("bhm600cr_demon.utc".into())]);
    let o = world.get(demon).unwrap();
    assert_eq!(o.kind, ObjectType::Creature);
    let s = world.script_state(demon).unwrap();
    assert_eq!((o.tag.as_str(), o.resref.as_str()), ("the_demon", "bhm600cr_demon.utc"));
    assert_eq!(world.creature_data(demon).first_appearance, Some(27));
    assert_eq!(
        (
            s.script.as_str(),
            world.model_state(demon).unwrap().appearance,
            world.activity(demon).unwrap().active
        ),
        ("demon_core", 27, false)
    );
    assert_eq!(
        (
            world.standing(demon).unwrap().allegiance.group,
            world.standing(demon).unwrap().allegiance.team,
            world.creature_data(demon).profile.rank
        ),
        (3, 2, 3)
    );
    let abilities = world.abilities(demon).unwrap();
    assert!(abilities.holds(90081) && abilities.holds(90102));
    assert_eq!(world.creature_data(demon).perception.range(), 30.0);
    assert_eq!(s.locals.ints.get("CREATURE_SPAWNED"), Some(&0));
    // Its template's sound set, as its set and its default (0x006C06F0).
    assert_eq!(world.creature_data(demon).voice.sound_set, "ss_monster_demon_rage");
    assert_eq!(
        world.creature_data(demon).voice.default_sound_set,
        "ss_monster_demon_rage"
    );
    // Its EVENT_TYPE_SPAWN waits.
    assert_eq!(world.queue_len(), waiting + 1);
    // An override script takes the template's place (0x00651A90).
    let other = create(&mut world, area, "bhm600cr_demon.utc", "my_script", 1);
    assert_eq!(world.script_state(other).unwrap().script, "my_script");
}

/// `CCArea::CreateObjectFromTemplate` (0x006861F0) → `CCPlaceable::ReadFields` (0x00750370 / 0x007503A0): a placeable
/// created dynamically via `CreateObject` (such as Gazarath's `liteip_gaz_rags.utp` "Pile of Rags") must instantiate
/// its `.utp` `ItemList` before `EVENT_TYPE_SPAWN`.
#[test]
fn create_object_placeable_loads_template_item_list() {
    const PLACEABLE_TYPE: i32 = 512;

    struct RagsData;
    impl crate::world::game::Data for RagsData {
        fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
            (resref == "liteip_gaz_rags.utp").then(|| crate::world::game::ObjectTemplate {
                tag: "litip_gaz_rags".into(),
                script: "placeable_core".into(),
                appearance: 153,
                ..Default::default()
            })
        }

        fn placeable_items(&self, resref: &str) -> Vec<crate::game::items::TemplateItem> {
            if resref == "liteip_gaz_rags" {
                vec![crate::game::items::TemplateItem {
                    resref: "gen_im_arm_bot_lgt_df1".into(),
                    stack: Some(1),
                    droppable: Some(true),
                    stealable: Some(false),
                    infinite: Some(false),
                    slot: 0,
                    set: -1,
                }]
            } else {
                Vec::new()
            }
        }

        fn item_template(&self, resref: &str) -> Option<crate::game::items::ItemTemplate> {
            (resref == "gen_im_arm_bot_lgt_df1").then(|| crate::game::items::ItemTemplate {
                tag: "gen_im_arm_bot_lgt_df1".into(),
                base_item: 1,
                stack: 1,
                ..Default::default()
            })
        }
    }

    let mut world = World::default();
    let area = area_with(&mut world);
    let mut f = crate::scripting::delivery::functions(&mut world);
    f.game.tables = &RagsData;
    let bag = crate::world::objects::create::create_object(
        &mut f.game,
        PLACEABLE_TYPE,
        "liteip_gaz_rags.utp",
        here(area),
        "",
        true,
        NO_PERM_DEATH_CLEAR,
    );
    assert_ne!(bag, OBJECT_INVALID);
    let items: Vec<&str> = world
        .backpack(bag)
        .iter()
        .filter_map(|&id| world.get(id).map(|o| o.resref.as_str()))
        .collect();
    assert_eq!(items, vec!["gen_im_arm_bot_lgt_df1"]);
}

/// When a placeable is made from its template, the end of its load shall apply its state at once where its appearance
/// names no model (the state's idle asked of its drawing as it is made), and shall leave the state to its model's
/// readiness where one is named. [CCPlaceable::InitFromTemplate 0x0074BB30; CCPlaceable::FinishLoad 0x007528D0: the
/// ModelName read (hash 0xFD8403D5), `ForScript_SetPlaceableState(state, 1)` where no model is loading]
#[test]
fn a_placeable_made_with_no_model_takes_its_state_at_once() {
    const PLACEABLE_TYPE: i32 = 512;
    const BARE: i32 = 7;
    const MODELLED: i32 = 8;

    struct Kinds;
    impl crate::world::game::Data for Kinds {
        fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
            let appearance = match resref {
                "bare.utp" => BARE,
                "modelled.utp" => MODELLED,
                _ => return None,
            };
            Some(crate::world::game::ObjectTemplate {
                appearance,
                ..Default::default()
            })
        }

        fn placeable_state(&self, _: i32, _: i32) -> Option<[i32; 7]> {
            Some([0; 7])
        }

        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == 93 && column == "ModelName" && row == MODELLED).then(|| "plc_chest".to_owned())
        }
    }

    let mut world = World::default();
    let area = area_with(&mut world);
    let mut f = crate::scripting::delivery::functions(&mut world);
    f.game.tables = &Kinds;
    let [bare, modelled] = ["bare.utp", "modelled.utp"].map(|template| {
        crate::world::objects::create::create_object(
            &mut f.game,
            PLACEABLE_TYPE,
            template,
            here(area),
            "",
            true,
            NO_PERM_DEATH_CLEAR,
        )
    });
    let look = |id| world.placeable(id).unwrap().look().map(|(_, look)| look);
    assert_eq!(
        look(bare),
        Some(crate::world::objects::placeable::Look::Idle { state: 0 })
    );
    assert_eq!(look(modelled), None);
}

/// `CreateObject` (`make_object`) registers any template `TeamId` in the area's team map once template fields are
/// loaded, so dynamically spawned reinforcements are found by `GetTeam` / `Area::team`.
#[test]
fn create_object_registers_template_team_id_in_area_teams() {
    const TEAM_ID: i32 = 17;

    struct TeamTemplateData;
    impl crate::world::game::Data for TeamTemplateData {
        fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
            (resref == "guard.utc").then(Default::default)
        }

        fn with_template_fields(
            &self,
            resref: &str,
            read: &mut dyn FnMut(&dyn crate::world::state::record::Source),
        ) -> bool {
            use crate::world::state::record::{Label, Value as Field};
            if resref != "guard.utc" {
                return false;
            }
            let fields = crate::test_support::Fields::of([(Label::Name("TeamId"), Field::Int(TEAM_ID))]);
            read(&fields);
            true
        }
    }

    let mut world = World::default();
    let area = area_with(&mut world);
    let mut f = crate::scripting::delivery::functions(&mut world);
    f.game.tables = &TeamTemplateData;
    let guard = crate::world::objects::create::create_object(
        &mut f.game,
        CREATURE_TYPE,
        "guard.utc",
        here(area),
        "",
        true,
        NO_PERM_DEATH_CLEAR,
    );
    assert_ne!(guard, OBJECT_INVALID);
    assert_eq!(world.team_of(guard), TEAM_ID);
    assert_eq!(
        world
            .area_lists(area)
            .unwrap()
            .team(ObjectType::Creature.type_byte(), TEAM_ID),
        [guard]
    );
}
