use super::*;

#[test]
fn set_material_object_0x004f49b0() {
    for (name, valid, taken) in [
        // MaterialObjectInstance::SetMaterialObject 0x004F49B0: a material object whose IsValid flag is set is
        // taken as given (0x004F49EC jumps to 0x004F4A2D).
        ("a.mao", true, "a.mao"),
        // A material object whose IsValid flag is clear is replaced by the default material object, GetObject
        // 0x004F78E0 of 0x004F6F30's name (0x004F49EE to 0x004F4A15).
        ("a.mao", false, DEFAULT_MATERIAL_OBJECT),
        // The replacement is made once. The default object is bound whether or not it is valid itself (0x004F4A2B
        // jumps to 0x004F4A38 with no second IsValid test).
        (DEFAULT_MATERIAL_OBJECT, false, DEFAULT_MATERIAL_OBJECT),
        (set_material_object("a.mao", false), false, DEFAULT_MATERIAL_OBJECT),
    ] {
        assert_eq!(set_material_object(name, valid), taken, "{name} {valid}");
    }
}

/// MaterialObjectInstance::SetMaterialObject 0x004F49B0 caches the bound object's semantic (+0x74) as the
/// instance's +0xC (0x004F4A46), which Render 0x004F5840 reads (0x004F58CE): the instance draws when that semantic
/// has a technique, and nothing when it has none (0x004F58FD).
#[test]
fn set_material_object_0x004f49b0_instance_draws_by_the_bound_objects_semantic() {
    assert!(instance_draws(true));
    assert!(!instance_draws(false));
}

/// MaterialObjectManager::GetDefaultMaterialName 0x004F6F30: the global it returns (0x00C30918) holds
/// "Default_Miss01.mao", the string 0x00AF2B98 the static init 0x00ACF000 copies in.
#[test]
fn get_default_material_name_0x004f6f30_is_default_miss01() {
    assert_eq!(DEFAULT_MATERIAL_OBJECT, "Default_Miss01.mao");
}

/// MaterialObjectManager::GetDefaultMaterialName 0x004F6F30: one name for every caller. SetMaterialObject
/// 0x004F49B0 replaces any invalid object by it. When GetObject 0x004F78E0 asks again for it, `Load` 0x004F72D0
/// looks for the name as it is, since it already ends in ".mao" (with ".xml" first).
#[test]
fn get_default_material_name_0x004f6f30_is_one_name_for_every_caller() {
    for name in ["a.mao", "b", "Default_Miss01.mao"] {
        assert_eq!(set_material_object(name, false), DEFAULT_MATERIAL_OBJECT);
    }
    assert_eq!(
        resource(DEFAULT_MATERIAL_OBJECT, &[DEFAULT_MATERIAL_OBJECT]).as_deref(),
        Some(DEFAULT_MATERIAL_OBJECT)
    );
}

/// Fixture: a manager holding objects (their names) by name, whose `Load` reads a name the install has a resource
/// of (by `material_object_resource`) and that parses, recording each name it loads.
#[derive(Default)]
struct Manager {
    held: std::collections::HashMap<String, String>,
    resources: Vec<&'static str>,
    unparsed: Vec<&'static str>,
    loads: Vec<String>,
}

impl MaterialObjectManager for Manager {
    type Object = String;

    fn find(&self, name: &str) -> Option<String> {
        self.held.get(name).cloned()
    }

    fn load(&mut self, name: &str) -> Option<String> {
        self.loads.push(name.to_owned());
        let resource = material_object_resource(name, |n| self.resources.contains(&n))?;
        (!self.unparsed.iter().any(|u| *u == resource)).then_some(resource)
    }

    fn register(&mut self, name: &str, object: String) {
        self.held.insert(name.to_owned(), object);
    }
}

fn default_resource() -> String {
    format!("{DEFAULT_MATERIAL_OBJECT}.xml")
}

