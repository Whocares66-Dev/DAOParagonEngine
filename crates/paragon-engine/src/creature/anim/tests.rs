use bevy::animation::{AnimatedBy, AnimationTargetId};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::{Clip, ClipChannel};
use paragon_core::animation::clip_set::Sampling;

use super::cache::{fit_key, rest_key};
use super::*;

fn edges(graph: &AnimationGraph) -> Vec<(AnimationNodeIndex, AnimationNodeIndex)> {
    graph
        .graph
        .edge_indices()
        .filter_map(|e| graph.graph.edge_endpoints(e))
        .collect()
}

/// A clip of `channels` a second long, played as it is: neither additive nor an override, its file's scale taken.
fn clip(channels: Vec<ClipChannel>) -> Clip {
    Clip {
        length: 1.0,
        additive: false,
        is_override: false,
        ignore_scale: false,
        channels,
    }
}

/// A clip that is never loaded, sampled as `sampling`.
fn unloaded(sampling: Sampling) -> (Handle<AnimationClip>, Sampling) {
    (Handle::default(), sampling)
}

/// An app that plays Bevy's animation.
fn animation_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), bevy::animation::AnimationPlugin));
    app
}

/// A clip flagged additive hangs on the additive layer, the others on the base's, and none from the root (#414).
#[test]
fn a_flagged_clip_is_on_the_additive_layer() {
    let clips = [unloaded(Sampling::Normal), unloaded(Sampling::Additive)];
    let CreatureGraph {
        graph, layers, nodes, ..
    } = creature_graph(Some(unloaded(Sampling::Normal)), clips);
    let edges = edges(&graph);
    assert!(edges.contains(&(layers.base, nodes[0])) && edges.contains(&(layers.add, nodes[1])));
    assert!(!edges.contains(&(graph.root, nodes[0])) && !edges.contains(&(graph.root, nodes[1])));
    assert!(edges.contains(&(graph.root, layers.add)) && edges.contains(&(layers.add, layers.over)));
    assert!(edges.contains(&(layers.over, layers.base)));
}

/// A clip flagged override (AnimationIsOverride, ModelAnimation +0x2C) is the override list's (0x008149D0), not the
/// normal tree's: it hangs on the override layer, beside the normal layer and blended after it (Bevy blends a node's
/// children by index, and the normal layer is made first), so its weight replaces the normal pose rather than being
/// a ratio of it (#473). Its node is recorded as an override's, whose weight the clip set plays as the override
/// share, and a creature's graph weighs its override clips by their nodes.
#[test]
fn a_clip_flagged_override_is_on_the_override_layer_after_the_normal_one() {
    let clips = [
        unloaded(Sampling::Override),
        unloaded(Sampling::Normal),
        unloaded(Sampling::Additive),
    ];
    let CreatureGraph {
        graph,
        layers,
        nodes,
        kinds,
        ..
    } = creature_graph(Some(unloaded(Sampling::Normal)), clips);
    let edges = edges(&graph);
    assert_eq!(layers.overrides_mix, Some(layers.over));
    assert!(
        edges.contains(&(layers.over, nodes[0])),
        "the override clip hangs on the override layer, beside the normal one"
    );
    assert!(
        !edges.contains(&(layers.base, nodes[0])),
        "not in the normal tree's ratio"
    );
    assert!(edges.contains(&(layers.base, nodes[1])));
    assert!(
        layers.base.index() < nodes[0].index(),
        "the normal layer is blended before the override clips"
    );
    assert_eq!(
        nodes.iter().map(|&n| kinds.of(n)).collect::<Vec<_>>(),
        [Sampling::Override, Sampling::Normal, Sampling::Additive]
    );
}

/// A creature whose trees have no pause clip still has its graph: every other clip has its node under its layer,
/// and its pause is a node with no clip under the base layer, so playing it poses nothing. The exe's creature plays
/// its rows whatever its trees hold (`CCCreature::AnimationStepLength` 0x006957A0 tests only for the model's
/// AnimBase); #504.
#[test]
fn a_creature_without_a_pause_clip_keeps_its_other_rows() {
    let clips = [unloaded(Sampling::Normal), unloaded(Sampling::Additive)];
    let made = creature_graph(None, clips);
    assert_eq!(made.nodes.len(), 2, "a node for each of its other clips");
    let edges = edges(&made.graph);
    assert!(edges.contains(&(made.layers.base, made.nodes[0])));
    assert!(edges.contains(&(made.layers.add, made.nodes[1])));
    assert!(
        edges.contains(&(made.layers.base, made.pause)),
        "the pause hangs on the base layer"
    );
    assert!(!made.nodes.contains(&made.pause), "the pause is its own node");
    assert!(
        matches!(
            made.graph.get(made.pause).map(|n| &n.node_type),
            Some(bevy::animation::graph::AnimationNodeType::Blend)
        ),
        "the missing pause plays no clip"
    );
    assert!(
        !edges.iter().any(|&(from, _)| from == made.pause),
        "nothing hangs under the missing pause"
    );
}

