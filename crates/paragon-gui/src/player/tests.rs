use super::*;

/// ResizeView (0x005111B0) leaves a full-size viewport unscaled. Below 1024 by
/// 768 the limiting side is the width through 4:3, then the height. These are
/// the drawing factors Ruffle needs after rounding the scale and its reciprocal.
#[test]
fn resize_view_0x005111b0_scales_the_viewport_to_fit_the_stage() {
    for (view, expected) in [
        ((1024, 768), 1.0),
        ((1920, 1080), 1.0),
        ((1280, 1024), 1.0),
        ((800, 600), 0.78125),
        ((640, 600), 0.625),
        ((1000, 900), f32::from_bits(0x3F79_FFFF)),
        ((800, 900), 0.78125),
        ((1280, 720), f32::from_bits(0x3F6F_FFFF)),
        ((1024, 700), f32::from_bits(0x3F69_5556)),
        ((900, 600), 0.78125),
        // Pillarboxed movie rectangles.
        ((1066, 600), 0.78125),
        ((1365, 768), 1.0),
    ] {
        assert_eq!(view_scale(view), f64::from(expected), "{view:?}");
    }
}

/// Exercise the installed movies' own MapNoteIcon.Update. MovieUtils.CreateMovie advances its unique ID before
/// calling attachMovie, even on a failure. The original spends one ID per update on each blank icon.
#[test]
fn map_note_images_attach_only_for_named_symbols() {
    use crate::patch::{self, Op, Value as Arg};
    use ruffle_render::backend::null::NullRenderer;

    let Ok(game) = std::env::var("PARAGON_GAME") else {
        return;
    };
    let index = Arc::new(paragon_assets::Index::build(std::path::Path::new(&game), None, None).unwrap());
    // CachedGameData.MapNotes = [{MapNote: "Door", Icon: ""}]. Use an AS2 literal as SWF 8 converts a blank string
    // in an object passed through ExternalInterface to "null".
    let fixture = patch::join(&[
        patch::push(&[Arg::text("CachedGameData")]),
        patch::do_op(Op::GetVariable),
        patch::push(&[
            Arg::text("MapNotes"),
            Arg::text("MapNote"),
            Arg::text("Door"),
            Arg::text("Icon"),
            Arg::text(""),
            Arg::Integer(2),
        ]),
        vec![0x43], // InitObject
        patch::push(&[Arg::Integer(1)]),
        patch::do_op(Op::InitArray),
        patch::do_op(Op::SetMember),
    ]);
    for file in ["minimap.gfx", "map.gfx"] {
        let (original, _) = crate::gfx::to_swf(&index.read(file).unwrap(), &mut |_| None).unwrap();
        let patched = patch::skip_empty_map_note_image(&original).expect("MapNoteIcon.Update assignment");
        for (swf, expected_attempts) in [(&original, 2.0), (&patched, 0.0)] {
            let swf = patch::append_do_action(swf, &fixture).unwrap();
            let view = (1024, 768);
            let renderer = NullRenderer::new(ViewportDimensions {
                width: view.0,
                height: view.1,
                scale_factor: view_scale(view),
            });
            // Both movies wait for gfxfontlib.swf before running their first frame.
            let files = index.clone();
            let load = Box::new(move |url: &str| {
                let name = url.rsplit('/').next()?.replace(".swf", ".gfx");
                crate::gfx::to_swf(&files.read(&name).ok()?, &mut |_| None)
                    .ok()
                    .map(|(swf, _)| Arc::from(swf))
            });
            let mut gui = Gui::new(Box::new(renderer), &swf, file, view, load, None, &[]).unwrap();
            for _ in 0..20 {
                gui.tick(16.7);
                if gui.is_ready() {
                    break;
                }
            }
            assert!(gui.is_ready(), "{file} did not finish preloading");
            assert_eq!(
                gui.get_variable("CachedGameData.MapNotes.0.Icon"),
                Value::String(String::new())
            );
            gui.invoke(
                "_root",
                "attachMovie",
                &["MapNoteIcon".into(), "note".into(), Value::Number(4000.0)],
            );
            let next_id = |gui: &mut Gui| match gui.get_variable("MovieUtils.cm_nNextUniqueID") {
                Value::Number(n) => n,
                value => panic!("{file} missing movie counter: {value:?}"),
            };
            let update = |gui: &mut Gui| gui.invoke("_root.note", "Update", &[Value::Null, Value::Number(0.0)]);
            let start = next_id(&mut gui);
            update(&mut gui);
            update(&mut gui);
            assert_eq!(next_id(&mut gui) - start, expected_attempts, "{file}");
            assert_eq!(gui.get_variable("_root.note.m_sTooltip"), "Door".into());
            assert_eq!(
                gui.take_traces()
                    .iter()
                    .filter(|t| *t == "Error creating movie from symbol ")
                    .count(),
                expected_attempts as usize
            );
            gui.set_variable("CachedGameData.MapNotes.0.Icon", "missing_symbol".into());
            update(&mut gui);
            assert!(
                gui.take_traces()
                    .iter()
                    .any(|t| t == "Error creating movie from symbol missing_symbol")
            );
            gui.set_variable("CachedGameData.MapNotes.0.Icon", "ico_mm_mapPin".into());
            update(&mut gui);
            assert!(gui.resolves("_root.note.m_mcMapNoteImage"), "{file}");
            let next = next_id(&mut gui);
            update(&mut gui);
            assert_eq!(next_id(&mut gui), next, "kept the image in {file}");
        }
    }
}