/// GetObject 0x004F78E0: an object held under the name (Find 0x004F7230) is given as it is, with no Load
/// (0x004F7930 jumps to 0x004F79B7).
#[test]
fn get_object_0x004f78e0_gives_a_held_object_without_loading() {
    let mut manager = Manager::default();
    manager.held.insert("a.mao".into(), "held".into());
    manager.resources = vec!["a.mao"];
    assert_eq!(get_object(&mut manager, "a.mao").as_deref(), Some("held"));
    assert!(manager.loads.is_empty());
}

/// GetObject 0x004F78E0: a name not held is loaded (0x004F793E), "X.mao.xml" before "X.mao" (Load 0x004F72D0), and
/// the object registered (Register 0x004F7830 at 0x004F7967), so asking again does not load again.
#[test]
fn get_object_0x004f78e0_loads_and_registers_a_name_not_held() {
    let mut manager = Manager {
        resources: vec!["a.mao", "a.mao.xml"],
        ..Default::default()
    };
    assert_eq!(get_object(&mut manager, "a").as_deref(), Some("a.mao.xml"));
    assert_eq!(get_object(&mut manager, "a").as_deref(), Some("a.mao.xml"));
    assert_eq!(manager.loads, ["a"]);
    assert_eq!(manager.held.get("a").map(String::as_str), Some("a.mao.xml"));
}

/// GetObject 0x004F78E0: a name the install has no resource of is answered with the default material object,
/// GetObject of 0x004F6F30's name (0x004F7970 to 0x004F79A1), which is registered under the default's name only.
#[test]
fn get_object_0x004f78e0_takes_the_default_for_a_missing_resource() {
    let mut manager = Manager {
        resources: vec!["Default_Miss01.mao.xml"],
        ..Default::default()
    };
    assert_eq!(get_object(&mut manager, "a.mao"), Some(default_resource()));
    assert_eq!(manager.loads, ["a.mao", DEFAULT_MATERIAL_OBJECT]);
    assert!(!manager.held.contains_key("a.mao"));
    assert_eq!(manager.held.get(DEFAULT_MATERIAL_OBJECT), Some(&default_resource()));
}

/// GetObject 0x004F78E0: a resource that is there but does not parse gives no object from Load too (0x004F7960),
/// and is answered with the default material object the same way.
#[test]
fn get_object_0x004f78e0_takes_the_default_for_a_resource_that_does_not_parse() {
    let mut manager = Manager {
        resources: vec!["a.mao", "Default_Miss01.mao"],
        unparsed: vec!["a.mao"],
        ..Default::default()
    };
    assert_eq!(
        get_object(&mut manager, "a.mao").as_deref(),
        Some(DEFAULT_MATERIAL_OBJECT)
    );
}

/// GetObject 0x004F78E0: when the name that gave no object is the default's, compared case-insensitively
/// (EqualsNoCase 0x004C0A50 at 0x004F797C), it is not asked again and there is no object (0x004F79B5).
#[test]
fn get_object_0x004f78e0_gives_none_when_the_default_does_not_load() {
    let mut manager = Manager::default();
    assert_eq!(get_object(&mut manager, "default_miss01.MAO"), None);
    assert_eq!(manager.loads, ["default_miss01.MAO"]);
    let mut manager = Manager::default();
    assert_eq!(get_object(&mut manager, "a.mao"), None);
    assert_eq!(manager.loads, ["a.mao", DEFAULT_MATERIAL_OBJECT]);
}

/// GetObject 0x004F78E0: a default held already is given for a name that does not load, with no Load of the
/// default (its own GetObject finds it, 0x004F7930).
#[test]
fn get_object_0x004f78e0_finds_a_held_default_for_a_name_that_does_not_load() {
    let mut manager = Manager::default();
    manager.held.insert(DEFAULT_MATERIAL_OBJECT.into(), "default".into());
    assert_eq!(get_object(&mut manager, "a.mao").as_deref(), Some("default"));
    assert_eq!(manager.loads, ["a.mao"]);
}

