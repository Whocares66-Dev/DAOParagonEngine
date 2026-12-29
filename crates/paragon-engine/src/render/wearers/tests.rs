use super::*;
use crate::creature::figure::FigureOf;
use crate::render::vfx::asset::EffectAsset;
use crate::render::vfx::emitter::EmitterSim;
use crate::render::vfx::playing::life_of;
use bevy::ecs::system::RunSystemOnce;
use bevy::render::render_resource::{
    BlendFactor, ColorTargetState, CompareFunction, DepthStencilState, FragmentState, MultisampleState, TextureFormat,
};
use paragon_assets::{Effect, EffectItem, Emitter};
use std::sync::Arc;

struct Fighter {
    creature: Entity,
    hand: Entity,
    body: Entity,
    sword: Entity,
}

/// A creature with a body and a sword in its hand.
fn figure(world: &mut World) -> Fighter {
    let creature = world.spawn_empty().id();
    let figure = world.spawn((FigureOf(creature), ChildOf(creature))).id();
    let body = world.spawn((Mesh3d::default(), ChildOf(figure))).id();
    let hand = world.spawn(ChildOf(figure)).id();
    let sword = world.spawn((Mesh3d::default(), ChildOf(hand))).id();
    Fighter {
        creature,
        hand,
        body,
        sword,
    }
}

/// An effect of one emitter on `owner`: the emitter's drawing, in view or not.
fn effect(world: &mut World, owner: Entity, in_view: bool) -> Entity {
    let visible = if in_view {
        ViewVisibility::VISIBLE
    } else {
        ViewVisibility::HIDDEN
    };
    let drawing = world.spawn((Mesh3d::default(), visible)).id();
    let emitter = Emitter::default();
    let asset = EffectAsset {
        effect: Effect {
            items: vec![EffectItem {
                emitter: Some(emitter.clone()),
                ..default()
            }],
            ..default()
        },
        ..default()
    };
    let mut sim = EmitterSim::bare(0, &emitter);
    sim.mesh_entity = drawing;
    let life = life_of(&asset, false);
    let root = world.spawn(ChildOf(owner)).id();
    world.spawn(VisualEffect {
        emitters: vec![sim],
        ..VisualEffect::new(Arc::new(asset), life, root, owner)
    });
    drawing
}

fn number_all(world: &mut World) {
    world.run_system_once(number_wearers).expect("number_wearers runs");
}

fn tag(world: &World, entity: Entity) -> u32 {
    world.get::<MeshTag>(entity).map_or(0, |tag| tag.value)
}

#[test]
fn an_effect_and_all_its_wearer_carries_share_a_number() {
    let mut world = World::new();
    world.init_resource::<Wearers>();
    let warded = figure(&mut world);
    let armed = figure(&mut world);
    let bystander = figure(&mut world);
    let on_the_ground = world.spawn_empty().id();
    let ward = effect(&mut world, warded.creature, true);
    // An effect on a weapon is worn by who holds it.
    let flames = effect(&mut world, armed.hand, true);
    let fire = effect(&mut world, on_the_ground, true);
    number_all(&mut world);

    let parts = &world.resource::<Wearers>().parts;
    for (drawing, figure) in [(ward, &warded), (flames, &armed)] {
        let number = u8::try_from(tag(&world, drawing)).unwrap();
        assert_ne!(number, 0);
        assert_eq!(parts.get(&figure.body), Some(&number));
        assert_eq!(parts.get(&figure.sword), Some(&number));
    }
    assert_ne!(tag(&world, ward), tag(&world, flames));
    assert_eq!(tag(&world, fire), 0);
    assert!(!parts.contains_key(&bystander.body));
}

#[test]
fn nobody_wears_an_effect_out_of_view() {
    let mut world = World::new();
    world.init_resource::<Wearers>();
    let warded = figure(&mut world);
    let ward = effect(&mut world, warded.creature, false);
    number_all(&mut world);
    assert!(world.resource::<Wearers>().parts.is_empty());

    world.entity_mut(ward).insert(ViewVisibility::VISIBLE);
    number_all(&mut world);
    assert_eq!(world.resource::<Wearers>().parts.len(), 2);

    world.entity_mut(ward).insert(ViewVisibility::HIDDEN);
    number_all(&mut world);
    assert!(world.resource::<Wearers>().parts.is_empty());
    assert!(world.resource::<Wearers>().numbers.is_empty());
}

#[test]
fn a_wearer_keeps_its_number_and_a_freed_one_is_given_again() {
    let mut world = World::new();
    let mut wearers = Wearers::default();
    let figures: Vec<_> = (0..256).map(|_| world.spawn_empty().id()).collect();
    for (i, &figure) in figures[..255].iter().enumerate() {
        assert_eq!(wearers.number(figure).map(usize::from), Some(i + 1));
    }
    assert_eq!(wearers.number(figures[255]), None, "no number is given twice");
    wearers.numbers.remove(&figures[6]);
    assert_eq!(wearers.number(figures[255]), Some(7));
    assert_eq!(wearers.number(figures[200]), Some(201));
}

#[test]
fn the_number_is_drawn_by_the_prepass_vertex_stage_where_its_own_depth_is_in_front() {
    let prepass = RenderPipelineDescriptor {
        depth_stencil: Some(DepthStencilState {
            format: TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(CompareFunction::GreaterEqual),
            stencil: default(),
            bias: default(),
        }),
        multisample: MultisampleState {
            count: 4,
            alpha_to_coverage_enabled: true,
            ..default()
        },
        fragment: Some(FragmentState {
            targets: vec![None, Some(ColorTargetState::from(TextureFormat::Rg16Float))],
            ..default()
        }),
        ..default()
    };
    let number = prepare::number_pipeline(&prepass, default());
    assert_eq!(number.vertex, prepass.vertex);
    assert_eq!(number.primitive, prepass.primitive);
    assert_eq!(number.multisample.count, 4);
    assert!(!number.multisample.alpha_to_coverage_enabled);
    let depth = number.depth_stencil.unwrap();
    assert_eq!(depth.depth_write_enabled, Some(false));
    assert_eq!(depth.depth_compare, Some(CompareFunction::Equal));
    let targets = number.fragment.unwrap().targets;
    let [Some(target)] = targets.as_slice() else {
        panic!("one target");
    };
    let blend = target.blend.unwrap().color;
    assert_eq!(
        (blend.src_factor, blend.dst_factor),
        (BlendFactor::Constant, BlendFactor::Zero)
    );
}
