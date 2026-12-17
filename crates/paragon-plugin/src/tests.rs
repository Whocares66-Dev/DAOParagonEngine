use crate::prelude::*;
use paragon_core::gui::ApprovalNotice;

#[derive(Resource, Default)]
struct Registered(Vec<String>);

struct TestMod {
    id: &'static str,
    dependencies: Vec<&'static str>,
}

impl TestMod {
    fn new(id: &'static str, dependencies: &[&'static str]) -> Self {
        Self {
            id,
            dependencies: dependencies.to_vec(),
        }
    }
}

impl ParagonMod for TestMod {
    fn metadata(&self) -> ModMetadata {
        ModMetadata {
            id: self.id.to_owned(),
            name: format!("Mod {}", self.id),
            version: "1.0.0".to_owned(),
            author: "Mod author".to_owned(),
            description: "Test mod".to_owned(),
            dependencies: self.dependencies.iter().map(|id| (*id).to_owned()).collect(),
        }
    }

    fn register(&self, app: &mut App) {
        // Dependencies must already be visible to callbacks, not merely planned for later.
        for dependency in &self.dependencies {
            assert!(app.world().resource::<ModRegistry>().get(dependency).is_some());
        }
        app.init_resource::<Registered>();
        app.world_mut().resource_mut::<Registered>().0.push(self.id.to_owned());
    }
}

fn ids(app: &App) -> Vec<&str> {
    app.world()
        .resource::<ModRegistry>()
        .mods()
        .iter()
        .map(|metadata| metadata.id.as_str())
        .collect()
}

#[test]
fn batches_resolve_dependencies_and_break_ties_by_id() {
    let a = TestMod::new("a", &["z", "z"]);
    let b = TestMod::new("b", &["z"]);
    let c = TestMod::new("c", &["a", "b"]);
    let z = TestMod::new("z", &[]);
    for batch in [[&c, &b, &a, &z], [&z, &a, &c, &b]] {
        let mut app = App::new();
        app.register_paragon_mods(&batch.map(|mod_| mod_ as &dyn ParagonMod))
            .unwrap();
        assert_eq!(ids(&app), ["z", "a", "b", "c"]);
        assert_eq!(app.world().resource::<Registered>().0, ["z", "a", "b", "c"]);
        assert_eq!(app.world().resource::<ModRegistry>().get("a"), Some(&a.metadata()));
        app.register_paragon_mod(&TestMod::new("later", &["c"])).unwrap();
        assert_eq!(ids(&app), ["z", "a", "b", "c", "later"]);
    }
}

struct OrdinaryPlugin;
impl Plugin for OrdinaryPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PluginInstalled);
    }
}
#[derive(Resource)]
struct PluginInstalled;

#[test]
fn missing_dependencies_leave_even_an_uninitialized_app_unchanged() {
    let mut app = App::new();
    let result = app.register_paragon_mods(&[&TestMod::new("good", &[]), &TestMod::new("bad", &["absent"])]);
    assert_eq!(
        result.err(),
        Some(ModError::MissingDependency {
            mod_id: "bad".to_owned(),
            dependency: "absent".to_owned(),
        })
    );
    assert!(!app.world().contains_resource::<Registered>());
    assert!(!app.world().contains_resource::<ModRegistry>());
    assert!(!app.is_plugin_added::<ParagonModHostPlugin>());
}

#[test]
fn duplicate_ids_in_a_batch_or_existing_registry_are_rejected() {
    let mut app = App::new();
    let a = TestMod::new("a", &[]);
    assert_eq!(
        app.register_paragon_mods(&[&a, &a]).err(),
        Some(ModError::DuplicateId { id: "a".to_owned() })
    );
    assert!(!app.world().contains_resource::<Registered>());
    app.register_paragon_mod(&a).unwrap();
    assert_eq!(
        app.register_paragon_mods(&[&TestMod::new("new", &[]), &a]).err(),
        Some(ModError::DuplicateId { id: "a".to_owned() })
    );
    assert_eq!(ids(&app), ["a"]);
    assert_eq!(app.world().resource::<Registered>().0, ["a"]);
}

