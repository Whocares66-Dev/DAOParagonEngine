//! An object a script makes (CreateObject): what is made, where, and from what.

use super::*;
use crate::scripting::value::OBJECT_INVALID;

#[derive(Debug)]
struct Kind {
    name: &'static str,
    bits: i32,
    template: &'static str,
    made: Option<ObjectType>,
}

/// When a script asks CreateObject, the object shall immediately make a creature or a placeable of the mask's highest
/// set bit from its template, and nothing otherwise. [`CREATEOBJECT` 0x00669550: `(int)(log(nType) / log(2)) + 1` at
/// 0x006696A3-0x006696C4; `CCArea::CreateObjectFromTemplate` 0x006861F0: 0x0068622C, 0x00686232, 0x0068627C,
/// 0x00686388]
#[test]
fn create_object_makes_a_creature_or_a_placeable_of_the_masks_highest_bit() {
    #[rustfmt::skip]
    let rows = [
        Kind { name: "a creature from its utc", bits: CREATURE_BIT, template: "wolf", made: Some(ObjectType::Creature) },
        Kind { name: "a placeable from its utp", bits: PLACEABLE_BIT, template: "chest", made: Some(ObjectType::Placeable) },
        Kind { name: "creature and placeable bits: a placeable", bits: CREATURE_BIT | PLACEABLE_BIT, template: "chest", made: Some(ObjectType::Placeable) },
        Kind { name: "creature and a lower bit: a creature", bits: CREATURE_BIT | 4, template: "wolf", made: Some(ObjectType::Creature) },
        Kind { name: "a placeable of a name with only a utc", bits: PLACEABLE_BIT, template: "wolf", made: None },
        Kind { name: "a creature whose utc does not load", bits: CREATURE_BIT, template: "nobody", made: None },
        Kind { name: "a placeable whose utp does not load", bits: PLACEABLE_BIT, template: "nobody", made: None },
        Kind { name: "an item", bits: ObjectType::Item.bit(), template: "wolf", made: None },
        Kind { name: "a waypoint", bits: ObjectType::Waypoint.bit(), template: "wolf", made: None },
        Kind { name: "a trigger", bits: ObjectType::Trigger.bit(), template: "wolf", made: None },
        Kind { name: "a type of 0", bits: 0, template: "wolf", made: None },
        Kind { name: "a type of -1", bits: -1, template: "wolf", made: None },
        Kind { name: "the lowest int", bits: i32::MIN, template: "wolf", made: None },
    ];
    for row in rows {
        let (mut w, here) = creating_world();
        let before = object_count(&w);
        let id = create(&mut w, Some(&Templates), Made::of(row.bits, row.template), spot(here));
        match row.made {
            Some(kind) => assert_eq!(made_as(&w, id).0, kind, "{}", row.name),
            None => {
                assert_eq!(id, OBJECT_INVALID, "{}", row.name);
                assert_eq!(object_count(&w), before, "{}: nothing left behind", row.name);
            }
        }
    }
}

/// When CreateObject makes an object, the object shall immediately put it in the controlled creature's area on the
/// ground at the location's x and y, facing its vector as given, active as asked. [`CCArea::CreateObject` 0x00687830 at
/// 0x0068793B; `CreateObjectFromTemplate` 0x006861F0: 0x00686322-0x00686370, `RestoreState` 0x006A8AC0 at 0x00686320;
/// `CREATEOBJECT` 0x00669550: 0x00669714-0x00669734, 0x00669739-0x0066974B]
#[test]
fn a_made_object_stands_on_the_ground_at_the_location_in_the_controlled_creatures_area() {
    let (mut w, here) = creating_world();
    let elsewhere = area(&mut w, "elsewhere");
    let tilted = Vec3::new(0.0, 2.0, 1.0);
    let mut at = spot(elsewhere).with_vector(tilted);
    at.position.z = 100.0;
    for active in [true, false] {
        let made = Made {
            active,
            ..Made::of(PLACEABLE_BIT, "chest")
        };
        let id = create(&mut w, Some(&Templates), made, at);
        assert_eq!(
            area_of(&w, id),
            here,
            "the controlled creature's area, not the location's"
        );
        assert_eq!(position_of(&w, id), Vec3::new(3.0, 4.0, GROUND_Z));
        assert_eq!(orientation_of(&w, id), tilted, "not normalized");
        assert_eq!(activity(&w, id).0, active);
    }
    let c = create(&mut w, Some(&Templates), Made::of(CREATURE_BIT, "wolf"), spot(here));
    assert!(state_of(&w, c, "ai_level.level").is_some(), "its state restored");
}

