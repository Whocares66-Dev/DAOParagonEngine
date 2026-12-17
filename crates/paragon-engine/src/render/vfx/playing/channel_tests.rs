use super::*;
use crate::render::vfx::asset::WHITE;
use crate::render::vfx::playing::channels::rest_value;

fn effect_with(items: Vec<paragon_assets::EffectItem>) -> VisualEffect {
    let n = items.len();
    // The effect's own entities, made as a world makes them: its nodes, its root and the object it is on.
    let mut world = World::new();
    let nodes: Vec<Entity> = (0..n).map(|_| world.spawn_empty().id()).collect();
    let root = world.spawn_empty().id();
    let owner = world.spawn_empty().id();
    let mut effect = VisualEffect::bare([None, None, None, None], owner);
    Arc::get_mut(&mut effect.asset)
        .expect("the effect's own asset")
        .effect
        .items = items;
    effect.nodes = nodes;
    effect.rest = vec![Transform::IDENTITY; n];
    effect.root = root;
    effect
}

/// GetExportValue (0x0053C890): a point light's tags 24 and 25 rest at its model light's colour and radius where no
/// clip keys them; an item that is no light has nothing there.
#[test]
fn a_point_lights_colour_and_radius_rest_at_its_models() {
    let light = paragon_assets::EffectItem {
        kind: paragon_assets::NodeKind::Light,
        light: Some(paragon_assets::EffectLight {
            colour: [0.5, 0.25, 1.0, 1.0],
            radius: 6.0,
            ..Default::default()
        }),
        ..Default::default()
    };
    let effect = effect_with(vec![light, paragon_assets::EffectItem::default()]);
    assert_eq!(rest_value(&effect, 0, tag::LIGHT_COLOUR), [0.5, 0.25, 1.0, 1.0]);
    assert_eq!(rest_value(&effect, 0, tag::LIGHT_RADIUS), [6.0, 0.0, 0.0, 0.0]);
    assert_eq!(rest_value(&effect, 1, tag::LIGHT_COLOUR), [0.0; 4]);
    assert_eq!(rest_value(&effect, 1, tag::LIGHT_RADIUS), [0.0; 4]);
}

/// An effect mesh's material, drawn under Direct3D's default state, its aur_vExternalColor `colour`.
fn vfx_mesh_material(colour: [f32; 4]) -> DaoVfxMesh {
    use crate::render::material::effects::DaoVfxMeshParams;
    use paragon_assets::{RenderState, SAMPLER_STAGES, SAMPLER_STATE_COUNT, STATE_COUNT};
    DaoVfxMesh {
        params: DaoVfxMeshParams {
            user_colour: Vec4::ONE,
            external_colour: Vec4::from_array(colour),
            fog_scene: crate::render::material::scene_fog::FogScene::None.uniform(),
            misc: Vec4::ZERO,
            family: Vec4::ZERO,
        },
        decal: Handle::default(),
        state: crate::render::state::draw(&RenderState {
            device: [None; STATE_COUNT],
            samplers: [[None; SAMPLER_STATE_COUNT]; SAMPLER_STAGES],
        }),
    }
}

/// The model's VFX mesh node on item 0 at `colour`, drawn with `material`.
fn vfx_mesh(material: Handle<DaoVfxMesh>, colour: [f32; 4]) -> crate::render::vfx::asset::EffectMesh {
    crate::render::vfx::asset::EffectMesh {
        item: 0,
        mesh: Handle::default(),
        material,
        material_colour: Some(colour),
    }
}