#[test]
fn cycles_and_self_dependencies_are_rejected_before_any_registration() {
    for batch in [
        vec![
            TestMod::new("independent", &[]),
            TestMod::new("b", &["a"]),
            TestMod::new("a", &["b"]),
        ],
        vec![TestMod::new("a", &["a"])],
    ] {
        let mut app = App::new();
        app.add_plugins(ParagonModHostPlugin);
        let refs: Vec<&dyn ParagonMod> = batch.iter().map(|mod_| mod_ as &dyn ParagonMod).collect();
        let error = app.register_paragon_mods(&refs).err().unwrap();
        let expected = if batch.len() == 1 { vec!["a"] } else { vec!["a", "b"] };
        assert_eq!(
            error,
            ModError::DependencyCycle {
                ids: expected.into_iter().map(str::to_owned).collect(),
            }
        );
        assert!(ids(&app).is_empty());
        assert!(!app.world().contains_resource::<Registered>());
    }
}

#[derive(Resource, Default)]
struct Stages(Vec<ModStage>);
#[derive(Resource, Default)]
struct SaveRequested(bool);

#[test]
fn stages_are_chained_and_save_hooks_can_be_gated() {
    let mut app = App::new();
    app.add_plugins(ParagonModHostPlugin)
        .init_resource::<Stages>()
        .init_resource::<SaveRequested>()
        .configure_sets(
            Update,
            (ModStage::OnSaveCapture, ModStage::OnSaveRestore).run_if(|request: Res<SaveRequested>| request.0),
        )
        .add_systems(
            Update,
            (
                (|mut stages: ResMut<Stages>| stages.0.push(ModStage::OnSaveRestore)).in_set(ModStage::OnSaveRestore),
                (|mut stages: ResMut<Stages>| stages.0.push(ModStage::PostWorldTick)).in_set(ModStage::PostWorldTick),
                (|mut stages: ResMut<Stages>| stages.0.push(ModStage::WorldTick)).in_set(ModStage::WorldTick),
                (|mut stages: ResMut<Stages>| stages.0.push(ModStage::OnSaveCapture)).in_set(ModStage::OnSaveCapture),
                (|mut stages: ResMut<Stages>| stages.0.push(ModStage::PreWorldTick)).in_set(ModStage::PreWorldTick),
            ),
        );
    app.update();
    assert_eq!(
        app.world().resource::<Stages>().0,
        [ModStage::PreWorldTick, ModStage::WorldTick, ModStage::PostWorldTick]
    );
    app.world_mut().resource_mut::<SaveRequested>().0 = true;
    for _ in 0..3 {
        app.world_mut().resource_mut::<Stages>().0.clear();
        app.update();
        assert_eq!(
            app.world().resource::<Stages>().0,
            [
                ModStage::PreWorldTick,
                ModStage::WorldTick,
                ModStage::PostWorldTick,
                ModStage::OnSaveCapture,
                ModStage::OnSaveRestore
            ]
        );
    }
}

#[derive(Resource, Default)]
struct Heard(Vec<ApprovalNotice>);

struct RulesMod;
impl ParagonMod for RulesMod {
    fn metadata(&self) -> ModMetadata {
        ModMetadata {
            id: "rules".to_owned(),
            ..Default::default()
        }
    }
    fn register(&self, app: &mut App) {
        app.add_plugins(OrdinaryPlugin).init_resource::<Heard>().add_systems(
            Update,
            (
                change_rules.in_set(ModStage::PreWorldTick),
                change_components.in_set(ModStage::WorldTick),
                hear_rules.in_set(ModStage::PostWorldTick),
            ),
        );
    }
}

fn change_rules(ecs: &mut World) {
    let world = ParagonWorld::from_ecs_mut(ecs);
    let hero = world.hero();
    assert_eq!(world.clock().now, 0.0);
    world.clock_mut().now = 42.0;
    world.tell(ApprovalNotice {
        follower: hero,
        amount: 7,
    });
}

fn change_components(clock: Res<WorldClock>, mut objects: Query<&mut Object>) {
    assert_eq!(clock.now, 42.0);
    let mut hero = objects.iter_mut().find(|object| object.tag == "player").unwrap();
    hero.resref = "modded_hero".to_owned();
}

fn hear_rules(mut messages: MessageReader<ApprovalNotice>, mut heard: ResMut<Heard>) {
    heard.0.extend(messages.read().copied());
}