#[test]
fn render_0x004f5840() {
    for (applied, opacity, draws) in [
        // MaterialObjectInstance::Render 0x004F5840: an instance whose fade override is applied (+0xD1) at an
        // opacity of exactly 0 draws none of its passes (0x004F58DD to 0x004F58EA). -0 is equal to the FLDZ too.
        (true, Some(SKIPPED_OPACITY), false),
        (true, Some(-0.0), false),
        // A faded instance at any other opacity is drawn (0x004F58EF), a NaN included (the unordered FCOMP takes
        // the JP at 0x004F58E6), as is one just above 0.
        (true, Some(0.5), true),
        (true, Some(1.0), true),
        (true, Some(f32::MIN_POSITIVE), true),
        (true, Some(-0.25), true),
        (true, Some(f32::NAN), true),
        // With the override not applied (+0xD1 clear, 0x004F58D1) the opacity is not looked at, 0 included. An
        // applied one with no opacity parameter (+0xDC null, 0x004F58DB) is drawn too.
        (false, Some(SKIPPED_OPACITY), true),
        (false, None, true),
        (false, Some(0.5), true),
        (true, None, true),
    ] {
        assert_eq!(render(applied, opacity), draws, "{applied} {opacity:?}");
    }
}

/// MaterialObjectInstance::Render 0x004F5840: an instance whose semantic is null draws nothing (0x004F58FD),
/// whatever its fade says: the semantic and the fade must both allow the draw.
#[test]
fn render_0x004f5840_draws_nothing_with_no_semantic() {
    for (semantic, applied, opacity) in [(false, false, None), (false, true, Some(0.5))] {
        assert!(!(instance_draws(semantic) && render(applied, opacity)));
    }
    assert!(instance_draws(true) && render(true, Some(0.5)));
}

/// `material_object_resource` over an install holding `existing`.
fn resource(name: &str, existing: &[&str]) -> Option<String> {
    material_object_resource(name, |n| existing.contains(&n))
}

#[test]
fn load_0x004f72d0() {
    let both: &[&str] = &["fvi_wall.mao.xml", "fvi_wall.mao"];
    let rows: &[(&str, &[&str], Option<&str>)] = &[
        // MaterialObjectManager::Load 0x004F72D0: a name of fewer than 4 characters is always given ".mao" (JBE at
        // 0x004F735C): "ab" is "ab.mao", and "mao" (3 characters, not ".mao") is "mao.mao". The empty name is
        // ".mao".
        ("ab", &["ab.mao"], Some("ab.mao")),
        ("mao", &["mao.mao.xml"], Some("mao.mao.xml")),
        ("", &[".mao"], Some(".mao")),
        // A name ending in ".mao" in any case (EqualsNoCase at 0x004F7388) is kept as written, its case too. Any
        // other is given ".mao" (0x004F7391), one that ends in "mao" without the dot included. A name of exactly
        // ".mao" (4 characters) is kept.
        ("FVI_WALL.MAO", &["FVI_WALL.MAO"], Some("FVI_WALL.MAO")),
        ("a.Mao", &["a.Mao"], Some("a.Mao")),
        ("wallmao", &["wallmao.mao"], Some("wallmao.mao")),
        ("a.mat", &["a.mat.mao"], Some("a.mat.mao")),
        (".mao", &[".mao"], Some(".mao")),
        // Load reads "X.mao.xml" before "X.mao" (0x004F7470, 0x004F7485): where both exist the .xml one is read,
        // and the plain one only where the .xml one is not found.
        ("fvi_wall", both, Some("fvi_wall.mao.xml")),
        ("fvi_wall.mao", both, Some("fvi_wall.mao.xml")),
        ("fvi_wall", &["fvi_wall.mao"], Some("fvi_wall.mao")),
        ("fvi_wall", &["fvi_wall.mao.xml"], Some("fvi_wall.mao.xml")),
        // Neither resource found (0x004F74FF): nothing is read, the object is null and `GetObject` takes the
        // default.
        ("fvi_wall", &[], None),
    ];
    for &(name, existing, found) in rows {
        assert_eq!(resource(name, existing).as_deref(), found, "{name:?}");
    }
}
