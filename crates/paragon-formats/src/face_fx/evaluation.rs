use std::collections::HashMap;

use super::{Actor, Anim, FaceGraphNode, MasterBone};

const EPSILON: f32 = f32::EPSILON; // 1.1920929e-7, the exe's 0xB2B574
const CORRECTIVE: u32 = 9;
const MATERIAL_TARGET: u32 = 8;

/// A bone's transform after the face graph, as the bone update computes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoneTransform {
    pub position: [f32; 3],
    /// `w, x, y, z`: the turn on the reference, `rotation_delta` times it.
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    /// `w, x, y, z`: the turn from the reference, as the engine works it out.
    pub rotation_delta: [f32; 4],
    /// `x, y, z, w`: `rotation_delta` as the engine hands it to the node, `[x, z, y, -w]`.
    pub node_rotation: [f32; 4],
    /// `(position - reference) / 100` with y and z swapped, as the engine hands it to the node.
    pub position_delta: [f32; 3],
}

impl Default for BoneTransform {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            rotation: [1.0, 0.0, 0.0, 0.0],
            scale: [1.0; 3],
            rotation_delta: [1.0, 0.0, 0.0, 0.0],
            node_rotation: [0.0, 0.0, 0.0, -1.0],
            position_delta: [0.0; 3],
        }
    }
}

/// What a time of an animation makes of an actor's face.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceState {
    /// By node index.
    pub node_values: Vec<f32>,
    /// `mml_fEmotionsMapWeight`'s slots, from the type 8 nodes by their `"Material parameter index"`.
    pub emotion_weights: [f32; 8],
    /// By master bone.
    pub bones: Vec<BoneTransform>,
}

/// Returns a link function's value for an input `x` and the link's parameters, by its id; ids above 10 give 0, and so
/// does the corrective (9), which the node handles.
pub fn link_function(function_id: u32, p: &[f32], x: f32) -> f32 {
    match function_id {
        1 => {
            // Linear: m * x + b
            if p.len() == 2 {
                (p[0] * x) + p[1]
            } else if p.len() == 1 {
                p[0] * x
            } else {
                x
            }
        }
        2 => param(p, 0, 1.0) * (x * x.abs()),
        3 => param(p, 0, 1.0) * (x * x * x),
        4 => {
            if x == 0.0 {
                0.0
            } else {
                param(p, 0, 1.0) * x.abs().sqrt().copysign(x)
            }
        }
        5 => -x,
        6 => {
            if x.abs() < EPSILON {
                0.0
            } else {
                1.0 / x
            }
        }
        7 => {
            if x <= 1.0 {
                1.0
            } else {
                1.0 / x
            }
        }
        8 => param(p, 0, 1.0),
        10 => {
            // ClampedLinear: m, clampx, clampy, clampdir
            if p.len() == 4 {
                let beyond = if p[3] > 0.0 { x > p[1] } else { x < p[1] };
                if beyond { (p[0] * (x - p[1])) + p[2] } else { p[2] }
            } else if p.len() == 1 {
                if x > 0.0 { p[0] * x } else { 0.0 }
            } else {
                x
            }
        }
        _ => 0.0,
    }
}

/// Returns every node's value at a time: the animation's curves set their nodes (found by name), then one pass in the
/// file's node order.
pub fn evaluate_graph(actor: &Actor, anim: &Anim, time: f32) -> Vec<f32> {
    let mut values = vec![0.0_f32; actor.nodes.len()];
    if !anim.curves.is_empty() {
        let mut by_name = HashMap::with_capacity(actor.nodes.len());
        for (i, node) in actor.nodes.iter().enumerate() {
            by_name.entry(node.name.as_str()).or_insert(i);
        }
        for curve in &anim.curves {
            if let Some(&idx) = by_name.get(curve.node_name.as_str()) {
                values[idx] = curve.evaluate(time);
            }
        }
    }
    for (i, node) in actor.nodes.iter().enumerate() {
        // Only the prefix has been evaluated. Self and forward links still see zero.
        let (evaluated, pending) = values.split_at_mut(i);
        pending[0] = node_value(node, &actor.nodes, evaluated, pending[0]);
    }
    values
}

/// Returns the master bones' transforms for node values (from [`evaluate_graph`]).
pub fn evaluate_bones(actor: &Actor, node_values: &[f32]) -> Vec<BoneTransform> {
    actor.bones.iter().map(|bone| bone_at(bone, node_values)).collect()
}

/// Returns the face at a time of an animation, in seconds as the curves' keys are.
pub fn evaluate(actor: &Actor, anim: &Anim, time: f32) -> FaceState {
    let node_values = evaluate_graph(actor, anim, time);
    let bones = evaluate_bones(actor, &node_values);
    let mut emotion_weights = [0.0_f32; 8];
    for (i, node) in actor.nodes.iter().enumerate() {
        if node.kind != MATERIAL_TARGET {
            continue;
        }
        for property in &node.user_properties {
            if property.name == "Material parameter index"
                && let Some(slot) = emotion_weights.get_mut(property.b as usize)
            {
                *slot = node_values[i];
            }
        }
    }
    FaceState {
        node_values,
        emotion_weights,
        bones,
    }
}

