use super::*;

/// An empty movie whose own frame is `w` by `h` pixels: the header, the frame rectangle (16 bits a field), a
/// ShowFrame per frame and the End.
fn empty_swf(w: u32, h: u32, frames: u16) -> Vec<u8> {
    const BITS: u32 = 16;
    const TWIPS: u32 = 20;
    let mut bits: Vec<bool> = (0..5).rev().map(|i| BITS >> i & 1 == 1).collect();
    for v in [0, w * TWIPS, 0, h * TWIPS] {
        bits.extend((0..BITS).rev().map(|i| v >> i & 1 == 1));
    }
    let mut swf = b"FWS\x08\0\0\0\0".to_vec();
    swf.extend(bits.chunks(8).map(|c| {
        c.iter()
            .enumerate()
            .fold(0u8, |b, (i, &on)| b | u8::from(on) << (7 - i))
    }));
    swf.extend_from_slice(&[0, 30]); // 30 frames a second
    swf.extend_from_slice(&frames.to_le_bytes());
    for _ in 0..frames {
        swf.extend_from_slice(&[0x40, 0x00]); // ShowFrame
    }
    swf.extend_from_slice(&[0, 0]); // End
    let len = swf.len() as u32;
    swf[4..8].copy_from_slice(&len.to_le_bytes());
    swf
}

fn gui(own: (u32, u32), view: (u32, u32)) -> Gui {
    timeline(own, view, 1)
}

fn timeline(own: (u32, u32), view: (u32, u32), frames: u16) -> Gui {
    let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
        width: view.0,
        height: view.1,
        scale_factor: view_scale(view),
    });
    Gui::new(
        Box::new(renderer),
        &empty_swf(own.0, own.1, frames),
        "test",
        view,
        Box::new(|_| None),
        None,
        &[],
    )
    .unwrap()
}

/// Inventory.UpdateCapacity passes occupied / maximum * _totalframes to gotoAndStop.
/// The original player truncates fractional targets, even when the previous frame is higher.
#[test]
fn fractional_movie_frames_follow_scaleform() {
    let mut movie = timeline((80, 60), (80, 60), 100);
    movie.tick(0.0);
    for method in ["gotoAndStop", "gotoAndPlay"] {
        for (occupied, frame) in [(56, 80), (52, 74), (55, 78), (58, 82), (0, 1), (70, 100)] {
            let target = f64::from(occupied) / 70.0 * 100.0;
            movie.invoke("_root", method, &[Value::Number(target)]);
            assert_eq!(
                movie.get_variable("_root._currentframe"),
                Value::Number(f64::from(frame)),
                "{method}({target})"
            );
        }
    }
}

#[test]
fn token_updates_wait_for_the_first_frame_to_register_the_getter() {
    use paragon_core::gui::tree::observer::Walk;

    let mut movie = gui((80, 60), (80, 60));
    movie.shared.observers.borrow_mut().legacy(None, "Party.Name");
    let pump = |movie: &mut Gui| {
        movie.pump_tokens(
            0.0,
            || (),
            |_, _| Walk {
                trail: 1,
                text: Some("Dog".into()),
            },
        )
    };
    assert_eq!(pump(&mut movie), 0);
    movie.tick(0.0);
    assert_eq!(pump(&mut movie), 1);
    assert_eq!(pump(&mut movie), 0);
}

/// HitTest (0x00950870) takes viewport points through the centred view
/// (0x00514940), including ResizeView's scaling below 1024 by 768 (0x005111B0).
#[test]
fn viewport_points_map_to_the_centred_and_scaled_stage() {
    for (view, points) in [
        (
            (1920, 1200),
            [((448.0, 216.0), (0.0, 0.0)), ((1891.0, 905.0), (1443.0, 689.0))],
        ),
        ((800, 600), [((400.0, 300.0), (512.0, 384.0)), ((0.0, 0.0), (0.0, 0.0))]),
    ] {
        let mut g = gui((1024, 768), view);
        for ((x, y), expected) in points {
            assert_eq!(g.viewport_to_stage(x, y), expected, "{view:?} at ({x}, {y})");
        }
    }
}

/// CreateMovieView (0x00514940) sets the background alpha to zero at 0x00514A91.
/// The view is made without running its first frame (0x00514A57).
#[test]
fn create_movie_view_0x00514940_starts_transparent_before_the_first_advance() {
    let mut g = gui((1024, 768), (1280, 1024));
    let alpha = g.with_player(|p| p.background_color().map(|c| c.a));
    assert_eq!(alpha, Some(0));
    assert!(!g.is_ready(), "nothing run as the view is made");
    g.tick(0.0);
    assert!(g.is_ready(), "the first advance runs the first frame");
}

/// `GFxMovieRoot::SetVariable` 0x0095A3B0 sets a variable on a clip that resolves: `_root.Filename`, the engine's
/// record name every movie is given at its start, takes (a clip reads as null through the external interface, and
/// every set on a clip's variable was refused as unresolved); a path under no clip does not.
#[test]
fn set_variable_0x0095a3b0_takes_on_the_root_clip() {
    let mut g = gui((1024, 768), (1280, 1024));
    g.tick(0.0);
    assert!(g.resolves("_root"));
    assert!(g.set_variable("_root.Filename", ExternalValue::String("navbar".into())));
    assert_eq!(g.get_variable("_root.Filename"), ExternalValue::String("navbar".into()));
    assert!(!g.resolves("_root.NoSuchClip"));
    assert!(!g.set_variable("_root.NoSuchClip._visible", ExternalValue::Bool(false)));
}

/// A white rectangle shape `id`, `w` by `h` pixels from the origin.
fn rect_shape(id: u16, w: i32, h: i32) -> ruffle_core::swf::Tag<'static> {
    use ruffle_core::swf::{
        self, Color, FillStyle, Point, PointDelta, Rectangle, Shape, ShapeRecord, ShapeStyles, StyleChangeData, Tag,
        Twips,
    };

    let tw = Twips::from_pixels_i32(w);
    let th = Twips::from_pixels_i32(h);
    Tag::DefineShape(Box::new(Shape {
        version: 1,
        id,
        shape_bounds: Rectangle {
            x_min: Twips::ZERO,
            x_max: tw,
            y_min: Twips::ZERO,
            y_max: th,
        },
        edge_bounds: Rectangle::default(),
        flags: swf::ShapeFlag::empty(),
        styles: ShapeStyles {
            fill_styles: vec![FillStyle::Color(Color::WHITE)],
            line_styles: vec![],
        },
        shape: vec![
            ShapeRecord::StyleChange(Box::new(StyleChangeData {
                move_to: Some(Point::new(Twips::ZERO, Twips::ZERO)),
                fill_style_0: None,
                fill_style_1: Some(1),
                line_style: None,
                new_styles: None,
            })),
            ShapeRecord::StraightEdge {
                delta: PointDelta::new(tw, Twips::ZERO),
            },
            ShapeRecord::StraightEdge {
                delta: PointDelta::new(Twips::ZERO, th),
            },
            ShapeRecord::StraightEdge {
                delta: PointDelta::new(-tw, Twips::ZERO),
            },
            ShapeRecord::StraightEdge {
                delta: PointDelta::new(Twips::ZERO, -th),
            },
        ],
    }))
}