pub(super) fn installed_movie(name: &str) -> Option<Gui> {
    use crate::gfx;
    use ruffle_render::backend::null::NullRenderer;

    let game_dir = std::env::var("PARAGON_GAME").ok()?;
    let index = std::sync::Arc::new(
        paragon_assets::Index::build(std::path::Path::new(&game_dir), None, None).expect("open install"),
    );
    let mut atlases = paragon_assets::atlas::Atlases::new(index.clone());
    let raw = index.read(&format!("{name}.gfx")).expect("read screen");
    let (swf, _) = gfx::to_swf(&raw, &mut |n| atlases.image(n)).expect("convert screen");
    let own = gfx::stage_size(&swf).unwrap_or((1024, 768));
    let view = (1280, 720);
    let files = Box::new(move |url: &str| {
        let file = url.rsplit('/').next().unwrap_or("");
        let bytes = index.read(&file.replace(".swf", ".gfx")).ok()?;
        gfx::to_swf(&bytes, &mut |_| None).ok().map(|(s, _)| Arc::from(s))
    });
    let init = [
        ("_root.Filename".to_owned(), Init::Str(name.to_owned())),
        ("_root.OriginalStageWidth".to_owned(), Init::Int(own.0 as i32)),
        ("_root.OriginalStageHeight".to_owned(), Init::Int(own.1 as i32)),
    ];
    let renderer = NullRenderer::new(ViewportDimensions {
        width: view.0,
        height: view.1,
        scale_factor: view_scale(view),
    });
    let gui = Gui::new(
        Box::new(renderer),
        &swf,
        &format!("{name}.swf"),
        view,
        files,
        None,
        &init,
    )
    .expect("build screen player");
    Some(gui)
}

/// BookBack.StartScene registers GUIBookback.ShowBlack to hide the initially visible
/// BlackBack clip on ordinary book pages. The world map uses it during travel.
#[test]
fn book_back_uses_show_black_before_the_first_draw() {
    use paragon_core::gui::{full_screen::Screen, tree::Tree};

    let Some(mut gui) = installed_movie("bookback") else {
        return;
    };
    let mut tree = Tree {
        front_end: 2,
        ..Tree::default()
    };
    tree.full_screens.show_only(Screen::Inventory);
    gui.tick(16.7);
    assert!(gui.is_ready());
    gui.start_scene_from_game();
    gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
    for black in [false, true, false] {
        tree.bookback.show_black = black;
        gui.pump_tokens(0.0167, || &tree, |t, path| t.walk(path));
        // The movie has two Background_mc clips. Depth 1 (AS2 -16383) is the black one.
        assert_eq!(
            gui.invoke("_root.Background_mc", "getDepth", &[]),
            Value::Number(-16383.0)
        );
        assert_eq!(gui.get_variable("_root.Background_mc._visible"), Value::Bool(black));
        gui.tick(16.7);
        gui.process_observer_batches();
    }
}