/// When CreateObject is given an event script, the object shall immediately take it in place of its template's; an empty
/// one leaves the template's. [`CREATEOBJECT` 0x00669550: 0x0066974D-0x00669754, `SetEventScript`; 0x00651A90]
#[test]
fn create_objects_script_takes_the_templates_place_unless_empty() {
    let (mut w, here) = creating_world();
    let own = create(&mut w, Some(&Templates), Made::of(PLACEABLE_BIT, "lever"), spot(here));
    let made = Made {
        script: "mine",
        ..Made::of(PLACEABLE_BIT, "lever")
    };
    let over = create(&mut w, Some(&Templates), made, spot(here));
    assert_eq!(made_as(&w, own).2, "lever_script");
    assert_eq!(made_as(&w, over).2, "mine");
    let made = Made {
        script: "wolf_script",
        ..Made::of(CREATURE_BIT, "wolf")
    };
    let wolf = create(&mut w, Some(&crate::test_support::EveryTemplate), made, spot(here));
    assert_eq!(
        made_as(&w, wolf).2,
        "wolf_script",
        "a creature made without a template's script"
    );
}

/// When CreateObject makes a creature new, the object shall never keep a non-zero bNoPermDeath on it, a new creature
/// having no pool reference. [`CREATEOBJECT` 0x00669550 at 0x0066977A: +0xB60 null]
#[test]
fn a_new_creature_never_keeps_no_perm_death() {
    let (mut w, here) = creating_world();
    let made = Made {
        no_perm_death: 1,
        ..Made::of(CREATURE_BIT, "wolf")
    };
    let id = create(&mut w, Some(&crate::test_support::EveryTemplate), made, spot(here));
    assert_ne!(id, OBJECT_INVALID);
    assert_eq!(state_of(&w, id, "creature.profile.no_permanent_death"), Some(0));
}

/// If the controlled creature is in no area, then CreateObject shall immediately make nothing and answer OBJECT_INVALID.
/// [`CREATEOBJECT` 0x00669550: `CClientExoApp::GetControlledCreatureArea` 0x005D6B30 null, the jump to 0x0066979B]
#[test]
fn create_object_without_a_controlled_creature_makes_nothing() {
    let mut w = bare_world();
    let here = area(&mut w, "area");
    let before = object_count(&w);
    assert_eq!(
        create(
            &mut w,
            Some(&crate::test_support::EveryTemplate),
            Made::of(CREATURE_BIT, "hurlock"),
            spot(here)
        ),
        OBJECT_INVALID
    );
    assert_eq!(object_count(&w), before);
}

/// When a script makes a creature with CreateObject's command, the object shall immediately push its id, the creature
/// tagged by its template's name at the location given, facing the location's facing. [`CREATEOBJECT` 0x00669550]
#[test]
fn the_create_object_command_pushes_the_creature_made_at_the_location() {
    use crate::scripting::commands::names::CREATE_OBJECT;
    let (mut w, here) = creating_world();
    let hero = w.hero();
    let at = location_command(&mut w, hero, here, Vec3::new(1.0, 2.0, 0.0), 90.0);
    let resource = Value::Resource(Arc::from("gen00fl_dog.utc"));
    let cells = [
        Value::Int(CREATURE_BIT),
        resource,
        at[0].clone(),
        text(""),
        Value::Int(1),
        Value::Int(0),
    ];
    let made = call_made(&mut w, here, CREATE_OBJECT, &cells);
    let [Value::Object(dog)] = made[..] else {
        panic!("{made:?}")
    };
    let (kind, tag, _, _) = made_as(&w, dog);
    assert_eq!((kind, tag.as_str()), (ObjectType::Creature, "gen00fl_dog"));
    assert_eq!(position_of(&w, dog), Vec3::new(1.0, 2.0, 0.0));
    assert!((facing_of(&w, dog) - 90.0).abs() < 1e-3);
}