#[test]
fn mods_share_the_hosts_real_core_resources_components_and_messages() {
    let mut app = App::new();
    let hero = ParagonWorld::install(app.world_mut()).hero();
    app.register_paragon_mod(&RulesMod).unwrap();
    assert!(app.world().contains_resource::<PluginInstalled>());
    app.update();
    let world = ParagonWorld::from_ecs(app.world());
    assert_eq!(world.get(hero).unwrap().resref, "modded_hero");
    assert_eq!(world.clock().now, 42.0);
    assert_eq!(
        app.world().resource::<Heard>().0,
        [ApprovalNotice {
            follower: hero,
            amount: 7
        }]
    );
    let entity = world.entity_of(hero).unwrap();
    assert_eq!(app.world().get::<Object>(entity).unwrap().resref, "modded_hero");
}

#[test]
fn ecs_systems_can_use_direct_access_alongside_the_object_lookup_param() {
    fn update_clock(mut clock: ResMut<WorldClock>, tags: Res<TagIndex>) {
        assert!(tags.is_added());
        clock.now = 42.0;
    }

    fn inspect_hero(
        hero: Res<ActiveHero>,
        lookup: ParagonObjects,
        objects: Res<Objects>,
        parts: Query<(&Place, &CreatureData, &CreatureProperties, &Holdings, &Effects)>,
    ) {
        let id = hero.0;
        let entity = objects.entity(id).unwrap();
        assert_eq!(lookup.entity(id), Some(entity));
        let hero = lookup.get(id).unwrap();
        assert_eq!(hero.tag, "player");
        assert!(parts.get(entity).is_ok());
        assert!(lookup.get(u32::MAX).is_none());
    }

    let mut app = App::new();
    ParagonWorld::install(app.world_mut());
    let clock_access = IntoSystem::into_system(update_clock).initialize(app.world_mut());
    let lookup_access = IntoSystem::into_system(inspect_hero).initialize(app.world_mut());
    assert!(clock_access.is_shared());
    assert!(lookup_access.is_shared());
    assert!(clock_access.is_compatible(&lookup_access));

    app.add_systems(Update, (update_clock, inspect_hero));
    app.update();
    assert_eq!(app.world().resource::<WorldClock>().now, 42.0);
}

#[test]
fn core_installs_independent_resources_for_parallel_sdk_systems() {
    use bevy_ecs::{component::Mutable, schedule::MultiThreadedExecutor, system::SystemAccess};

    fn add_resource_system<R: Resource<Mutability = Mutable>>(app: &mut App) -> SystemAccess {
        fn check_resource<R: Resource<Mutability = Mutable>>(resource: ResMut<R>) {
            assert!(resource.is_added());
        }

        assert!(app.world().contains_resource::<R>(), "{}", std::any::type_name::<R>());
        let access = IntoSystem::into_system(check_resource::<R>).initialize(app.world_mut());
        app.add_systems(Update, check_resource::<R>);
        access
    }

    let mut app = App::new();
    ParagonWorld::install(app.world_mut());
    app.edit_schedule(Update, |schedule| {
        schedule.set_executor(MultiThreadedExecutor::new());
    });
    let accesses = [
        add_resource_system::<ecs::AreaGrids>(&mut app),
        add_resource_system::<ecs::GroupHostility>(&mut app),
        add_resource_system::<ecs::GameModeLoading>(&mut app),
        add_resource_system::<ecs::ModeStates>(&mut app),
        add_resource_system::<ecs::SceneCreatures>(&mut app),
        add_resource_system::<ecs::TagIndex>(&mut app),
        add_resource_system::<ecs::Running>(&mut app),
        add_resource_system::<ActiveModule>(&mut app),
        add_resource_system::<ActiveHero>(&mut app),
        add_resource_system::<ActiveParty>(&mut app),
        add_resource_system::<AreaListIndex>(&mut app),
        add_resource_system::<AreaObjects>(&mut app),
        add_resource_system::<BarkClears>(&mut app),
        add_resource_system::<ClipEvents>(&mut app),
        add_resource_system::<CommandSequence>(&mut app),
        add_resource_system::<CreaturePools>(&mut app),
        add_resource_system::<DialogDeactivated>(&mut app),
        add_resource_system::<EventQueue>(&mut app),
        add_resource_system::<InventoryFlags>(&mut app),
        add_resource_system::<ModulePackages>(&mut app),
        add_resource_system::<OwedUpdates>(&mut app),
        add_resource_system::<PartyProperties>(&mut app),
        add_resource_system::<PendingGameLoad>(&mut app),
        add_resource_system::<PlotDepth>(&mut app),
        add_resource_system::<PropertyDefinitions>(&mut app),
        add_resource_system::<ReleasedWalkers>(&mut app),
        add_resource_system::<ScriptDelivery>(&mut app),
        add_resource_system::<SyncRequests>(&mut app),
        add_resource_system::<VisibleOrder>(&mut app),
        add_resource_system::<WorldNotes>(&mut app),
    ];
    for (index, access) in accesses.iter().enumerate() {
        assert!(access.is_shared());
        assert!(accesses[..index].iter().all(|other| access.is_compatible(other)));
    }

    app.update();
}