/// `ObjectNodeVFXMesh::GetExportValue` (0x00559FC0): tag 36 rests at the VFX mesh node's own colour, its +0x1D0 as
/// `Instantiate` (0x0057D010) copied it from the blueprint's MMHMeshMaterialColor; an item with no VFX mesh binds
/// nothing (`ObjectNode::GetExportValue` answers none above tag 27, 0x0055DBE9), and is left at white.
#[test]
fn a_vfx_meshs_material_colour_rests_at_its_nodes() {
    let mut effect = effect_with(vec![
        paragon_assets::EffectItem::default(),
        paragon_assets::EffectItem::default(),
    ]);
    let colour = [0.25, 0.5, 0.75, 0.5];
    Arc::get_mut(&mut effect.asset).expect("the effect's own asset").meshes = vec![vfx_mesh(Handle::default(), colour)];
    assert_eq!(rest_value(&effect, 0, tag::MATERIAL_COLOUR), colour);
    assert_eq!(rest_value(&effect, 1, tag::MATERIAL_COLOUR), WHITE);
}

/// The AoE indicator's case (fxg_aoe_p's Indicator, a VFX mesh node exporting `indicator_materialcolor`, tag 36):
/// its clip's MaterialColor is the node's colour (`ObjectNodeVFXMesh::GetExportValue` 0x00559FC0), which each draw
/// gives the shader (`RenderPasses` 0x0055AAD0, the submission's +0xD0). The node's colour is its own: the material
/// it shared with every node of its material object keeps the model's colour.
#[test]
fn a_clips_material_colour_colours_its_vfx_mesh() {
    let rest = [0.25, 0.5, 0.75, 1.0];
    let mut materials = Assets::<DaoVfxMesh>::default();
    let shared = materials.add(vfx_mesh_material(rest));
    let mut made = asset([None, None, Some(keyed(&[(0, tag::MATERIAL_COLOUR)])), None]);
    made.effect.items = vec![paragon_assets::EffectItem {
        kind: paragon_assets::NodeKind::Mesh,
        ..Default::default()
    }];
    made.meshes = vec![vfx_mesh(shared.clone(), rest)];
    let (mut ecs, entity) = spawned(made, materials, None);
    assert_eq!(effect(&mut ecs, entity).life.phase(), DURATION);
    let drawing = effect(&mut ecs, entity).vfx_meshes[0].entity;
    run(&mut ecs, 0.1, 1);
    let own = ecs
        .get::<MeshMaterial3d<DaoVfxMesh>>(drawing)
        .expect("its material")
        .0
        .clone();
    assert_ne!(own, shared, "its own material");
    let materials = ecs.resource::<Assets<DaoVfxMesh>>();
    let keyed_colour = crate::render::frame_space::srgb_to_linear_rgba(Vec4::new(1.0, 2.0, 3.0, 0.0));
    assert_eq!(materials.get(&own).expect("made").params.external_colour, keyed_colour);
    assert_eq!(
        materials.get(&shared).expect("kept").params.external_colour,
        Vec4::from_array(rest)
    );
}