/// A creature whose trees have a pause clip plays that clip as its pause, on its flag's layer.
#[test]
fn a_creatures_pause_clip_is_its_pause() {
    let made = creature_graph(Some(unloaded(Sampling::Normal)), std::iter::empty());
    assert!(made.nodes.is_empty());
    assert!(matches!(
        made.graph.get(made.pause).map(|n| &n.node_type),
        Some(bevy::animation::graph::AnimationNodeType::Clip(_))
    ));
    let edges = edges(&made.graph);
    assert!(edges.contains(&(made.layers.base, made.pause)));
}

/// The same rotation within rounding, by component (`q` and `-q` alike). Not by `angle_between`: its arccosine of a
/// dot within an f32 step of 1 is already some 5e-4, so one step of rounding failed a 1e-4 bound (train 184643).
fn near(a: Quat, b: Quat) -> bool {
    a.abs_diff_eq(b, 1e-5) || a.abs_diff_eq(-b, 1e-5)
}

/// A clip whose track for a bone has no keys adds nothing to it (0x00544689-0x00544693): its Bevy form has no curve
/// for the bone, so the bone is not among the clip's inputs.
#[test]
fn a_track_without_keys_adds_nothing_to_its_bone() {
    let mut empty = channel("bone_a", "rotation", true);
    empty.keys.clear();
    let clip = Clip {
        additive: true,
        ..clip(vec![empty, channel("bone_b", "rotation", true)])
    };
    let made = bevy_clip(&clip, &HashMap::default());
    assert!(made.curves_for_target(target_of("bone_a")).is_none());
    assert!(made.curves_for_target(target_of("bone_b")).is_some());
}

/// A clip of rotation tracks holding `turns` (by bone) the whole of a second.
fn held_clip(turns: &[(&str, Quat)]) -> AnimationClip {
    let channels = turns.iter().map(|(node, q)| held(node, true, q.to_array())).collect();
    bevy_clip(&clip(channels), &HashMap::default())
}

/// A creature's graph played through Bevy's player: a normal clip poses two bones, and two additive clips that key
/// only the first go on its pose in their order, each at its weight on the left (0x00544620 called by 0x00545020 on
/// the normal layer's result); the bone they do not key keeps the normal pose.
#[test]
fn the_additive_layer_puts_its_clips_on_the_pose_in_order() {
    let pose = Quat::from_rotation_y(0.6);
    let first = Quat::from_rotation_x(0.8);
    let second = Quat::from_rotation_z(0.5);
    let half = Quat::from_rotation_x(0.4);
    let quarter = Quat::from_rotation_z(0.25);
    for (weights, expected) in [
        (&[][..], pose),
        (&[0.0], pose),
        (&[super::sampling::MIN_WEIGHT], pose),
        (&[0.5], half * pose),
        (&[1.0], first * pose),
        (&[1.0, 0.5], quarter * first * pose),
    ] {
        let mut app = animation_app();
        let mut clips = app.world_mut().resource_mut::<Assets<AnimationClip>>();
        let base = clips.add(held_clip(&[("bone", pose), ("other", pose)]));
        let a = clips.add(held_clip(&[("bone", first)]));
        let b = clips.add(held_clip(&[("bone", second)]));
        let made = creature_graph(
            Some((base, Sampling::Normal)),
            [a, b]
                .into_iter()
                .take(weights.len())
                .map(|clip| (clip, Sampling::Additive)),
        );
        let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(made.graph);
        let mut player = AnimationPlayer::default();
        player.play(made.pause).repeat();
        for (i, &weight) in weights.iter().enumerate() {
            player.play(made.nodes[i]).repeat().set_weight(weight);
        }
        let creature = app.world_mut().spawn((player, AnimationGraphHandle(graph))).id();
        let mut bone = |name: &str| {
            app.world_mut()
                .spawn((target_of(name), AnimatedBy(creature), Transform::default()))
                .id()
        };
        let (keyed, other) = (bone("bone"), bone("other"));
        for _ in 0..3 {
            app.update();
        }
        let rotation = |e: Entity| app.world().get::<Transform>(e).unwrap().rotation;
        assert!(
            near(rotation(keyed), expected),
            "{weights:?}: {:?} vs {expected:?}",
            rotation(keyed)
        );
        assert!(near(rotation(other), pose), "{weights:?}: {:?}", rotation(other));
    }
}

/// A track holding `value` (a rotation, or a translation's delta) the whole of a second.
fn held(node: &str, rotation: bool, value: [f32; 4]) -> ClipChannel {
    ClipChannel {
        node: node.into(),
        what: if rotation { "rotation" } else { "translation" }.into(),
        is_rotation: rotation,
        keys: vec![(0.0, value), (1.0, value)],
    }
}

