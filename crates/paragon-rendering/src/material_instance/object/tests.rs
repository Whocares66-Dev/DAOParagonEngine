use super::*;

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
        (
            "Default_Miss01.mao",
            &["Default_Miss01.mao"],
            Some("Default_Miss01.mao"),
        ),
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