/// Builds a 1024x768 SWF with a timeline `clip_depth` mask covering `(0, 0)..(100, 100)` over a child MovieClip
/// (`map_mc`) whose filled square spans `(0, 0)..(800, 600)` — matching `minimap.gfx`'s circular mask over
/// `MapImage_mc`.
fn timeline_masked_swf() -> Vec<u8> {
    use ruffle_core::swf::{
        self, Compression, Fixed8, Header, PlaceObject, PlaceObjectAction, Rectangle, Sprite, Tag, Twips,
    };

    let map_sprite = Tag::DefineSprite(Sprite {
        id: 3,
        num_frames: 1,
        tags: vec![
            Tag::PlaceObject(Box::new(PlaceObject {
                version: 2,
                action: PlaceObjectAction::Place(2),
                depth: 1,
                matrix: None,
                color_transform: None,
                ratio: None,
                name: None,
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
    });

    let header = Header {
        compression: Compression::None,
        version: 8,
        stage_size: Rectangle {
            x_min: Twips::ZERO,
            x_max: Twips::from_pixels_i32(1024),
            y_min: Twips::ZERO,
            y_max: Twips::from_pixels_i32(768),
        },
        frame_rate: Fixed8::from_f32(30.0),
        num_frames: 1,
    };
    let tags = [
        rect_shape(1, 100, 100),
        rect_shape(2, 800, 600),
        map_sprite,
        Tag::PlaceObject(Box::new(PlaceObject {
            version: 2,
            action: PlaceObjectAction::Place(1),
            depth: 1,
            matrix: None,
            color_transform: None,
            ratio: None,
            name: None,
            clip_depth: Some(3),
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
        Tag::PlaceObject(Box::new(PlaceObject {
            version: 2,
            action: PlaceObjectAction::Place(3),
            depth: 2,
            matrix: None,
            color_transform: None,
            ratio: None,
            name: Some(swf::SwfStr::from_utf8_str("map_mc")),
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
    ];
    let mut out = Vec::new();
    swf::write_swf(&header, &tags, &mut out).unwrap();
    out
}

/// A child MovieClip clipped by a timeline `clip_depth` mask (like `minimap.gfx`'s `MapImage_mc` behind the
/// circular minimap mask) must only hit-test inside the mask, never in the invisible masked-out area over the 3D
/// viewport.
#[test]
fn hit_test_respects_timeline_clip_depth_masks() {
    let view = (1024, 768);
    let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
        width: view.0,
        height: view.1,
        scale_factor: view_scale(view),
    });
    let mut g = Gui::new(
        Box::new(renderer),
        &timeline_masked_swf(),
        "minimap_mask_test",
        view,
        Box::new(|_| None),
        None,
        &[],
    )
    .unwrap();
    g.tick(0.0);
    assert!(g.hit_test(50, 50), "inside the mask should hit");
    assert!(
        !g.hit_test(400, 300),
        "outside the mask must not hit even though map_mc extends to (800, 600)"
    );
}

#[test]
fn scaleform_mouse_cursor_constants_and_cursor_type_updates() {
    let mut g = gui((1024, 768), (1024, 768));
    g.tick(0.0);
    assert_eq!(g.get_variable("Mouse.ARROW"), Value::Number(0.0));
    assert_eq!(g.get_variable("Mouse.HAND"), Value::Number(1.0));
    assert_eq!(g.get_variable("Mouse.IBEAM"), Value::Number(2.0));
    // Calling sync_mouse_cursor on a movie without `Mouse.setCursorType` must be a clean no-op.
    g.shared.mouse_cursor.set(Some(MouseCursor::Hand));
    g.sync_mouse_cursor();
    g.shared.mouse_cursor.set(Some(MouseCursor::Arrow));
    g.sync_mouse_cursor();
    assert!(g.take_traces().is_empty());
}

/// Two clips of one name under the root, as `fademap.gfx`'s pin holds them at the end of its unlock animation: a 100 by
/// 100 `Button_mc` at depth 1 (frame script: `this.mark = "lower"`) and a 50 by 50 `Button_mc` at depth 5 over it
/// (`"upper"`), and `_root.pickMark = function() { return Mouse.getTopMostEntity(25, 25, true).mark; }`.
fn same_named_children_swf() -> Vec<u8> {
    use ruffle_core::swf::avm1::types::{Action, DefineFunction, Value as AvmValue};
    use ruffle_core::swf::{
        Compression, Fixed8, Header, PlaceObject, PlaceObjectAction, Rectangle, Sprite, SwfStr, Tag, Twips, write_swf,
    };

    fn compile(f: impl FnOnce(&mut ruffle_core::swf::avm1::write::Writer<&mut Vec<u8>>)) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut writer = ruffle_core::swf::avm1::write::Writer::new(&mut out);
            f(&mut writer);
        }
        out.push(0); // End
        out
    }
    fn sprite(id: u16, shape: u16, script: &[u8]) -> Tag<'_> {
        Tag::DefineSprite(Sprite {
            id,
            num_frames: 1,
            tags: vec![
                Tag::PlaceObject(Box::new(PlaceObject {
                    version: 2,
                    action: PlaceObjectAction::Place(shape),
                    depth: 1,
                    matrix: None,
                    color_transform: None,
                    ratio: None,
                    name: None,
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
                Tag::DoAction(script),
                Tag::ShowFrame,
            ],
        })
    }
    let str = |s: &'static str| AvmValue::Str(SwfStr::from_utf8_str(s));
    let mark = |m: &'static str| {
        compile(|w| {
            w.write_push(&[str("this")]).unwrap();
            w.write_action(&Action::GetVariable).unwrap();
            w.write_push(&[str("mark"), str(m)]).unwrap();
            w.write_action(&Action::SetMember).unwrap();
        })
    };
    let (lower_mark, upper_mark) = (mark("lower"), mark("upper"));
    let pick_body = compile(|w| {
        w.write_push(&[
            AvmValue::Bool(true),
            AvmValue::Int(25),
            AvmValue::Int(25),
            AvmValue::Int(3),
            str("Mouse"),
        ])
        .unwrap();
        w.write_action(&Action::GetVariable).unwrap();
        w.write_push(&[str("getTopMostEntity")]).unwrap();
        w.write_action(&Action::CallMethod).unwrap();
        w.write_push(&[str("mark")]).unwrap();
        w.write_action(&Action::GetMember).unwrap();
        w.write_action(&Action::Return).unwrap();
    });
    let root_script = compile(|w| {
        w.write_action(&Action::DefineFunction(DefineFunction {
            name: SwfStr::from_utf8_str("pickMark"),
            params: vec![],
            actions: &pick_body,
        }))
        .unwrap();
    });
    let place = |id: u16, depth: u16| {
        Tag::PlaceObject(Box::new(PlaceObject {
            version: 2,
            action: PlaceObjectAction::Place(id),
            depth,
            matrix: None,
            color_transform: None,
            ratio: None,
            name: Some(SwfStr::from_utf8_str("Button_mc")),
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
        }))
    };
    let header = Header {
        compression: Compression::None,
        version: 8,
        stage_size: Rectangle {
            x_min: Twips::ZERO,
            x_max: Twips::from_pixels_i32(1024),
            y_min: Twips::ZERO,
            y_max: Twips::from_pixels_i32(768),
        },
        frame_rate: Fixed8::from_f32(30.0),
        num_frames: 1,
    };
    let tags = [
        rect_shape(1, 100, 100),
        rect_shape(2, 50, 50),
        sprite(10, 1, &lower_mark),
        sprite(11, 2, &upper_mark),
        place(10, 1),
        place(11, 5),
        Tag::DoAction(root_script.as_slice()),
        Tag::ShowFrame,
    ];
    let mut out = Vec::new();
    write_swf(&header, &tags, &mut out).expect("write synthetic SWF");
    out
}

/// Scaleform's `Mouse.getTopMostEntity` walks the display list, so of two children of one name the one at the higher
/// depth is met first: on a newly unlocked Fade map island the pick names the unlocked `Button_mc`'s hit area, as
/// Ruffle's own pick does, not the faded-out locked `Button_mc` under it (qa/mage issue 4). The names the pick renames
/// for a moment are put back: the name still reaches the lower child.
#[test]
fn the_pick_meets_a_child_hidden_by_a_name_it_shares() {
    let view = (1024, 768);
    let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
        width: view.0,
        height: view.1,
        scale_factor: view_scale(view),
    });
    let mut g = Gui::new(
        Box::new(renderer),
        &same_named_children_swf(),
        "same_names_test",
        view,
        Box::new(|_| None),
        None,
        &[],
    )
    .unwrap();
    g.tick(0.0);
    g.tick(33.0);
    assert_eq!(g.get_variable("_root.Button_mc.mark"), Value::String("lower".into()));
    assert_eq!(g.invoke("_root", "pickMark", &[]), Value::String("upper".into()));
    assert_eq!(g.get_variable("_root.Button_mc.mark"), Value::String("lower".into()));
    assert_eq!(
        g.get_variable("_root.Button_mc._name"),
        Value::String("Button_mc".into())
    );
}

/// GuiMovie::Invoke 0x00518850 forwards numArgs to GFxMovieRoot::Invoke 0x00956E80.
/// GASArrayProto::push 0x009B70B0 appends exactly NArgs elements and returns the new length.
#[test]
fn proof_bridge_invoke_passes_one_argument() {
    let mut movie = gui((80, 60), (80, 60));
    movie.tick(0.0);
    movie.set_variable("_root.items", Value::List(vec![]));
    assert_eq!(movie.get_variable("_root.items.length"), Value::Number(0.0));
    let length = movie.invoke("_root.items", "push", &[Value::String("one".into())]);
    assert_eq!(length, Value::Number(1.0));
}

/// GuiMovie::SetFSCommandReturnValue 0x00518830 writes an ordinary movie variable.
/// GFxMovieRoot::GetVariable 0x00954AD0 reads it without clearing it.
#[test]
fn proof_bridge_fscommand_answer_survives_a_second_read() {
    let mut movie = gui((80, 60), (80, 60));
    movie.tick(0.0);
    movie.set_variable("_root.fsc_retval", Value::Number(-1.0));
    *movie.shared.retval.borrow_mut() = Some(Value::Number(3.0));
    assert_eq!(movie.get_variable("_root.fsc_retval"), Value::Number(3.0));
    assert_eq!(movie.get_variable("_root.fsc_retval"), Value::Number(3.0));
}

#[test]
fn unresolved_normal_set_logs_and_pending_set_waits_for_clip_creation() {
    use crate::sticky::SetType;
    let mut movie = gui((80, 60), (80, 60));
    movie.tick(0.0);
    let path = "_root.panel.mark";
    movie.shared.traces.borrow_mut().clear();
    assert!(!movie.set_variable_typed(path, Value::Number(1.0), SetType::Normal));
    assert!(movie.shared.sticky.borrow().is_empty());
    assert!(!movie.set_variable_typed(path, Value::Number(2.0), SetType::Pending));
    assert_eq!(
        movie.shared.traces.borrow().as_slice(),
        [r#"Error: SetVariable failed: can't resolve the path "_root.panel.mark""#]
    );
    movie.invoke(
        "_root",
        "createEmptyMovieClip",
        &[Value::String("panel".into()), Value::Number(5.0)],
    );
    movie.tick(1.0);
    assert_eq!(movie.get_variable(path), Value::Number(2.0));
    assert!(movie.shared.sticky.borrow().is_empty());
}

/// GFxMovieRoot::SetVariable 0x0095A3B0 keeps a permanent set even on success.
/// ResolveStickyVariables 0x00958480 applies it to every new clip at that path.
#[test]
fn proof_bridge_permanent_value_reaches_replacement_between_ticks() {
    let mut movie = gui((80, 60), (80, 60));
    movie.tick(0.0);
    let args = [Value::String("panel".into()), Value::Number(5.0)];
    movie.invoke("_root", "createEmptyMovieClip", &args);
    let path = "_root.panel.mark";
    assert!(movie.set_variable_typed(path, Value::Number(42.0), crate::sticky::SetType::Permanent));
    assert_eq!(movie.get_variable(path), Value::Number(42.0));
    movie.invoke("_root.panel", "removeMovieClip", &[]);
    assert!(!movie.resolves("_root.panel"));
    movie.invoke("_root", "createEmptyMovieClip", &args);
    movie.tick(1.0);
    assert!(movie.resolves("_root.panel"));
    assert_eq!(movie.get_variable(path), Value::Number(42.0));
}

/// GuiExternal::AddTokenObserverWithID 0x0051CEA0 installs the id and delay via
/// GuiMovie::AddTokenObserverWithID 0x0051A4A0 and answers the supplied id.
#[test]
fn proof_bridge_external_add_by_id_registers_a_callback() {
    use ruffle_core::external::ExternalInterfaceProvider;
    let mut movie = gui((80, 60), (80, 60));
    movie.tick(0.0);
    let external = External(movie.shared.clone());
    let args = [
        Value::Number(8.0),
        Value::String("Area.Name".into()),
        Value::Number(1.0),
    ];
    let answer = movie.with_player(|p| {
        p.mutate_with_update_context(|ctx| external.call_method(ctx, "AddTokenObserverWithID", &args))
    });
    let observers = movie.shared.observers.borrow();
    let entry = observers.list.first().map(|o| (o.id, o.token.path(), o.token.delay()));
    assert_eq!((answer, entry), (Value::Number(8.0), Some((8, "Area.Name", 1.0))));
}

/// GFxMovieRoot::OnMovieFocus 0x0094EAB0 calls ResetState 0x009B3C00 on loss of focus.
/// Only a real KeyUp in HandleEvent 0x009503F0 sends a release to listeners.
#[test]
fn proof_bridge_focus_loss_clears_keys_silently() {
    use crate::keys::KeyEvent;
    use crate::patch::{Op, Value as V, append_do_action, do_op, function, join, push};
    // _root.onKeyUp = function() { _root.released = 1; }; Key.addListener(_root);
    let root = join(&[push(&[V::text("_root")]), do_op(Op::GetVariable)]);
    let actions = join(&[
        root.clone(),
        push(&[V::text("onKeyUp")]),
        function(&join(&[
            root.clone(),
            push(&[V::text("released"), V::Integer(1)]),
            do_op(Op::SetMember),
        ])),
        do_op(Op::SetMember),
        root,
        push(&[V::Integer(1), V::text("Key")]),
        do_op(Op::GetVariable),
        push(&[V::text("addListener")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
    ]);
    let swf = append_do_action(&empty_swf(80, 60, 1), &actions).unwrap();
    let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
        width: 80,
        height: 60,
        scale_factor: view_scale((80, 60)),
    });
    let mut movie = Gui::new(
        Box::new(renderer),
        &swf,
        "test",
        (80, 60),
        Box::new(|_| None),
        None,
        &[],
    )
    .unwrap();
    movie.tick(0.0);
    let key = |down| KeyEvent {
        down,
        code: 65,
        modifiers: 0,
    };
    movie.key(key(true));
    movie.key(key(false));
    assert_eq!(movie.get_variable("_root.released"), Value::Number(1.0));
    movie.set_variable("_root.released", Value::Number(0.0));
    movie.key(key(true));
    movie.set_focus(false);
    assert_eq!(movie.get_variable("_root.released"), Value::Number(0.0));
}

/// GuiMovie::DeliverTokens 0x00519B00 drains pending notifications only. A callback's
/// new batch is read by Step 0x0051ADA0 via ProcessAddTokenObserverBatch 0x0051A8B0.
#[test]
fn proof_bridge_callback_observer_batch_waits_for_the_next_step() {
    use crate::patch::{Op, Value as V, append_do_action, do_op, function, join, push};
    use paragon_core::gui::tree::observer::Walk;
    // TokenManager is the root clip. Its callback queues [8, "Area.Name", 0].
    let root = join(&[push(&[V::text("_root")]), do_op(Op::GetVariable)]);
    let actions = join(&[
        push(&[V::text("_global")]),
        do_op(Op::GetVariable),
        push(&[V::text("TokenManager")]),
        root.clone(),
        do_op(Op::SetMember),
        root.clone(),
        push(&[V::text("PerformBatchTokenReplacements")]),
        function(&join(&[
            root.clone(),
            push(&[V::text("called"), V::Integer(1)]),
            do_op(Op::SetMember),
            root,
            push(&[
                V::text("AddTokenObserverBatchData"),
                V::Integer(0),
                V::text("Area.Name"),
                V::Integer(8),
                V::Integer(3),
            ]),
            do_op(Op::InitArray),
            do_op(Op::SetMember),
        ])),
        do_op(Op::SetMember),
    ]);
    let swf = append_do_action(&empty_swf(80, 60, 1), &actions).unwrap();
    let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
        width: 80,
        height: 60,
        scale_factor: view_scale((80, 60)),
    });
    let mut movie = Gui::new(
        Box::new(renderer),
        &swf,
        "test",
        (80, 60),
        Box::new(|_| None),
        None,
        &[],
    )
    .unwrap();
    movie.tick(0.0);
    movie.shared.observers.borrow_mut().add(7, "Party.Name".into(), 0.0);
    movie.pump_tokens(
        0.0,
        || (),
        |_, path| Walk {
            trail: 1,
            text: Some(path.to_owned()),
        },
    );
    assert_eq!(movie.get_variable("_root.called"), Value::Number(1.0));
    let observers = movie.shared.observers.borrow();
    assert_eq!(observers.list.iter().map(|o| o.id).collect::<Vec<_>>(), [7]);
}

/// `Key.isDown` and `Key.isToggled` read the movie root's keyboard state: a key down is down, a loss of focus
/// (`ResetState` 0x009B3C00) lets it go, and a toggle is the event's modifier byte (0x00950428), not a press of its key.
#[test]
fn key_is_down_and_is_toggled_read_the_movie_roots_keyboard_state() {
    use crate::keys::KeyEvent;
    let mut movie = gui((80, 60), (80, 60));
    movie.tick(0.0);
    movie.set_focus(true);
    let ask = |movie: &mut Gui, method: &str, code: u32| movie.invoke("Key", method, &[Value::Number(f64::from(code))]);
    movie.key(KeyEvent {
        down: true,
        code: 65,
        modifiers: 0,
    });
    assert_eq!(ask(&mut movie, "isDown", 65), Value::Bool(true));
    movie.key(KeyEvent {
        down: true,
        code: crate::input::CAPS_LOCK,
        modifiers: 0,
    });
    assert_eq!(
        ask(&mut movie, "isToggled", crate::input::CAPS_LOCK),
        Value::Bool(false)
    );
    movie.set_focus(false);
    assert_eq!(ask(&mut movie, "isDown", 65), Value::Bool(false));
}

/// GuiMovie::DeliverTokens 0x00519B00 loops up to 11 rounds so an observer registered inside a
/// callback via AddTokenObserverWithID (0x0051A4A0) receives its initial value in the same frame.
#[test]
fn pump_tokens_delivers_observers_registered_during_callback_in_same_frame() {
    use crate::patch::{Op, Value as V, append_do_action, do_op, function, join, push};
    use paragon_core::gui::tree::observer::Walk;

    let root = join(&[push(&[V::text("_root")]), do_op(Op::GetVariable)]);
    let ext_iface = join(&[
        push(&[V::text("flash")]),
        do_op(Op::GetVariable),
        push(&[V::text("external")]),
        do_op(Op::GetMember),
        push(&[V::text("ExternalInterface")]),
        do_op(Op::GetMember),
    ]);
    // Round 2 callback: _root.second = TokenManager.BatchTokenReplacementValues[0];
    let round_two = function(&join(&[
        root.clone(),
        push(&[V::text("second")]),
        root.clone(),
        push(&[V::text("BatchTokenReplacementValues")]),
        do_op(Op::GetMember),
        push(&[V::Integer(0)]),
        do_op(Op::GetMember),
        do_op(Op::SetMember),
    ]));
    // Round 1 callback: swap handler to round_two and register observer 9 ("Area.Name") via AddTokenObserverWithID.
    let round_one = function(&join(&[
        root.clone(),
        push(&[V::text("PerformBatchTokenReplacements")]),
        round_two,
        do_op(Op::SetMember),
        push(&[
            V::text("Area.Name"),
            V::Integer(9),
            V::text("AddTokenObserverWithID"),
            V::Integer(3),
        ]),
        ext_iface,
        push(&[V::text("call")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
    ]));
    let actions = join(&[
        push(&[V::text("_global")]),
        do_op(Op::GetVariable),
        push(&[V::text("TokenManager")]),
        root.clone(),
        do_op(Op::SetMember),
        root,
        push(&[V::text("PerformBatchTokenReplacements")]),
        round_one,
        do_op(Op::SetMember),
    ]);
    let swf = append_do_action(&empty_swf(80, 60, 1), &actions).unwrap();
    let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
        width: 80,
        height: 60,
        scale_factor: view_scale((80, 60)),
    });
    let mut movie = Gui::new(
        Box::new(renderer),
        &swf,
        "test",
        (80, 60),
        Box::new(|_| None),
        None,
        &[],
    )
    .unwrap();
    movie.tick(0.0);
    movie.shared.observers.borrow_mut().add(7, "Party.Name".into(), 0.0);
    let delivered = movie.pump_tokens(
        0.0,
        || (),
        |_, path| Walk {
            trail: 1,
            text: Some(path.to_owned()),
        },
    );
    assert_eq!(delivered, 2);
    assert_eq!(movie.get_variable("_root.second"), Value::String("Area.Name".into()));
}

/// Blank and whitespace strings passed via set_variable and invoke must arrive verbatim in SWF 8
/// rather than being coerced to `"null"`.
#[test]
fn blank_strings_survive_set_variable_and_invoke_in_swf8() {
    let mut movie = gui((80, 60), (80, 60));
    movie.tick(0.0);
    movie.set_variable("_root.empty", Value::String(String::new()));
    movie.set_variable("_root.spaces", Value::String("   ".into()));
    assert_eq!(movie.get_variable("_root.empty"), Value::String(String::new()));
    assert_eq!(movie.get_variable("_root.spaces"), Value::String("   ".into()));

    movie.set_variable("_root.items", Value::List(vec![]));
    movie.invoke(
        "_root.items",
        "push",
        &[Value::String(String::new()), Value::String("  ".into())],
    );
    assert_eq!(movie.get_variable("_root.items.0"), Value::String(String::new()));
    assert_eq!(movie.get_variable("_root.items.1"), Value::String("  ".into()));
}

/// GuiExternal::GetAbilityAttributes (0x00714570) writes `_root.ReturnedAbilityAttributes` and returns
/// `undefined` to ActionScript, preserving empty icon strings inside the array.
#[test]
fn get_ability_attributes_sets_root_array_and_returns_undefined() {
    struct AbilityHost;
    impl Host for AbilityHost {
        fn fscommand(&mut self, _: &str, _: &str) -> Option<Reply> {
            None
        }
        fn external(&mut self, name: &str, _: &[Value]) -> Value {
            if name == "GetAbilityAttributes" {
                Value::List(vec![
                    Value::Number(10.0),
                    Value::Number(1.0),
                    Value::String(String::new()),
                    Value::Number(2.0),
                    Value::Number(0.0),
                    Value::Number(0.0),
                ])
            } else {
                Value::Undefined
            }
        }
    }
    let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
        width: 80,
        height: 60,
        scale_factor: view_scale((80, 60)),
    });
    let mut movie = Gui::new(
        Box::new(renderer),
        &empty_swf(80, 60, 1),
        "test",
        (80, 60),
        Box::new(|_| None),
        Some(Box::new(AbilityHost)),
        &[],
    )
    .unwrap();
    movie.tick(0.0);
    let ret = movie.invoke(
        "flash.external.ExternalInterface",
        "call",
        &[
            Value::String("GetAbilityAttributes".into()),
            Value::String("GUI.SelectedChar.Stats.TalentChains.0".into()),
        ],
    );
    assert_eq!(ret, Value::Undefined);
    assert_eq!(
        movie.get_variable("_root.ReturnedAbilityAttributes.0"),
        Value::Number(10.0)
    );
    assert_eq!(
        movie.get_variable("_root.ReturnedAbilityAttributes.2"),
        Value::String(String::new())
    );
}

/// GASMouseCtorFunction::GetMember (0x009BFB40) exposes 1-based Mouse.LEFT/RIGHT/MIDDLE (1/2/3),
/// and GFxMovieRoot::Advance (0x00959590) notifies Mouse listeners with `(buttonId, targetPath, 0, x, y)`
/// before clip onPress/onRelease.
#[test]
fn mouse_constants_order_and_target_path_match_scaleform() {
    use crate::patch::{Op, Value as V, do_op, function, join, push};
    use ruffle_core::swf::{
        Compression, Fixed8, Header, PlaceObject, PlaceObjectAction, Rectangle, Sprite, Tag, Twips, write_swf,
    };

    let root = join(&[push(&[V::text("_root")]), do_op(Op::GetVariable)]);
    let log_push = |item: Vec<u8>| {
        join(&[
            item,
            push(&[V::Integer(1)]),
            root.clone(),
            push(&[V::text("log")]),
            do_op(Op::GetMember),
            push(&[V::text("push")]),
            do_op(Op::CallMethod),
            do_op(Op::Pop),
        ])
    };
    let btn_sprite = Tag::DefineSprite(Sprite {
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
                name: None,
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
    });
    // Record listener events (arguments[0] = button, arguments[1] = target) and button onPress/onRelease order.
    // _root.log = []; _root.btn.onPress = fn; _root.btn.onRelease = fn; _root.listener = { onMouseDown, onMouseUp };
    // Mouse.addListener(_root.listener);
    // A listener reads `arguments`, which `patch::function` suppresses (its DefineFunction2 flags, 0x0029, carry
    // SuppressArguments): a listener is a plain ActionDefineFunction, which always has them. Its record is the empty
    // name, no parameters and the body's size; the body follows the record.
    let function_with_arguments = |body: &[u8]| {
        const DEFINE_FUNCTION: u8 = 0x9B;
        let mut record = vec![0]; // the empty name's terminator
        record.extend_from_slice(&0u16.to_le_bytes()); // no parameters
        record.extend_from_slice(&(body.len() as u16).to_le_bytes());
        let mut out = vec![DEFINE_FUNCTION];
        out.extend_from_slice(&(record.len() as u16).to_le_bytes());
        out.extend_from_slice(&record);
        out.extend_from_slice(body);
        out
    };
    let record_arg = |label: &str, out_btn: &str, out_target: &str| {
        function_with_arguments(&join(&[
            log_push(push(&[V::text(label)])),
            root.clone(),
            push(&[V::text(out_btn), V::text("arguments")]),
            do_op(Op::GetVariable),
            push(&[V::Integer(0)]),
            do_op(Op::GetMember),
            do_op(Op::SetMember),
            root.clone(),
            push(&[V::text(out_target), V::text("arguments")]),
            do_op(Op::GetVariable),
            push(&[V::Integer(1)]),
            do_op(Op::GetMember),
            do_op(Op::SetMember),
        ]))
    };
    let listener = join(&[root.clone(), push(&[V::text("listener")]), do_op(Op::GetMember)]);
    let script = join(&[
        root.clone(),
        push(&[V::text("log"), V::Integer(0)]),
        do_op(Op::InitArray),
        do_op(Op::SetMember),
        root.clone(),
        push(&[V::text("listener"), V::Integer(0)]),
        vec![0x43], // InitObject
        do_op(Op::SetMember),
        root.clone(),
        push(&[V::text("btn")]),
        do_op(Op::GetMember),
        push(&[V::text("onPress")]),
        function(&log_push(push(&[V::text("press")]))),
        do_op(Op::SetMember),
        root.clone(),
        push(&[V::text("btn")]),
        do_op(Op::GetMember),
        push(&[V::text("onRelease")]),
        function(&log_push(push(&[V::text("release")]))),
        do_op(Op::SetMember),
        listener.clone(),
        push(&[V::text("onMouseDown")]),
        record_arg("down", "downBtn", "downTarget"),
        do_op(Op::SetMember),
        listener.clone(),
        push(&[V::text("onMouseUp")]),
        record_arg("up", "upBtn", "upTarget"),
        do_op(Op::SetMember),
        listener,
        push(&[V::Integer(1), V::text("Mouse")]),
        do_op(Op::GetVariable),
        push(&[V::text("addListener")]),
        do_op(Op::CallMethod),
        do_op(Op::Pop),
    ]);
    let header = Header {
        compression: Compression::None,
        version: 8,
        stage_size: Rectangle {
            x_min: Twips::ZERO,
            x_max: Twips::from_pixels_i32(100),
            y_min: Twips::ZERO,
            y_max: Twips::from_pixels_i32(100),
        },
        frame_rate: Fixed8::from_f32(30.0),
        num_frames: 1,
    };
    let tags = [
        rect_shape(1, 50, 50),
        btn_sprite,
        Tag::PlaceObject(Box::new(PlaceObject {
            version: 2,
            action: PlaceObjectAction::Place(2),
            depth: 1,
            matrix: None,
            color_transform: None,
            ratio: None,
            name: Some(ruffle_core::swf::SwfStr::from_utf8_str("btn")),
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
        Tag::DoAction(&script),
        Tag::ShowFrame,
    ];
    let mut swf = Vec::new();
    write_swf(&header, &tags, &mut swf).expect("write SWF");
    let view = (100, 100);
    let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
        width: view.0,
        height: view.1,
        scale_factor: 1.0,
    });
    let mut movie = Gui::new_with_scale_factor(
        Box::new(renderer),
        &swf,
        "mouse_test",
        view,
        Box::new(|_| None),
        None,
        &[],
        MovieScaleMode::NoScale,
        1.0,
    )
    .unwrap();
    movie.tick(0.0);

    assert_eq!(movie.get_variable("Mouse.LEFT"), Value::Number(1.0));
    assert_eq!(movie.get_variable("Mouse.RIGHT"), Value::Number(2.0));
    assert_eq!(movie.get_variable("Mouse.MIDDLE"), Value::Number(3.0));

    movie.mouse_move(20.0, 20.0);
    movie.mouse_button(20.0, 20.0, 0, true);
    movie.mouse_button(20.0, 20.0, 0, false);

    assert_eq!(
        movie.get_variable("_root.log"),
        Value::List(vec![
            Value::String("down".into()),
            Value::String("press".into()),
            Value::String("up".into()),
            Value::String("release".into()),
        ]),
        "Mouse listeners must run before clip onPress/onRelease"
    );
    assert_eq!(movie.get_variable("_root.downBtn"), Value::Number(1.0));
    assert_eq!(
        movie.get_variable("_root.downTarget"),
        Value::String("_level0.btn".into())
    );
    assert_eq!(movie.get_variable("_root.upBtn"), Value::Number(1.0));
    assert_eq!(
        movie.get_variable("_root.upTarget"),
        Value::String("_level0.btn".into())
    );

    // Right click (0-based 1 -> Scaleform 2) and left double-click (0-based 4 -> Scaleform 5).
    movie.mouse_event("onMouseDown", 1);
    assert_eq!(movie.get_variable("_root.downBtn"), Value::Number(2.0));
    assert_eq!(
        movie.get_variable("_root.downTarget"),
        Value::String("_level0.btn".into())
    );
    movie.mouse_event("onMouseDown", 4);
    assert_eq!(movie.get_variable("_root.downBtn"), Value::Number(5.0));

    // Disabling the button removes it from interactive picking while keeping visible shape hits.
    movie.set_variable("_root.btn.enabled", Value::Bool(false));
    assert_eq!(movie.top_entity(false), "");
    assert_eq!(movie.top_entity(true), "/btn");
}

/// `GuiFSCommand::AdvanceFrame` 0x0051CCC0 steps the movie by no time while its count of them is under 2, and every
/// `GuiMovie::Step` 0x0051ADA0 sets the count to 0 after its advance (0x0051AE48): the `Step(0, 0, false)` of
/// `HideMovie` and `StartDragging` (`advance_zero`) as the frame's step does.
#[test]
fn advance_frame_0x0051ccc0_counts_two_a_step_and_every_step_starts_the_count_again() {
    use ruffle_core::external::FsCommandProvider;
    let mut movie = gui((80, 60), (80, 60));
    movie.tick(0.0);
    let fs = Fs(movie.shared.clone());
    let ask = |movie: &mut Gui| {
        movie.with_player(|p| {
            p.mutate_with_update_context(|ctx| fs.on_fs_command_with_context(ctx, "AdvanceFrame", ""))
        });
        movie.shared.advance_frame_count.get()
    };
    assert_eq!([ask(&mut movie), ask(&mut movie), ask(&mut movie)], [1, 2, 2]);
    movie.advance_zero();
    assert_eq!(movie.shared.advance_frame_count.get(), 0);
    assert_eq!(ask(&mut movie), 1);
    movie.tick(33.0);
    assert_eq!(movie.shared.advance_frame_count.get(), 0);
}

/// A 100 by 100 stage with one clip, `panel`: a 100 by 100 shape of its own and, over it, a Button, `btn`, placed at
/// (50, 50), whose 50 by 50 shape is centred on its registration point (the record's matrix moves it 25 up and left):
/// the button's shape covers (25, 25) to (75, 75).
fn centred_button_swf() -> Vec<u8> {
    use ruffle_core::swf::{
        BlendMode, Button, ButtonRecord, ButtonState, ColorTransform, Compression, Fixed8, Header, Matrix, PlaceObject,
        PlaceObjectAction, Rectangle, Sprite, SwfStr, Tag, Twips, write_swf,
    };

    let place = |id: u16, depth: u16, at: i32, name: Option<&'static str>| {
        Tag::PlaceObject(Box::new(PlaceObject {
            version: 2,
            action: PlaceObjectAction::Place(id),
            depth,
            matrix: Some(Matrix::translate(
                Twips::from_pixels_i32(at),
                Twips::from_pixels_i32(at),
            )),
            color_transform: None,
            ratio: None,
            name: name.map(SwfStr::from_utf8_str),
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
        }))
    };
    let button = Tag::DefineButton2(Box::new(Button {
        id: 3,
        is_track_as_menu: false,
        records: vec![ButtonRecord {
            states: ButtonState::UP | ButtonState::OVER | ButtonState::DOWN | ButtonState::HIT_TEST,
            id: 2,
            depth: 1,
            matrix: Matrix::translate(Twips::from_pixels_i32(-25), Twips::from_pixels_i32(-25)),
            color_transform: ColorTransform::default(),
            filters: vec![],
            blend_mode: BlendMode::Normal,
        }],
        actions: vec![],
    }));
    let panel = Tag::DefineSprite(Sprite {
        id: 4,
        num_frames: 1,
        tags: vec![place(1, 1, 0, None), place(3, 2, 50, Some("btn")), Tag::ShowFrame],
    });
    let header = Header {
        compression: Compression::None,
        version: 8,
        stage_size: Rectangle {
            x_min: Twips::ZERO,
            x_max: Twips::from_pixels_i32(100),
            y_min: Twips::ZERO,
            y_max: Twips::from_pixels_i32(100),
        },
        frame_rate: Fixed8::from_f32(30.0),
        num_frames: 1,
    };
    let tags = [
        rect_shape(1, 100, 100),
        rect_shape(2, 50, 50),
        button,
        panel,
        place(4, 1, 0, Some("panel")),
        Tag::ShowFrame,
    ];
    let mut out = Vec::new();
    write_swf(&header, &tags, &mut out).expect("write synthetic SWF");
    out
}

/// The pick finds a Button where its shapes are, not in a rectangle from its registration point by its size: a point
/// on the shape up and left of the registration point is the button's, with a shape of its parent's own under it; a
/// point in that rectangle and off the shape is the parent's. The button, moved in its parent for the test, is back
/// where it was.
#[test]
fn the_pick_tests_a_buttons_shapes_not_a_rectangle_from_its_registration_point() {
    let view = (100, 100);
    let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
        width: view.0,
        height: view.1,
        scale_factor: 1.0,
    });
    let mut movie = Gui::new_with_scale_factor(
        Box::new(renderer),
        &centred_button_swf(),
        "button_test",
        view,
        Box::new(|_| None),
        None,
        &[],
        MovieScaleMode::NoScale,
        1.0,
    )
    .unwrap();
    movie.tick(0.0);
    movie.mouse_move(30.0, 30.0);
    assert_eq!(movie.top_entity(true), "/panel/btn");
    movie.mouse_move(90.0, 90.0);
    assert_eq!(movie.top_entity(true), "/panel");
    assert!(movie.hit_test(90, 90));
    assert_eq!(movie.get_variable("_root.panel.btn._x"), Value::Number(50.0));
}