/// The model's nodes `bones` (name and transform) after the clip of `channels`, made for the rest `rest`, plays on
/// them through Bevy's player, as level.rs binds a model's nodes (by [`target_of`] their name).
fn bind_and_play(
    channels: Vec<ClipChannel>,
    rest: &HashMap<String, Vec3>,
    bones: &[(&str, Transform)],
) -> Vec<Transform> {
    play_on_figure(channels, rest, bones, Vec3::ONE, false)
}

/// [`bind_and_play`] on a figure whose animation scale is `scale`, the clip's file saying to ignore the scale or
/// not.
fn play_on_figure(
    channels: Vec<ClipChannel>,
    rest: &HashMap<String, Vec3>,
    bones: &[(&str, Transform)],
    scale: Vec3,
    ignore_scale: bool,
) -> Vec<Transform> {
    let mut app = animation_app();
    let clip = Clip {
        ignore_scale,
        ..clip(channels)
    };
    let handle = app
        .world_mut()
        .resource_mut::<Assets<AnimationClip>>()
        .add(bevy_clip_scaled(&clip, rest, scale));
    let made = creature_graph(Some((handle, Sampling::Normal)), []);
    let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(made.graph);
    let mut player = AnimationPlayer::default();
    player.play(made.pause).repeat();
    let creature = app.world_mut().spawn((player, AnimationGraphHandle(graph))).id();
    let entities: Vec<Entity> = bones
        .iter()
        .map(|(name, transform)| {
            app.world_mut()
                .spawn((target_of(name), AnimatedBy(creature), *transform))
                .id()
        })
        .collect();
    for _ in 0..3 {
        app.update();
    }
    entities
        .iter()
        .map(|e| *app.world().get::<Transform>(*e).unwrap())
        .collect()
}

/// Each bone plays the track of its name (0x008165D2: an equal compare binds the track to the bone's slot).
/// In vanilla `ModelAnimation::BindTracks` (0x008164C0) the merge-join requires ascending UTF-16 order on both sides;
/// across the full shipped install (4,522 `.ani` clips and 7,673 `.mmh` models, pinned in `paragon-assets`
/// `shipped_clips_and_model_exports_are_lowercase_and_sorted_for_bind_tracks`) both sides are always lowercase and
/// sorted, so hash binding in [`target_of`] produces identical bone bindings (#483).
#[test]
fn a_bone_plays_the_track_of_its_name() {
    let a = Quat::from_rotation_x(0.7);
    let b = Quat::from_rotation_y(0.4);
    let out = bind_and_play(
        vec![held("bone_b", true, b.to_array()), held("bone_a", true, a.to_array())],
        &HashMap::default(),
        &[("bone_a", Transform::default()), ("bone_b", Transform::default())],
    );
    assert!(near(out[0].rotation, a), "{:?}", out[0].rotation);
    assert!(near(out[1].rotation, b), "{:?}", out[1].rotation);
}

/// Models name bones in mixed case (`"Root"`, `"LeftIndexFinger1"`) while `.ani` channels and `.mmh` `xprt` exports
/// store them in lower case; [`target_of`] folds ASCII case identically for both short (stack-buffered) and >64-byte
/// names so bone targets match their clip channels (#483).
#[test]
fn target_of_folds_ascii_case_to_match_lowercase_exports() {
    let long_mixed = "BoneNameWithUpperCaseLetters_".repeat(3);
    let long_upper = format!("BONE_{}", "X".repeat(80));
    for (name, lower) in [
        ("root", "root"),
        ("Root", "root"),
        ("LeftIndexFinger1", "leftindexfinger1"),
        ("HeadBase", "headbase"),
        (&long_mixed, &"bonenamewithuppercaseletters_".repeat(3)),
        (&long_upper, &format!("bone_{}", "x".repeat(80))),
    ] {
        assert_eq!(
            target_of(name),
            AnimationTargetId::from_name(&Name::new(lower.to_owned())),
            "{name}"
        );
        assert_eq!(target_of(name), target_of(lower));
    }
    let q = Quat::from_rotation_z(0.5);
    let out = bind_and_play(
        vec![held("leftindexfinger1", true, q.to_array())],
        &HashMap::default(),
        &[("LeftIndexFinger1", Transform::default())],
    );
    assert!(near(out[0].rotation, q), "{:?}", out[0].rotation);
}

/// A bone no track names gets no track (0x00816605, and 0x00816630 past the clip's last track) and keeps its pose.
#[test]
fn a_bone_no_track_names_keeps_its_pose() {
    let own = Transform::from_translation(Vec3::new(1.0, 2.0, 3.0)).with_rotation(Quat::from_rotation_z(0.3));
    let out = bind_and_play(
        vec![held("bone_a", true, Quat::from_rotation_x(0.7).to_array())],
        &HashMap::default(),
        &[("bone_a", Transform::default()), ("bone_z", own), ("aaa", own)],
    );
    assert_eq!(out[1], own);
    assert_eq!(out[2], own);
}

