//! What the performer's tests share.

use crate::creature::clipset::ClipSet;
use crate::scripting::performer::Performer;
use crate::scripting::rules;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::world::state::object::ObjectType;

pub(super) fn figure_of_row(row: i32) -> Performer {
    let mut p = Performer::new(AnimationNodeIndex::new(0), HashMap::default());
    p.appearance_row = row;
    p
}

/// A creature in the script world and drawn, with what its commands keep on its entity.
pub(super) fn creature(app: &mut App) -> (Entity, u32) {
    let id = {
        let w = rules::rules_mut(app.world_mut());
        let area = w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO);
        w.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO)
    };
    let node = AnimationNodeIndex::new(1);
    let entity = crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        id,
        (
            Performer::new(node, HashMap::default()),
            crate::world::level::Walker::default(),
            AnimationPlayer::default(),
            ClipSet::new(),
            Transform::IDENTITY,
        ),
    );
    (entity, id)
}

pub(super) fn set(app: &mut App, id: u32, key: &'static str, value: i32) {
    let w = rules::rules_mut(app.world_mut());
    // The combat state as a script's SetCombatState sets it, the enter or the leave run inside the call.
    if key == "combat_state" {
        paragon_core::game::combat::combat_state::set_combat_state(
            &mut paragon_core::scripting::delivery::functions(w).game,
            id,
            value,
        );
        return;
    }
    // The combat record's other words as they are named, written as they are.
    if !w.creature_mut(id).unwrap().combat.set_word(key, value) {
        w.set_object_field(id, key, paragon_core::world::state::record::Value::Int(value));
    }
}

/// Both hands' drawn bytes, as a clip's two events leave them.
pub(super) fn hands(app: &mut App, id: u32, drawn: bool) {
    let w = rules::rules_mut(app.world_mut());
    w.creature_mut(id)
        .unwrap()
        .combat
        .set_weapons_drawn(drawn, paragon_core::game::combat::combat_data::DrawnHand::Both);
}

pub(crate) fn event_track(id: u32, times: &[f64]) -> Vec<u8> {
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec, Writer};

    let mut track = Writer::new("EVT", "V1.0");
    let event = track.add_template(
        "EVNT",
        &[FieldSpec::scalar(4016, Type::F64), FieldSpec::scalar(4017, Type::U32)],
    );
    let root = track.root("EVT", &[FieldSpec::of_struct(4020, event, LIST)]);
    let marks = track.structs(root, 4020, times.len());
    for &mark in &marks {
        track.u32(mark, 4017, id);
    }
    // Writer has no f64 setter. Time is the first field in each mark.
    let mut bytes = track.save();
    let data = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
    for (mark, time) in marks.iter().zip(times) {
        let start = data + mark.at;
        bytes[start..start + 8].copy_from_slice(&time.to_le_bytes());
    }
    bytes
}

/// Row 148 exits through 152, each of a state of its own, whose event 32 adds the killer's row (364, a node of the creature's own tree, 2 s) if it
/// occurs in the chain.
pub(crate) fn pose_install() -> paragon_assets::Index {
    use crate::scripting::install_data::test_table;
    use paragon_formats::gda::Cell::{Int, Text};
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec, Writer};
    let index = paragon_assets::Index::build(&std::env::temp_dir().join("paragon-pose-rows"), None, None).unwrap();
    index.add_virtual_file(
        "test",
        "m2da_base.gda",
        test_table(&["ID", "Worksheet"], &[&[Int(0), Text("anim_base".into())]]),
    );
    index.add_virtual_file(
        "test",
        "anim_base.gda",
        test_table(
            &["ID", "AnimName", "TransitionTo", "State", "Replacement"],
            &[
                &[Int(100), Text("draw".into()), Int(0), Int(0), Int(0)],
                &[Int(110), Text("draw_unarmed".into()), Int(0), Int(0), Int(0)],
                &[Int(148), Text("fall".into()), Int(152), Int(2), Int(0)],
                &[Int(149), Text("absent".into()), Int(0), Int(0), Int(152)],
                &[Int(152), Text("rise".into()), Int(364), Int(3), Int(0)],
                &[Int(364), Text("die".into()), Int(0), Int(4), Int(0)],
            ],
        ),
    );
    let anb = |nodes: &[(&str, f32)]| {
        let mut tree = Writer::new("ANBT", "V1.0");
        let node = tree.add_template(
            "NODE",
            &[
                FieldSpec::scalar(4024, Type::String),
                FieldSpec::scalar(4025, Type::String),
                FieldSpec::scalar(4027, Type::U32),
            ],
        );
        let root = tree.root("TREE", &[FieldSpec::of_struct(4021, node, LIST)]);
        for (at, &(name, _)) in tree.structs(root, 4021, nodes.len()).into_iter().zip(nodes) {
            tree.string(at, 4024, name);
            tree.string(at, 4025, &format!("{name}.ani"));
            tree.u32(at, 4027, 1);
        }
        tree.save()
    };
    let clips = [("rise", 1.0), ("die", 2.0), ("draw", 1.0), ("draw_unarmed", 1.0)];
    index.add_virtual_file("test", "pose.anb", anb(&clips));
    index.add_virtual_file(
        "test",
        "pose_unarmed.anb",
        anb(&[("rise", 1.0), ("die", 2.0), ("draw_unarmed", 1.0)]),
    );
    for (name, seconds) in clips {
        let mut clip = Writer::new("ANI", "V1.0");
        let root = clip.root("ANI", &[FieldSpec::scalar(4009, Type::F32)]);
        clip.f32(root, 4009, seconds);
        index.add_virtual_file("test", &format!("{name}.ani"), clip.save());
    }
    index.add_virtual_file("test", "rise.evt", event_track(32, &[0.5]));
    index
}

pub(super) fn pose_app() -> (App, Entity, u32) {
    use crate::world::level::{ClipRest, ClipTree, Install};
    let mut app = App::new();
    rules::rules_into(app.world_mut(), default());
    app.insert_resource(Install(std::sync::Arc::new(pose_install())))
        .init_resource::<Assets<AnimationGraph>>()
        .init_resource::<Assets<AnimationClip>>()
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>();
    let (drawing, creature) = creature(&mut app);
    let graph = app
        .world_mut()
        .resource_mut::<Assets<AnimationGraph>>()
        .add(AnimationGraph::new());
    app.world_mut().entity_mut(drawing).insert((
        AnimationGraphHandle(graph),
        ClipRest(default(), Vec3::ONE, default()),
        ClipTree {
            appearance: 0,
            gender: 0,
        },
    ));
    app.world_mut().get_mut::<Performer>(drawing).unwrap().borrowed = Some("pose.anb".into());
    (app, drawing, creature)
}
