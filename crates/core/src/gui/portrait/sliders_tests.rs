use super::*;
use crate::gui::portrait::Pose;

/// The Background slider's setter (0x007FF450) runs at each set of that slider's value, with the value set, and for
/// no other slider or path: the slider is the one added with id 0x38 (0x0073A438), wherever it stands in the list.
#[test]
fn a_set_of_the_background_slider_is_its_setters_call() {
    let mut tree = Tree::default();
    tree.appearance.sliders = vec![slider(0x39, 0.0), slider(BACKGROUND_SLIDER, 1.0)];
    assert_eq!(
        background_set(&tree, "GUICharGen.AppearanceSliders.1.Value", "4"),
        Some(4.0)
    );
    assert_eq!(
        background_set(&tree, "GUICharGen.AppearanceSliders.1.Value", "1"),
        Some(1.0),
        "a set of the value it stands at is a call too"
    );
    assert_eq!(background_set(&tree, "GUICharGen.AppearanceSliders.0.Value", "4"), None);
    assert_eq!(background_set(&tree, "GUICharGen.AppearanceSliders.2.Value", "4"), None);
    assert_eq!(background_set(&tree, "GUICharGen.AppearanceSliders.1.Min", "4"), None);
    assert_eq!(background_set(&tree, "GUI.TooltipText", "4"), None);
}

/// The hero's portrait shows the backdrop SetPortraitBackground (0x007FF450) wrote its record (0x007FF4D5) in place
/// of its row's; a creature whose record the setter never wrote shows its row's (ReadPortraitRow 0x007F3740).
#[test]
fn a_written_backdrop_is_the_one_the_portrait_shows() {
    assert_eq!(member_tint(Some(12.0), || 1), 12);
    assert_eq!(member_tint(Some(1.0), || 17), 1);
    assert_eq!(member_tint(None, || 17), 17);
}

/// The appearance page's portrait sliders write the paper creature's portrait settings (SetPortrait*, 0x007FF310 to
/// 0x007FF4E0): a slider moved changes its own field of the camera and no other, and the sideways one reaches the
/// camera the other way (Render, 0x007F46E0).
#[test]
fn a_portrait_slider_moves_its_own_field() {
    let before = Pose::DEFAULT;
    let mut pose = Pose::DEFAULT;
    pose.apply_moves(&[(0x34, 0.7), (0x35, 0.01), (0x38, 4.0)]);
    assert_eq!(pose.distance, 0.7);
    assert_eq!(pose.x, -0.01);
    assert_eq!(pose.tint, 4);
    for id in [0x32, 0x33, 0x34, 0x35, 0x36, 0x38, 0x39] {
        assert!(pose.slider_value(id).is_some());
    }
    assert_eq!(
        pose.slider_value(0x35),
        Some(0.01),
        "a slider reads back what it was given"
    );
    assert_eq!(
        (pose.pitch, pose.rotation, pose.z, pose.expression),
        (before.pitch, before.rotation, before.z, before.expression)
    );
    // A head slider's id is not a portrait one.
    let mut pose = Pose::DEFAULT;
    pose.apply_moves(&[(0x22, 3.0), (0x37, 3.0)]);
    assert_eq!(pose.distance, before.distance);
}

/// One portrait slider of the appearance page and what the record keeps for it (the getters 0x007FE900 to
/// 0x007FE9C0, the setters 0x007FF310 to 0x007FF4E0), as the tests below check them one rule at a time.
struct PortraitSlider {
    /// The slider's name, with the getter, setter and RenderPortrait call addresses it is read from.
    name: &'static str,
    id: u8,
    /// The pose's field the slider writes.
    get: fn(&Pose) -> f32,
    set: fn(&mut Pose, f32),
    /// Whether the camera takes the record's value the other way (`x`: Render, 0x007F49C9), so the pose holds it
    /// negated.
    negated: bool,
    /// Values the setter is given and the getter returns: no rounding, no clamp, no scale, no sign change.
    values: &'static [f32],
    /// A value for the "writes only its own field" case.
    moved: f32,
    /// The slider's (value, min, max) in the movie, and the two values it is moved to in turn.
    scene: (f32, f32, f32),
    moves: (f32, f32),
}