/// Animated `MaterialColor` (`indicator_materialcolor` on `fx_aoe_radius`/`fx_cone_radius`, #342): both the initial
/// clone and later in-place updates decode authored RGB into working linear space (`rgba_in_frame_space`, γ = 2.2)
/// while preserving alpha verbatim, matching `EffectLibrary::mesh_material`.
#[test]
fn a_clips_material_colour_decodes_rgb_in_frame_space_and_preserves_alpha() {
    use crate::render::frame_space::WORKING_GAMMA;
    use crate::render::frame_space::srgb_to_linear_rgba;

    let rest = [1.0, 1.0, 1.0, 1.0];
    let mut materials = Assets::<DaoVfxMesh>::default();
    let shared = materials.add(vfx_mesh_material(rest));
    let first = [0.75, 0.75, 0.75, 0.6];
    let second = [0.5, 0.25, 1.0, 0.4];
    let mut duration = keyed(&[(0, tag::MATERIAL_COLOUR)]);
    duration.channels[0].keys = vec![(0.0, first), (0.25, first), (0.5, second), (2.0, second)];
    let mut made = asset([None, None, Some(duration), None]);
    made.effect.items = vec![paragon_assets::EffectItem {
        kind: paragon_assets::NodeKind::Mesh,
        ..Default::default()
    }];
    made.meshes = vec![vfx_mesh(shared.clone(), rest)];
    let (mut ecs, entity) = spawned(made, materials, None);
    let drawing = effect(&mut ecs, entity).vfx_meshes[0].entity;

    // Initial binding at t = 0.1 (on the flat [0.0, 0.25] segment) -> first key (0.75^2.2 ≈ 0.531 RGB, alpha 0.6).
    run(&mut ecs, 0.1, 1);
    let own = ecs
        .get::<MeshMaterial3d<DaoVfxMesh>>(drawing)
        .expect("its own material")
        .0
        .clone();
    assert_ne!(own, shared);
    let initial = ecs
        .resource::<Assets<DaoVfxMesh>>()
        .get(&own)
        .unwrap()
        .params
        .external_colour;
    assert_eq!(initial, srgb_to_linear_rgba(Vec4::from_array(first)));
    assert!((initial.x - 0.75_f32.powf(WORKING_GAMMA)).abs() < 1e-6);
    assert_eq!(initial.w, first[3]);

    // Later update at t = 0.7 (6 x 0.1 s, on the flat [0.5, 2.0] segment) -> second key decoded in place.
    run(&mut ecs, 0.1, 6);
    let updated = ecs
        .resource::<Assets<DaoVfxMesh>>()
        .get(&own)
        .unwrap()
        .params
        .external_colour;
    assert_eq!(updated, srgb_to_linear_rgba(Vec4::from_array(second)));
    assert!((updated.x - 0.5_f32.powf(WORKING_GAMMA)).abs() < 1e-6);
    assert!((updated.y - 0.25_f32.powf(WORKING_GAMMA)).abs() < 1e-6);
    assert_eq!(updated.z, 1.0);
    assert_eq!(updated.w, second[3]);

    // Unchanged sample on the flat segment [0.5, 2.0] does not re-dirty Assets<DaoVfxMesh>.
    ecs.clear_trackers();
    run(&mut ecs, 0.1, 2);
    assert!(!ecs.resource_ref::<Assets<DaoVfxMesh>>().is_changed());
}

/// AcquireTrackRow 0x0054D380: an object with no exports (0x0054D398, 0x0054D3B5) has nothing bound; its clips
/// carry no channel an export names.
#[test]
fn an_object_without_exports_binds_nothing() {
    let (mut world, entity) = world_playing([None, Some(keyed(&[])), None, None], IMPACT, 0.5);
    frame(&mut world);
    assert!(bound(&world, entity).is_empty());
}

/// AcquireTrackRow 0x0054D380: the entry's clip has its tracks bound to the exports (0x0054D48D), every one of
/// them.
#[test]
fn a_weighted_clip_has_every_channel_bound() {
    let channels = [(0, tag::TRANSLATION), (1, tag::TRANSLATION), (1, tag::GOB_TRANSLATION)];
    let (mut world, entity) = world_playing([None, Some(keyed(&channels)), None, None], IMPACT, 0.5);
    frame(&mut world);
    assert_eq!(bound(&world, entity), channels);
}

/// UpdateWeights 0x008143B5: only an entry whose weight is above 0 is given a row.
#[test]
fn a_clip_at_no_weight_is_not_bound() {
    let channels = [(0, tag::TRANSLATION)];
    let (mut world, entity) = world_playing([None, Some(keyed(&channels)), None, None], IMPACT, 0.0);
    frame(&mut world);
    assert!(bound(&world, entity).is_empty());
}

/// UpdateWeights 0x008143A7-0x008143B5: the weight tested is the one the frame's step leaves, so a clip from no
/// weight is bound the first frame it fades in.
#[test]
fn a_clip_is_bound_the_frame_its_weight_steps_above_zero() {
    let channels = [(0, tag::TRANSLATION)];
    let (mut world, entity) = world_playing([None, Some(keyed(&channels)), None, None], IMPACT, 0.0);
    step_clocks(&mut world);
    frame(&mut world);
    assert_eq!(effect_of(&world, entity).weight, BLEND_RATE * STEP);
    assert_eq!(bound(&world, entity), channels);
}