/// Improvement over the exe (A75). Returning to RaceGender must keep the unscaled box hidden
/// throughout its fade while the screen-sized background remains in the movie.
#[test]
fn chargen_keeps_the_fixed_size_fade_hidden_on_every_race_gender_entry() {
    let Some(mut gui) = load_screen("chargen") else { return };
    for _ in 0..2 {
        gui.invoke("_root", "gotoAndStop", &[Value::String("RaceGender".into())]);
        let Value::Number(start) = gui.get_variable("_root._currentframe") else {
            panic!("missing page")
        };
        assert_eq!(gui.get_variable("_root.Black_mc._alpha"), Value::Number(100.0));
        for offset in 0..10 {
            gui.invoke("_root", "gotoAndStop", &[Value::Number(start + f64::from(offset))]);
            assert_eq!(
                gui.get_variable("_root.Black_mc._visible"),
                Value::Bool(false),
                "fade frame {offset}"
            );
        }
        assert_eq!(gui.get_variable("_root.Black_mc._alpha"), Value::Number(0.0));
        gui.invoke("_root", "gotoAndStop", &[Value::Number(start - 1.0)]);
        assert!(!gui.resolves("_root.Black_mc"));
    }
}

fn load_screen(name: &str) -> Option<Gui> {
    let mut gui = installed_movie(name)?;
    for _ in 0..20 {
        gui.tick(16.7);
        if gui.is_ready() {
            break;
        }
    }
    assert!(gui.is_ready(), "{name} should become ready after preload ticks");
    gui.start_scene_from_game();
    gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
    Some(gui)
}

/// The save dialog gives its field focus. Edit the proposed name through the same keys
/// as the player, without touching the host clipboard or accepting the dialog.
#[test]
fn popup_name_selection_and_clipboard() {
    use crate::keys::{CTRL, KeyEvent, SHIFT};
    use ruffle_core::events::KeyCode;

    let Some(mut gui) = load_screen("popuplayer") else {
        return;
    };
    gui.invoke(
        "PopupLayer",
        "ShowDialogBox",
        &[
            "DiagPop2_m".into(),
            "Save".into(),
            Value::Bool(true),
            "Castle".into(),
            Value::Bool(false),
            "".into(),
            "".into(),
            "".into(),
            "".into(),
            Value::Number(0.0),
            Value::Number(0.0),
            "Save".into(),
            "SaveGame".into(),
            "Cancel".into(),
            "Cancel".into(),
        ],
    );
    gui.tick(16.7);
    let name = |gui: &mut Gui| gui.get_variable("PopupLayer.ms_mcPopup.TextInput_mc.TextField.text");
    let press = |gui: &mut Gui, key: KeyCode, modifiers| {
        for down in [true, false] {
            gui.key(KeyEvent {
                code: key.value(),
                modifiers,
                down,
            });
        }
    };
    assert_eq!(name(&mut gui), "Castle".into());
    for c in "ABC".chars() {
        gui.text_input(c);
    }
    press(&mut gui, KeyCode::LEFT, SHIFT);
    press(&mut gui, KeyCode::C, CTRL);
    press(&mut gui, KeyCode::HOME, 0);
    press(&mut gui, KeyCode::V, CTRL);
    assert_eq!(name(&mut gui), "CABC".into());
    press(&mut gui, KeyCode::END, SHIFT);
    press(&mut gui, KeyCode::X, CTRL);
    assert_eq!(name(&mut gui), "C".into());
    press(&mut gui, KeyCode::A, CTRL);
    press(&mut gui, KeyCode::INSERT, SHIFT);
    assert_eq!(name(&mut gui), "ABC".into());
}

#[test]
fn item_upgrade_binds_the_description_before_the_first_item_update() {
    let Some(mut gui) = load_screen("itemupgrade") else {
        return;
    };
    let panel = "_root.ScrollingDescription_mc.Scrollable_mc";
    assert!(gui.resolves(panel));
    assert_eq!(
        gui.get_variable("ItemUpgrade.mcDescription._target"),
        gui.get_variable(&format!("{panel}._target"))
    );
    gui.invoke("ItemUpgrade", "UpdateDescriptionText", &[]);
    assert_eq!(
        gui.get_variable(&format!("{panel}.TextField.text")),
        ExternalValue::String(String::new())
    );
}