fn param(p: &[f32], i: usize, fallback: f32) -> f32 {
    p.get(i).copied().unwrap_or(fallback)
}

fn corrected(corrective: f32, input: &FaceGraphNode, input_value: f32, factor: f32) -> f32 {
    let activity = (input.max_reciprocal * input_value).max(-input.min_reciprocal * input_value);
    (corrective + (factor * activity)).min(1.0)
}

fn initial_accumulator(node: &FaceGraphNode) -> f32 {
    if node.links.is_empty() || node.input_operation == 0 {
        0.0
    } else {
        1.0
    }
}

fn node_value(node: &FaceGraphNode, nodes: &[FaceGraphNode], values: &[f32], pending: f32) -> f32 {
    let mut acc = initial_accumulator(node);
    let mut corrective = 0.0_f32;
    for link in &node.links {
        let idx = link.input_node as usize;
        if idx >= nodes.len() {
            continue;
        }
        let x = values.get(idx).copied().unwrap_or(0.0);
        if link.function_id == CORRECTIVE {
            corrective = corrected(corrective, &nodes[idx], x, param(&link.parameters, 0, 1.0));
            continue;
        }
        let y = link_function(link.function_id, &link.parameters, x);
        acc = if node.input_operation == 0 { acc + y } else { acc * y };
    }
    let v = (acc + pending) * (1.0 - corrective);
    v.min(node.max).max(node.min)
}

type Quat = [f32; 4]; // w, x, y, z

fn multiply(a: Quat, b: Quat) -> Quat {
    let w = ((a[0] * b[0]) - (a[1] * b[1])) - ((a[2] * b[2]) + (a[3] * b[3]));
    let x = ((a[0] * b[1]) + (a[1] * b[0])) + ((a[2] * b[3]) - (a[3] * b[2]));
    let y = ((a[0] * b[2]) - (a[1] * b[3])) + ((a[2] * b[0]) + (a[3] * b[1]));
    let z = ((a[0] * b[3]) + (a[1] * b[2])) - ((a[2] * b[1]) - (a[3] * b[0]));
    [w, x, y, z]
}

fn dot(a: Quat, b: Quat) -> f32 {
    ((a[0] * b[0]) + (a[1] * b[1])) + ((a[2] * b[2]) + (a[3] * b[3]))
}

fn mix(a: f32, from: Quat, b: f32, to: Quat) -> Quat {
    [
        (a * from[0]) + (b * to[0]),
        (a * from[1]) + (b * to[1]),
        (a * from[2]) + (b * to[2]),
        (a * from[3]) + (b * to[3]),
    ]
}

fn blend(from: Quat, mut to: Quat, v: f32) -> Quat {
    let mut d = dot(from, to);
    if d < 0.0 {
        for c in &mut to {
            *c = -*c;
        }
        d = -d;
    }
    let mut a = 1.0 - v;
    let mut b = v;
    if d <= 0.55 {
        let angle = d.min(1.0).acos();
        let sine = angle.sin();
        if sine > EPSILON {
            a = ((1.0 - v) * angle).sin() / sine;
            b = (v * angle).sin() / sine;
        }
    }
    mix(a, from, b, to)
}

fn bone_at(master: &MasterBone, values: &[f32]) -> BoneTransform {
    let mut rotation: Quat = [1.0, 0.0, 0.0, 0.0];
    let mut position = master.reference.position;
    let mut scale = master.reference.scale;
    for pose in &master.poses {
        let v = values.get(pose.node_index as usize).copied().unwrap_or(0.0);
        if v.abs() < EPSILON {
            continue;
        }
        for i in 0..3 {
            position[i] += v * pose.pose.position[i];
            scale[i] += v * pose.pose.scale[i];
        }
        rotation = multiply(
            rotation,
            multiply(
                blend(master.reference.rotation, pose.pose.rotation, v),
                master.conjugate,
            ),
        );
    }
    let length = dot(rotation, rotation).sqrt();
    if length < EPSILON {
        rotation = [1.0, 0.0, 0.0, 0.0];
    } else {
        for c in &mut rotation {
            *c /= length;
        }
    }
    BoneTransform {
        position,
        rotation: multiply(rotation, master.reference.rotation),
        scale,
        rotation_delta: rotation,
        node_rotation: [rotation[1], rotation[3], rotation[2], -rotation[0]],
        position_delta: [
            (position[0] - master.reference.position[0]) / 100.0,
            (position[2] - master.reference.position[2]) / 100.0,
            (position[1] - master.reference.position[1]) / 100.0,
        ],
    }
}