/// When CreateObject makes an object, the object table, the module's tag index and the area's lists shall hold it
/// immediately, before the call returns: IsObjectValid answers 1, its tag finds it and its area's x list has it.
/// [`CCArea::CreateObjectFromTemplate` 0x006861F0: the object's constructor takes its id, `SetLocation(this)` at its end
/// puts it in the area (`CCArea::AddObject` 0x0068BF90); `CCModule::AddObjectToTagIndex` (0x00600270's second half)]
#[test]
fn a_made_object_is_found_by_id_and_tag_before_the_call_returns() {
    let (mut w, here) = creating_world();
    let made = create(&mut w, Some(&Templates), Made::of(PLACEABLE_BIT, "lever"), spot(here));
    assert!(is_valid(&mut w, made));
    assert_eq!(w.by_tag("the_lever", 0), Some(made));
    let area = area_of(&w, made);
    assert_eq!(by_x(&w, area, &[made]), [made]);
}

/// The creature template whose LocName names [`NAMED_STRREF`].
const NAMED: &str = "named";
/// The LocName's string reference in [`NAMED`]'s template.
const NAMED_STRREF: i32 = 4321;
/// The talk table's text of [`NAMED_STRREF`].
const NAMED_TEXT: &str = "Duncan";

/// A host with the creature template [`NAMED`], whose fields by name hold its LocName, and a talk table of its one
/// string; `wolf` is a template with no LocName.
struct Named;

impl crate::world::game::Data for Named {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
        matches!(resref, "named.utc" | "wolf.utc").then(Default::default)
    }
    fn with_template_fields(
        &self,
        resref: &str,
        read: &mut dyn FnMut(&dyn crate::world::state::record::Source),
    ) -> bool {
        use crate::world::state::record::{Label, Value as Field};
        let name = crate::world::state::object::TlkString {
            strref: Some(NAMED_STRREF),
            text: None,
        };
        let fields = match resref {
            "named.utc" => crate::test_support::Fields::of([(Label::Name("LocName"), Field::Tlk(name))]),
            "wolf.utc" => crate::test_support::Fields::default(),
            _ => return false,
        };
        read(&fields);
        true
    }
    fn string(&self, id: i32) -> Option<String> {
        (id == NAMED_STRREF).then(|| NAMED_TEXT.to_owned())
    }
}

/// When CreateObject makes a creature that no script has named, GetName shall immediately answer the talk table's text of
/// its template's LocName and GetNameStrRef that LocName's strref; a template with no LocName gives the empty name and -1,
/// not the tag. [`CCObject::ReadFields` 0x0069AAD0: `ForScript_SetLocName` 0x00699F80 with the LocName read, the default
/// the name as it stands, called by `CCCreature::ReadFields` 0x006C06F0 at 0x006C0745; `GETNAME` 0x0066BBA0 (`GetText`
/// 0x004D1EB0), `GETNAMESTRREF` 0x00669370]
#[test]
fn a_made_creature_is_named_by_its_templates_loc_name() {
    use crate::scripting::commands::names::{GET_NAME, GET_NAME_STRREF};
    let rows = [(NAMED, NAMED_TEXT, NAMED_STRREF), ("wolf", "", -1)];
    for (template, name, strref) in rows {
        let (mut w, here) = creating_world();
        let made = create(&mut w, Some(&Named), Made::of(CREATURE_BIT, template), spot(here));
        let hero = w.hero();
        let ask = |w: &mut World, command| {
            crate::world::objects::placeable::contract_support::call_with(
                w,
                Some(&Named),
                hero,
                command,
                &[Value::Object(made)],
            )
        };
        assert_eq!(ask(&mut w, GET_NAME), [text(name)], "{template}");
        assert_eq!(ask(&mut w, GET_NAME_STRREF), [Value::Int(strref)], "{template}");
    }
}

/// When a creature made from its template speaks a line, the conversation's history shall record its template's LocName
/// strref as the speaker's name. [`GameModeDialog::ShowLine` 0x0068E250: the speaker's name attribute's strref to
/// `AddConversationLine` 0x006F25E0; the attribute from `CCObject::ReadFields` 0x0069AAD0]
#[test]
fn a_made_creature_speaks_in_the_history_under_its_templates_name() {
    let (mut w, here) = creating_world();
    let made = create(&mut w, Some(&Named), Made::of(CREATURE_BIT, NAMED), spot(here));
    assert_eq!(
        crate::conversation::walk::speaker_name_strref(&w, made),
        NAMED_STRREF as u32
    );
}
