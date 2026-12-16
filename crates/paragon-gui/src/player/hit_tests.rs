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
    assert!(movie.shared.observers.borrow().list[0].token.is_unread());
    movie.tick(0.0);
    assert_eq!(pump(&mut movie), 1);
    assert_eq!(pump(&mut movie), 0);
}

/// The hit test's point is the viewport's mapped through the view (`GFxMovieRoot::HitTest` 0x00950870), as a mouse
/// event's is: a 1024 by 768 movie in a 1920 by 1200 view is centred, so the viewport's (448, 216) is the stage's
/// corner and the tutorial box's arrow at (1891, 905) is the stage's (1443, 689) (#447: the raw point missed every
/// movie's shapes).
#[test]
fn a_viewport_point_is_the_centred_stage_point() {
    let mut g = gui((1024, 768), (1920, 1200));
    assert_eq!(g.viewport_to_stage(448.0, 216.0), (0.0, 0.0));
    assert_eq!(g.viewport_to_stage(1891.0, 905.0), (1443.0, 689.0));
}

/// `ScaleformManager::CreateMovieView` 0x00514940: a new view's background alpha is set to 0 (slot 0x84 given 0.0,
/// 0x00514A91), so only what the movie draws shows over the game, not its stage colour.
#[test]
fn create_movie_view_0x00514940_makes_the_background_transparent() {
    let mut g = gui((1024, 768), (1280, 1024));
    let alpha = g.with_player(|p| p.background_color().map(|c| c.a));
    assert_eq!(alpha, Some(0));
}

/// `ScaleformManager::CreateMovieView` 0x00514940: the view is made with its first frame not run (the definition's
/// slot 0x44 given 0, 0x00514A57); the first frame runs at the first advance.
#[test]
fn create_movie_view_0x00514940_runs_no_frame_at_creation() {
    let mut g = gui((1024, 768), (1280, 1024));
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
    assert!(g.set_variable_took("_root.Filename", ExternalValue::String("navbar".into())));
    assert_eq!(g.get_variable("_root.Filename"), ExternalValue::String("navbar".into()));
    assert!(!g.resolves("_root.NoSuchClip"));
    assert!(!g.set_variable_took("_root.NoSuchClip._visible", ExternalValue::Bool(false)));
}

/// Under 1024 by 768 the view's scale makes the stage 1024 by 768 (`view_scale`): the viewport's middle is the
/// stage's.
#[test]
fn a_small_view_scales_its_point() {
    let mut g = gui((1024, 768), (800, 600));
    assert_eq!(g.viewport_to_stage(400.0, 300.0), (512.0, 384.0));
    assert_eq!(g.viewport_to_stage(0.0, 0.0), (0.0, 0.0));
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
    use ruffle_core::swf::avm1::types::{Action, DefineFunction, Push, Value as AvmValue};
    use ruffle_core::swf::{
        Compression, Fixed8, Header, PlaceObject, PlaceObjectAction, Rectangle, Sprite, SwfStr, Tag, Twips, write_swf,
    };

    fn compile(actions: &[Action<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut writer = ruffle_core::swf::avm1::write::Writer::new(&mut out, 8);
        for action in actions {
            writer.write_action(action).expect("write AVM1 action");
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
        compile(&[
            Action::Push(Push {
                values: vec![str("this")],
            }),
            Action::GetVariable,
            Action::Push(Push {
                values: vec![str("mark"), str(m)],
            }),
            Action::SetMember,
        ])
    };
    let (lower_mark, upper_mark) = (mark("lower"), mark("upper"));
    let pick_body = compile(&[
        Action::Push(Push {
            values: vec![
                AvmValue::Bool(true),
                AvmValue::Int(25),
                AvmValue::Int(25),
                AvmValue::Int(3),
                str("Mouse"),
            ],
        }),
        Action::GetVariable,
        Action::Push(Push {
            values: vec![str("getTopMostEntity")],
        }),
        Action::CallMethod,
        Action::Push(Push {
            values: vec![str("mark")],
        }),
        Action::GetMember,
        Action::Return,
    ]);
    let root_script = compile(&[Action::DefineFunction(DefineFunction {
        name: SwfStr::from_utf8_str("pickMark"),
        params: vec![],
        actions: &pick_body,
    })]);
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