#[test]
fn empty_registration_installs_host_and_can_be_followed_by_mods() {
    let mut app = App::new();
    app.register_paragon_mods(&[]).unwrap();
    assert!(ids(&app).is_empty());
    app.register_paragon_mod(&TestMod::new("first", &[])).unwrap();
    assert_eq!(ids(&app), ["first"]);
    assert!(app.is_plugin_added::<ParagonModHostPlugin>());
}

#[test]
fn mod_options_registry_roundtrips_ini_and_dirty_flag() {
    let mut reg = ModOptionsRegistry::default();
    reg.register_section(ModOptionSection {
        mod_id: "turn_based".into(),
        title: "Turn-Based Combat".into(),
        entries: vec![
            ModOptionEntry::toggle("enabled", "Turn-based combat", "Toggle mode.", true),
            ModOptionEntry::choice(
                "speed",
                "Fight speed",
                "Combat playback speed.",
                vec!["0.5x".into(), "1x".into(), "2x".into()],
                1,
            ),
            ModOptionEntry::keybind(
                "end_turn",
                "End turn",
                "Ends active turn.",
                KeyChord::key(KeyCode::Enter),
            ),
        ],
        ..Default::default()
    });
    assert_eq!(reg.get_bool("turn_based", "enabled"), Some(true));
    assert_eq!(reg.get_choice("turn_based", "speed"), Some(1));
    assert_eq!(
        reg.get_keybind("turn_based", "end_turn"),
        Some(KeyChord::key(KeyCode::Enter))
    );

    assert!(reg.set_bool("turn_based", "enabled", false));
    assert!(reg.set_choice("turn_based", "speed", 2));
    assert!(reg.set_keybind(
        "turn_based",
        "end_turn",
        KeyChord {
            key: Some(KeyCode::KeyE),
            ctrl: true,
            alt: false,
            shift: false,
        },
    ));
    assert!(reg.take_dirty());
    assert!(!reg.take_dirty());

    let ini = reg.serialize_ini("turn_based").unwrap();
    // The sidecar uses the displayed choice and key chord, independent of the reader.
    for line in ["[turn_based]", "enabled = false", "speed = 2x", "end_turn = Ctrl+E"] {
        assert!(ini.lines().any(|s| s == line), "missing {line} in {ini}");
    }
    let mut reg2 = ModOptionsRegistry::default();
    reg2.register_section(ModOptionSection {
        mod_id: "turn_based".into(),
        title: "Turn-Based Combat".into(),
        entries: vec![
            ModOptionEntry::toggle("enabled", "Turn-based combat", "", true),
            ModOptionEntry::choice(
                "speed",
                "Fight speed",
                "",
                vec!["0.5x".into(), "1x".into(), "2x".into()],
                0,
            ),
            ModOptionEntry::keybind("end_turn", "End turn", "", KeyChord::NONE),
        ],
        ..Default::default()
    });
    reg2.apply_ini("turn_based", &ini);
    assert_eq!(reg2.get_bool("turn_based", "enabled"), Some(false));
    assert_eq!(reg2.get_choice("turn_based", "speed"), Some(2));
    assert_eq!(
        reg2.get_keybind("turn_based", "end_turn"),
        Some(KeyChord {
            key: Some(KeyCode::KeyE),
            ctrl: true,
            alt: false,
            shift: false,
        })
    );

    let mut bindings = paragon_input::bindings::ActionKeys::default();
    let mut specs = reg2.custom_action_specs();
    assert_eq!(specs.len(), 1);
    let spec = specs.pop().unwrap();
    let expected = paragon_input::word::InputWord::key(0x12).with(paragon_input::word::Modifiers::CTRL);
    assert_eq!(spec.defaults[0], expected);
    bindings.register_custom_action(spec);
    bindings.load_from_config("");
    let saved = bindings.save_to_config("");
    bindings.set_custom_key("end_turn", 0, paragon_input::word::InputWord::NONE);
    bindings.load_from_config(&saved);
    assert_eq!(bindings.get_custom("end_turn", 0), expected);
}