#[test]
fn chanters_initial_layout_reads_the_placed_clips() {
    let Some(mut gui) = load_screen("chanters") else { return };
    for path in ["Chanters.nPrintyOrigY", "Chanters.nQuestNameOrigHeight"] {
        assert!(
            matches!(gui.get_variable(path), ExternalValue::Number(v) if v.is_finite()),
            "{path}"
        );
    }
}

#[test]
fn character_record_binds_the_page_button() {
    let Some(mut gui) = load_screen("characterrecord") else {
        return;
    };
    assert!(gui.resolves("CharacterRecord.mcPageFlipButton"));
}

/// On letterboxed aspect ratios (`m_nLetterboxHeight >= 40`, e.g. 16:10), `conversation.gfx`
/// `InitBackground` hides `ResponseBackground_mc` during `StartSceneFromGame` while `m_nNumResponses == 0`,
/// which makes `ButtonContainer_mc._height == 0` under `GFxSprite::GetBounds` (0x0096A660).
/// `StartSceneFromGame` alone (matching `OpenMovie` 0x00514B10 -> 0x00518D2D) keeps `ButtonContainer_mc`
/// aligned at the bottom of the stage so responses appear on-screen, whereas an extra post-start
/// `MovieUtils.UpdateAllLayouts()` would push `m_nResponseListOriginalY` 175 px below the viewport.
#[test]
fn conversation_letterbox_keeps_response_list_on_screen_after_start_scene() {
    use crate::player::Host;
    use paragon_core::gui::{GameMode, tree::Tree, views::ConversationView};
    use ruffle_render::backend::null::NullRenderer;

    struct PcHost(std::sync::Arc<std::sync::Mutex<Tree>>);
    impl Host for PcHost {
        fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply> {
            match name {
                "GetValue" => {
                    if args == "Scaleform.Platform" {
                        return Some(ExternalValue::String("PC".to_owned()).into());
                    }
                    let t = self.0.lock().unwrap();
                    Some(t.get(args).map_or(ExternalValue::Null, ExternalValue::String).into())
                }
                "GetNumMembers" => {
                    let count = self.0.lock().unwrap().member_count(args)?;
                    Some(ExternalValue::Number(count as f64).into())
                }
                _ => None,
            }
        }
        fn external(&mut self, name: &str, args: &[Value]) -> Value {
            let Some(Value::String(path)) = args.first() else {
                return Value::Undefined;
            };
            match name {
                "GetValue" | "GetString" => {
                    if path == "Scaleform.Platform" {
                        return Value::String("PC".to_owned());
                    }
                    let t = self.0.lock().unwrap();
                    t.get(path).map_or(Value::Null, Value::String)
                }
                "GetNumMembers" => {
                    let count = self.0.lock().unwrap().member_count(path).unwrap_or(0);
                    Value::Number(count as f64)
                }
                _ => Value::Undefined,
            }
        }
    }

    let Ok(game_dir) = std::env::var("PARAGON_GAME") else {
        return;
    };
    let index = std::sync::Arc::new(
        paragon_assets::Index::build(std::path::Path::new(&game_dir), None, None).expect("open install"),
    );
    let mut atlases = paragon_assets::atlas::Atlases::new(index.clone());
    let raw = index.read("conversation.gfx").expect("read conversation");
    let (swf, _) = crate::gfx::to_swf(&raw, &mut |n| atlases.image(n)).expect("convert");
    let own = crate::gfx::stage_size(&swf).unwrap_or((1024, 768));

    let view = (2844u32, 1814u32);
    let scale_factor = crate::scale::auto_ui_scale(view, 1.15);
    let tree = std::sync::Arc::new(std::sync::Mutex::new(Tree {
        front_end: 2,
        game_mode: GameMode::Dialog,
        conversation: Some(ConversationView {
            line: "What do you wish of me?".to_owned(),
            responses: vec![
                ("I have a few questions for you.".to_owned(), 0),
                ("Tell me about the Circle.".to_owned(), 0),
                ("Never mind.".to_owned(), 0),
            ],
            has_voice: true,
            voice_over: true,
            picture: String::new(),
            slideshow: false,
        }),
        ..Tree::default()
    }));
    tree.lock().unwrap().lists.responses_shown();

    let idx = index;
    let files = Box::new(move |url: &str| {
        let file = url.rsplit('/').next().unwrap_or("");
        let bytes = idx.read(&file.replace(".swf", ".gfx")).ok()?;
        crate::gfx::to_swf(&bytes, &mut |_| None)
            .ok()
            .map(|(s, _)| Arc::from(s))
    });
    let init = [
        ("_root.Filename".to_owned(), Init::Str("conversation".to_owned())),
        ("_root.OriginalStageWidth".to_owned(), Init::Int(own.0 as i32)),
        ("_root.OriginalStageHeight".to_owned(), Init::Int(own.1 as i32)),
    ];
    let renderer = NullRenderer::new(ViewportDimensions {
        width: view.0,
        height: view.1,
        scale_factor,
    });
    let mut gui = Gui::new(
        Box::new(renderer),
        &swf,
        "conversation.swf",
        view,
        files,
        Some(Box::new(PcHost(tree.clone()))),
        &init,
    )
    .expect("build conversation");
    gui.resize_with_scale(view, scale_factor);
    for _ in 0..20 {
        gui.tick(16.7);
        if gui.is_ready() {
            break;
        }
    }
    assert!(gui.is_ready());
    gui.start_scene_from_game();

    let Value::Number(stage_h) = gui.get_variable("Stage.height") else {
        panic!("missing Stage.height");
    };
    let stage_bottom = f64::from(own.1) + (stage_h - f64::from(own.1)) / 2.0;
    let Value::Number(post_start_y) = gui.get_variable("_root.ButtonContainer_mc._y") else {
        panic!("missing ButtonContainer_mc._y");
    };
    assert!(
        (post_start_y - stage_bottom).abs() < 1.0,
        "ButtonContainer_mc._y ({post_start_y}) should align to stage bottom ({stage_bottom})"
    );

    for _ in 0..20 {
        gui.pump_tokens(0.0167, || tree.lock().unwrap(), |t, path| t.walk(path));
        gui.tick(16.7);
        gui.process_observer_batches();
    }
    let Value::Number(orig_y) = gui.get_variable("Conversation.m_nResponseListOriginalY") else {
        panic!("missing m_nResponseListOriginalY");
    };
    assert!(
        (orig_y - stage_bottom).abs() < 1.0,
        "m_nResponseListOriginalY ({orig_y}) should stay at stage bottom ({stage_bottom})"
    );
    assert_eq!(gui.get_variable("_root.ButtonContainer_mc._visible"), Value::Bool(true));
}

