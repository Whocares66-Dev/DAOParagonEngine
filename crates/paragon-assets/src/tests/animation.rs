mod sample_rotation_keys_tests {
    //! `AnimClip::SampleRotationKeys` (0x00A38D20), as a cut's travel samples its orientation keys
    //! ([`crate::gad_keys_orientation_at`]): keys of (time, x, y, z, w).
    use crate::gad_keys_orientation_at;

    const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

    /// A turn of `degrees` about y as (x, y, z, w).
    fn about_y(degrees: f32) -> [f32; 4] {
        let half = degrees.to_radians() / 2.0;
        [0.0, half.sin(), 0.0, half.cos()]
    }

    /// The orientation sampled at `time` into the clip from keys of (time, quaternion).
    fn sample(keys: &[(f32, [f32; 4])], time: f32) -> [f32; 4] {
        let keys: Vec<[f32; 5]> = keys.iter().map(|&(t, [x, y, z, w])| [t, x, y, z, w]).collect();
        gad_keys_orientation_at(&keys, time).expect("orientation keys sample")
    }

    fn assert_near(got: [f32; 4], want: [f32; 4], what: &str) {
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-5, "{what}: {got:?} is not {want:?}");
        }
    }

    /// 0x00A38D36: a first key later than the time answers the first key's value, unblended.
    #[test]
    fn a_time_before_the_first_key_answers_the_first_key() {
        let keys = [(2.0, about_y(30.0)), (4.0, about_y(90.0))];
        assert_near(sample(&keys, 1.0), about_y(30.0), "before the first");
        assert_near(sample(&keys, -5.0), about_y(30.0), "well before the first");
    }

    /// 0x00A38D3C: one key answers itself before, on and after its time.
    #[test]
    fn a_single_key_answers_itself_at_any_time() {
        let keys = [(1.0, about_y(45.0))];
        for time in [0.0, 1.0, 3.0] {
            assert_near(sample(&keys, time), about_y(45.0), &format!("time {time}"));
        }
    }

    /// 0x00A38D55 to 0x00A38D7C: no key after the time leaves the walk on the last key, whose value is answered.
    #[test]
    fn a_time_at_or_after_the_last_key_answers_the_last_key() {
        let keys = [(0.0, IDENTITY), (1.0, about_y(45.0)), (2.0, about_y(90.0))];
        assert_near(sample(&keys, 2.0), about_y(90.0), "on the last");
        assert_near(sample(&keys, 7.0), about_y(90.0), "after the last");
    }

    /// `InterpolateRotationKeys` (0x00A38BF0): the slerp from the earlier key at (time - t0) / (t1 - t0).
    #[test]
    fn a_time_between_keys_slerps_by_the_fraction_of_the_span() {
        let keys = [(2.0, IDENTITY), (6.0, about_y(90.0))];
        assert_near(sample(&keys, 3.0), about_y(22.5), "a quarter of the way");
        assert_near(sample(&keys, 4.0), about_y(45.0), "half the way");
    }

    /// 0x00A38D5B: the later key is the first strictly after the time, so a time on a key answers that key.
    #[test]
    fn a_time_on_a_key_answers_that_key() {
        let keys = [(0.0, IDENTITY), (1.0, about_y(90.0)), (2.0, about_y(180.0))];
        assert_near(sample(&keys, 0.0), IDENTITY, "on the first");
        assert_near(sample(&keys, 1.0), about_y(90.0), "on an inner key");
    }

    /// 0x00A38C1A to 0x00A38C39: a dot below 0 negates the later key, so the blend takes the short way round.
    #[test]
    fn a_later_key_on_the_far_side_is_negated_for_the_short_way() {
        let [x, y, z, w] = about_y(90.0);
        let keys = [(0.0, IDENTITY), (1.0, [-x, -y, -z, -w])];
        assert_near(sample(&keys, 0.5), about_y(45.0), "the short way to the same turn");
    }

    /// 0x00A38C2A: the JP takes a dot of exactly 0 as not below 0, so the later key is blended as written.
    #[test]
    fn a_dot_of_exactly_zero_is_not_negated() {
        let keys = [(0.0, IDENTITY), (1.0, [0.0, 1.0, 0.0, 0.0])];
        assert_near(sample(&keys, 0.5), about_y(90.0), "half of the half turn as written");
    }
}

#[cfg(test)]
mod sample_vector_keys_tests {
    //! `AnimClip::SampleVectorKeys` (0x00A38DE0), as a cut's travel samples its position keys
    //! ([`crate::gad_keys_position_at`]): keys of (time, x, y, z).
    use crate::gad_keys_position_at;

    /// The position sampled at `time` into the clip from keys of (time, position).
    fn sample(keys: &[(f32, [f32; 3])], time: f32) -> [f32; 3] {
        let keys: Vec<[f32; 4]> = keys.iter().map(|&(t, [x, y, z])| [t, x, y, z]).collect();
        gad_keys_position_at(&keys, time).expect("position keys sample")
    }