#[test]
fn mod_options_registry_multi_section_ini_isolates_sections_and_tracks_dirty_mods() {
    let mut reg = ModOptionsRegistry::default();
    reg.register_section(ModOptionSection {
        mod_id: "paragon_gameplay".into(),
        title: "Gameplay".into(),
        entries: vec![ModOptionEntry::toggle("Enabled", "Enabled", "Gameplay toggle.", false)],
        ..Default::default()
    });
    reg.register_section(ModOptionSection {
        mod_id: "paragon_debug".into(),
        title: "Debug".into(),
        entries: vec![ModOptionEntry::toggle("Enabled", "Enabled", "Debug toggle.", false)],
        ..Default::default()
    });
    reg.register_section(ModOptionSection {
        mod_id: "turn_based".into(),
        title: "Turn-Based".into(),
        entries: vec![ModOptionEntry::toggle("Enabled", "Enabled", "Mod toggle.", false)],
        ..Default::default()
    });

    assert!(reg.set_bool("paragon_gameplay", "Enabled", true));
    let dirty = reg.take_dirty_mods();
    assert_eq!(dirty.into_iter().collect::<Vec<_>>(), vec!["paragon_gameplay"]);
    assert!(reg.take_dirty_mods().is_empty());

    let ini = reg
        .serialize_ini_sections(&[
            ("paragon_gameplay", "Gameplay"),
            ("paragon_debug", "Debug"),
            ("unregistered_section", "Missing"),
        ])
        .expect("serialized multi-section INI");
    assert_eq!(
        ini,
        "\
[Gameplay]
# Gameplay toggle.
Enabled = true

[Debug]
# Debug toggle.
Enabled = false
"
    );

    let mut reg2 = ModOptionsRegistry::default();
    reg2.register_section(ModOptionSection {
        mod_id: "paragon_gameplay".into(),
        title: "Gameplay".into(),
        entries: vec![ModOptionEntry::toggle("Enabled", "Enabled", "", false)],
        ..Default::default()
    });
    reg2.register_section(ModOptionSection {
        mod_id: "paragon_debug".into(),
        title: "Debug".into(),
        entries: vec![ModOptionEntry::toggle("Enabled", "Enabled", "", true)],
        ..Default::default()
    });
    reg2.register_section(ModOptionSection {
        mod_id: "paragon_ui".into(),
        title: "Interface".into(),
        entries: vec![ModOptionEntry::toggle("Enabled", "Enabled", "", false)],
        ..Default::default()
    });

    let with_bom = format!("\u{feff}{ini}");
    assert!(reg2.apply_ini_section("paragon_gameplay", "gameplay", &with_bom));
    assert!(reg2.apply_ini_section("paragon_debug", "DEBUG", &with_bom));
    assert!(!reg2.apply_ini_section("paragon_ui", "UI", &with_bom));

    // Shared key name "Enabled" stayed strictly isolated per section.
    assert_eq!(reg2.get_bool("paragon_gameplay", "Enabled"), Some(true));
    assert_eq!(reg2.get_bool("paragon_debug", "Enabled"), Some(false));
    assert_eq!(reg2.get_bool("paragon_ui", "Enabled"), Some(false));
    assert!(!reg2.take_dirty());
}

