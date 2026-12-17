use crate::{gad_keys_orientation_at, gad_keys_position_at, get_clearance};

/// A step holds the old pose exactly at the upper bound; `Curve::ValueAt` (0x007D2440) tests strictly.
#[test]
fn a_step_curve_changes_only_inside_the_snap_window() {
    let key = |time, value| crate::CurveVertex {
        time,
        value,
        transition: 2,
        ..Default::default()
    };
    let keys = [key(0.0, 1.0), key(2.0001, 9.0)];
    assert_eq!(crate::curve_value_at(0.0, keys, 2.0), 1.0);
    assert_eq!(crate::curve_value_at(0.0, keys, 2.0_f32.next_up()), 9.0);
}

/// A turn of `degrees` about y as (x, y, z, w).
fn about_y(degrees: f32) -> [f32; 4] {
    let half = degrees.to_radians() / 2.0;
    [0.0, half.sin(), 0.0, half.cos()]
}

fn assert_near<const N: usize>(got: [f32; N], want: [f32; N], time: f32) {
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < 1e-5, "time {time}: {got:?} is not {want:?}");
    }
}

/// AnimClip::SampleRotationKeys (0x00A38D20) clamps at both ends. Between keys,
/// InterpolateRotationKeys (0x00A38BF0) takes the short arc, negating only for a negative dot.
#[test]
fn rotation_samples_clamp_or_slerp_along_the_short_arc() {
    let key = |time, degrees| {
        let [x, y, z, w] = about_y(degrees);
        [time, x, y, z, w]
    };
    let before = [key(2., 30.), key(4., 90.)];
    let single = [key(1., 45.)];
    let after = [key(0., 0.), key(1., 45.), key(2., 90.)];
    let span = [key(2., 0.), key(6., 90.)];
    let on_key = [key(0., 0.), key(1., 90.), key(2., 180.)];
    let [x, y, z, w] = about_y(90.);
    let far = [key(0., 0.), [1., -x, -y, -z, -w]];
    let perpendicular = [key(0., 0.), [1., 0., 1., 0., 0.]];
    for (keys, time, degrees) in [
        (&before[..], 1., 30.),
        (&before, -5., 30.),
        (&single, 0., 45.),
        (&single, 1., 45.),
        (&single, 3., 45.),
        (&after, 2., 90.),
        (&after, 7., 90.),
        (&span, 3., 22.5),
        (&span, 4., 45.),
        (&on_key, 0., 0.),
        (&on_key, 1., 90.),
        (&far, 0.5, 45.),
        (&perpendicular, 0.5, 90.),
    ] {
        assert_near(
            gad_keys_orientation_at(keys, time).expect("rotation"),
            about_y(degrees),
            time,
        );
    }
}

/// AnimClip::SampleVectorKeys (0x00A38DE0) clamps at both ends. InterpolateVectorKeys
/// (0x00A38C60) blends linearly even when the endpoints are opposite.
#[test]
fn position_samples_clamp_or_interpolate_each_axis() {
    let before = [[2., 1., 2., 3.], [4., 5., 6., 7.]];
    let single = [[1., 4., -2., 0.5]];
    let after = [[0., 0., 0., 0.], [1., 1., 0., 0.], [2., 3., 4., 5.]];
    let span = [[2., 0., 10., -4.], [6., 8., 2., 4.]];
    let on_key = [[0., 1., 1., 1.], [1., 2., 3., 4.], [2., 9., 9., 9.]];
    let opposite = [[0., 1., 2., 3.], [1., -1., -2., -3.]];
    for (keys, time, expected) in [
        (&before[..], 1., [1., 2., 3.]),
        (&before, -5., [1., 2., 3.]),
        (&single, 0., [4., -2., 0.5]),
        (&single, 1., [4., -2., 0.5]),
        (&single, 3., [4., -2., 0.5]),
        (&after, 2., [3., 4., 5.]),
        (&after, 7., [3., 4., 5.]),
        (&span, 3., [2., 8., -2.]),
        (&span, 4., [4., 6., 0.]),
        (&on_key, 0., [1., 1., 1.]),
        (&on_key, 1., [2., 3., 4.]),
        (&opposite, 0.5, [0., 0., 0.]),
        (&opposite, 0.75, [-0.5, -1., -1.5]),
    ] {
        assert_near(gad_keys_position_at(keys, time).expect("position"), expected, time);
    }
}

