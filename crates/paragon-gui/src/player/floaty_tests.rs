use super::*;
use ruffle_render::backend::null::NullRenderer;

fn load_real_hud(name: &str) -> Option<Gui> {
    let mut gui = super::tests::installed_movie(name)?;
    gui.preload_hud();
    assert!(
        gui.is_ready(),
        "{name} should finish its local imports on the opening frame"
    );
    gui.start_scene_from_game();
    gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
    Some(gui)
}

/// The installed quickbar registers its slots during StartSceneFromGame. Reading batches only before the
/// call delivers no slots on the first draw after a conversation, leaving the movie's sample text visible.
#[test]
fn real_quickbar_receives_its_slots_once_before_the_first_draw() {
    let Some(mut gui) = load_real_hud("quickbar") else {
        return;
    };
    let mut saw_slots = false;
    let delivered = gui.pump_tokens(
        0.0,
        || (),
        |_, path| {
            saw_slots |= path.contains(".QuickSlots.");
            Default::default()
        },
    );
    assert!(
        delivered > 0 && saw_slots,
        "slot observers missing on the opening frame"
    );
    gui.tick(16.7);
    gui.process_observer_batches();
    assert_eq!(gui.pump_tokens(0.0167, || (), |_, _| Default::default()), 0);
}

fn deliver_create_stats(gui: &mut Gui, id: u32) {
    gui.set_variable(
        "FloatyLayer.BatchCreateIDs",
        ExternalValue::List(vec![ExternalValue::Number(f64::from(id))]),
    );
    gui.set_variable(
        "FloatyLayer.BatchCreateSymbolIDs",
        ExternalValue::List(vec![ExternalValue::Number(0.0)]),
    );
    gui.invoke("FloatyLayer", "ProcessBatchUpdates", &[]);
}

fn deliver_show_and_update_stats(gui: &mut Gui, id: u32, name: &str) {
    gui.set_variable(
        "FloatyLayer.BatchShowIDs",
        ExternalValue::List(vec![ExternalValue::Number(f64::from(id))]),
    );
    gui.set_variable(
        "FloatyLayer.BatchUpdateIDs",
        ExternalValue::List(vec![ExternalValue::Number(f64::from(id))]),
    );
    gui.set_variable(
        "FloatyLayer.BatchUpdatePositionsScalesAlphas",
        ExternalValue::List(vec![
            ExternalValue::Number(500.0),
            ExternalValue::Number(300.0),
            ExternalValue::Number(10.0),
            ExternalValue::Number(1.0),
            ExternalValue::Number(1.0),
        ]),
    );
    gui.set_variable(
        "FloatyLayer.BatchUpdateOffsets",
        ExternalValue::List(vec![ExternalValue::Number(0.0)]),
    );
    gui.set_variable(
        "FloatyLayer.BatchUpdateStatsIDs",
        ExternalValue::List(vec![ExternalValue::Number(f64::from(id))]),
    );
    gui.set_variable(
        "FloatyLayer.BatchUpdateStatsFlags",
        ExternalValue::List(vec![ExternalValue::Number(35.0)]),
    );
    gui.set_variable(
        "FloatyLayer.BatchUpdateStatsNames",
        ExternalValue::List(vec![ExternalValue::String(name.to_owned())]),
    );
    gui.set_variable(
        "FloatyLayer.BatchUpdateStatsCurrentHealths",
        ExternalValue::List(vec![ExternalValue::Number(80.0)]),
    );
    gui.set_variable(
        "FloatyLayer.BatchUpdateStatsTotalHealths",
        ExternalValue::List(vec![ExternalValue::Number(100.0)]),
    );
    gui.set_variable(
        "FloatyLayer.BatchUpdateStatsRanks",
        ExternalValue::List(vec![ExternalValue::Number(3.0)]),
    );
    gui.invoke("FloatyLayer", "ProcessBatchUpdates", &[]);
}