/// SWF 8 ExternalInterface calls (`set_variable`, `invoke`, `fsc_retval`, sticky vars) must deliver empty
/// and whitespace-only strings verbatim without turning them into `"null"`.
#[test]
fn swf8_preserves_empty_and_whitespace_strings_natively() {
    let mut movie = gui((80, 60), (80, 60));
    movie.tick(0.0);
    movie.set_variable("_root.blank", Value::String(String::new()));
    movie.set_variable("_root.spaces", Value::String("   ".into()));
    movie.set_variable(
        "_root.arr",
        Value::List(vec![Value::String(String::new()), Value::String("  ".into())]),
    );
    assert_eq!(movie.get_variable("_root.blank"), Value::String(String::new()));
    assert_eq!(movie.get_variable("_root.spaces"), Value::String("   ".into()));
    assert_eq!(
        movie.get_variable("_root.arr"),
        Value::List(vec![Value::String(String::new()), Value::String("  ".into())])
    );

    *movie.shared.retval.borrow_mut() = Some(Value::String(String::new()));
    assert_eq!(movie.get_variable("_root.fsc_retval"), Value::String(String::new()));

    // Sticky variable resolved onto a newly created clip also keeps empty string intact.
    assert!(!movie.set_variable_typed(
        "_root.late.label",
        Value::String(String::new()),
        crate::sticky::SetType::Pending
    ));
    movie.invoke(
        "_root",
        "createEmptyMovieClip",
        &[Value::String("late".into()), Value::Number(2.0)],
    );
    movie.tick(1.0);
    assert_eq!(movie.get_variable("_root.late.label"), Value::String(String::new()));
}