/// UpdateWeights 0x00814394-0x0081439B: an entry not active is neither stepped nor bound; an unstarted effect (the
/// exe's phase 0) has no clip playing, so its weight stands and none of its channels is bound.
#[test]
fn an_unstarted_effect_steps_no_weight_and_binds_nothing() {
    let channels = [(0, tag::TRANSLATION)];
    let (mut world, entity) = world_playing([Some(keyed(&channels)), Some(keyed(&channels)), None, None], CAST, 0.5);
    hold(&mut world, entity);
    step_clocks(&mut world);
    frame(&mut world);
    assert_eq!(effect_of(&world, entity).weight, 0.5);
    assert!(bound(&world, entity).is_empty());
}

/// AcquireTrackRow 0x0054D48F: the entry's row is set, so the next frames (0x008143C2) bind it no more.
#[test]
fn a_bound_clip_is_bound_once() {
    let channels = [(0, tag::TRANSLATION), (1, tag::GOB_TRANSLATION)];
    let (mut world, entity) = world_playing([None, Some(keyed(&channels)), None, None], IMPACT, 0.5);
    frame(&mut world);
    frame(&mut world);
    frame(&mut world);
    assert_eq!(bound(&world, entity), channels);
}

/// AcquireTrackRow 0x0054D3D2-0x0054D429: a new entry takes a free row or a new one, so the entries bound before
/// keep theirs; a channel both clips key is bound once.
#[test]
fn a_second_clip_binds_beside_the_first() {
    let impact = [(0, tag::TRANSLATION), (1, tag::TRANSLATION)];
    let duration = [(1, tag::TRANSLATION), (2, tag::GOB_TRANSLATION)];
    let (mut world, entity) = world_playing([None, Some(keyed(&impact)), Some(keyed(&duration)), None], IMPACT, 0.5);
    frame(&mut world);
    assert_eq!(bound(&world, entity), impact);
    {
        let mut e = world.get_mut::<VisualEffect>(entity).unwrap();
        e.advance_playback();
        e.weight = 0.5;
    }
    frame(&mut world);
    assert_eq!(
        bound(&world, entity),
        [(0, tag::TRANSLATION), (1, tag::TRANSLATION), (2, tag::GOB_TRANSLATION)]
    );
}

/// Where a node starts in the gate's tests: away from its rest and from any key, so a node no controller wrote is
/// plain.
const UNTOUCHED: Vec3 = Vec3::new(9.0, 9.0, 9.0);

/// `count` nodes for the effect `entity`, each at [`UNTOUCHED`] with its rest at the origin.
fn give_nodes(world: &mut World, entity: Entity, count: usize) -> Vec<Entity> {
    let nodes: Vec<Entity> = (0..count)
        .map(|_| world.spawn(Transform::from_translation(UNTOUCHED)).id())
        .collect();
    let mut e = world.get_mut::<VisualEffect>(entity).unwrap();
    e.nodes = nodes.clone();
    e.rest = vec![Transform::default(); count];
    nodes
}

fn translation_of(world: &World, node: Entity) -> Vec3 {
    world.get::<Transform>(node).expect("the node is there").translation
}

/// AnyTrackHasKey 0x00544270, 0x00544279: no row keys any channel, so it is false for each and no controller runs
/// (UpdateFloatController 0x00544F52): nothing is bound and no node moves.
#[test]
fn any_track_has_key_0x00544270_with_no_track_drives_nothing() {
    let (mut world, entity) = world_playing([None, Some(keyed(&[])), None, None], IMPACT, 0.5);
    let nodes = give_nodes(&mut world, entity, 1);
    frame(&mut world);
    assert!(bound(&world, entity).is_empty());
    assert_eq!(translation_of(&world, nodes[0]), UNTOUCHED);
}

