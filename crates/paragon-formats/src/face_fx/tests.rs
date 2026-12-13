use super::*;

struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    fn new(magic: [u8; 4]) -> Self {
        Self { buf: magic.to_vec() }
    }

    fn u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn string(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.buf.extend_from_slice(s.as_bytes());
    }

    fn header(&mut self, versions: &[(&str, u16)], names: &[&str]) {
        self.u32(ARCHIVE_VERSION);
        self.string("Bioware Edmonton");
        self.string("Dragon Age");
        self.u32(1);
        self.u16(1);
        self.u32(1); // 1 bucket
        self.u32(0); // bucket hash
        self.u32(versions.len() as u32);
        for &(class, ver) in versions {
            self.string(class);
            self.u16(ver);
        }
        self.u32(names.len() as u32);
        for &name in names {
            self.string(name);
        }
    }
}

#[test]
fn header_errors_name_the_start_of_the_failed_read() {
    for (bytes, at, what) in [
        (b"BAD!".as_slice(), 0, "FaceFX magic"),
        (b"BIO", 0, "FaceFX magic"),
        (b"FACE\x01\x02", 4, "FaceFX archive version"),
    ] {
        let error = read_anim_set(bytes).unwrap_err();
        assert_eq!((error.at, error.what), (at, what));
    }
    let mut w = Writer::new(*b"BIOE");
    w.u32(ARCHIVE_VERSION);
    w.u32(u32::MAX);
    let error = read_anim_set(&w.buf).unwrap_err();
    assert_eq!((error.at, error.what), (8, "FaceFX licensee"));
}

#[test]
fn reads_anim_set_and_evaluates_curves() {
    let mut w = Writer::new(*b"BIOE");
    w.header(
        &[
            ("FxAnimSet", 0),
            ("FxAnim", 6),
            ("FxAnimCurve", 1),
            ("FxAnimGroup", 0),
            ("FxName", 1),
        ],
        &["100007_m", "Default", "line1", "open"],
    );
    w.u32(0); // set name
    w.u32(0); // second_slot
    w.u32(1); // 1 group
    w.u32(1); // group name
    w.u32(1); // 1 anim
    w.u32(2); // anim name
    w.u32(1); // 1 curve
    w.u32(3); // curve nodeName = "open"
    w.u32(Interpolation::Linear as u32);
    w.u32(2); // total keys
    // key 0: t=0, v=0
    w.f32(0.0);
    w.f32(0.0);
    w.f32(0.0);
    w.f32(0.0);
    // key 1: t=1, v=1
    w.f32(1.0);
    w.f32(1.0);
    w.f32(0.0);
    w.f32(0.0);
    let counts_at = w.buf.len();
    w.u32(1); // counts len
    w.u32(2); // curve 0 has 2 keys
    w.f32(0.1); // blendIn
    w.f32(0.2); // blendOut
    w.u32(0); // boneWeights
    w.string("a\0b");
    w.string("");
    w.u32(0xFFFF_FFFF);

    let set = read_anim_set(&w.buf).expect("anim set");
    assert_eq!(set.name, "100007_m");
    assert_eq!(set.groups.len(), 1);
    let anim = &set.groups[0].anims[0];
    assert_eq!(anim.reserved1, "a\0b");
    assert_eq!(anim.end_time(), 1.0);
    assert_eq!(anim.curves[0].evaluate(-1.0), 0.0);
    assert_eq!(anim.curves[0].evaluate(0.5), 0.5);
    assert_eq!(anim.curves[0].evaluate(2.0), 1.0);

    for (at, value, error_at, what) in [
        (counts_at, 0_u32, counts_at, "FaceFX key count mismatch"),
        (counts_at + 4, 3, counts_at + 4, "FaceFX curve key slice past pool"),
        (counts_at + 4, 1, counts_at + 8, "FaceFX unused keys in pool"),
    ] {
        let mut bad = w.buf.clone();
        bad[at..at + 4].copy_from_slice(&value.to_le_bytes());
        let error = read_anim_set(&bad).unwrap_err();
        assert_eq!((error.at, error.what), (error_at, what));
    }

    // Trailing bytes must be refused.
    let mut bad = w.buf;
    bad.push(0);
    assert!(read_anim_set(&bad).is_err());
}