/// Scaleform `hitTestDisable = true` makes a visible overlay clip transparent to both mouse button presses
/// and `hit_test` / `Mouse.getTopMostEntity`, letting clicks pass through to an underlying button.
#[test]
fn hit_test_disable_passes_mouse_clicks_through_visible_overlay() {
    use crate::patch::{Op, Value as V, do_op, function, join, push};
    use ruffle_core::swf::{
        Compression, Fixed8, Header, PlaceObject, PlaceObjectAction, Rectangle, Sprite, SwfStr, Tag, Twips, write_swf,
    };

    let root = join(&[push(&[V::text("_root")]), do_op(Op::GetVariable)]);
    let script = join(&[
        root.clone(),
        push(&[V::text("clicks"), V::Integer(0)]),
        do_op(Op::SetMember),
        root.clone(),
        push(&[V::text("btn")]),
        do_op(Op::GetMember),
        push(&[V::text("onPress")]),
        function(&join(&[
            root,
            push(&[V::text("clicks"), V::Integer(1)]),
            do_op(Op::SetMember),
        ])),
        do_op(Op::SetMember),
    ]);
    let sprite = |id: u16, shape_id: u16| {
        Tag::DefineSprite(Sprite {
            id,
            num_frames: 1,
            tags: vec![
                Tag::PlaceObject(Box::new(PlaceObject {
                    version: 2,
                    action: PlaceObjectAction::Place(shape_id),
                    depth: 1,
                    matrix: None,
                    color_transform: None,
                    ratio: None,
                    name: None,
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
        })
    };
    let place = |id: u16, depth: u16, name: &'static str| {
        Tag::PlaceObject(Box::new(PlaceObject {
            version: 2,
            action: PlaceObjectAction::Place(id),
            depth,
            matrix: None,
            color_transform: None,
            ratio: None,
            name: Some(SwfStr::from_utf8_str(name)),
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
        }))
    };
    let header = Header {
        compression: Compression::None,
        version: 8,
        stage_size: Rectangle {
            x_min: Twips::ZERO,
            x_max: Twips::from_pixels_i32(100),
            y_min: Twips::ZERO,
            y_max: Twips::from_pixels_i32(100),
        },
        frame_rate: Fixed8::from_f32(30.0),
        num_frames: 1,
    };
    let mut swf = Vec::new();
    write_swf(
        &header,
        &[
            rect_shape(1, 50, 50),
            rect_shape(2, 80, 80),
            sprite(10, 1),
            sprite(11, 2),
            place(10, 1, "btn"),
            place(11, 2, "overlay"),
            Tag::DoAction(&script),
            Tag::ShowFrame,
        ],
        &mut swf,
    )
    .unwrap();

    let view = (100, 100);
    let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
        width: view.0,
        height: view.1,
        scale_factor: 1.0,
    });
    let mut movie = Gui::new_with_scale_factor(
        Box::new(renderer),
        &swf,
        "hit_disable_test",
        view,
        Box::new(|_| None),
        None,
        &[],
        MovieScaleMode::NoScale,
        1.0,
    )
    .unwrap();
    movie.tick(0.0);

    // Initially `overlay` is on top; disable hit-testing on `overlay` and verify clicks reach `btn`.
    movie.mouse_move(20.0, 20.0);
    assert_eq!(movie.top_entity(true), "/overlay");
    movie.set_variable("_root.overlay.hitTestDisable", Value::Bool(true));
    assert_eq!(movie.top_entity(true), "/btn");
    assert_eq!(movie.top_entity(false), "/btn");
    assert!(!movie.hit_test(70, 70), "overlay-only region must not hit");
    movie.mouse_button(20.0, 20.0, 0, true);
    assert_eq!(movie.get_variable("_root.clicks"), Value::Number(1.0));
}

/// Scaleform `TextField.textAutoSize` and `verticalAlign` are exposed natively to AVM1.
#[test]
fn text_field_exposes_scaleform_text_auto_size_and_vertical_align() {
    let mut movie = gui((200, 100), (200, 100));
    movie.tick(0.0);
    movie.invoke(
        "_root",
        "createTextField",
        &[
            Value::String("lbl".into()),
            Value::Number(1.0),
            Value::Number(0.0),
            Value::Number(0.0),
            Value::Number(40.0),
            Value::Number(24.0),
        ],
    );
    assert_eq!(
        movie.get_variable("_root.lbl.textAutoSize"),
        Value::String("none".into())
    );
    movie.set_variable("_root.lbl.textAutoSize", Value::String("shrink".into()));
    movie.set_variable("_root.lbl.verticalAlign", Value::String("center".into()));
    assert_eq!(
        movie.get_variable("_root.lbl.textAutoSize"),
        Value::String("shrink".into())
    );
    assert_eq!(
        movie.get_variable("_root.lbl.verticalAlign"),
        Value::String("center".into())
    );
}

/// Scaleform `loadMovie("img://...")` populates clip dimensions synchronously without waiting for an async tick.
#[test]
fn load_movie_img_populates_dimensions_synchronously() {
    let files: Files = Box::new(|url| {
        (url == "img://icon.dds?Width=23&Height=23").then(|| {
            Arc::from(crate::smooth::image_as_swf(
                &paragon_assets::atlas::Image {
                    width: 4,
                    height: 4,
                    rgba: vec![0xFF; 64],
                },
                23,
                23,
            ))
        })
    });
    let view = (100, 100);
    let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
        width: view.0,
        height: view.1,
        scale_factor: 1.0,
    });
    let mut movie = Gui::new_with_scale_factor(
        Box::new(renderer),
        &empty_swf(100, 100, 1),
        "sync_img",
        view,
        files,
        None,
        &[],
        MovieScaleMode::NoScale,
        1.0,
    )
    .unwrap();
    movie.tick(0.0);
    movie.invoke(
        "_root",
        "createEmptyMovieClip",
        &[Value::String("icon".into()), Value::Number(1.0)],
    );
    movie.invoke(
        "_root.icon",
        "loadMovie",
        &[Value::String("img://icon.dds?Width=23&Height=23".into())],
    );
    // Immediately available before any subsequent tick!
    assert_eq!(movie.get_variable("_root.icon._width"), Value::Number(23.0));
    assert_eq!(movie.get_variable("_root.icon._height"), Value::Number(23.0));
}