fn portrait_sliders() -> [PortraitSlider; 6] {
    [
        PortraitSlider {
            name: "Look Up / Down (record +0x58): getter 0x007FE900 (0x007FE915), setter 0x007FF310 (FLD 0x007FF328, FSTP 0x007FF330), RenderPortrait 0x007FF33A",
            id: 0x32,
            get: |p| p.pitch,
            set: |p, v| p.pitch = v,
            negated: false,
            values: &[-7.5, -7.25, 0.0, 0.333, 12.25, 12.5, -400.0, 65505.0],
            moved: 3.5,
            scene: (1.0, -10.0, 10.0),
            moves: (2.5, -3.0),
        },
        PortraitSlider {
            name: "Turn Left / Right (+0x5C): getter 0x007FE920 (0x007FE935), setter 0x007FF350 (FLD 0x007FF368, FSTP 0x007FF370), RenderPortrait 0x007FF37A",
            id: 0x33,
            get: |p| p.rotation,
            set: |p, v| p.rotation = v,
            negated: false,
            values: &[23.5, -90.0, 0.0, 0.333, 359.5, 370.0, 720.25, -1000.0, 65505.0],
            moved: 53.5,
            scene: (0.0, -180.0, 180.0),
            moves: (30.0, -45.5),
        },
        PortraitSlider {
            name: "Camera Distance (+0x60, not PlaceCamera's scaled distance): getter 0x007FE940 (0x007FE955), setter 0x007FF390 (FLD 0x007FF3A8, FSTP 0x007FF3B0), RenderPortrait 0x007FF3BA",
            id: 0x34,
            get: |p| p.distance,
            set: |p, v| p.distance = v,
            negated: false,
            values: &[0.675, -0.5, -1.5, 0.0, 0.333, 1.75, 30.0, 40.0, 65505.0],
            moved: 2.675,
            scene: (1.0, 0.0, 5.0),
            moves: (1.5, 2.25),
        },
        PortraitSlider {
            name: "Move Left / Right (+0x64, the camera takes it the other way): getter 0x007FE960, setter 0x007FF3D0 (FLD 0x007FF3E8, FSTP 0x007FF3F0), RenderPortrait 0x007FF3FA",
            id: 0x35,
            get: |p| p.x,
            set: |p, v| p.x = v,
            negated: true,
            values: &[-0.036, -0.001, 0.0, 0.0123, 0.036, 65505.0],
            moved: 0.02,
            scene: (0.0, -0.036, 0.036),
            moves: (0.01, -0.02),
        },
        PortraitSlider {
            name: "Move Up / Down (+0x68, no sign change): getter 0x007FE980, setter 0x007FF410 (FLD 0x007FF428, FSTP 0x007FF430), RenderPortrait 0x007FF43A",
            id: 0x36,
            get: |p| p.z,
            set: |p, v| p.z = v,
            negated: false,
            values: &[-0.038, -0.001, 0.0, 0.0123, 0.038, 65505.0],
            moved: 0.058,
            scene: (0.0, -0.038, 0.038),
            moves: (0.01, -0.02),
        },
        PortraitSlider {
            name: "Expression (+0x7C): getter 0x007FE9C0 (0x007FE9D5), setter 0x007FF4E0 (FLD 0x007FF4F8, FSTP 0x007FF500), RenderPortrait 0x007FF50A",
            id: 0x39,
            get: |p| p.expression,
            set: |p, v| p.expression = v,
            negated: false,
            values: &[2.75, -0.5, -1.5, 0.0, 0.0333, 0.133_333, 65505.0],
            moved: 0.1,
            scene: (0.0, 0.0, 0.133_333),
            moves: (0.05, 0.1),
        },
    ]
}

/// Each portrait slider's setter stores the value it is given as the record's field as it is (no rounding, no
/// clamp, no scale, no sign change; the camera's sideways move is held negated, as Render takes it the other way),
/// and its getter returns the record's field as stored.
#[test]
fn a_portrait_sliders_setter_stores_the_value_and_its_getter_returns_it_as_stored() {
    for s in portrait_sliders() {
        for &v in s.values {
            let mut pose = Pose::DEFAULT;
            pose.apply_moves(&[(s.id, v)]);
            let held = if s.negated { -v } else { v };
            assert_eq!((s.get)(&pose), held, "{}: setter of {v}", s.name);
            assert_eq!(pose.slider_value(s.id), Some(v), "{}: getter of {v}", s.name);
            if !s.negated {
                let mut pose = Pose::DEFAULT;
                (s.set)(&mut pose, v);
                assert_eq!(
                    pose.slider_value(s.id),
                    Some(v),
                    "{}: the record's own value {v}",
                    s.name
                );
            }
        }
    }
}

/// Each portrait slider's getter reads the field its setter writes: a value moved in reads back unchanged (with its
/// sign), and moving any other portrait slider leaves it as it was.
#[test]
fn a_portrait_slider_reads_back_what_its_setter_wrote() {
    const IDS: [u8; 7] = [0x32, 0x33, 0x34, 0x35, 0x36, 0x38, 0x39];
    for s in portrait_sliders() {
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(s.id, s.moved)]);
        assert_eq!(pose.slider_value(s.id), Some(s.moved), "{}", s.name);
        let others: Vec<(u8, f32)> = IDS
            .iter()
            .filter(|&&id| id != s.id)
            .enumerate()
            .map(|(i, &id)| (id, i as f32 + 1.0))
            .collect();
        pose.apply_moves(&others);
        assert_eq!(
            pose.slider_value(s.id),
            Some(s.moved),
            "{}: after the others moved",
            s.name
        );
    }
}