/// A track that names no bone is passed over (0x008165F7) and drives no bone, while the tracks around it still
/// bind.
#[test]
fn a_track_naming_no_bone_drives_nothing() {
    let a = Quat::from_rotation_x(0.7);
    let c = Quat::from_rotation_y(0.2);
    let out = bind_and_play(
        vec![
            held("bone_a", true, a.to_array()),
            held("bone_b", true, Quat::from_rotation_z(1.1).to_array()),
            held("bone_c", true, c.to_array()),
        ],
        &HashMap::default(),
        &[
            ("bone_a", Transform::default()),
            ("bone_c", Transform::default()),
            ("other", Transform::default()),
        ],
    );
    assert!(near(out[0].rotation, a), "{:?}", out[0].rotation);
    assert!(near(out[1].rotation, c), "{:?}", out[1].rotation);
    assert_eq!(out[2], Transform::default());
}

/// While a figure has an animation scale, a bone a clip translates shall go to its rest plus the clip's key
/// multiplied by the scale axis by axis, its rest and its rotation unscaled; where the clip's file says to ignore
/// the scale, to its rest plus the key as it is. [ApplyModelScale 0x006A13C0; CollectActiveClips 0x008149D0:
/// 0x00814AC6; SampleVector3Track 0x00811A60: 0x00811AFE-0x00811B10]
#[test]
fn a_figures_scale_is_on_its_clips_translation_keys_alone() {
    let at = Vec3::new(0.0, 1.0, 0.0);
    let rest = HashMap::from_iter([("pelvis".to_owned(), at)]);
    let turn = Quat::from_rotation_y(0.9);
    let scale = Vec3::new(0.5, 2.0, 0.25);
    let play = |ignore: bool| {
        play_on_figure(
            vec![
                held("pelvis", false, [2.0, 3.0, 4.0, 0.0]),
                held("pelvis", true, turn.to_array()),
            ],
            &rest,
            &[("pelvis", Transform::from_translation(at))],
            scale,
            ignore,
        )[0]
    };
    let scaled = play(false);
    // The rest (0, 1, 0) is kept whole; the key (2, 3, 4) is taken at (0.5, 2, 0.25): (1, 6, 1).
    assert!(
        scaled.translation.abs_diff_eq(Vec3::new(1.0, 7.0, 1.0), 1e-4),
        "{:?}",
        scaled.translation
    );
    assert!(near(scaled.rotation, turn), "{:?}", scaled.rotation);
    assert_eq!(scaled.scale, Vec3::ONE);
    let ignored = play(true);
    assert!(
        ignored.translation.abs_diff_eq(Vec3::new(2.0, 4.0, 4.0), 1e-4),
        "{:?}",
        ignored.translation
    );
}

/// The root's track is bound as it is (0x008165D8-0x008165E5 store the track and nothing else): the root goes to
/// its rest plus the track's key and turns to its rotation, none of its travel taken out.
#[test]
fn the_root_plays_its_track_with_its_travel() {
    let rest = HashMap::from_iter([("root".to_owned(), Vec3::new(0.0, 1.0, 0.0))]);
    let turn = Quat::from_rotation_y(0.9);
    let out = bind_and_play(
        vec![
            held("root", false, [2.0, 0.0, 3.0, 0.0]),
            held("root", true, turn.to_array()),
        ],
        &rest,
        &[("root", Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)))],
    );
    assert!(
        out[0].translation.abs_diff_eq(Vec3::new(2.0, 1.0, 3.0), 1e-4),
        "{:?}",
        out[0].translation
    );
    assert!(near(out[0].rotation, turn), "{:?}", out[0].rotation);
}

fn channel(node: &str, what: &str, rotation: bool) -> ClipChannel {
    ClipChannel {
        node: node.into(),
        what: what.into(),
        is_rotation: rotation,
        keys: vec![(0.0, [0.0, 0.0, 0.0, 1.0]), (1.0, [1.0, 0.0, 0.0, 1.0])],
    }
}

/// The cache must include every rest value baked into a translation curve.
#[test]
fn a_clips_key_follows_the_rest_where_it_translates() {
    let mut clip = clip(vec![
        channel("root", "translation", false),
        channel("bone_a", "rotation", true),
        channel("bone_b", "translation", false),
    ]);
    let rest = |a: Vec3, root: Vec3, b: Vec3| {
        HashMap::from_iter([
            ("bone_a".to_owned(), a),
            ("root".to_owned(), root),
            ("bone_b".to_owned(), b),
        ])
    };
    let base = rest(Vec3::X, Vec3::Y, Vec3::Z);
    let mut other = base.clone();
    other.insert("not_in_the_clip".into(), Vec3::ONE);
    assert_eq!(rest_key(&clip, &base), rest_key(&clip, &other));
    // Both the constant (bone_a) and animated (bone_b) translations matter.
    let changed = rest(Vec3::splat(9.0), Vec3::Y, Vec3::Z);
    assert_ne!(rest_key(&clip, &base), rest_key(&clip, &changed));
    assert_ne!(
        rest_key(&clip, &base),
        rest_key(&clip, &rest(Vec3::X, Vec3::Y, Vec3::splat(2.0)))
    );
    let missing = HashMap::from_iter([("root".to_owned(), Vec3::Y)]);
    assert_ne!(rest_key(&clip, &base), rest_key(&clip, &missing));
    // An override only replaces the fields that it keys.
    clip.is_override = true;
    assert_eq!(rest_key(&clip, &base), rest_key(&clip, &changed));
}