/// Pathfinding::World::GetClearance (0x00A46830) returns 1 unless both signed dimensions are positive.
#[test]
fn only_a_grid_with_cells_uses_its_stored_clearance() {
    for (columns, rows, stored, expected) in [
        (4, 4, 0.5, 0.5),
        (1, 1, 0.0, 0.0),
        (4, 2, 2.5, 2.5),
        (0, 4, 0.5, 1.0),
        (-1, 4, 0.5, 1.0),
        (i32::MIN, 4, 2.5, 1.0),
        (4, 0, 0.5, 1.0),
        (4, -1, 0.0, 1.0),
        (0, 0, 2.5, 1.0),
    ] {
        assert_eq!(get_clearance(columns, rows, stored), expected, "{columns} by {rows}");
    }
}

mod room_anim_tree_tests {
    //! A room's animation tree (core's anb::RoomTreeOf), as room model creation (0x0053A510) plays a placed model's
    //! DefaultAnimation from its BlendTreeName + ".anb".
    use crate::{RoomAnimNode, RoomAnimTree};

    /// Fixture: Redcliffe's water-wheel room's tree as the game ships it (lak100d_4_4_0.anb), with a third node added
    /// that plays once at half speed, to tell Speed and NoLoop from their defaults.
    const TREE: &str = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        "\r\n<!-- Exported by EditorLvl --><ModelAnimationTree Name=\"lak100d_4_4_0\">\r\n",
        "\t<AnimationTree Name=\"VectorBlend\" Type=\"Vector3\">\r\n",
        "\t\t<AnimationNode Name=\"RootAnimationNode\" WeightType=\"Dynamic\" StartWeight=\"1.0\" EndWeight=\"1.0\" ",
        "Speed=\"1.0\">\r\n",
        "\t\t\t<AnimationNode Name=\"FHE_WtrWhl_0.Turn\" WeightType=\"Dynamic\" StartWeight=\"1.0\" EndWeight=\"1.0\" ",
        "Speed=\"1.0\" NoLoop=\"False\" Animation=\"FHE_WtrWhl_0.Turn.ani\"/>\r\n",
        "\t\t\t<AnimationNode Name=\"prp_rowboat01_0.boat\" WeightType=\"Dynamic\" StartWeight=\"1.0\" EndWeight=\"1.0\" ",
        "Speed=\"1.0\" NoLoop=\"False\" Animation=\"prp_rowboat01_0.boat.ani\"/>\r\n",
        "\t\t\t<AnimationNode Name=\"once\" WeightType=\"Dynamic\" StartWeight=\"1.0\" EndWeight=\"1.0\" ",
        "Speed=\"0.5\" NoLoop=\"True\" Animation=\"once.ani\"/>\r\n",
        "\t\t</AnimationNode>\r\n\t</AnimationTree>\r\n</ModelAnimationTree>"
    );

    /// A placed model's DefaultAnimation names its node in any case, and the node gives its clip, its Speed and whether
    /// it loops.
    #[test]
    fn a_default_animation_finds_its_node_in_any_case() {
        let tree = RoomAnimTree::parse(TREE.as_bytes()).expect("a room tree");
        let wheel = RoomAnimNode {
            clip: "FHE_WtrWhl_0.Turn.ani".into(),
            speed: 1.0,
            no_loop: false,
        };
        assert_eq!(tree.find("fhe_wtrwhl_0.turn"), Some(wheel));
        let once = tree.find("ONCE").expect("the node that plays once");
        assert_eq!((once.clip.as_str(), once.speed, once.no_loop), ("once.ani", 0.5, true));
    }

    /// A node with no clip of its own (the tree's root, which holds the others) is no animation to play, and a name no
    /// node has finds none.
    #[test]
    fn a_node_without_a_clip_or_a_name_not_there_is_none() {
        let tree = RoomAnimTree::parse(TREE.as_bytes()).expect("a room tree");
        assert_eq!(tree.find("RootAnimationNode"), None);
        assert_eq!(tree.find("fhec_windmillwhl_0.wind"), None);
    }

    /// Text that is no ModelAnimationTree is refused, rather than taken as a tree with no nodes.
    #[test]
    fn text_that_is_no_room_tree_is_refused() {
        assert!(RoomAnimTree::parse(b"<MaterialObject Name=\"x\"/>").is_err());
    }
}