fn assert_stats_visible(gui: &mut Gui, id: u32, expected_name: &str, context: &str) {
    let prefix = format!("FloatyLayer.m_mapFloaties.{id}");
    assert_eq!(
        gui.get_variable(&format!("{prefix}._visible")),
        ExternalValue::Bool(true),
        "{context}: floaty root should be visible"
    );
    assert_eq!(
        gui.get_variable(&format!("{prefix}.Name_mc._visible")),
        ExternalValue::Bool(true),
        "{context}: Name_mc should be visible"
    );
    assert_eq!(
        gui.get_variable(&format!("{prefix}.HealthBar_mc._visible")),
        ExternalValue::Bool(true),
        "{context}: HealthBar_mc should be visible"
    );
    assert_eq!(
        gui.get_variable(&format!("{prefix}.Name_mc.TextField.text")),
        ExternalValue::String(expected_name.to_owned()),
        "{context}: Name_mc.TextField.text should match"
    );
}

fn check_stats_visible_across_frames(frame_ms: f64, label: &str) {
    let Some(mut gui) = load_real_hud("floatylayer") else {
        return;
    };
    let fps = gui.with_player(|p| p.frame_rate());
    gui.tick(1000.0 / fps);

    // Case 1: Frame N create drains FloatyStats child init immediately (before any subsequent tick).
    deliver_create_stats(&mut gui, 1);
    assert_eq!(
        gui.get_variable("FloatyLayer.m_mapFloaties.1.Name_mc._visible"),
        ExternalValue::Bool(false),
        "{label}: Name_mc_init should run immediately during ProcessBatchUpdates"
    );
    assert_eq!(
        gui.get_variable("FloatyLayer.m_mapFloaties.1.HealthBar_mc._visible"),
        ExternalValue::Bool(false),
        "{label}: HealthBar_mc_init should run immediately during ProcessBatchUpdates"
    );

    // Case 2: Immediate follow-up UpdateStats before any tick (e.g. back-to-back invokes) must not be
    // clobbered by deferred Name_mc_init/HealthBar_mc_init on the next tick.
    deliver_create_stats(&mut gui, 2);
    deliver_show_and_update_stats(&mut gui, 2, "Demon");
    assert_stats_visible(&mut gui, 2, "Demon", &format!("{label} immediate post-update"));

    // Frame N+1: advance one frame at the target refresh rate, then show + update id = 1.
    gui.tick(frame_ms);
    deliver_show_and_update_stats(&mut gui, 1, "Demon");

    // Verify both floaties stay visible with their name text across subsequent frames (crossing 33.3 ms).
    for step in 1..=6 {
        assert_stats_visible(&mut gui, 1, "Demon", &format!("{label} id=1 frame N+{step}"));
        assert_stats_visible(&mut gui, 2, "Demon", &format!("{label} id=2 frame N+{step}"));
        gui.tick(frame_ms);
    }
}

/// Regression test for Root Cause 2 against the real `floatylayer.gfx` (when `PARAGON_GAME` is set):
/// `call_bridge` must drain Ruffle's `action_queue` after `call_internal_interface` so `attachMovie`
/// init/onLoad actions (like `Name_mc_init` / `HealthBar_mc_init` hiding sub-clips) execute immediately
/// rather than remaining queued and clobbering a subsequent `UpdateFloatyStats` call.
#[test]
fn real_floatylayer_stats_survive_high_refresh_rates() {
    check_stats_visible_across_frames(8.3, "120Hz");
    check_stats_visible_across_frames(4.1, "240Hz");
    check_stats_visible_across_frames(16.7, "60Hz");
}

