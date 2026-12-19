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