/// Issue #629: Scaleform GFx `GFxSprite::GetBounds` (`0x0096A660`) skips invisible children, so
/// hiding an expanded codex category body with `_visible = false` shrinks the parent clip's
/// `_height` / `_width` while the hidden child still reports its own dimensions.
#[test]
fn hidden_child_excluded_from_parent_height_matches_scaleform() {
    use ruffle_core::swf::{
        self, Compression, Fixed8, Fixed16, Header, Matrix, PlaceObject, PlaceObjectAction, Rectangle, Sprite, SwfStr,
        Tag, Twips,
    };

    let place_at = |id: u16, depth: u16, name: Option<&'static str>, ty: i32| {
        Tag::PlaceObject(Box::new(PlaceObject {
            version: 2,
            action: PlaceObjectAction::Place(id),
            depth,
            matrix: (ty != 0).then(|| Matrix {
                a: Fixed16::ONE,
                d: Fixed16::ONE,
                ty: Twips::from_pixels_i32(ty),
                ..Default::default()
            }),
            color_transform: None,
            ratio: None,
            name: name.map(SwfStr::from_utf8_str),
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
        }))
    };

    let tags = [
        rect_shape(1, 40, 20),
        rect_shape(2, 60, 80),
        Tag::DefineSprite(Sprite {
            id: 3,
            num_frames: 1,
            tags: vec![place_at(1, 1, None, 0), Tag::ShowFrame],
        }),
        Tag::DefineSprite(Sprite {
            id: 4,
            num_frames: 1,
            tags: vec![place_at(2, 1, None, 0), Tag::ShowFrame],
        }),
        Tag::DefineSprite(Sprite {
            id: 5,
            num_frames: 1,
            tags: vec![
                place_at(3, 1, Some("header"), 0),
                place_at(4, 2, Some("body"), 20),
                Tag::ShowFrame,
            ],
        }),
        place_at(5, 1, Some("section"), 0),
        Tag::ShowFrame,
    ];
    let header = Header {
        compression: Compression::None,
        version: 8,
        stage_size: Rectangle {
            x_min: Twips::ZERO,
            x_max: Twips::from_pixels_i32(200),
            y_min: Twips::ZERO,
            y_max: Twips::from_pixels_i32(200),
        },
        frame_rate: Fixed8::from_f32(30.0),
        num_frames: 1,
    };
    let mut swf = Vec::new();
    swf::write_swf(&header, &tags, &mut swf).unwrap();

    let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
        width: 200,
        height: 200,
        scale_factor: 1.0,
    });
    let mut movie = Gui::new(
        Box::new(renderer),
        &swf,
        "hidden_child_bounds",
        (200, 200),
        Box::new(|_| None),
        None,
        &[],
    )
    .unwrap();
    movie.tick(0.0);
    assert_eq!(movie.get_variable("_root.section._width"), Value::Number(60.0));
    assert_eq!(movie.get_variable("_root.section._height"), Value::Number(100.0));

    movie.set_variable("_root.section.body._visible", Value::Bool(false));
    assert_eq!(movie.get_variable("_root.section._width"), Value::Number(40.0));
    assert_eq!(movie.get_variable("_root.section._height"), Value::Number(20.0));
    assert_eq!(movie.get_variable("_root.section.body._height"), Value::Number(80.0));

    movie.set_variable("_root.section.body._visible", Value::Bool(true));
    assert_eq!(movie.get_variable("_root.section._height"), Value::Number(100.0));
}