/// Real `gp_inventory.gfx` places `ItemCategories_mc` on Frame 2 (where `ItemCategoryButton.OnButtonAction` fires
/// while `_root.InventoryContents_mc.Scrollable_mc` does not yet exist) and `InventoryContents_mc` on Frame 11.
/// Without suppressing `_root.GPCatDone`, `GPCatRetry_mc` applies the selected tab's `SetItemListFilter` once
/// `InventoryContents_mc.Scrollable_mc` is on stage.
#[test]
fn gp_inventory_sends_initial_category_filter_after_list_loads() {
    use paragon_core::gui::tree::Tree;
    use ruffle_render::backend::null::NullRenderer;

    struct InvHost {
        tree: std::sync::Arc<std::sync::Mutex<Tree>>,
        sent: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }
    impl Host for InvHost {
        fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply> {
            match name {
                "GetValue" => Some(
                    self.tree
                        .lock()
                        .unwrap()
                        .get(args)
                        .map_or(Value::Null, Value::String)
                        .into(),
                ),
                "GetNumMembers" => Some(Value::Number(self.tree.lock().unwrap().count(args) as f64).into()),
                "SetValue" | "SetValueUnicode" => {
                    self.tree.lock().unwrap().set_value(args);
                    None
                }
                "SendMessage" => {
                    self.sent.lock().unwrap().push(args.to_owned());
                    if let Some(rest) = args.strip_prefix("GUIInventory.SetItemListFilter ")
                        && let Ok(key) = rest.trim().parse::<i32>()
                    {
                        self.tree
                            .lock()
                            .unwrap()
                            .handle_message_inventory_set_item_list_filter_message(key);
                    }
                    None
                }
                "GetTlkString" => Some(Value::String(format!("tlk_{args}")).into()),
                _ => None,
            }
        }
        fn external(&mut self, name: &str, args: &[Value]) -> Value {
            let path = match args.first() {
                Some(Value::String(s)) => s.as_str(),
                _ => "",
            };
            match name {
                "GetValue" | "GetString" | "DAOGP_Get" => {
                    self.tree.lock().unwrap().get(path).map_or(Value::Null, Value::String)
                }
                "GetNumber" => self
                    .tree
                    .lock()
                    .unwrap()
                    .get(path)
                    .and_then(|s| s.parse::<f64>().ok())
                    .map_or(Value::Null, Value::Number),
                _ => Value::Undefined,
            }
        }
    }

    let Ok(game_dir) = std::env::var("PARAGON_GAME") else {
        return;
    };
    let profile = paragon_assets::profile_folder();
    let index = std::sync::Arc::new(
        paragon_assets::Index::build(std::path::Path::new(&game_dir), profile.as_deref(), None).expect("open install"),
    );
    let Ok(raw) = index.read("gp_inventory.gfx") else {
        return;
    };
    let mut atlases = paragon_assets::atlas::Atlases::new(index.clone());
    let (mut swf, _) = crate::gfx::to_swf(&raw, &mut |n| atlases.image(n)).expect("convert gp_inventory");
    if let Some(patched) = crate::patch::disable_stagger_initial_load(&swf) {
        swf = patched;
    }
    swf = crate::patch::fix_gp_inventory_category_icons(&swf).expect("patch gp_inventory category icons");
    let own = crate::gfx::stage_size(&swf).unwrap_or((1280, 720));

    let run = |written_category: Option<&str>, suppress_gp_cat_done: bool| -> (Vec<String>, Value) {
        let mut tree = Tree {
            front_end: 2,
            ..Tree::default()
        };
        tree.controller.console_movies_available = true;
        tree.controller.active = true;
        if let Some(cat) = written_category {
            tree.written.insert("GUIInventory.Category".into(), cat.into());
        }
        let tree = std::sync::Arc::new(std::sync::Mutex::new(tree));
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let idx = index.clone();
        let files = Box::new(move |url: &str| {
            let file = url.rsplit('/').next().unwrap_or("");
            let bytes = idx.read(&file.replace(".swf", ".gfx")).ok()?;
            crate::gfx::to_swf(&bytes, &mut |_| None)
                .ok()
                .map(|(s, _)| Arc::from(s))
        });
        let init = [
            ("_root.Filename".to_owned(), Init::Str("gp_inventory".to_owned())),
            ("_root.OriginalStageWidth".to_owned(), Init::Int(own.0 as i32)),
            ("_root.OriginalStageHeight".to_owned(), Init::Int(own.1 as i32)),
        ];
        let renderer = NullRenderer::new(ViewportDimensions {
            width: 1280,
            height: 720,
            scale_factor: 1.0,
        });
        let mut gui = Gui::new(
            Box::new(renderer),
            &swf,
            "gp_inventory.swf",
            (1280, 720),
            files,
            Some(Box::new(InvHost {
                tree: tree.clone(),
                sent: sent.clone(),
            })),
            &init,
        )
        .expect("build gp_inventory");
        for _ in 0..20 {
            gui.tick(16.7);
            if gui.is_ready() {
                break;
            }
        }
        assert!(gui.is_ready());
        gui.set_variable("ExternalCommands.GPOwns", Value::Undefined);
        if suppress_gp_cat_done {
            gui.set_variable("_root.GPCatDone", Value::Bool(true));
        }
        gui.start_scene_from_game();
        let mut early_positions = None;
        for frame in 0..70 {
            gui.pump_tokens(0.0167, || tree.lock().unwrap(), |t, path| t.walk(path));
            gui.tick(33.4);
            gui.process_observer_batches();
            if frame == 3 {
                early_positions = Some((
                    gui.get_variable("_root.ItemCategories_mc.icon6._x"),
                    gui.get_variable("_root.ItemCategories_mc.icon7._x"),
                    gui.get_variable("_root.ItemCategories_mc.icon8._x"),
                    gui.get_variable("_root.ItemCategories_mc.icon6._visible"),
                    gui.get_variable("_root.ItemCategories_mc.onEnterFrame"),
                ));
            }
        }
        let late_positions = (
            gui.get_variable("_root.ItemCategories_mc.icon7._x"),
            gui.get_variable("_root.ItemCategories_mc.icon8._x"),
            gui.get_variable("_root.ItemCategories_mc.icon7._visible"),
            gui.get_variable("_root.ItemCategories_mc.icon8._visible"),
        );
        if let Some((x6, x7, x8, vis6, oef)) = early_positions {
            assert_eq!(vis6, Value::Bool(false), "icon6 should be hidden");
            assert_eq!(oef, Value::Undefined, "delayed onEnterFrame timer should be removed");
            assert_eq!(
                x7, x6,
                "icon7 (Quest) should start in icon6's slot immediately, not at frame 30"
            );
            assert_eq!(
                x8,
                Value::Number(298.0),
                "icon8 (Trash) should start in icon7's old slot immediately"
            );
            assert_eq!(late_positions.0, x6, "icon7 should stay in icon6's slot past frame 60");
            assert_eq!(
                late_positions.1,
                Value::Number(298.0),
                "icon8 should stay in icon7's old slot past frame 60"
            );
            assert_eq!(late_positions.2, Value::Bool(true));
            assert_eq!(late_positions.3, Value::Bool(true));
        }
        let eq_cat = gui.get_variable("ExternalCommands.GPEqCat");
        let msgs = sent.lock().unwrap().clone();
        (msgs, eq_cat)
    };

    // Suppressing `_root.GPCatDone` reproduces the bug: `SetItemListFilter` is never sent.
    let (bug_msgs, _) = run(None, true);
    assert!(
        !bug_msgs.iter().any(|m| m.starts_with("GUIInventory.SetItemListFilter")),
        "with _root.GPCatDone=true, SetItemListFilter was unexpectedly sent: {bug_msgs:?}"
    );

    // Without `_root.GPCatDone=true`, first open filters Weapons (1).
    let (weapons_msgs, weapons_cat) = run(None, false);
    assert!(
        weapons_msgs.iter().any(|m| m == "GUIInventory.SetItemListFilter 1"),
        "expected SetItemListFilter 1 on first open, got: {weapons_msgs:?}"
    );
    assert_eq!(weapons_cat, Value::Number(1.0));

    // Reopen on Accessories (index 2) filters Accessories (3).
    let (acc_msgs, acc_cat) = run(Some("2"), false);
    assert!(
        acc_msgs.iter().any(|m| m == "GUIInventory.SetItemListFilter 3"),
        "expected SetItemListFilter 3 on Accessories reopen, got: {acc_msgs:?}"
    );
    assert_eq!(acc_cat, Value::Number(3.0));

    // Reopen on Junk (index 6) sends ALL (0) and sets GPEqCat = 9 so AS2 filters junk.
    let (junk_msgs, junk_cat) = run(Some("6"), false);
    assert!(
        junk_msgs.iter().any(|m| m == "GUIInventory.SetItemListFilter 0"),
        "expected SetItemListFilter 0 on Junk reopen, got: {junk_msgs:?}"
    );
    assert_eq!(junk_cat, Value::Number(9.0));
}