/// Each portrait slider's setter writes its field and nothing else of the record (its one store).
#[test]
fn a_portrait_sliders_setter_writes_only_its_own_field() {
    for s in portrait_sliders() {
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(s.id, s.moved)]);
        let mut expected = Pose::DEFAULT;
        (s.set)(&mut expected, if s.negated { -s.moved } else { s.moved });
        assert_eq!(pose, expected, "{}", s.name);
    }
}

/// Each portrait setter ends in CCCreature::RenderPortrait: the paper creature's portrait is made again whenever
/// the movie moves the slider. The moves the portrait is made again for are the paper moves; the slider moved shows
/// in them with its new value, and moved again it shows the next one.
#[test]
fn moving_a_portrait_slider_has_the_portrait_made_again() {
    for s in portrait_sliders() {
        let (start, min, max) = s.scene;
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![crate::gui::panels::appearance::Slider {
            id: s.id,
            name: String::new(),
            group: 0,
            value: start,
            stored: start,
            min,
            max,
            integral: false,
        }];
        assert!(
            paper_moves(&tree).is_empty(),
            "{}: not moved: nothing to render again",
            s.name
        );
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), s.moves.0.to_string());
        let first = paper_moves(&tree);
        assert_eq!(first, vec![(s.id, s.moves.0)], "{}", s.name);
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), s.moves.1.to_string());
        let second = paper_moves(&tree);
        assert_ne!(first, second, "{}: a new value is a new render", s.name);
        assert_eq!(second, vec![(s.id, s.moves.1)], "{}", s.name);
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&second);
        assert_eq!(pose.slider_value(s.id), Some(s.moves.1), "{}", s.name);
    }
}

/// A slider of the appearance page with the id given, standing at `value`.
fn slider(id: u8, value: f32) -> crate::gui::panels::appearance::Slider {
    crate::gui::panels::appearance::Slider {
        id,
        name: String::new(),
        group: 8,
        value,
        stored: value,
        min: 1.0,
        max: 20.0,
        integral: true,
    }
}

/// SetPortraitBackground (0x007FF450) stores the value it is given as the paper creature's backdrop (record +0x6C;
/// FLD at 0x007FF465, the attribute's Set at 0x007FF477), which the Background slider's getter (0x007FE9A0) reads
/// back.
#[test]
fn the_background_setter_stores_the_value_as_given() {
    for v in [1.0, 2.0, 7.0, 20.0] {
        let mut pose = Pose::DEFAULT;
        pose.apply_moves(&[(BACKGROUND_SLIDER, v)]);
        assert_eq!(pose.tint as f32, v);
        assert_eq!(pose.slider_value(BACKGROUND_SLIDER), Some(v));
    }
}

/// SetPortraitBackground (0x007FF450) writes the backdrop and nothing else of the paper creature's record (its one
/// store on it, 0x007FF477).
#[test]
fn the_background_setter_writes_only_the_backdrop() {
    let before = Pose::DEFAULT;
    let mut pose = Pose::DEFAULT;
    pose.apply_moves(&[(BACKGROUND_SLIDER, 9.0)]);
    assert_eq!(pose.tint, 9);
    assert_eq!(
        (
            pose.pitch,
            pose.rotation,
            pose.distance,
            pose.x,
            pose.z,
            pose.expression,
            pose.light
        ),
        (
            before.pitch,
            before.rotation,
            before.distance,
            before.x,
            before.z,
            before.expression,
            before.light
        )
    );
}

/// SetPortraitBackground (0x007FF450) calls no CCCreature::RenderPortrait (0x0069ED50), unlike the six other
/// portrait setters: the Background slider moved alone asks for no new picture, and moved with another only that
/// other does.
#[test]
fn moving_the_background_slider_alone_does_not_render_the_portrait_again() {
    let mut tree = Tree::default();
    tree.appearance.sliders = vec![slider(BACKGROUND_SLIDER, 1.0), slider(0x39, 0.0)];
    tree.written
        .insert("GUICharGen.AppearanceSliders.0.Value".into(), "5".into());
    assert_eq!(
        paper_moves(&tree),
        vec![(BACKGROUND_SLIDER, 5.0)],
        "the backdrop is still a paper move"
    );
    assert!(rendering_moves(paper_moves(&tree)).is_empty());
    let before = rendering_moves(paper_moves(&tree));
    tree.written
        .insert("GUICharGen.AppearanceSliders.0.Value".into(), "6".into());
    assert_eq!(
        rendering_moves(paper_moves(&tree)),
        before,
        "another backdrop: still no render"
    );
    tree.written
        .insert("GUICharGen.AppearanceSliders.1.Value".into(), "0.1".into());
    assert_eq!(rendering_moves(paper_moves(&tree)), vec![(0x39, 0.1)]);
}