/// Builds a synthetic 30 FPS SWF with an exported sprite `"Widget"` whose child clip `Child_mc` runs a
/// frame-1 init script setting `_visible = false` (mirroring `FloatyStats`'s `Name_mc_init` / `HealthBar_mc_init`).
/// `_root.spawnWidget()` attaches `"Widget"` as `_root.w`.
fn attach_movie_child_init_swf() -> Vec<u8> {
    use ruffle_core::swf::avm1::types::{Action, DefineFunction, Value as AvmValue};
    use ruffle_core::swf::{
        ExportedAsset, Fixed8, Header, PlaceObject, PlaceObjectAction, Rectangle, Sprite, SwfStr, Tag, Twips, write_swf,
    };

    fn compile(f: impl FnOnce(&mut ruffle_core::swf::avm1::write::Writer<&mut Vec<u8>>)) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut writer = ruffle_core::swf::avm1::write::Writer::new(&mut out);
            f(&mut writer);
        }
        out.push(0); // End action
        out
    }

    // Child sprite (id = 1): frame 1 DoAction sets `this._visible = false; this.initRan = true;`.
    let child_init = compile(|w| {
        w.write_push(&[AvmValue::Str(SwfStr::from_utf8_str("this"))]).unwrap();
        w.write_action(&Action::GetVariable).unwrap();
        w.write_push(&[AvmValue::Str(SwfStr::from_utf8_str("_visible")), AvmValue::Bool(false)])
            .unwrap();
        w.write_action(&Action::SetMember).unwrap();
        w.write_push(&[AvmValue::Str(SwfStr::from_utf8_str("this"))]).unwrap();
        w.write_action(&Action::GetVariable).unwrap();
        w.write_push(&[AvmValue::Str(SwfStr::from_utf8_str("initRan")), AvmValue::Bool(true)])
            .unwrap();
        w.write_action(&Action::SetMember).unwrap();
    });

    // Root frame 1 DoAction: defines `_root.spawnWidget = function() { _root.attachMovie("Widget", "w", 1); };`.
    let spawn_body = compile(|w| {
        w.write_push(&[
            AvmValue::Int(1),
            AvmValue::Str(SwfStr::from_utf8_str("w")),
            AvmValue::Str(SwfStr::from_utf8_str("Widget")),
            AvmValue::Int(3),
            AvmValue::Str(SwfStr::from_utf8_str("_root")),
        ])
        .unwrap();
        w.write_action(&Action::GetVariable).unwrap();
        w.write_push(&[AvmValue::Str(SwfStr::from_utf8_str("attachMovie"))])
            .unwrap();
        w.write_action(&Action::CallMethod).unwrap();
        w.write_action(&Action::Pop).unwrap();
    });
    let root_init = compile(|w| {
        w.write_action(&Action::DefineFunction(DefineFunction {
            name: SwfStr::from_utf8_str("spawnWidget"),
            params: vec![],
            actions: &spawn_body,
        }))
        .unwrap();
    });

    let child_sprite = Sprite {
        id: 1,
        num_frames: 1,
        tags: vec![Tag::DoAction(child_init.as_slice()), Tag::ShowFrame],
    };
    let widget_sprite = Sprite {
        id: 2,
        num_frames: 1,
        tags: vec![
            Tag::PlaceObject(Box::new(PlaceObject {
                version: 2,
                action: PlaceObjectAction::Place(1),
                depth: 1,
                matrix: None,
                color_transform: None,
                ratio: None,
                name: Some(SwfStr::from_utf8_str("Child_mc")),
                clip_depth: None,
                class_name: None,
                filters: None,
                background_color: None,
                blend_mode: None,
                clip_actions: None,
                has_image: false,
                is_bitmap_cached: None,
                is_visible: None,
                amf_data: None,
            })),
            Tag::ShowFrame,
        ],
    };

    let header = Header {
        compression: ruffle_core::swf::Compression::None,
        version: 8,
        stage_size: Rectangle {
            x_min: Twips::ZERO,
            x_max: Twips::from_pixels(1024.0),
            y_min: Twips::ZERO,
            y_max: Twips::from_pixels(768.0),
        },
        frame_rate: Fixed8::from_f32(30.0),
        num_frames: 1,
    };

    let tags = vec![
        Tag::DefineSprite(child_sprite),
        Tag::DefineSprite(widget_sprite),
        Tag::ExportAssets(vec![ExportedAsset {
            id: 2,
            name: SwfStr::from_utf8_str("Widget"),
        }]),
        Tag::DoAction(root_init.as_slice()),
        Tag::ShowFrame,
    ];

    let mut swf = Vec::new();
    write_swf(&header, &tags, &mut swf).expect("write synthetic SWF");
    swf
}