/// Real `gp_abilities.gfx`: `dim_book_ability_icons_via_color_transform` replaces `BookAbilityIcon`'s 75%-alpha
/// black `Unavailable_mc` overlay with a 25% RGB `ColorTransform` on `AbilityIconImage_mc`, so unlearned icons stay
/// uniformly dimmed from the very first fade-in frame instead of appearing bright and darkening as the screen appears.
#[test]
fn gp_abilities_dims_inactive_icons_via_color_transform() {
    use ruffle_render::backend::null::NullRenderer;

    let Ok(game_dir) = std::env::var("PARAGON_GAME") else {
        return;
    };
    let profile = paragon_assets::profile_folder();
    let index = std::sync::Arc::new(
        paragon_assets::Index::build(std::path::Path::new(&game_dir), profile.as_deref(), None).expect("open install"),
    );
    let Ok(raw) = index.read("gp_abilities.gfx") else {
        return;
    };
    let (swf, _) = crate::gfx::to_swf(&raw, &mut |_| None).expect("convert gp_abilities");
    let swf = crate::patch::dim_book_ability_icons_via_color_transform(&swf).expect("patch gp_abilities");
    let own = crate::gfx::stage_size(&swf).unwrap_or((1280, 720));

    let idx = index;
    let files = Box::new(move |url: &str| {
        let file = url.rsplit('/').next().unwrap_or("");
        let bytes = idx.read(&file.replace(".swf", ".gfx")).ok()?;
        crate::gfx::to_swf(&bytes, &mut |_| None)
            .ok()
            .map(|(s, _)| Arc::from(s))
    });
    let init = [
        ("_root.Filename".to_owned(), Init::Str("gp_abilities".to_owned())),
        ("_root.OriginalStageWidth".to_owned(), Init::Int(own.0 as i32)),
        ("_root.OriginalStageHeight".to_owned(), Init::Int(own.1 as i32)),
    ];
    let renderer = NullRenderer::new(ViewportDimensions {
        width: 1280,
        height: 720,
        scale_factor: 1.0,
    });
    let mut gui = Gui::new(
        Box::new(renderer),
        &swf,
        "gp_abilities.swf",
        (1280, 720),
        files,
        None,
        &init,
    )
    .expect("build gp_abilities");
    for _ in 0..20 {
        gui.tick(16.7);
        if gui.is_ready() {
            break;
        }
    }
    assert!(gui.is_ready());

    // Attach two real `AbilityIcon` clips (`BookAbilityIcon`) directly on `_root`: one learned, one unlearned.
    gui.invoke(
        "_root",
        "attachMovie",
        &[
            Value::String("AbilityIcon".into()),
            Value::String("ic_have".into()),
            Value::Number(9001.0),
        ],
    );
    gui.invoke(
        "_root",
        "attachMovie",
        &[
            Value::String("AbilityIcon".into()),
            Value::String("ic_locked".into()),
            Value::Number(9002.0),
        ],
    );
    let have_state = gui.get_variable("SharedLibrary.Ability.DISPLAYSTATE_HAVE");
    let locked_state = gui.get_variable("SharedLibrary.Ability.DISPLAYSTATE_UNLOCKABLE");
    gui.set_variable(
        "_root.ic_have.m_oAbility",
        Value::Object(std::collections::BTreeMap::from([
            ("bChargenMode".into(), Value::Bool(false)),
            ("nDisplayState".into(), have_state),
        ])),
    );
    gui.set_variable(
        "_root.ic_locked.m_oAbility",
        Value::Object(std::collections::BTreeMap::from([
            ("bChargenMode".into(), Value::Bool(false)),
            ("nDisplayState".into(), locked_state),
        ])),
    );

    gui.invoke("_root.ic_have", "UpdateState", &[Value::Bool(true)]);
    gui.invoke("_root.ic_locked", "UpdateState", &[Value::Bool(true)]);

    assert_eq!(
        gui.get_variable("_root.ic_have.Unavailable_mc._visible"),
        Value::Bool(false)
    );
    assert_eq!(
        gui.get_variable("_root.ic_locked.Unavailable_mc._visible"),
        Value::Bool(false)
    );

    // Verify ColorTransform on AbilityIconImage_mc directly via `transform.colorTransform.redMultiplier`.
    let check_ra = |gui: &mut Gui, clip: &str| -> Value {
        gui.get_variable(&format!(
            "{clip}.AbilityIconImage_mc.transform.colorTransform.redMultiplier"
        ))
    };
    assert_eq!(check_ra(&mut gui, "_root.ic_have"), Value::Number(1.0));
    assert_eq!(check_ra(&mut gui, "_root.ic_locked"), Value::Number(0.25));

    // Transitioning locked -> learned restores full brightness (1.0).
    let have_state = gui.get_variable("SharedLibrary.Ability.DISPLAYSTATE_HAVE");
    gui.set_variable("_root.ic_locked.m_oAbility.nDisplayState", have_state);
    gui.invoke("_root.ic_locked", "UpdateState", &[Value::Bool(false)]);
    assert_eq!(
        gui.get_variable("_root.ic_locked.Unavailable_mc._visible"),
        Value::Bool(false)
    );
    assert_eq!(check_ra(&mut gui, "_root.ic_locked"), Value::Number(1.0));
}