    fn assert_near(got: [f32; 3], want: [f32; 3], what: &str) {
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-5, "{what}: {got:?} is not {want:?}");
        }
    }

    /// 0x00A38DFA: a first key later than the time answers the first key's value, unblended.
    #[test]
    fn a_time_before_the_first_key_answers_the_first_key() {
        let keys = [(2.0, [1.0, 2.0, 3.0]), (4.0, [5.0, 6.0, 7.0])];
        assert_near(sample(&keys, 1.0), [1.0, 2.0, 3.0], "before the first");
        assert_near(sample(&keys, -5.0), [1.0, 2.0, 3.0], "well before the first");
    }

    /// 0x00A38DFF: one key answers itself before, on and after its time.
    #[test]
    fn a_single_key_answers_itself_at_any_time() {
        let keys = [(1.0, [4.0, -2.0, 0.5])];
        for time in [0.0, 1.0, 3.0] {
            assert_near(sample(&keys, time), [4.0, -2.0, 0.5], &format!("time {time}"));
        }
    }

    /// 0x00A38E18 to 0x00A38E3E: no key after the time leaves the walk on the last key, whose value is answered.
    #[test]
    fn a_time_at_or_after_the_last_key_answers_the_last_key() {
        let keys = [(0.0, [0.0, 0.0, 0.0]), (1.0, [1.0, 0.0, 0.0]), (2.0, [3.0, 4.0, 5.0])];
        assert_near(sample(&keys, 2.0), [3.0, 4.0, 5.0], "on the last");
        assert_near(sample(&keys, 7.0), [3.0, 4.0, 5.0], "after the last");
    }

    /// `InterpolateVectorKeys` (0x00A38C60): ((t1 - time) v0 + (time - t0) v1) / (t1 - t0), each axis on its own.
    #[test]
    fn a_time_between_keys_blends_in_a_straight_line() {
        let keys = [(2.0, [0.0, 10.0, -4.0]), (6.0, [8.0, 2.0, 4.0])];
        assert_near(sample(&keys, 3.0), [2.0, 8.0, -2.0], "a quarter of the way");
        assert_near(sample(&keys, 4.0), [4.0, 6.0, 0.0], "half the way");
    }

    /// 0x00A38E1E: the later key is the first strictly after the time, so a time on a key answers that key.
    #[test]
    fn a_time_on_a_key_answers_that_key() {
        let keys = [(0.0, [1.0, 1.0, 1.0]), (1.0, [2.0, 3.0, 4.0]), (2.0, [9.0, 9.0, 9.0])];
        assert_near(sample(&keys, 0.0), [1.0, 1.0, 1.0], "on the first");
        assert_near(sample(&keys, 1.0), [2.0, 3.0, 4.0], "on an inner key");
    }

    /// 0x00A38C60 has no dot test (unlike `InterpolateRotationKeys` 0x00A38BF0): opposite keys blend through the
    /// origin.
    #[test]
    fn opposite_keys_blend_through_the_origin_unflipped() {
        let keys = [(0.0, [1.0, 2.0, 3.0]), (1.0, [-1.0, -2.0, -3.0])];
        assert_near(sample(&keys, 0.5), [0.0, 0.0, 0.0], "halfway");
        assert_near(sample(&keys, 0.75), [-0.5, -1.0, -1.5], "three quarters");
    }
}

#[cfg(test)]
mod grid_clearance_tests {
    use crate::game_types::DEFAULT_CLEARANCE;
    use crate::get_clearance;

    /// `Grid::GetClearance` (0x00A46830): with columns and rows both above 0 the stored +0x34 is answered as written,
    /// 0.0 and values above 1.0 included (0x00A4685E).
    #[test]
    fn a_grid_with_columns_and_rows_answers_its_stored_clearance() {
        assert_eq!(get_clearance(4, 4, 0.5), 0.5);
        assert_eq!(get_clearance(1, 1, 0.0), 0.0);
        assert_eq!(get_clearance(4, 2, 2.5), 2.5);
    }

    /// `Grid::GetClearance` (0x00A46830): columns of 0 or fewer (the signed `JLE` at 0x00A46856) answer the 1.0 of the
    /// `FLD1`, whatever is stored.
    #[test]
    fn a_grid_without_positive_columns_answers_one() {
        assert_eq!(get_clearance(0, 4, 0.5), DEFAULT_CLEARANCE);
        assert_eq!(get_clearance(-1, 4, 0.5), DEFAULT_CLEARANCE);
        assert_eq!(get_clearance(i32::MIN, 4, 2.5), DEFAULT_CLEARANCE);
        assert_eq!(DEFAULT_CLEARANCE, 1.0);
    }

    /// `Grid::GetClearance` (0x00A46830): rows of 0 or fewer (the signed `JLE` at 0x00A4685C) answer the 1.0 of the
    /// `FLD1`, whatever is stored.
    #[test]
    fn a_grid_without_positive_rows_answers_one() {
        assert_eq!(get_clearance(4, 0, 0.5), DEFAULT_CLEARANCE);
        assert_eq!(get_clearance(4, -1, 0.0), DEFAULT_CLEARANCE);
        assert_eq!(get_clearance(0, 0, 2.5), DEFAULT_CLEARANCE);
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