#[test]
fn restore_tab_defaults_respects_out_of_combat_restriction() {
    let mut reg = ModOptionsRegistry::default();
    reg.register_section(ModOptionSection {
        mod_id: "turn_based".into(),
        title: "Turn-based".into(),
        tab: ModOptionsTab::Game,
        entries: vec![
            ModOptionEntry::toggle("TurnBasedCombat", "Turn-based combat", "", true).out_of_combat_only(),
            ModOptionEntry::choice(
                "TurnBasedSpeed",
                "Fight speed",
                "",
                vec!["0.5x".into(), "1x".into(), "2x".into()],
                1,
            ),
            ModOptionEntry::keybind("TurnBasedEndTurn", "End turn", "", KeyChord::key(KeyCode::Enter)),
        ],
        ..Default::default()
    });
    assert!(reg.set_bool("turn_based", "TurnBasedCombat", false));
    assert!(reg.set_choice("turn_based", "TurnBasedSpeed", 2));
    assert!(reg.set_keybind("turn_based", "TurnBasedEndTurn", KeyChord::key(KeyCode::KeyE)));

    // Restoring Game tab defaults during combat resets unlocked options, keeps keybinds, and refuses
    // out_of_combat_only toggles (returning their retained token so the UI snaps the control back).
    let retained = reg.restore_tab_defaults(ModOptionsTab::Game, true);
    assert_eq!(retained, vec![("TurnBasedCombat".to_owned(), "0".to_owned())]);
    assert_eq!(reg.get_bool("turn_based", "TurnBasedCombat"), Some(false));
    assert_eq!(reg.get_choice("turn_based", "TurnBasedSpeed"), Some(1));
    assert_eq!(
        reg.get_keybind("turn_based", "TurnBasedEndTurn"),
        Some(KeyChord::key(KeyCode::KeyE))
    );

    // Out of combat, restoring defaults also resets out_of_combat_only options.
    let retained_ooc = reg.restore_tab_defaults(ModOptionsTab::Game, false);
    assert!(retained_ooc.is_empty());
    assert_eq!(reg.get_bool("turn_based", "TurnBasedCombat"), Some(true));
}

#[test]
fn mod_cosave_roundtrips_arbitrary_json_values() {
    let mut cosave = ModCoSave::default();
    let nested = serde_json::json!({
        "overrides": {
            "alistair": "manual",
            "morrigan": "tactics\\raw\nline2\"quoted\""
        },
        "counts": [1, -2, 3.5, true, false, null],
        "nested": { "active": true, "note": "line1\nline2" }
    });
    cosave.write_value("turn_based", nested.clone());
    cosave.write_value("other_mod", serde_json::json!("plain\nstring\\with\\escapes"));
    cosave.write_value("flag_mod", serde_json::json!(null));

    let encoded = cosave.encode();
    // The .cosave.json sidecar is keyed directly by mod ID, including explicit nulls.
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&encoded).unwrap(),
        serde_json::json!({
            "turn_based": nested,
            "other_mod": "plain\nstring\\with\\escapes",
            "flag_mod": null,
        })
    );

    let restored = ModCoSave::decode(&encoded).unwrap();
    assert_eq!(restored.read_value("turn_based"), Some(&nested));
    assert_eq!(
        restored.read_value("other_mod"),
        Some(&serde_json::json!("plain\nstring\\with\\escapes"))
    );
    assert_eq!(restored.read_value("flag_mod"), Some(&serde_json::Value::Null));
}

#[test]
fn mod_cosave_typed_write_read_and_remove() {
    #[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    struct CustomSave {
        round: u32,
        notes: Vec<String>,
        active: bool,
        tag: Option<String>,
    }

    let payload = CustomSave {
        round: 7,
        notes: vec!["first\nline".into(), "second\\line".into()],
        active: true,
        tag: Some("alistair".into()),
    };

    let mut cosave = ModCoSave::default();
    cosave.write("custom_mod", &payload).unwrap();
    cosave.write("ephemeral", &42_i32).unwrap();
    assert_eq!(cosave.remove("ephemeral"), Some(serde_json::json!(42)));
    assert_eq!(cosave.read_value("ephemeral"), None);

    let restored = ModCoSave::decode(&cosave.encode()).unwrap();
    assert_eq!(restored.read::<CustomSave>("custom_mod"), Some(payload));
    assert_eq!(restored.read::<Vec<u32>>("custom_mod"), None);
    assert_eq!(restored.read::<CustomSave>("missing_mod"), None);
}