/// While two figures rest alike where a clip translates them, they shall share the clip made for one exactly when
/// their animation scales are equal, or when the clip's file says to ignore the scale. [CollectActiveClips
/// 0x008149D0: 0x00814AC6; SampleVector3Track 0x00811A60: 0x00811AFE-0x00811B10]
#[test]
fn figures_share_a_clip_only_where_its_keys_are_scaled_alike() {
    let clip = |ignore_scale: bool| Clip {
        ignore_scale,
        ..clip(vec![channel("pelvis", "translation", false)])
    };
    let rest = HashMap::from_iter([("pelvis".to_owned(), Vec3::Y)]);
    let (small, large) = (Vec3::splat(0.9), Vec3::new(1.1, 1.1, 1.0));
    let scaled = clip(false);
    assert_ne!(fit_key(&scaled, &rest, small), fit_key(&scaled, &rest, large));
    let ignoring = clip(true);
    assert_eq!(fit_key(&ignoring, &rest, small), fit_key(&ignoring, &rest, large));
}

/// A clip a figure asks for after another of the same rest and animation scale made it, whenever it asks, shall be
/// the clip made then; a figure of another scale, or a player that takes no marks from it, shall have its own.
#[test]
fn the_areas_cache_gives_a_figure_the_clip_made_for_one_like_it() {
    let clip = clip(vec![channel("pelvis", "translation", false)]);
    let rest = HashMap::from_iter([("pelvis".to_owned(), Vec3::Y)]);
    let assets = Assets::<AnimationClip>::default();
    let mut cache = ClipCache::default();
    let made = std::cell::Cell::new(0);
    let ask = |cache: &mut ClipCache, file: &str, scale: Vec3, marks: Marks| {
        let key = ClipKey::new(file, &clip, &rest, scale, marks);
        cache
            .get_or_make(key, clip.length, || {
                made.set(made.get() + 1);
                assets.reserve_handle()
            })
            .0
    };
    let first = ask(&mut cache, "mh_m.walk.ani", Vec3::ONE, Marks::Raised);
    assert_eq!(ask(&mut cache, "MH_M.WALK.ANI", Vec3::ONE, Marks::Raised), first);
    assert_ne!(ask(&mut cache, "mh_m.walk.ani", Vec3::splat(1.1), Marks::Raised), first);
    assert_ne!(ask(&mut cache, "mh_m.walk.ani", Vec3::ONE, Marks::Left), first);
    assert_eq!(made.get(), 3, "one clip made for each figure unlike the others");
    cache.clear();
    assert_ne!(ask(&mut cache, "mh_m.walk.ani", Vec3::ONE, Marks::Raised), first);
}