/// 0x00544294-0x005442A9: one row keying the channel makes it true, so its controller sets the node from the key.
#[test]
fn any_track_has_key_0x00544270_a_channel_one_clip_keys_is_driven() {
    let (mut world, entity) = world_playing([None, Some(keyed(&[(0, tag::TRANSLATION)])), None, None], IMPACT, 0.5);
    let nodes = give_nodes(&mut world, entity, 1);
    frame(&mut world);
    assert_eq!(translation_of(&world, nodes[0]), Vec3::new(1.0, 2.0, 3.0));
    world.clear_trackers();
    frame(&mut world);
    assert!(!world.entity(nodes[0]).get_ref::<Transform>().unwrap().is_changed());
    assert!(!world.entity(entity).get_ref::<VisualEffect>().unwrap().is_changed());
}

/// 0x0054429E-0x005442A2: a channel no row keys is false after every row, and its controller is skipped: the node
/// is left as it is, not put to its rest.
#[test]
fn any_track_has_key_0x00544270_a_channel_no_clip_keys_is_left_as_it_is() {
    let (mut world, entity) = world_playing([None, Some(keyed(&[(0, tag::TRANSLATION)])), None, None], IMPACT, 0.5);
    let nodes = give_nodes(&mut world, entity, 2);
    frame(&mut world);
    assert!(!bound(&world, entity).contains(&(1, tag::TRANSLATION)));
    assert_eq!(translation_of(&world, nodes[1]), UNTOUCHED);
}

/// 0x0054428B-0x0054429C: only the channel's own slot in each row is read, so a clip keying another channel of the
/// same node (its rotation) does not make the node's translation keyed.
#[test]
fn any_track_has_key_0x00544270_reads_only_the_channels_own_slot() {
    let (mut world, entity) = world_playing([None, Some(keyed(&[(0, tag::ROTATION)])), None, None], IMPACT, 0.5);
    let nodes = give_nodes(&mut world, entity, 1);
    frame(&mut world);
    assert_eq!(bound(&world, entity), [(0, tag::ROTATION)]);
    assert_eq!(translation_of(&world, nodes[0]), UNTOUCHED);
}

/// 0x00544299-0x005442A0: every row is walked, so a channel keyed only by the second active clip (the cessation
/// over the fading duration) is driven as one keyed only by the first is. Each is then the tree's mean
/// (BlendTreeFloat 0x00544410) of its key and, for the clip not keying it, its rest: half the key at equal weights.
#[test]
fn any_track_has_key_0x00544270_a_key_in_any_row_drives_the_channel() {
    let duration = Some(keyed(&[(0, tag::TRANSLATION)]));
    let cessation = Some(keyed(&[(1, tag::TRANSLATION)]));
    let (mut world, entity) = world_playing([None, None, duration, cessation], CESSATION, 0.5);
    world.get_mut::<VisualEffect>(entity).unwrap().leaving = Some(Leaving { time: 0.0, weight: 0.5 });
    let nodes = give_nodes(&mut world, entity, 2);
    frame(&mut world);
    for node in nodes {
        assert_eq!(translation_of(&world, node), Vec3::new(0.5, 1.0, 1.5));
    }
}

/// 0x007E99D0: the fading clip still drives its channels, by its weight: the tree's mean (0x00544410) of its key at
/// weight 3/4 and, for the cessation not keying the channel, the rest (0) at 1/4.
#[test]
fn fade_out_phase_animation_0x007e99d0_drives_its_channels_by_its_weight() {
    let duration = Some(keyed(&[(0, tag::TRANSLATION)]));
    let cessation = Some(keyed(&[(1, tag::TRANSLATION)]));
    let (mut world, entity) = world_playing([None, None, duration, cessation], CESSATION, 0.25);
    world.get_mut::<VisualEffect>(entity).unwrap().leaving = Some(Leaving {
        time: 0.0,
        weight: 0.75,
    });
    let nodes = give_nodes(&mut world, entity, 1);
    frame(&mut world);
    assert_eq!(translation_of(&world, nodes[0]), Vec3::new(0.75, 1.5, 2.25));
}