#[test]
fn reads_actor_with_face_magic_and_evaluates_graph_and_bones() {
    let mut w = Writer::new(*b"FACE");
    w.header(
        &[
            ("FxActor", 3),
            ("FxMasterBoneList", 2),
            ("FxBone", 0),
            ("FxCompiledFaceGraph", 0),
            ("FxAnimGroup", 0),
            ("FxName", 1),
            ("FxLinkFnParameters", 1),
        ],
        &[
            "humanmale",
            "Jaw",
            "open",
            "jaw_bone",
            "emo",
            "Material parameter index",
            "Default",
        ],
    );
    w.u32(0); // actor name
    w.u32(0); // second_slot
    // 1 master bone
    w.u32(1);
    w.u32(1); // bone name "Jaw"
    for f in [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0] {
        w.f32(f);
    }
    for f in [1.0, 0.0, 0.0, 0.0] {
        w.f32(f); // conjugate
    }
    w.u32(0); // unknown_index
    w.f32(1.0); // unknown_float
    w.u32(1); // 1 pose
    w.u32(1); // node_index = 1 ("jaw_bone")
    w.u32(1); // pose bone name "Jaw"
    for f in [10.0, 20.0, 30.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] {
        w.f32(f);
    }
    // 3 nodes: 0 = "open" (combiner), 1 = "jaw_bone" (bone target), 2 = "emo" (material target)
    w.u32(3);
    // node 0: open
    w.u32(0);
    w.u32(2);
    w.f32(0.0);
    w.f32(0.0);
    w.f32(1.0);
    w.f32(1.0);
    w.u32(0); // sum
    w.u32(0); // links
    w.u32(0); // props
    // node 1: jaw_bone <- linear(2.0) from node 0
    w.u32(4);
    w.u32(3);
    w.f32(0.0);
    w.f32(0.0);
    w.f32(1.0);
    w.f32(1.0);
    w.u32(0); // sum
    w.u32(1); // 1 link
    w.u32(0); // input_node = 0
    w.u32(1); // linear
    w.u32(1); // 1 param
    w.f32(2.0);
    w.u32(0); // props
    // node 2: emo (type 8) <- linear(1.0) from node 0, user property "Material parameter index" b=3
    w.u32(8);
    w.u32(4);
    w.f32(0.0);
    w.f32(0.0);
    w.f32(1.0);
    w.f32(1.0);
    w.u32(0);
    w.u32(1);
    w.u32(0);
    w.u32(1);
    w.u32(0);
    w.u32(1); // 1 user prop
    w.u32(5); // "Material parameter index"
    w.u32(0);
    w.u32(3); // slot 3
    w.f32(0.0);
    w.u32(0); // strings
    // node map: 1 bucket with 1 entry
    w.u32(1);
    w.u32(0);
    w.u32(1);
    w.string("open");
    w.u32(0);
    // default group
    w.u32(6);
    w.u32(0);
    // groups
    w.u32(0);
    // phonemes
    w.u32(0);
    w.u32(0);

    let actor = read_actor(&w.buf).expect("actor");
    assert_eq!(actor.name, "humanmale");
    assert_eq!(actor.node_index("open"), Some(0));

    let anim = Anim {
        curves: vec![AnimCurve {
            node_name: "open".into(),
            interpolation: Interpolation::Linear as u32,
            keys: vec![AnimKey {
                time: 0.0,
                value: 0.25,
                slope_in: 0.0,
                slope_out: 0.0,
            }],
        }],
        ..Anim::default()
    };

    let state = evaluate(&actor, &anim, 0.0);
    assert_eq!(state.node_values, vec![0.25, 0.5, 0.25]);
    assert_eq!(state.emotion_weights[3], 0.25);
    assert_eq!(state.bones.len(), 1);
    assert_eq!(state.bones[0].position, [5.0, 10.0, 15.0]);
    assert_eq!(state.bones[0].position_delta, [0.05, 0.15, 0.10]);
}

#[test]
fn graph_links_see_only_evaluated_nodes() {
    let link = |input_node| FaceGraphLink {
        input_node,
        function_id: 1,
        parameters: vec![1.0, 0.0],
    };
    let actor = Actor {
        nodes: vec![
            FaceGraphNode {
                name: "first".to_owned(),
                max: 10.0,
                links: vec![link(0), link(1)],
                ..FaceGraphNode::default()
            },
            FaceGraphNode {
                name: "second".to_owned(),
                max: 10.0,
                links: vec![link(0)],
                ..FaceGraphNode::default()
            },
        ],
        ..Actor::default()
    };
    let curve = |name: &str, value| AnimCurve {
        node_name: name.to_owned(),
        keys: vec![AnimKey {
            value,
            ..AnimKey::default()
        }],
        ..AnimCurve::default()
    };
    let anim = Anim {
        curves: vec![curve("first", 2.0), curve("second", 3.0)],
        ..Anim::default()
    };
    assert_eq!(evaluate_graph(&actor, &anim, 0.0), [2.0, 5.0]);
}

#[test]
fn link_functions_match_facefx_definitions() {
    assert_eq!(link_function(1, &[2.0, 3.0], 4.0), 11.0);
    assert_eq!(link_function(2, &[1.0], -2.0), -4.0);
    assert_eq!(link_function(3, &[2.0], -2.0), -16.0);
    assert_eq!(link_function(4, &[1.0], -4.0), -2.0);
    assert_eq!(link_function(5, &[], 3.0), -3.0);
    assert_eq!(link_function(6, &[], 0.0), 0.0);
    assert_eq!(link_function(6, &[], 4.0), 0.25);
    assert_eq!(link_function(7, &[], 0.5), 1.0);
    assert_eq!(link_function(7, &[], 2.0), 0.5);
    assert_eq!(link_function(8, &[0.7], 99.0), 0.7);
    assert_eq!(link_function(10, &[2.0, 1.0, 0.5, 1.0], 3.0), 4.5);
    assert_eq!(link_function(10, &[2.0, 1.0, 0.5, 1.0], 0.0), 0.5);
    assert_eq!(link_function(9, &[], 1.0), 0.0);
    assert_eq!(link_function(99, &[], 1.0), 0.0);
}