#[test]
fn mabari_run_blends_the_shoulder_back_to_rest() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    // c_doga_0.mmh bone 49. Both exploration clips turn it, only runf translates it.
    let shoulder = Vec3::new(0.074176, -0.149790, -0.0110657);
    let rest = HashMap::from_iter([("rightclav".to_owned(), shoulder)]);
    let mut app = animation_app();
    let mut clips = app.world_mut().resource_mut::<Assets<AnimationClip>>();
    let mut load = |name| {
        let clip = paragon_data::animation_clips::read_clip(&install, name).unwrap();
        (clips.add(bevy_clip_scaled(&clip, &rest, Vec3::ONE)), Sampling::Normal)
    };
    let made = creature_graph(Some(load("c_dog.p.ani")), [load("c_dog.rnf.ani")]);
    let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(made.graph);
    let mut player = AnimationPlayer::default();
    player.play(made.pause).repeat().set_speed(0.0).set_weight(0.5);
    player.play(made.nodes[0]).repeat().set_speed(0.0).set_weight(0.5);
    let root = app.world_mut().spawn((player, AnimationGraphHandle(graph))).id();
    let bone = app
        .world_mut()
        .spawn((
            target_of("RightClav"),
            AnimatedBy(root),
            Transform::from_translation(shoulder),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    // BlendTreeVector3 (0x00544140) includes the default for a missing channel.
    let run_delta = Vec3::new(-0.0123804, 0.023958, 0.108877);
    let blended = app.world().get::<Transform>(bone).unwrap().translation;
    app.world_mut()
        .get_mut::<AnimationPlayer>(root)
        .unwrap()
        .stop(made.nodes[0]);
    app.update();
    let idle = app.world().get::<Transform>(bone).unwrap().translation;
    assert!(
        blended.abs_diff_eq(shoulder + run_delta * 0.5, 1e-5) && idle.abs_diff_eq(shoulder, 1e-5),
        "shoulder at half run {blended:?}, idle {idle:?}"
    );
}

#[test]
fn single_key_channel_holds_its_pose() {
    let rot = Quat::from_rotation_x(0.5);
    let one = ClipChannel {
        node: "bone_a".into(),
        what: "rotation".into(),
        is_rotation: true,
        keys: vec![(0.0, rot.to_array())],
    };
    let out = bind_and_play(vec![one], &HashMap::default(), &[("bone_a", Transform::default())]);
    assert!(near(out[0].rotation, rot), "{:?}", out[0].rotation);
}

#[test]
fn additive_translation_and_rotation_preserve_rest_pose_with_baseline_and_base_clip() {
    let brow_rest = Vec3::new(-0.0153, -0.0694, 0.0500);
    let lid_rest = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let brow_delta = Vec3::new(0.002, -0.004, -0.006);
    let lid_delta = Quat::from_rotation_z(0.4);

    let rest_t = HashMap::from_iter([
        ("brow_right".to_owned(), brow_rest),
        ("eyeblink_left".to_owned(), Vec3::ZERO),
    ]);
    let rest_r = HashMap::from_iter([
        ("brow_right".to_owned(), Quat::IDENTITY),
        ("eyeblink_left".to_owned(), lid_rest),
    ]);

    let additive = Clip {
        length: 1.0,
        additive: true,
        is_override: false,
        ignore_scale: false,
        channels: vec![
            ClipChannel {
                node: "brow_right".into(),
                what: "translation".into(),
                is_rotation: false,
                keys: vec![
                    (0.0, [brow_delta.x, brow_delta.y, brow_delta.z, 0.0]),
                    (1.0, [brow_delta.x, brow_delta.y, brow_delta.z, 0.0]),
                ],
            },
            ClipChannel {
                node: "eyeBlink_Left".into(),
                what: "rotation".into(),
                is_rotation: true,
                keys: vec![(0.0, lid_delta.to_array()), (1.0, lid_delta.to_array())],
            },
        ],
    };

    // Case 1: no base clip keys brow_right/eyeBlink_Left; rest_baseline_clip seeds rest pose.
    let mut app = animation_app();
    let add_clip = app
        .world_mut()
        .resource_mut::<Assets<AnimationClip>>()
        .add(bevy_clip_scaled(&additive, &rest_t, Vec3::ONE));
    let baseline_clip = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(
        rest_baseline_clip(["brow_right".to_owned(), "eyeBlink_Left".to_owned()], &rest_t, &rest_r)
            .expect("baseline clip"),
    );
    let mut graph = AnimationGraph::new();
    let layers = Layers::new(&mut graph);
    let base_node = graph.add_clip(baseline_clip, 1.0, layers.base);
    let add_node = graph.add_clip(add_clip.clone(), 1.0, layers.add);
    let graph_handle = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);

    let mut player = AnimationPlayer::default();
    player.play(base_node).repeat().set_weight(REST_BASELINE_WEIGHT);
    player.play(add_node).repeat().set_weight(0.5);
    let root = app.world_mut().spawn((player, AnimationGraphHandle(graph_handle))).id();
    let brow = app
        .world_mut()
        .spawn((
            Transform::from_translation(brow_rest),
            target_of("brow_right"),
            AnimatedBy(root),
        ))
        .id();
    let lid = app
        .world_mut()
        .spawn((
            Transform::from_rotation(lid_rest),
            target_of("eyeBlink_Left"),
            AnimatedBy(root),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }

    let brow_t = app.world().get::<Transform>(brow).unwrap().translation;
    let expected_brow = brow_rest + 0.5 * brow_delta;
    assert!(
        brow_t.abs_diff_eq(expected_brow, 1e-4),
        "brow collapsed: got {brow_t:?}, expected {expected_brow:?}"
    );
    let lid_r = app.world().get::<Transform>(lid).unwrap().rotation;
    let expected_lid = Quat::IDENTITY.slerp(lid_delta, 0.5) * lid_rest;
    assert!(
        near(lid_r, expected_lid),
        "eyelid lost rest rotation: got {lid_r:?}, expected {expected_lid:?}"
    );

    // Case 2: a normal base clip DOES key brow_right; additive clip must add delta once (not rest + delta).
    let base_offset = Vec3::new(0.001, 0.002, 0.003);
    let normal = Clip {
        length: 1.0,
        additive: false,
        is_override: false,
        ignore_scale: false,
        channels: vec![ClipChannel {
            node: "brow_right".into(),
            what: "translation".into(),
            is_rotation: false,
            keys: vec![
                (0.0, [base_offset.x, base_offset.y, base_offset.z, 0.0]),
                (1.0, [base_offset.x, base_offset.y, base_offset.z, 0.0]),
            ],
        }],
    };
    let normal_clip = app
        .world_mut()
        .resource_mut::<Assets<AnimationClip>>()
        .add(bevy_clip_scaled(&normal, &rest_t, Vec3::ONE));
    let mut graph2 = AnimationGraph::new();
    let layers2 = Layers::new(&mut graph2);
    let normal_node = graph2.add_clip(normal_clip, 1.0, layers2.base);
    let add_node2 = graph2.add_clip(add_clip, 1.0, layers2.add);
    let graph2_handle = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph2);
    let mut player2 = AnimationPlayer::default();
    player2.play(normal_node).repeat().set_weight(1.0);
    player2.play(add_node2).repeat().set_weight(1.0);
    let root2 = app
        .world_mut()
        .spawn((player2, AnimationGraphHandle(graph2_handle)))
        .id();
    let brow2 = app
        .world_mut()
        .spawn((
            Transform::from_translation(brow_rest),
            target_of("brow_right"),
            AnimatedBy(root2),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }

    let brow2_t = app.world().get::<Transform>(brow2).unwrap().translation;
    let expected_brow2 = brow_rest + base_offset + brow_delta;
    assert!(
        brow2_t.abs_diff_eq(expected_brow2, 1e-4),
        "brow double-counted rest: got {brow2_t:?}, expected {expected_brow2:?}"
    );
}

/// While a creature's own override clips play at once, the animation shall weigh each bone by the total of the
/// override clips that key it: two clips of one bone at a half each replace the normal pose there, a half each (and
/// at 0.8 and 0.2 four to one), and a clip of another bone at 1 leaves a clip of this bone at 0.2 a fifth of it.
/// [ExportValue::BlendRotations 0x00544510: only the override entries with a track for the bone are taken up;
/// UpdateRotationController 0x00545020: the normal blend is left one less that bone's total]
#[test]
fn simultaneous_override_clips_total_a_bone_at_a_time() {
    /// Fixture: how near a posed value is to the one asked. An override total of 1 is played at 0.9999 of the pose
    /// (`sampling::override_weight`'s clamp), a ten-thousandth of the fixture's greatest value (30) short of the whole.
    const NEAR: f32 = 0.02;
    let rest_t = HashMap::default();
    let const_clip = |bones: &[(&str, f32)], is_override: bool| Clip {
        length: 1.0,
        additive: false,
        is_override,
        ignore_scale: false,
        channels: bones
            .iter()
            .map(|&(bone, x)| ClipChannel {
                node: bone.into(),
                what: "translation".into(),
                is_rotation: false,
                keys: vec![(0.0, [x, 0.0, 0.0, 0.0]), (1.0, [x, 0.0, 0.0, 0.0])],
            })
            .collect(),
    };
    let mut app = animation_app();
    let mut add = |clip: Clip| {
        app.world_mut()
            .resource_mut::<Assets<AnimationClip>>()
            .add(bevy_clip_scaled(&clip, &rest_t, Vec3::ONE))
    };
    let base_clip = add(const_clip(&[("arm", 0.0), ("leg", 0.0)], false));
    let override_clips = [
        add(const_clip(&[("arm", 10.0)], true)),
        add(const_clip(&[("arm", 20.0)], true)),
        add(const_clip(&[("leg", 30.0)], true)),
    ];

    let mut graph = AnimationGraph::new();
    let layers = Layers::new_for_creature(&mut graph);
    let base_node = graph.add_clip(base_clip, 1.0, layers.base);
    let mut kinds = ClipKinds::default();
    let override_nodes = override_clips.map(|clip| {
        let node = graph.add_clip(clip, 1.0, layers.parent(Sampling::Override));
        kinds.insert(node, Sampling::Override);
        node
    });
    let graph_handle = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);

    let mut player = AnimationPlayer::default();
    player.play(base_node).repeat().set_weight(1.0);
    for node in override_nodes {
        player.play(node).repeat().set_weight(0.0);
    }
    let root = app
        .world_mut()
        .spawn((player, AnimationGraphHandle(graph_handle.clone())))
        .id();
    let [arm, leg] = ["arm", "leg"].map(|bone| {
        app.world_mut()
            .spawn((Transform::IDENTITY, target_of(bone), AnimatedBy(root)))
            .id()
    });

    // The two arm clips and the leg clip at these weights, their nodes weighed as the clip set's advance weighs them,
    // then posed: where the arm and the leg come to.
    let mut posed = |weights: [f32; 3]| {
        let world = app.world_mut();
        let mut player = world.get_mut::<AnimationPlayer>(root).unwrap();
        for (node, weight) in override_nodes.into_iter().zip(weights) {
            player.animation_mut(node).unwrap().set_weight(weight);
        }
        world.resource_scope(|world, mut graphs: Mut<Assets<AnimationGraph>>| {
            crate::creature::clipset::sync_overrides_mix(
                graphs
                    .bypass_change_detection()
                    .get_mut_untracked(&graph_handle)
                    .unwrap(),
                layers,
                &kinds,
                world.get::<AnimationPlayer>(root).unwrap(),
                world.resource::<Assets<AnimationClip>>(),
            );
        });
        for _ in 0..3 {
            app.update();
        }
        let x = |bone: Entity| app.world().get::<Transform>(bone).unwrap().translation.x;
        (x(arm), x(leg))
    };

    // Two halves of one bone: none of the base (0) is left, and the two (10, 20) are a half each.
    let (arm_x, _) = posed([0.5, 0.5, 0.0]);
    assert!((arm_x - 15.0).abs() < NEAR, "{arm_x}");
    // 0.8 and 0.2 of one bone: four to one.
    let (arm_x, _) = posed([0.8, 0.2, 0.0]);
    assert!((arm_x - 12.0).abs() < NEAR, "{arm_x}");
    // A clip of the arm at 0.2 beside a clip of the leg at 1: the arm stays a fifth override (10), four fifths base
    // (0), and the leg is its clip's (30).
    let (arm_x, leg_x) = posed([0.2, 0.0, 1.0]);
    assert!((arm_x - 2.0).abs() < NEAR, "{arm_x}");
    assert!((leg_x - 30.0).abs() < NEAR, "{leg_x}");
}