#[test]
fn mod_cosave_decode_rejects_non_object_and_invalid_json() {
    for invalid in [
        "",
        "{broken",
        "[]",
        "[1, 2, 3]",
        "\"hello\"",
        "42",
        "true",
        "null",
        "paragon_cosave 1\nend\n",
    ] {
        assert_eq!(ModCoSave::decode(invalid), None, "expected rejection for {invalid:?}");
    }
    assert_eq!(ModCoSave::decode("{}"), Some(ModCoSave::default()));
}

#[test]
fn mod_host_plugin_installs_all_sdk_resources() {
    let mut app = App::new();
    app.add_plugins(ParagonModHostPlugin);
    let world = app.world();
    assert!(world.contains_resource::<ModPauseGate>());
    assert!(world.contains_resource::<ModSpeedOverride>());
    assert!(world.contains_resource::<ModHudOverrides>());
    assert!(world.contains_resource::<ModSaveLifecycle>());
    assert!(world.contains_resource::<ModActions>());
    assert!(world.contains_resource::<ModUiState>());
    assert!(world.contains_resource::<ModCameraDirector>());
    assert!(world.contains_resource::<ModWorldDraw>());
    assert!(world.contains_resource::<ModOptionsRegistry>());
    assert!(world.contains_resource::<ModCoSave>());
    assert!(world.contains_resource::<ModTables>());
}

#[test]
fn mod_options_registry_backup_revert_commit_and_per_mod_dirty() {
    let mut reg = ModOptionsRegistry::default();
    reg.register_section(ModOptionSection {
        mod_id: "mod_a".into(),
        title: "Mod A".into(),
        tab: ModOptionsTab::Paragon,
        entries: vec![ModOptionEntry::toggle("OptA", "Option A", "", false)],
        ..Default::default()
    });
    reg.register_section(ModOptionSection {
        mod_id: "mod_b".into(),
        title: "Mod B".into(),
        tab: ModOptionsTab::Paragon,
        entries: vec![ModOptionEntry::toggle("OptB", "Option B", "", true)],
        ..Default::default()
    });

    // Opening the Options menu starts a transactional session; UI edits don't dirty disk writes.
    reg.backup();
    assert!(reg.in_menu_session());
    assert_eq!(
        reg.handle_client_option_message("OptA", "1", false).as_deref(),
        Some("1")
    );
    assert_eq!(reg.get_bool("mod_a", "OptA"), Some(true));
    assert!(!reg.is_dirty());
    assert!(reg.take_dirty_mods().is_empty());

    // Cancel reverts live values and leaves dirty_mods empty.
    let v_before_revert = reg.version();
    assert_eq!(reg.revert(), 1);
    assert!(!reg.in_menu_session());
    assert_eq!(reg.get_bool("mod_a", "OptA"), Some(false));
    assert!(reg.version() > v_before_revert);
    assert!(!reg.is_dirty());

    // OK commits only the modified mod, and the subsequent close->revert is a no-op.
    reg.backup();
    assert_eq!(
        reg.handle_client_option_message("OptA", "1", false).as_deref(),
        Some("1")
    );
    assert_eq!(reg.commit(), 1);
    assert_eq!(
        reg.take_dirty_mods(),
        std::collections::BTreeSet::from(["mod_a".to_owned()])
    );
    assert_eq!(reg.revert(), 0);
    assert_eq!(reg.get_bool("mod_a", "OptA"), Some(true));
    assert_eq!(reg.get_bool("mod_b", "OptB"), Some(true));

    // Programmatic writes outside a menu session dirty only that mod immediately.
    assert!(reg.set_bool("mod_b", "OptB", false));
    assert_eq!(
        reg.take_dirty_mods(),
        std::collections::BTreeSet::from(["mod_b".to_owned()])
    );
}