/// Self-contained regression test (no game install required): invoking an ActionScript method that calls
/// `attachMovie` must drain Ruffle's `action_queue` before `invoke` returns so child clip frame-1 init
/// actions run immediately and cannot later overwrite subsequent host updates.
#[test]
fn invoke_drains_action_queue_for_attached_child_clips() {
    let view = (1024, 768);
    let renderer = NullRenderer::new(ViewportDimensions {
        width: view.0,
        height: view.1,
        scale_factor: view_scale(view),
    });
    let mut gui = Gui::new(
        Box::new(renderer),
        &attach_movie_child_init_swf(),
        "test.swf",
        view,
        Box::new(|_| None),
        None,
        &[],
    )
    .expect("build synthetic player");
    gui.tick(0.0);
    assert!(gui.is_ready());

    // Invoke `spawnWidget` which calls `_root.attachMovie("Widget", "w", 1)`.
    gui.invoke("_root", "spawnWidget", &[]);

    // Child clip's frame-1 init action MUST have already run during `invoke`.
    assert_eq!(
        gui.get_variable("_root.w.Child_mc.initRan"),
        ExternalValue::Bool(true),
        "child init action must drain before invoke returns"
    );
    assert_eq!(
        gui.get_variable("_root.w.Child_mc._visible"),
        ExternalValue::Bool(false),
        "child init action must have hidden Child_mc immediately"
    );

    // A subsequent host update showing Child_mc must survive across ticks.
    gui.set_variable("_root.w.Child_mc._visible", ExternalValue::Bool(true));
    for _ in 0..5 {
        gui.tick(8.3);
        assert_eq!(
            gui.get_variable("_root.w.Child_mc._visible"),
            ExternalValue::Bool(true),
            "Child_mc must remain visible after ticks"
        );
    }
}

#[test]
fn army_counter_rebinds_after_recreating_the_buttons() {
    use paragon_core::gui::panels::army::{self, ArmySlot, ArmyView};
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Clone, Default)]
    struct Army(Rc<RefCell<ArmyView>>);
    impl Army {
        fn read(&self, path: &str) -> Option<String> {
            army::get(Some(&self.0.borrow()), path).flatten()
        }
    }
    impl Host for Army {
        fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply> {
            if name != "GetValue" {
                return None;
            }
            self.read(args).map(|s| ExternalValue::String(s).into())
        }
        fn external(&mut self, name: &str, args: &[ExternalValue]) -> ExternalValue {
            if let ("GetValue" | "GetString", [ExternalValue::String(path)]) = (name, args) {
                return self.read(path).map_or(ExternalValue::Null, ExternalValue::String);
            }
            ExternalValue::Undefined
        }
    }
    let Some(mut gui) = super::tests::installed_movie("armycontrol") else {
        return;
    };
    let view = Army::default();
    gui.set_host(Box::new(view.clone()));
    gui.preload_hud();
    gui.start_scene_from_game();
    gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
    let button = "_root.ArmyGroupShifter_mc.ButtonGroupFader_mc.ArmyButtonGroup_mc.Army0_mc";
    let mut show = |set, health| {
        *view.0.borrow_mut() = ArmyView {
            action_set: set,
            enabled: true,
            new_action_set: set != 0,
            slots: if set == 0 {
                vec![]
            } else {
                vec![ArmySlot {
                    id: 1,
                    state: 1,
                    health,
                    ..Default::default()
                }]
            },
        };
        // Let the frame change, the button initializers and their token batches all run.
        for _ in 0..8 {
            gui.tick(50.0);
            gui.process_observer_batches();
            gui.pump_tokens(
                0.05,
                || (),
                |_, path| paragon_core::gui::tree::observer::Walk {
                    text: view.read(path),
                    ..Default::default()
                },
            );
        }
        gui.get_variable(&format!("{button}.Counter_mc.TextField.text"))
    };
    for (set, count) in [
        (0, -1),
        (1, 37),
        (1, 42),
        (0, -1),
        (1, 42),
        (1, 51),
        (10, 55),
        (1, 56),
        (2, -1),
        (11, -1),
        (1, 77),
        (0, -1),
        (1, 83),
    ] {
        let expected = if count < 0 {
            ExternalValue::Undefined
        } else {
            ExternalValue::String(count.to_string())
        };
        assert_eq!(show(set, count), expected, "action set {set}, count {count}");
    }
}