/// Real Bevy `MovementTreeGroups` (`AnimationNodeType::Blend`) preserve group normalization:
/// with `walk = 0.5`, `run = 0.5`, `runf = 0.6`, `runleanl = 0.4`, `walkf = 0.6`, the `Walk` group normalizes `walkf`
/// to 100% before blending 50/50 against `Run` (`60% runf + 40% runleanl`), yielding `50% walkf + 30% runf + 20% lean`
/// instead of flattening to `37.5% walkf + 37.5% runf + 25% lean`.
#[test]
fn movement_tree_blend_groups_preserve_vanilla_walk_run_lean_ratio() {
    let rest_t = HashMap::default();
    let const_clip = |x: f32| Clip {
        length: 1.0,
        additive: false,
        is_override: false,
        ignore_scale: false,
        channels: vec![ClipChannel {
            node: "pelvis".into(),
            what: "translation".into(),
            is_rotation: false,
            keys: vec![(0.0, [x, 0.0, 0.0, 0.0]), (1.0, [x, 0.0, 0.0, 0.0])],
        }],
    };
    let mut app = animation_app();
    let walk_clip = app
        .world_mut()
        .resource_mut::<Assets<AnimationClip>>()
        .add(bevy_clip_scaled(&const_clip(0.0), &rest_t, Vec3::ONE));
    let run_clip = app
        .world_mut()
        .resource_mut::<Assets<AnimationClip>>()
        .add(bevy_clip_scaled(&const_clip(10.0), &rest_t, Vec3::ONE));
    let lean_clip = app
        .world_mut()
        .resource_mut::<Assets<AnimationClip>>()
        .add(bevy_clip_scaled(&const_clip(20.0), &rest_t, Vec3::ONE));

    let mut graph = AnimationGraph::new();
    let layers = Layers::new_for_creature(&mut graph);
    let groups = MovementTreeGroups::new(&mut graph, layers.base);
    let walk_node = graph.add_clip(walk_clip, 1.0, groups.walk_forward);
    let run_node = graph.add_clip(run_clip, 1.0, groups.run);
    let lean_node = graph.add_clip(lean_clip, 1.0, groups.run);
    let graph_handle = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);

    let mut player = AnimationPlayer::default();
    player.play(walk_node).repeat().set_weight(0.6);
    player.play(run_node).repeat().set_weight(0.6);
    player.play(lean_node).repeat().set_weight(0.4);
    let root = app
        .world_mut()
        .spawn((player, AnimationGraphHandle(graph_handle.clone())))
        .id();
    let pelvis = app
        .world_mut()
        .spawn((Transform::IDENTITY, target_of("pelvis"), AnimatedBy(root)))
        .id();

    for _ in 0..2 {
        app.update();
    }
    // Write the interior Blend weights to the asset untracked (no change event, so no graph re-threading).
    {
        let mut graphs = app.world_mut().resource_mut::<Assets<AnimationGraph>>();
        let g = graphs
            .bypass_change_detection()
            .get_mut_untracked(&graph_handle)
            .unwrap();
        g.get_mut(groups.root).unwrap().weight = 1.0;
        g.get_mut(groups.motion).unwrap().weight = 1.0;
        g.get_mut(groups.walk).unwrap().weight = 0.5;
        g.get_mut(groups.run).unwrap().weight = 0.5;
        g.get_mut(groups.walk_forward).unwrap().weight = 1.0;
    }
    app.update();
    // Expected: 0.5 * 0.0 (walkf) + 0.5 * (0.6 * 10.0 + 0.4 * 20.0) = 0.5 * 14.0 = 7.0.
    // Flat blending would give (0.3 * 0.0 + 0.3 * 10.0 + 0.2 * 20.0) / 0.8 = 8.75.
    let x = app.world().get::<Transform>(pelvis).unwrap().translation.x;
    assert!((x - 7.0).abs() < 1e-3, "expected hierarchical 7.0, got {x}");
}