#[test]
fn mod_scaleform_revision_and_targeted_patches_avoid_cloning() {
    let sf = crate::gui::ModScaleform::default();
    // The host compares revisions to decide when to fetch a fresh snapshot.
    let initial = sf.movies_revision();
    sf.register_movie(crate::gui::ModMovieSpec {
        name: "hud_ext".into(),
        swf: vec![1, 2, 3],
        scale_mode: crate::gui::ScaleformScaleMode::NoScale,
        visible: true,
        is_hud: true,
        hide_in_screenshots: false,
    });
    let registered = sf.movies_revision();
    assert!(registered > initial);
    let original = sf.movies_snapshot();
    assert!(!sf.reload_movie_swf("unknown", vec![7]));
    assert_eq!(sf.movies_revision(), registered);
    assert!(sf.reload_movie_swf("hud_ext", vec![4, 5, 6]));
    assert!(sf.movies_revision() > registered);
    assert_eq!(original[0].swf, [1, 2, 3]);
    let refreshed = sf.movies_snapshot();
    assert_eq!(refreshed.len(), 1);
    assert_eq!(refreshed[0].name, "hud_ext");
    assert_eq!(refreshed[0].swf, [4, 5, 6]);

    sf.add_movie_patch_for(
        "only_options",
        "optionsmenu",
        0,
        std::sync::Arc::new(|_, mut b| {
            b.push(9);
            b
        }),
    );
    assert!(sf.has_patches_for("optionsmenu"));
    assert!(sf.has_patches_for("OptionsMenu"));
    assert!(!sf.has_patches_for("hud"));

    let base = std::sync::Arc::new(vec![10, 20]);
    let same = sf.apply_movie_patches_shared("hud", &base);
    assert!(std::sync::Arc::ptr_eq(&base, &same));
    let patched = sf.apply_movie_patches_shared("optionsmenu", &base);
    assert_eq!(&*patched, &[10, 20, 9]);
}

#[test]
fn key_chords_round_trip_direct_input_rows_and_aliases() {
    use paragon_input::word::InputWord;
    for (first, row) in [
        (0x01, "Escape 1 2 3 4 5 6 7 8 9 0"),
        (0x0E, "Backspace Tab Q W E R T Y U I O P"),
        (0x1C, "Enter"),
        (0x1E, "A S D F G H J K L"),
        (0x2C, "Z X C V B N M"),
        (0x39, "Space"),
        (0x3B, "F1 F2 F3 F4 F5 F6 F7 F8 F9 F10"),
        (0x57, "F11 F12"),
    ] {
        for (dik, name) in (first..).zip(row.split_whitespace()) {
            let chord = KeyChord::parse(name);
            assert_eq!(chord.to_input_word(), InputWord::key(dik), "{name}");
            assert_eq!(chord.display(), name);
        }
    }
    assert_eq!(KeyChord::parse("a+EsC"), KeyChord::key(KeyCode::Escape));
    assert_eq!(
        KeyChord::parse("shift+control+alt+Return").display(),
        "Ctrl+Alt+Shift+Enter"
    );
    assert_eq!(KeyChord::parse("A+unknown"), KeyChord::NONE);
    assert_eq!(KeyChord::NONE.display(), "None");
    assert_eq!(KeyChord::NONE.to_input_word(), InputWord::NONE);
    let unsupported = KeyChord::key(KeyCode::F13);
    assert_eq!(unsupported.display(), "Other");
    assert_eq!(unsupported.to_input_word(), InputWord::NONE);
}

#[test]
fn fscommand_replacement_and_reentrant_registration_use_one_snapshot() {
    use std::sync::Arc;
    let sf = crate::gui::ModScaleform::default();
    sf.add_fscommand_handler("last", 0, Arc::new(|_, _, _| panic!("replaced")));
    let registry = sf.clone();
    sf.add_fscommand_handler(
        "first",
        0,
        Arc::new(move |_, _, _| {
            registry.add_fscommand_handler("first", 0, Arc::new(|_, _, _| panic!("already handled")));
            None
        }),
    );
    sf.add_fscommand_handler("last", 0, Arc::new(|_, _, _| Some(None)));
    assert_eq!(
        sf.fscommand_handler_descriptors(),
        [("first".into(), 0), ("last".into(), 0)]
    );
    assert_eq!(sf.handle_fscommand("hud", "test", ""), Some(None));
    assert_eq!(
        sf.fscommand_handler_descriptors(),
        [("last".into(), 0), ("first".into(), 0)]
    );
    assert_eq!(sf.handle_fscommand("hud", "test", ""), Some(None));
}