/// 0x007E99DD and SetWeightById 0x00A5C840: with no clip for the duration's row nothing fades, by either caller,
/// and the cessation is entered as ever.
#[test]
fn fade_out_phase_animation_0x007e99d0_without_a_duration_clip_fades_nothing() {
    let phases = || [Some(clip(1.0)), None, None, Some(clip(0.5))];
    let (mut world, entity) = world_playing(phases(), CAST, 0.5);
    assert!(!stopped(&mut world, entity));
    let e = effect_of(&world, entity);
    assert!(e.leaving.is_none());
    assert_eq!(e.life.phase(), CESSATION);
    let e = advanced(phases(), CAST);
    assert!(e.leaving.is_none());
    assert_eq!(e.life.phase(), CESSATION);
}

/// `ObjectNode::GetExportValue` (0x0055DBE0): a channel of a node tag (0, 1, 27) is bound to the node's own field
/// (0x0055DBFC to 0x0055DC0C) and moves it; one of an object tag (2, 3, 4, 5, 26) is bound to a field of the node's
/// object (the pointer read from node +0x154, 0x0055DC14 to 0x0055DC4C), so the node that exports it stays as it
/// is.
#[test]
fn a_node_tag_moves_its_node_and_an_object_tag_moves_none() {
    let channels = [
        (0, tag::TRANSLATION),
        (1, tag::GOB_TRANSLATION),
        (2, tag::GOB_ROTATION),
        (3, tag::GOB_SCALE),
        (4, tag::MIN_BBOX),
        (5, tag::MAX_BBOX),
        (6, tag::SCALE),
    ];
    let (mut world, entity) = world_playing([None, Some(keyed(&channels)), None, None], IMPACT, 1.0);
    let nodes: Vec<Entity> = (0..channels.len())
        .map(|_| world.spawn(Transform::IDENTITY).id())
        .collect();
    {
        let mut effect = world.get_mut::<VisualEffect>(entity).unwrap();
        effect.nodes.clone_from(&nodes);
        effect.rest = vec![Transform::IDENTITY; nodes.len()];
    }
    frame(&mut world);
    assert_eq!(bound(&world, entity), channels, "each is bound all the same");
    let at = |item: usize| *world.get::<Transform>(nodes[item]).expect("the node");
    // The clip's one key, (1, 2, 3, 0): the node's translation from its rest, and its scale.
    assert_eq!(at(0).translation, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(at(6).scale, Vec3::new(1.0, 2.0, 3.0));
    for item in 1..=5 {
        assert_eq!(at(item), Transform::IDENTITY, "item {item}'s node is not the object");
    }
}

#[test]
fn a_duplicate_track_samples_the_first_keyed_track() {
    let channel = (0, tag::TRANSLATION);
    let mut clip = keyed(&[channel, channel]);
    clip.channels[1].keys[0].1 = [4.0, 5.0, 6.0, 0.0];
    let (mut world, entity) = world_playing([None, Some(clip), None, None], IMPACT, 1.0);
    let nodes = give_nodes(&mut world, entity, 1);
    frame(&mut world);
    assert_eq!(bound(&world, entity), [channel]);
    assert_eq!(translation_of(&world, nodes[0]), Vec3::new(1.0, 2.0, 3.0));
}

/// Cutscene `VisualEffect`s evaluate their bound channels from `CutsceneVfxDrive` (resetting to rest once clips
/// stop), mirror a crust actor's `InheritedVisibility` onto `effect.root`, and clean up their `PartOf` entities
/// when the cutscene actor despawns even when the crust target creature survives.
#[test]
fn cutscene_vfx_drive_animates_emitter_mirrors_crust_visibility_and_cleans_up_on_actor_despawn() {
    use crate::render::vfx::emitter::EmitterSim;
    use crate::render::vfx::playing::{CutsceneClipSample, CutsceneVfxDrive, PartOf};
    use paragon_core::animation::{clip_set::Sampling, controllers::Channel};
    use paragon_core::rendering::emitter::blueprint::Emitter;

    let mut world = World::new();
    world.init_resource::<Time<crate::frame::Animation>>();
    world.init_resource::<Assets<DaoVfxMesh>>();

    let target = world.spawn((Transform::IDENTITY, Visibility::Visible)).id();
    let root = world
        .spawn((Transform::IDENTITY, Visibility::Inherited, ChildOf(target)))
        .id();
    let actor = world
        .spawn((
            Transform::IDENTITY,
            Visibility::Visible,
            InheritedVisibility::VISIBLE,
            CutsceneVfxDrive {
                clips: vec![CutsceneClipSample {
                    action: 0,
                    sought: false,
                    file: "fxa_test.impa.ani".to_owned(),
                    time: 0.25,
                    weight: 1.0,
                }],
            },
        ))
        .id();

    let emitter_bp = Emitter {
        birth_rate: 4.0,
        ..Emitter::default()
    };
    let asset = Arc::new(EffectAsset {
        emitters: vec![Some(emitter_bp.clone())],
        effect: paragon_assets::Effect {
            items: vec![paragon_assets::EffectItem {
                emitter: Some(paragon_assets::Emitter::default()),
                ..Default::default()
            }],
            ..Default::default()
        },
        ..Default::default()
    });
    let clip = Arc::new(PhaseClip {
        length: 1.0,
        seconds: 1.0,
        channels: vec![Channel {
            item: 0,
            parameter: tag::BIRTH_RATE,
            keys: vec![(0.0, [25.0, 0.0, 0.0, 0.0]), (1.0, [25.0, 0.0, 0.0, 0.0])],
        }],
        events: Vec::new(),
        sampling: Sampling::Normal,
    });
    let life = life_of(&asset, false);
    let mut effect = VisualEffect {
        nodes: vec![root],
        rest: vec![Transform::IDENTITY],
        emitters: vec![EmitterSim::bare(0, &emitter_bp)],
        cutscene_actor: Some(actor),
        ..VisualEffect::new(asset, life, root, target)
    };
    effect.cutscene_clips.insert("fxa_test.impa.ani".to_owned(), Some(clip));
    let effect_entity = world.spawn(effect).id();
    world.entity_mut(root).insert(PartOf(effect_entity));

    // Active cutscene clip drives emitter birth rate from rest 4.0 -> 25.0.
    frame(&mut world);
    assert_eq!(effect_of(&world, effect_entity).emitters[0].live().birth_rate, 25.0);

    // Clearing active clips restores bound channel back to rest value (4.0).
    world.get_mut::<CutsceneVfxDrive>(actor).unwrap().clips.clear();
    frame(&mut world);
    assert_eq!(effect_of(&world, effect_entity).emitters[0].live().birth_rate, 4.0);

    // Hiding the crust actor mirrors Visibility::Hidden onto effect.root under the visible target creature.
    world.entity_mut(actor).insert(InheritedVisibility::HIDDEN);
    frame(&mut world);
    assert_eq!(*world.get::<Visibility>(root).unwrap(), Visibility::Hidden);

    // Despawning the cutscene actor ends the VisualEffect and despawns its PartOf entities while target survives.
    world.entity_mut(actor).despawn();
    frame(&mut world);
    assert!(world.get_entity(effect_entity).is_err(), "VisualEffect despawned");
    assert!(
        world.get_entity(root).is_err(),
        "effect root despawned with VisualEffect"
    );
    assert!(world.get_entity(target).is_ok(), "crust target creature survives");
}
