use super::bake::Baked;
use super::lod::LodSlot;
use super::lod::LodValues;
use super::lod::TreeLevels;
use super::mesh::leaf_mesh;
use super::mesh::leaf_solid_mesh;
use super::wind::WIND_LEAF_ANGLES;
use crate::render::material::{
    tree::ATTRIBUTE_TREE_B, tree::ATTRIBUTE_TREE_CENTRE, tree::ATTRIBUTE_TREE_LEAF, tree::ATTRIBUTE_TREE_N,
    tree::ATTRIBUTE_TREE_WIND,
};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use paragon_core::math::angle::RADIANS_PER_DEGREE;
use paragon_core::rendering::tree_lod::cut_alpha;

#[test]
fn wind_counter_belongs_to_each_app_and_wraps() {
    let mut first = App::new();
    let mut second = App::new();
    first.init_resource::<super::wind::WindCounter>();
    second.init_resource::<super::wind::WindCounter>();
    assert_eq!(first.world_mut().resource_mut::<super::wind::WindCounter>().next(), 0);
    assert_eq!(first.world_mut().resource_mut::<super::wind::WindCounter>().next(), 1);
    assert_eq!(second.world_mut().resource_mut::<super::wind::WindCounter>().next(), 0);
    first.world_mut().resource_mut::<super::wind::WindCounter>().0 = u32::MAX;
    assert_eq!(
        first.world_mut().resource_mut::<super::wind::WindCounter>().next(),
        u32::MAX
    );
    assert_eq!(first.world_mut().resource_mut::<super::wind::WindCounter>().next(), 0);
}

/// A leaf as a test gives it: its centre, its four corners' normals, its card, its wind (two weights, two
/// matrices).
struct TestLeaf {
    centre: [f32; 3],
    normals: [[f32; 3]; 4],
    card: u8,
    weights: [f32; 2],
    matrices: [u8; 2],
    /// Its tangent and binormal at corner 0.
    tangent: [f32; 3],
    binormal: [f32; 3],
}

fn leaf(centre: [f32; 3], card: u8) -> TestLeaf {
    TestLeaf {
        centre,
        normals: [[0.0, 0.0, 1.0]; 4],
        card,
        weights: [0.0, 0.0],
        matrices: [0, 0],
        tangent: [0.0; 3],
        binormal: [0.0; 3],
    }
}

/// A card's leaf mesh as a test gives it, in its own space.
struct TestMesh {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

/// A triangle of three vertices at the origin.
fn triangle() -> TestMesh {
    TestMesh {
        positions: vec![[0.0; 3]; 3],
        normals: vec![[0.0; 3]; 3],
        uv: vec![[0.0; 2]; 3],
        indices: vec![0, 1, 2],
    }
}

/// A leaf card as a test gives it: its dimensions, pivot, two angles in degrees, four uvs, and its leaf mesh if any.
struct TestCard {
    width: f32,
    height: f32,
    pivot: [f32; 2],
    degrees: [f32; 2],
    uv: [[f32; 2]; 4],
    mesh: Option<TestMesh>,
}

fn card(mesh: bool) -> TestCard {
    TestCard {
        width: 0.0,
        height: 0.0,
        pivot: [0.5, 0.5],
        degrees: [0.0, 0.0],
        uv: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        mesh: mesh.then(triangle),
    }
}

fn mesh_card(mesh: TestMesh) -> TestCard {
    TestCard {
        mesh: Some(mesh),
        ..card(false)
    }
}

#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn u32(&mut self, v: u32) {
        self.0.extend(v.to_le_bytes());
    }
    fn f32s(&mut self, vs: &[f32]) {
        for v in vs {
            self.0.extend(v.to_le_bytes());
        }
    }
    fn pad(&mut self) {
        while !self.0.len().is_multiple_of(4) {
            self.0.push(0);
        }
    }
}

fn write_test_card(b: &mut Bytes, c: &TestCard, legacy_v7: bool) {
    b.f32s(&[c.width, c.height, c.pivot[0], c.pivot[1], c.degrees[0], c.degrees[1]]);
    b.f32s(c.uv.as_flattened());
    if legacy_v7 {
        // Non-zero sentinel legacy SCard::m_pCoords to ensure read_legacy_v7 ignores them.
        b.f32s(&[99.0; 12]);
    }
    if let Some(m) = &c.mesh {
        b.u32(m.positions.len() as u32);
        b.f32s(m.positions.as_flattened());
        b.f32s(m.normals.as_flattened());
        b.f32s(m.uv.as_flattened());
        b.u32(m.indices.len() as u32);
        for &i in &m.indices {
            b.u32(i);
        }
    } else {
        b.u32(0);
    }
}

fn write_test_leaves(b: &mut Bytes, leaves: &[TestLeaf]) {
    b.u32(leaves.len() as u32);
    for l in leaves {
        b.f32s(&l.centre);
    }
    for l in leaves {
        b.f32s(l.normals.as_flattened());
    }
    for l in leaves {
        b.f32s(&l.binormal);
    }
    for l in leaves {
        b.f32s(&l.tangent);
    }
    b.f32s(&vec![0.0; leaves.len()]); // dimming
    for l in leaves {
        b.f32s(&l.weights);
    }
    b.0.extend(vec![0; leaves.len() * 5]); // colours, maps
    b.0.extend(leaves.iter().map(|l| l.card));
    b.0.extend(leaves.iter().flat_map(|l| l.matrices));
    b.pad();
}

/// A baked tree of the given leaf levels, leaf scalars and shared cards, in the baker's PTRE v8 form, read back.
fn baked(levels: &[Vec<TestLeaf>], scalars: [f32; 2], cards: &[TestCard]) -> Baked {
    baked_in([0.0; 3], [0.0; 3], levels, scalars, cards)
}

/// [`baked`] with its bounding box from `min` to `max`.
fn baked_in(min: [f32; 3], max: [f32; 3], levels: &[Vec<TestLeaf>], scalars: [f32; 2], cards: &[TestCard]) -> Baked {
    let per_lod: Vec<(&[TestLeaf], &[TestCard])> = levels.iter().map(|l| (l.as_slice(), cards)).collect();
    let bytes = ptree_v8_bytes(min, max, &per_lod, scalars);
    Baked::read(&bytes).expect("the test tree reads")
}

/// Encodes PTRE v8 bytes with distinct per-LOD card tables (`SLeaf[lod].m_pCards`).
fn ptree_v8_bytes(min: [f32; 3], max: [f32; 3], levels: &[(&[TestLeaf], &[TestCard])], scalars: [f32; 2]) -> Vec<u8> {
    let mut b = Bytes::default();
    b.0.extend(b"PTRE");
    b.u32(8);
    b.f32s(&min);
    b.f32s(&max);
    b.f32s(&[0.0; 2]); // the size and its variance
    for _ in 0..6 {
        b.u32(0); // the maps' names
    }
    for _ in 0..2 {
        b.f32s(&[0.0]); // the branches and fronds: no vertices, no levels
        b.u32(0);
        b.u32(0);
    }
    b.u32(levels.len() as u32);
    for &(leaves, cards) in levels {
        write_test_leaves(&mut b, leaves);
        b.u32(cards.len() as u32);
        for c in cards {
            write_test_card(&mut b, c, false);
        }
    }
    b.f32s(&scalars);
    b.f32s(&[0.0, 0.0]); // the billboard: none
    b.u32(0);
    b.f32s(&[0.0; 3]);
    b.u32(0); // no level samples
    b.u32(0); // no collision objects
    b.0
}

/// Encodes legacy PTRE v7 bytes (single shared card table + legacy 12-float `m_pCoords`).
fn ptree_v7_bytes(
    min: [f32; 3],
    max: [f32; 3],
    levels: &[Vec<TestLeaf>],
    scalars: [f32; 2],
    cards: &[TestCard],
) -> Vec<u8> {
    let mut b = Bytes::default();
    b.0.extend(b"PTRE");
    b.u32(7);
    b.f32s(&min);
    b.f32s(&max);
    b.f32s(&[0.0; 2]);
    for _ in 0..6 {
        b.u32(0);
    }
    for _ in 0..2 {
        b.f32s(&[0.0]);
        b.u32(0);
        b.u32(0);
    }
    b.u32(levels.len() as u32);
    for leaves in levels {
        write_test_leaves(&mut b, leaves);
    }
    b.f32s(&scalars);
    b.u32(cards.len() as u32);
    for c in cards {
        write_test_card(&mut b, c, true);
    }
    b.f32s(&[0.0, 0.0]);
    b.u32(0);
    b.f32s(&[0.0; 3]);
    b.u32(0);
    b.u32(0);
    b.0
}

fn f32x4(mesh: &Mesh, attribute: MeshVertexAttribute) -> Vec<[f32; 4]> {
    match mesh.attribute(attribute) {
        Some(VertexAttributeValues::Float32x4(v)) => v.clone(),
        other => panic!("not float4: {other:?}"),
    }
}

fn f32x2(mesh: &Mesh, attribute: MeshVertexAttribute) -> Vec<[f32; 2]> {
    match mesh.attribute(attribute) {
        Some(VertexAttributeValues::Float32x2(v)) => v.clone(),
        other => panic!("not float2: {other:?}"),
    }
}

fn f32x3(mesh: &Mesh, attribute: MeshVertexAttribute) -> Vec<[f32; 3]> {
    match mesh.attribute(attribute) {
        Some(VertexAttributeValues::Float32x3(v)) => v.clone(),
        other => panic!("not float3: {other:?}"),
    }
}

fn indices(mesh: &Mesh) -> Vec<u32> {
    match mesh.indices() {
        Some(Indices::U32(v)) => v.clone(),
        other => panic!("not u32 indices: {other:?}"),
    }
}

/// 0x0052C614: each leaf level is filled on its own; a level of no leaves (0x0052C65C) gives nothing.
#[test]
fn each_leaf_level_is_its_own_mesh_and_an_empty_one_none() {
    let tree = baked(&[vec![leaf([1.0, 2.0, 3.0], 0)], vec![]], [0.0, 0.0], &[card(false)]);
    let first = leaf_mesh(&tree, 0).expect("level 0 has a card leaf");
    assert_eq!(f32x3(&first, Mesh::ATTRIBUTE_POSITION), vec![[1.0, 2.0, 3.0]; 4]);
    assert!(leaf_mesh(&tree, 1).is_none());
    assert!(leaf_mesh(&tree, 2).is_none());
}

/// 0x0052C672: a leaf whose card is a mesh gets no card vertices, and the next card leaf's follow on directly.
#[test]
fn a_mesh_cards_leaf_gets_no_vertices_and_the_next_packs_on() {
    let level = vec![
        leaf([1.0, 0.0, 0.0], 1),
        leaf([2.0, 0.0, 0.0], 0),
        leaf([3.0, 0.0, 0.0], 1),
    ];
    let tree = baked(&[level], [0.0, 0.0], &[card(true), card(false)]);
    let mesh = leaf_mesh(&tree, 0).unwrap();
    let positions = f32x3(&mesh, Mesh::ATTRIBUTE_POSITION);
    assert_eq!(positions.len(), 8);
    assert_eq!(positions[..4], [[1.0, 0.0, 0.0]; 4]);
    assert_eq!(positions[4..], [[3.0, 0.0, 0.0]; 4]);
    assert_eq!(indices(&mesh), vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]);
    // A level whose every leaf is a mesh card has no card mesh.
    let all_mesh = baked(&[vec![leaf([0.0; 3], 0)]], [0.0, 0.0], &[card(true)]);
    assert!(leaf_mesh(&all_mesh, 0).is_none_or(|m| f32x3(&m, Mesh::ATTRIBUTE_POSITION).is_empty()));
}

/// 0x0052C626..0x0052C64D: a card is two triangles over its corners 0, 1, 2 and 0, 2, 3.
#[test]
fn a_card_is_two_triangles_0_1_2_and_0_2_3() {
    let tree = baked(&[vec![leaf([0.0; 3], 0)]], [0.0, 0.0], &[card(false)]);
    assert_eq!(indices(&leaf_mesh(&tree, 0).unwrap()), vec![0, 1, 2, 0, 2, 3]);
}

/// 0x0052C6D6..0x0052C6FB: every corner's position is its leaf's centre (the corners' offsets are added to it;
/// the test cards' are zero).
#[test]
fn every_corner_is_placed_at_its_leafs_centre() {
    let tree = baked(
        &[vec![leaf([4.0, -5.0, 6.5], 0), leaf([-1.0, 7.0, 0.25], 0)]],
        [0.0, 0.0],
        &[card(false)],
    );
    let positions = f32x3(&leaf_mesh(&tree, 0).unwrap(), Mesh::ATTRIBUTE_POSITION);
    assert_eq!(positions[..4], [[4.0, -5.0, 6.5]; 4]);
    assert_eq!(positions[4..], [[-1.0, 7.0, 0.25]; 4]);
}

/// 0x0052C70B..0x0052C73F: corner k of leaf i takes normal i*4 + k, not the leaf's corner-0 normal.
#[test]
fn each_corner_takes_its_own_normal() {
    let mut second = leaf([0.0; 3], 0);
    second.normals = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]];
    let tree = baked(&[vec![leaf([0.0; 3], 0), second]], [0.0, 0.0], &[card(false)]);
    let normals = f32x3(&leaf_mesh(&tree, 0).unwrap(), Mesh::ATTRIBUTE_NORMAL);
    assert_eq!(
        normals[4..],
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]
    );
}

/// 0x0052C755..0x0052C775: corner k's texture coordinate is the card's uv k.
#[test]
fn each_corner_takes_its_cards_uv() {
    let mut c = card(false);
    c.uv = [[0.1, 0.2], [0.3, 0.4], [0.5, 0.6], [0.7, 0.8]];
    let tree = baked(&[vec![leaf([0.0; 3], 0)]], [0.0, 0.0], &[c]);
    assert_eq!(
        f32x2(&leaf_mesh(&tree, 0).unwrap(), Mesh::ATTRIBUTE_UV_0),
        vec![[0.1, 0.2], [0.3, 0.4], [0.5, 0.6], [0.7, 0.8]]
    );
}

/// 0x0052C7D5..0x0052C7EF: the card's angles are its degrees times the double at 0x00AF14C0, rounded to a float.
#[test]
fn card_angles_are_degrees_times_the_exes_factor() {
    let mut c = card(false);
    c.degrees = [30.0, -75.0];
    let tree = baked(&[vec![leaf([0.0; 3], 0)]], [0.0, 0.0], &[c]);
    let turns = f32x4(&leaf_mesh(&tree, 0).unwrap(), ATTRIBUTE_TREE_LEAF);
    let a0 = 30.0 * RADIANS_PER_DEGREE;
    let a1 = -75.0 * RADIANS_PER_DEGREE;
    for t in turns {
        assert_eq!(t[0].to_bits(), a0.to_bits());
        assert_eq!(t[1].to_bits(), a1.to_bits());
    }
}

/// 0x0052C68E: the angle index is the leaf's number modulo the leaf angle matrices.
#[test]
fn the_angle_index_is_the_leaf_number_modulo_the_angles() {
    let level: Vec<_> = (0..WIND_LEAF_ANGLES + 2).map(|_| leaf([0.0; 3], 0)).collect();
    let tree = baked(&[level], [0.0, 0.0], &[card(false)]);
    let turns = f32x4(&leaf_mesh(&tree, 0).unwrap(), ATTRIBUTE_TREE_LEAF);
    for (v, t) in turns.iter().enumerate() {
        assert_eq!(t[2], ((v / 4) % WIND_LEAF_ANGLES) as f32);
    }
    assert_eq!(turns[(WIND_LEAF_ANGLES + 1) * 4][2], 1.0);
}

/// 0x0052C672 with 0x0052C68E: the angle index counts every leaf, the skipped mesh-card leaves too.
#[test]
fn the_angle_index_counts_the_skipped_mesh_leaves() {
    let level = vec![leaf([0.0; 3], 1), leaf([0.0; 3], 1), leaf([0.0; 3], 0)];
    let tree = baked(&[level], [0.0, 0.0], &[card(false), card(true)]);
    let turns = f32x4(&leaf_mesh(&tree, 0).unwrap(), ATTRIBUTE_TREE_LEAF);
    assert_eq!(turns.len(), 4);
    assert!(turns.iter().all(|t| t[2] == 2.0));
}

/// 0x0052C81E..0x0052C86B: the wind is (matrix 0, weight 0, matrix 1, weight 1) of the leaf.
#[test]
fn the_wind_is_matrix_weight_matrix_weight() {
    let mut l = leaf([0.0; 3], 0);
    l.weights = [0.25, 0.75];
    l.matrices = [3, 5];
    let tree = baked(&[vec![l]], [0.0, 0.0], &[card(false)]);
    assert_eq!(
        f32x4(&leaf_mesh(&tree, 0).unwrap(), ATTRIBUTE_TREE_WIND),
        vec![[3.0, 0.25, 5.0, 0.75]; 4]
    );
}

/// 0x0052C5E9..0x0052C5FD: the rock and rustle scalars are SLeaf[0]'s two floats.
#[test]
fn the_leaf_scalars_are_the_rock_and_rustle() {
    let tree = baked(&[vec![leaf([0.0; 3], 0)]], [0.4, 1.5], &[card(false)]);
    assert_eq!(tree.leaf_scalars, [0.4, 1.5]);
}

/// UpdateBoundingSphere 0x0052E3B4: the box's max - min is taken before halving, so the size goes by the box's
/// extent and not where it sits.
#[test]
fn the_size_takes_the_boxs_extent_not_its_place() {
    let centred = baked_in([-1.0, -2.0, -3.0], [1.0, 2.0, 3.0], &[], [0.0, 0.0], &[]);
    let moved = baked_in([9.0, 8.0, 10.0], [11.0, 12.0, 16.0], &[], [0.0, 0.0], &[]);
    assert_eq!(centred.half_extent, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(moved.half_extent, Vec3::new(1.0, 2.0, 3.0));
}

/// A leaf whose frame at corner 0 is tangent y, binormal z, normal x (its corners 1..3 have other normals).
fn framed(centre: [f32; 3], card: u8) -> TestLeaf {
    TestLeaf {
        normals: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
        tangent: [0.0, 1.0, 0.0],
        binormal: [0.0, 0.0, 1.0],
        ..leaf(centre, card)
    }
}

/// A mesh of `n` vertices, vertex v at (v, 0, 0), as one triangle fan's list.
fn numbered(n: u32) -> TestMesh {
    TestMesh {
        positions: (0..n).map(|v| [v as f32, 0.0, 0.0]).collect(),
        normals: vec![[0.0, 0.0, 1.0]; n as usize],
        uv: (0..n).map(|v| [v as f32 * 0.25, 1.0 - v as f32 * 0.25]).collect(),
        indices: (1..n - 1).flat_map(|v| [0, v, v + 1]).collect(),
    }
}

/// 0x0052C983, 0x0052C98B: only a leaf whose card has a mesh (more than 2 indices) is a leaf mesh; card leaves
/// add nothing to it.
#[test]
fn only_mesh_card_leaves_are_drawn_as_meshes() {
    let level = vec![
        leaf([1.0, 0.0, 0.0], 0),
        leaf([2.0, 0.0, 0.0], 1),
        leaf([3.0, 0.0, 0.0], 0),
    ];
    let tree = baked(&[level], [0.0, 0.0], &[card(false), card(true)]);
    let mesh = leaf_solid_mesh(&tree, 0).unwrap();
    assert_eq!(f32x3(&mesh, ATTRIBUTE_TREE_CENTRE), vec![[2.0, 0.0, 0.0]; 3]);
    assert_eq!(indices(&mesh), vec![0, 1, 2]);
}

/// 0x0052C9D0..0x0052CB99: a mesh leaf adds one vertex per mesh vertex, in the mesh's order, after the leaves
/// before.
#[test]
fn mesh_leaves_vertices_follow_in_leaf_order() {
    let mut first = leaf([0.0; 3], 0);
    first.tangent = [1.0, 0.0, 0.0];
    let mut second = leaf([10.0, 0.0, 0.0], 1);
    second.tangent = [1.0, 0.0, 0.0];
    let tree = baked(
        &[vec![first, second]],
        [0.0, 0.0],
        &[mesh_card(numbered(4)), mesh_card(numbered(3))],
    );
    let positions = f32x3(&leaf_solid_mesh(&tree, 0).unwrap(), Mesh::ATTRIBUTE_POSITION);
    let x: Vec<f32> = positions.iter().map(|p| p[0]).collect();
    assert_eq!(x, vec![0.0, 1.0, 2.0, 3.0, 10.0, 11.0, 12.0]);
}

/// 0x0052C9FE..0x0052CABE: the mesh's vertex and normal are set in the leaf's corner-0 frame (rows of tangent,
/// binormal, normal), the vertex about the leaf's centre.
#[test]
fn positions_and_normals_are_set_in_the_leafs_frame_about_its_centre() {
    let m = TestMesh {
        positions: vec![[1.0, 2.0, 3.0], [0.0; 3], [0.0; 3]],
        normals: vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        uv: vec![[0.0; 2]; 3],
        indices: vec![0, 1, 2],
    };
    let tree = baked(&[vec![framed([10.0, 20.0, 30.0], 0)]], [0.0, 0.0], &[mesh_card(m)]);
    let mesh = leaf_solid_mesh(&tree, 0).unwrap();
    // x along the tangent (y), y along the binormal (z), z along the normal (x).
    assert_eq!(
        f32x3(&mesh, Mesh::ATTRIBUTE_POSITION),
        vec![[13.0, 21.0, 32.0], [10.0, 20.0, 30.0], [10.0, 20.0, 30.0]]
    );
    assert_eq!(
        f32x3(&mesh, Mesh::ATTRIBUTE_NORMAL),
        vec![[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]
    );
}

/// 0x0052CA01, 0x0052CA35, 0x0052CA7B (leaf * 0x30: corner 0), 0x0052CABE: every vertex carries its leaf's corner-0
/// tangent, binormal and normal, and its centre.
#[test]
fn every_vertex_carries_its_leafs_corner_0_frame_and_centre() {
    let tree = baked(&[vec![framed([4.0, 5.0, 6.0], 0)]], [0.0, 0.0], &[card(true)]);
    let mesh = leaf_solid_mesh(&tree, 0).unwrap();
    assert_eq!(f32x4(&mesh, Mesh::ATTRIBUTE_TANGENT), vec![[0.0, 1.0, 0.0, 1.0]; 3]);
    assert_eq!(f32x3(&mesh, ATTRIBUTE_TREE_B), vec![[0.0, 0.0, 1.0]; 3]);
    assert_eq!(f32x3(&mesh, ATTRIBUTE_TREE_N), vec![[1.0, 0.0, 0.0]; 3]);
    assert_eq!(f32x3(&mesh, ATTRIBUTE_TREE_CENTRE), vec![[4.0, 5.0, 6.0]; 3]);
}

/// 0x0052CAD1..0x0052CAE8: a vertex's texture coordinates are its mesh vertex's.
#[test]
fn each_mesh_vertex_takes_its_meshs_uv() {
    let tree = baked(&[vec![leaf([0.0; 3], 0)]], [0.0, 0.0], &[mesh_card(numbered(3))]);
    assert_eq!(
        f32x2(&leaf_solid_mesh(&tree, 0).unwrap(), Mesh::ATTRIBUTE_UV_0),
        vec![[0.0, 1.0], [0.25, 0.75], [0.5, 0.5]]
    );
}

/// 0x0052C9B5: the angle index is the leaf's number in its level, card leaves counted, modulo the leaf angles.
#[test]
fn the_mesh_angle_index_is_the_leaf_number_modulo_the_angles() {
    let mut level: Vec<_> = (0..WIND_LEAF_ANGLES + 1).map(|_| leaf([0.0; 3], 0)).collect();
    level.push(leaf([0.0; 3], 1));
    level.push(leaf([0.0; 3], 1));
    let tree = baked(&[level], [0.0, 0.0], &[card(false), card(true)]);
    let turns = f32x4(&leaf_solid_mesh(&tree, 0).unwrap(), ATTRIBUTE_TREE_LEAF);
    let angles: Vec<f32> = turns.iter().map(|t| t[2]).collect();
    let (a, b) = (
        ((WIND_LEAF_ANGLES + 1) % WIND_LEAF_ANGLES) as f32,
        ((WIND_LEAF_ANGLES + 2) % WIND_LEAF_ANGLES) as f32,
    );
    assert_eq!(angles, vec![a, a, a, b, b, b]);
}

/// 0x0052CB18..0x0052CB70: a mesh vertex's wind is the leaf's (matrix 0, weight 0, matrix 1, weight 1).
#[test]
fn the_mesh_wind_is_matrix_weight_matrix_weight() {
    let mut l = leaf([0.0; 3], 0);
    l.weights = [0.25, 0.75];
    l.matrices = [3, 5];
    let tree = baked(&[vec![l]], [0.0, 0.0], &[card(true)]);
    assert_eq!(
        f32x4(&leaf_solid_mesh(&tree, 0).unwrap(), ATTRIBUTE_TREE_WIND),
        vec![[3.0, 0.25, 5.0, 0.75]; 3]
    );
}

/// 0x0052CBA3..0x0052CBF0: a leaf's mesh indices are offset by its first vertex, in leaf order, as one list.
#[test]
fn mesh_indices_are_offset_by_the_leafs_first_vertex() {
    let level = vec![leaf([0.0; 3], 0), leaf([0.0; 3], 2), leaf([0.0; 3], 1)];
    let tree = baked(
        &[level],
        [0.0, 0.0],
        &[mesh_card(numbered(4)), mesh_card(numbered(3)), card(false)],
    );
    assert_eq!(
        indices(&leaf_solid_mesh(&tree, 0).unwrap()),
        vec![0, 1, 2, 0, 2, 3, 4, 5, 6]
    );
}

/// 0x0052C940, 0x0052CC33: each leaf level of detail is filled from its own leaves.
#[test]
fn each_leaf_level_is_its_own_leaf_mesh() {
    let tree = baked(
        &[
            vec![leaf([1.0, 0.0, 0.0], 0)],
            vec![leaf([2.0, 0.0, 0.0], 0), leaf([3.0, 0.0, 0.0], 0)],
        ],
        [0.0, 0.0],
        &[card(true)],
    );
    let centres = |l| f32x3(&leaf_solid_mesh(&tree, l).unwrap(), ATTRIBUTE_TREE_CENTRE);
    assert_eq!(centres(0), vec![[1.0, 0.0, 0.0]; 3]);
    assert_eq!(centres(1)[..3], [[2.0, 0.0, 0.0]; 3]);
    assert_eq!(centres(1)[3..], [[3.0, 0.0, 0.0]; 3]);
}

/// 0x0052C8E9, 0x0052C95B: a level with no mesh leaves, or no leaves, or past the levels, has no leaf mesh.
#[test]
fn a_level_without_mesh_leaves_has_no_leaf_mesh() {
    let tree = baked(&[vec![leaf([0.0; 3], 0)], vec![]], [0.0, 0.0], &[card(false)]);
    assert!(leaf_solid_mesh(&tree, 0).is_none());
    assert!(leaf_solid_mesh(&tree, 1).is_none());
    assert!(leaf_solid_mesh(&tree, 2).is_none());
}

/// A tree's parts in the given slots, each with a material of its own at `variant.w` 1, under the cutoff `cutoff`.
fn cut_tree(cutoff: f32, cut_away: bool, slots: &[LodSlot]) -> (World, Vec<Entity>) {
    use super::lod::TreeLod;
    use crate::render::material::tree::DaoTree;
    use crate::render::material::tree::TreePart;
    use crate::render::render_path::PathMaterials;
    use crate::render::render_path::Vanilla;
    let mut world = World::new();
    world.insert_resource(crate::camera::cutoff::SceneCutoff(cutoff));
    world.init_resource::<Assets<DaoTree>>();
    let levels = std::sync::Arc::new(TreeLevels {
        lods: Vec::new(),
        branches: Vec::new(),
        fronds: Vec::new(),
        leaves: Vec::new(),
        leaf_meshes: Vec::new(),
        billboard: None,
        cut_away,
    });
    let mut parts = Vec::new();
    for &slot in slots {
        let part = match slot {
            LodSlot::Branch => TreePart::Branch,
            LodSlot::Frond => TreePart::Frond,
            LodSlot::Leaf(_) => TreePart::Leaf,
            LodSlot::LeafMesh(_) => TreePart::LeafMesh,
            LodSlot::Billboard => TreePart::Billboard,
        };
        let mut material = DaoTree::default();
        material.params.variant.x = part as u8 as f32;
        let handle = world.resource_mut::<Assets<DaoTree>>().add(material);
        parts.push(
            world
                .spawn((
                    TreeLod {
                        near2: 0.0,
                        far2: 0.0,
                        wind: 0,
                        slot,
                        levels: levels.clone(),
                    },
                    PathMaterials::new(Vanilla::Tree(handle), None),
                ))
                .id(),
        );
    }
    (world, parts)
}

/// g_fAlphaMultiplier each part's material is drawn at after the cut fade.
fn faded_alpha(world: &mut World, parts: &[Entity]) -> Vec<f32> {
    use bevy::ecs::system::RunSystemOnce;
    world.run_system_once(super::lod::tree_cut_fade).unwrap();
    parts
        .iter()
        .map(|&p| {
            match &world
                .get::<crate::render::render_path::PathMaterials>(p)
                .unwrap()
                .vanilla
            {
                crate::render::render_path::Vanilla::Tree(h) => {
                    world
                        .resource::<Assets<crate::render::material::tree::DaoTree>>()
                        .get(h)
                        .unwrap()
                        .params
                        .variant
                        .w
                }
                _ => panic!("a tree material"),
            }
        })
        .collect()
}

/// The cut fade's alpha on each part of a tree, by cutoff and whether the tree is cut away.
#[test]
fn tree_cut_fade_draws_each_part_at_the_cut_alpha() {
    let all = [
        LodSlot::Branch,
        LodSlot::Frond,
        LodSlot::Leaf(0),
        LodSlot::Leaf(1),
        LodSlot::LeafMesh(0),
        LodSlot::LeafMesh(1),
    ];
    let kinds = [LodSlot::Branch, LodSlot::Frond, LodSlot::Leaf(0), LodSlot::LeafMesh(0)];
    let kinds_and_billboard = [
        LodSlot::Branch,
        LodSlot::Frond,
        LodSlot::Leaf(0),
        LodSlot::LeafMesh(0),
        LodSlot::Billboard,
    ];
    let rows: [(&str, f32, bool, &[LodSlot], Vec<f32>); 7] = [
        // CreateMaterials (0x0052D870) makes one material for each of the four parts (SPT_Branch, SPT_Fronds,
        // SPT_LeafCards, SPT_LeafMeshes) and gives each the mode-2 override, which `DrawFadedInstances`
        // (0x00534CF0) turns on for kinds 1, 2, 4 and 8: every part of a cut-away tree is drawn at the cut alpha,
        // its branches too.
        ("every part, the branch too", 0.5, true, &all, vec![0.5; 6]),
        // The faded branch takes the same floor as the rest (`UpdateAlphaMultiplier` 0x0052CC60, 0.12 at
        // 0x00AF6E98): the override is the same on all four materials.
        ("the branch's floor", 0.0, true, &all[..2], vec![cut_alpha(0.0); 2]),
        // Only the faded draw turns the override on: a tree that is not cut away, and a cut-away tree while the
        // cutoff is 1, keep g_fAlphaMultiplier 1 on every part, so each is drawn under its own state.
        ("not cut away", 0.5, false, &kinds, vec![1.0; 4]),
        ("a cutoff of 1", 1.0, true, &kinds, vec![1.0; 4]),
        // `SOSMRenderFadedSpeedTrees::Execute` (0x0046F590) draws the faded trees in the main view
        // (`DrawFadedInstances` 0x00534CF0): below a cutoff of 1, a cut-away tree's four kinds are drawn at
        // max(cutoff, 0.12) (0x00AF6E98), not hidden, and its billboard is not among them.
        (
            "the faded draw",
            0.5,
            true,
            &kinds_and_billboard,
            vec![0.5, 0.5, 0.5, 0.5, 1.0],
        ),
        (
            "the faded draw's floor",
            0.05,
            true,
            &kinds_and_billboard,
            vec![0.12, 0.12, 0.12, 0.12, 1.0],
        ),
        // The billboards are none of the four materials CreateMaterials overrides, and not a kind
        // `DrawFadedInstances` draws: a cut-away tree's billboard is not faded.
        (
            "the billboard",
            0.5,
            true,
            &[LodSlot::Billboard, LodSlot::Branch],
            vec![1.0, 0.5],
        ),
    ];
    for (case, cutoff, cut_away, slots, alphas) in rows {
        let (mut world, parts) = cut_tree(cutoff, cut_away, slots);
        assert_eq!(faded_alpha(&mut world, &parts), alphas, "{case}");
    }
}

/// The group runs every frame with the cutoff of that frame (0x00BF73FC): when the cutoff moves, the faded draw
/// takes the new alpha, and back at 1 the tree is drawn whole again.
#[test]
fn sosm_render_faded_speed_trees_execute_0x0046f590_follows_the_cutoff_each_frame() {
    let (mut world, parts) = cut_tree(0.5, true, &[LodSlot::Leaf(0)]);
    assert_eq!(faded_alpha(&mut world, &parts), vec![0.5]);
    world.resource_mut::<crate::camera::cutoff::SceneCutoff>().0 = 0.25;
    assert_eq!(faded_alpha(&mut world, &parts), vec![0.25]);
    world.resource_mut::<crate::camera::cutoff::SceneCutoff>().0 = 1.0;
    assert_eq!(faded_alpha(&mut world, &parts), vec![1.0]);
}

/// A part whose material was not made (0x0052D8F0, 0x0052D9C8, 0x0052DA89, 0x0052DBBB: no material, no override)
/// is given no fade, and the others of the tree are faded as before.
#[test]
fn create_materials_0x0052d870_a_part_without_a_material_gets_no_override() {
    use crate::render::render_path::PathMaterials;
    use crate::render::render_path::Vanilla;
    use bevy::ecs::system::RunSystemOnce;
    let (mut world, parts) = cut_tree(0.5, true, &[LodSlot::Branch, LodSlot::Frond]);
    let missing = match &world.get::<PathMaterials>(parts[0]).unwrap().vanilla {
        Vanilla::Tree(h) => h.clone(),
        _ => unreachable!(),
    };
    world
        .resource_mut::<Assets<crate::render::material::tree::DaoTree>>()
        .remove(&missing);
    world.run_system_once(super::lod::tree_cut_fade).unwrap();
    assert!(
        world
            .resource::<Assets<crate::render::material::tree::DaoTree>>()
            .get(&missing)
            .is_none()
    );
    assert_eq!(faded_alpha(&mut world, &parts[1..]), vec![0.5]);
}

#[test]
fn billboard_light_refreshes_changed_and_new_materials_with_a_still_camera() {
    use crate::render::material::tree::{DaoTree, TreePart};
    use crate::render::render_path::PathCamera;

    let mut app = App::new();
    app.init_resource::<Assets<DaoTree>>()
        .add_systems(Update, super::lod::tree_billboard_light);
    let camera = app.world_mut().spawn((GlobalTransform::IDENTITY, PathCamera)).id();
    let billboard = |sun_direction: Vec3| {
        let mut material = DaoTree::default();
        material.params.variant.x = TreePart::Billboard as u8 as f32;
        material.params.sun_direction = sun_direction.extend(0.0);
        material.params.sun_color.w = -1.0;
        material
    };
    let weight = |app: &App, handle: &Handle<DaoTree>| {
        app.world()
            .resource::<Assets<DaoTree>>()
            .get(handle)
            .unwrap()
            .params
            .sun_color
            .w
    };
    let first = app
        .world_mut()
        .resource_mut::<Assets<DaoTree>>()
        .add(billboard(Vec3::X));
    app.update();
    assert_eq!(weight(&app, &first), 0.5);
    app.update();

    // Camera at IDENTITY looks along -Z (`camera_back = +Z`, game `-Y`).
    // `first` sun travels along +Z (`toward_sun` = -Z, game `+Y`): camera looks toward the sun (backlit -> 1.0).
    // `second` sun travels along -Z (`toward_sun` = +Z, game `-Y`): sun is behind the camera (frontlit -> 0.0).
    let second = {
        let mut materials = app.world_mut().resource_mut::<Assets<DaoTree>>();
        materials.get_mut(&first).unwrap().params.sun_direction = Vec3::Z.extend(0.0);
        materials.add(billboard(Vec3::NEG_Z))
    };
    app.update();
    assert_eq!(weight(&app, &first), 1.0);
    assert_eq!(weight(&app, &second), 0.0);

    // Turn camera to look along +Z (`camera_back = -Z`): frontlit/backlit weights swap.
    *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() =
        GlobalTransform::from(Transform::IDENTITY.looking_to(Vec3::Z, Vec3::Y));
    app.update();
    assert_eq!(weight(&app, &first), 0.0);
    assert_eq!(weight(&app, &second), 1.0);
}

#[test]
fn billboard_light_gates_on_asset_added_and_skips_self_modified_rescan() {
    use crate::render::material::tree::{DaoTree, TreePart};
    use crate::render::render_path::PathCamera;

    let mut app = App::new();
    app.init_resource::<Assets<DaoTree>>()
        .add_message::<AssetEvent<DaoTree>>()
        .add_systems(Update, super::lod::tree_billboard_light);
    app.world_mut().spawn((GlobalTransform::IDENTITY, PathCamera));
    let billboard = |sun_direction: Vec3| {
        let mut material = DaoTree::default();
        material.params.variant.x = TreePart::Billboard as u8 as f32;
        material.params.sun_direction = sun_direction.extend(0.0);
        material.params.sun_color.w = -1.0;
        material
    };
    let weight = |app: &App, handle: &Handle<DaoTree>| {
        app.world()
            .resource::<Assets<DaoTree>>()
            .get(handle)
            .unwrap()
            .params
            .sun_color
            .w
    };
    let first = app
        .world_mut()
        .resource_mut::<Assets<DaoTree>>()
        .add(billboard(Vec3::X));
    app.update();
    assert_eq!(weight(&app, &first), 0.5);

    // Self-emitted AssetEvent::Modified with a still camera must not trigger a rescan.
    app.world_mut()
        .resource_mut::<Assets<DaoTree>>()
        .get_mut(&first)
        .unwrap()
        .params
        .sun_direction = Vec3::Z.extend(0.0);
    app.world_mut().write_message(AssetEvent::Modified { id: first.id() });
    app.update();
    assert_eq!(weight(&app, &first), 0.5);

    // AssetEvent::Added with a still camera triggers the scan and updates the new material.
    let second = app
        .world_mut()
        .resource_mut::<Assets<DaoTree>>()
        .add(billboard(Vec3::NEG_Z));
    app.world_mut().write_message(AssetEvent::Added { id: second.id() });
    app.update();
    assert_eq!(weight(&app, &second), 0.0);
}

#[test]
fn wind_vertices_are_matrix_weight_matrix_weight() {
    let wind = super::bake::wind_vertices(&[[0.25, 0.5]], &[3, 5]);
    assert_eq!(wind, vec![[3.0, 0.25, 5.0, 0.5]]);
}

/// A PWND file of five winds and `samples` samples whose texel `t` of sample `s` in wind `k` holds the floats
/// (1000 k + 100 s + t, .1, .2, .3) offset per component, so that every row tells where it came from.
fn pwnd(samples: u32) -> Vec<u8> {
    let mut bytes = b"PWND".to_vec();
    for word in [1u32, 5, samples, super::wind::WIND_TEXELS] {
        bytes.extend(word.to_le_bytes());
    }
    for k in 0..5 {
        for s in 0..samples {
            for t in 0..super::wind::WIND_TEXELS {
                let base = (1000 * k + 100 * s + t) as f32;
                for c in 0..4 {
                    bytes.extend((base + c as f32 / 10.0).to_le_bytes());
                }
            }
        }
    }
    bytes
}

/// The float4 at (texel, sample, wind) of a wind table.
fn texel(image: &Image, texel: u32, sample: u32, wind: u32) -> [f32; 4] {
    let size = image.texture_descriptor.size;
    let data = image.data.as_deref().expect("the table's bytes");
    let at = (((wind * size.height + sample) * size.width + texel) * 16) as usize;
    let mut v = [0f32; 4];
    for (c, value) in v.iter_mut().enumerate() {
        let b = &data[at + c * 4..at + c * 4 + 4];
        *value = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    }
    v
}

#[test]
fn wind_matrices_are_28_float4() {
    // GetInstanceWindMatrices 0x00534E80 reports 0x1c0 bytes on every path: 28 float4, four rows a matrix.
    use super::wind::WIND_TEXELS;
    use super::wind::still_wind;
    use super::wind::wind_image;
    assert_eq!(WIND_TEXELS * 16, 0x1c0);
    let bytes = pwnd(3);
    let allocation = bytes.as_ptr();
    let table = wind_image(bytes).expect("a well-formed table");
    assert_eq!(table.data.as_ref().unwrap().as_ptr(), allocation);
    assert_eq!(table.texture_descriptor.size.width, 28);
    assert_eq!(still_wind().texture_descriptor.size.width, 28);
}

#[test]
fn instance_takes_its_wind_slot() {
    // With no wind of its own the instance reads the library's array for its slot k (+0x128, the counter mod 5,
    // 0x00531D00): the tag carries k, and the table's layer k is that wind's matrices.
    use super::wind::wind_image;
    use paragon_core::rendering::tree_lod::wind_tag;
    let table = wind_image(pwnd(1)).expect("a well-formed table");
    for counter in 0..12u32 {
        let k = (wind_tag(counter, 0) >> 16) & 7;
        assert_eq!(k, counter % 5);
        for t in 0..24 {
            assert_eq!(texel(&table, t, 0, k)[0], (1000 * k + t) as f32);
        }
    }
}

#[test]
fn no_slot_array_still_gives_a_whole_table() {
    // An empty or missing array still answers with 0x1c0 bytes (s_default 0x00C30438 at 0x0053524C): a file that
    // is not a table is no table, and the still wind stands in, whole, for all five slots.
    use super::wind::still_wind;
    use super::wind::wind_image;
    assert!(wind_image(Vec::new()).is_none());
    assert!(wind_image(b"PWND".to_vec()).is_none());
    assert!(wind_image(pwnd(0)).is_none());
    let mut short = pwnd(2);
    short.truncate(short.len() - 16);
    assert!(wind_image(short).is_none());
    let still = still_wind();
    let size = still.texture_descriptor.size;
    assert_eq!((size.width, size.height, size.depth_or_array_layers), (28, 1, 5));
}

#[test]
fn matrix_m_is_rows_4m_to_4m_plus_3() {
    // Matrix m's 16 floats, row by row as stored, are rows 4m..4m+3 (0x00534F2F..0x00535048), every component
    // kept.
    use super::wind::wind_image;
    let table = wind_image(pwnd(1)).expect("a well-formed table");
    for k in 0..5 {
        for m in 0..6 {
            for r in 0..4 {
                let row = 4 * m + r;
                let base = (1000 * k + row) as f32;
                assert_eq!(texel(&table, row, 0, k), [base, base + 0.1, base + 0.2, base + 0.3]);
            }
        }
    }
}

#[test]
fn matrices_past_the_winds_are_the_identity() {
    // Every matrix the wind does not give is the identity, rows (1,0,0,0) (0,1,0,0) (0,0,1,0) (0,0,0,1)
    // (0x00535052..0x005351A4): with no wind, none is given.
    use super::wind::still_wind;
    let still = still_wind();
    for k in 0..5 {
        for m in 0..6 {
            for r in 0..4 {
                let mut row = [0.0; 4];
                row[r as usize] = 1.0;
                assert_eq!(texel(&still, 4 * m + r, 0, k), row);
            }
        }
    }
}

#[test]
fn each_sample_is_a_whole_set_of_rows() {
    // Each call rewrites all 28 rows in place (0x00534F03): a sample's rows are its own, none carried from
    // the one before.
    use super::wind::wind_image;
    let table = wind_image(pwnd(3)).expect("a well-formed table");
    assert_eq!(table.texture_descriptor.size.height, 3);
    for s in 0..3 {
        for t in 0..24 {
            assert_eq!(texel(&table, t, s, 2)[0], (2000 + 100 * s + t) as f32);
        }
    }
}

fn sample(branch: i32, alpha: f32, fade: f32) -> LodValues {
    LodValues {
        branch,
        branch_alpha: alpha,
        billboard_fade: fade,
        ..LodValues::default()
    }
}

#[test]
fn levels_between_samples() {
    // Samples at L = 0.25, 0.5, 0.75 and 1.
    let samples = [
        sample(1, 200.0, 0.5),
        sample(1, 100.0, 0.0),
        sample(0, 84.0, 0.0),
        sample(0, 84.0, 0.0),
    ];
    // Below the first sample, the first.
    assert_eq!(LodValues::at(&samples, 0.1), samples[0]);
    // Between two of one level, the alphas and fade linearly.
    let between = LodValues::at(&samples, 0.375);
    assert_eq!(between.branch, 1);
    assert!((between.branch_alpha - 150.0).abs() < 1e-3);
    assert!((between.billboard_fade - 0.25).abs() < 1e-3);
    // Across a change of level, the nearer sample.
    assert_eq!(LodValues::at(&samples, 0.55), samples[1]);
    assert_eq!(LodValues::at(&samples, 0.7), samples[2]);
    assert_eq!(LodValues::at(&samples, 1.0), samples[3]);
    assert_eq!(LodValues::at(&[], 0.5), LodValues::default());
}

/// A tree of three meshes for each part and one GetLodValues sample, which every level above 0 gives.
fn levels(values: LodValues) -> (TreeLevels, Assets<Mesh>) {
    let mut assets = Assets::<Mesh>::default();
    let three = |assets: &mut Assets<Mesh>| -> Vec<Option<Handle<Mesh>>> {
        (0..3)
            .map(|_| {
                Some(assets.add(Mesh::new(
                    PrimitiveTopology::TriangleList,
                    RenderAssetUsages::RENDER_WORLD,
                )))
            })
            .collect()
    };
    let tree = TreeLevels {
        lods: vec![values],
        branches: three(&mut assets),
        fronds: three(&mut assets),
        leaves: three(&mut assets),
        leaf_meshes: three(&mut assets),
        billboard: Some(assets.add(Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        ))),
        cut_away: false,
    };
    (tree, assets)
}

/// 0x0052CD6D..0x0052CD7E: at a level of 0 or below the billboard is drawn wholly in, whatever GetLodValues'
/// fade.
#[test]
fn at_zero_or_below_the_billboard_is_drawn_at_fade_1() {
    let (tree, _assets) = levels(LodValues::default());
    let billboard = tree.billboard.as_ref().unwrap();
    assert_eq!(tree.part(LodSlot::Billboard, 0.0), Some((billboard, 1.0)));
    assert_eq!(tree.part(LodSlot::Billboard, -0.5), Some((billboard, 1.0)));
    // Above 0 GetLodValues' fade of 0 holds: not drawn.
    assert_eq!(tree.part(LodSlot::Billboard, 0.5), None);
}

/// 0x0052CE1A..0x0052CE3A: above 0 the fade is GetLodValues', and the billboard is drawn only where it is above 0.
#[test]
fn above_zero_the_billboard_takes_the_fade_and_is_drawn_only_above_0() {
    let fade = |f: f32| {
        let (tree, _assets) = levels(LodValues {
            billboard_fade: f,
            ..LodValues::default()
        });
        tree.part(LodSlot::Billboard, 0.5).map(|(_, f)| f)
    };
    assert_eq!(fade(0.4), Some(0.4));
    assert_eq!(fade(1.0), Some(1.0));
    assert_eq!(fade(0.0), None);
    assert_eq!(fade(-0.25), None);
}

/// 0x0052CDBC..0x0052CDD7: the fronds' level is one less than GetLodValues', 0 at least.
#[test]
fn the_frond_level_is_one_less_and_0_at_least() {
    for (given, drawn) in [(2, 1), (1, 0), (0, 0), (-3, 0)] {
        let (tree, _assets) = levels(LodValues {
            frond: given,
            ..LodValues::default()
        });
        let (mesh, _) = tree
            .part(LodSlot::Frond, 0.5)
            .expect("a frond level of 0 or more is drawn");
        assert_eq!(Some(mesh), tree.fronds[drawn].as_ref(), "GetLodValues' {given}");
    }
}

/// 0x0052CDAE, 0x0052CDCC: the branches' level and alpha are GetLodValues' own.
#[test]
fn the_branch_level_and_alpha_are_get_lod_values_own() {
    let (tree, _assets) = levels(LodValues {
        branch: 1,
        branch_alpha: 120.0,
        ..LodValues::default()
    });
    assert_eq!(
        tree.part(LodSlot::Branch, 0.5),
        Some((tree.branches[1].as_ref().unwrap(), 120.0 / 255.0))
    );
}

/// 0x0052CDBF: the fronds' alpha is GetLodValues' own, stored whatever the leaf levels.
#[test]
fn the_frond_alpha_is_get_lod_values_own_whatever_the_leaves() {
    let (tree, _assets) = levels(LodValues {
        frond: 1,
        frond_alpha: 200.0,
        leaves: [-1, -1],
        leaf_alphas: [90.0, 90.0],
        ..LodValues::default()
    });
    assert_eq!(
        tree.part(LodSlot::Frond, 0.5),
        Some((tree.fronds[0].as_ref().unwrap(), 200.0 / 255.0))
    );
}

/// 0x0052CDDA..0x0052CE14: a negative leaf level is -1, not drawn; one of 0 or more is kept with its own alpha,
/// each of the two on its own.
#[test]
fn a_negative_leaf_level_is_not_drawn_and_another_keeps_its_alpha() {
    let (tree, _assets) = levels(LodValues {
        leaves: [-2, 0],
        leaf_alphas: [90.0, 150.0],
        ..LodValues::default()
    });
    assert_eq!(tree.part(LodSlot::Leaf(0), 0.5), None);
    assert_eq!(tree.part(LodSlot::LeafMesh(0), 0.5), None);
    assert_eq!(
        tree.part(LodSlot::Leaf(1), 0.5),
        Some((tree.leaves[0].as_ref().unwrap(), 150.0 / 255.0))
    );
    assert_eq!(
        tree.part(LodSlot::LeafMesh(1), 0.5),
        Some((tree.leaf_meshes[0].as_ref().unwrap(), 150.0 / 255.0))
    );
    let (swapped, _assets) = levels(LodValues {
        leaves: [2, -1],
        leaf_alphas: [90.0, 150.0],
        ..LodValues::default()
    });
    assert_eq!(
        swapped.part(LodSlot::Leaf(0), 0.5),
        Some((swapped.leaves[2].as_ref().unwrap(), 90.0 / 255.0))
    );
    assert_eq!(swapped.part(LodSlot::Leaf(1), 0.5), None);
}

/// 0x0052CD78 with its caller 0x00536010: at a level of 0 the billboard alone is drawn; the geometry, whose levels
/// SetLod leaves as they were, is not, nor anywhere below 0.001.
#[test]
fn at_zero_the_geometry_is_not_drawn_beside_the_billboard() {
    let (tree, _assets) = levels(LodValues {
        branch: 0,
        frond: 1,
        leaves: [0, 0],
        ..LodValues::default()
    });
    for level in [0.0, 0.0005] {
        for slot in [
            LodSlot::Branch,
            LodSlot::Frond,
            LodSlot::Leaf(0),
            LodSlot::Leaf(1),
            LodSlot::LeafMesh(0),
        ] {
            assert_eq!(tree.part(slot, level), None, "{slot:?} at {level}");
        }
    }
    assert!(tree.part(LodSlot::Branch, 0.001).is_some());
}

/// 0x0052DE4C and 0x0052DEFE: both leaf levels are drawn, each at its own level with its own alpha.
#[test]
fn both_leaf_levels_are_drawn_each_with_its_own_level_and_alpha() {
    let (tree, _assets) = levels(LodValues {
        leaves: [1, 2],
        leaf_alphas: [100.0, 200.0],
        ..LodValues::default()
    });
    assert_eq!(
        tree.part(LodSlot::Leaf(0), 0.5),
        Some((tree.leaves[1].as_ref().unwrap(), 100.0 / 255.0))
    );
    assert_eq!(
        tree.part(LodSlot::Leaf(1), 0.5),
        Some((tree.leaves[2].as_ref().unwrap(), 200.0 / 255.0))
    );
}

/// 0x0052CE80 (kinds 4 and 8 alike): the leaf meshes take the same two slots' levels and alphas as the cards.
#[test]
fn leaf_meshes_take_the_leaf_cards_slots() {
    let (tree, _assets) = levels(LodValues {
        leaves: [1, 0],
        leaf_alphas: [100.0, 200.0],
        ..LodValues::default()
    });
    assert_eq!(
        tree.part(LodSlot::LeafMesh(0), 0.5),
        Some((tree.leaf_meshes[1].as_ref().unwrap(), 100.0 / 255.0))
    );
    assert_eq!(
        tree.part(LodSlot::LeafMesh(1), 0.5),
        Some((tree.leaf_meshes[0].as_ref().unwrap(), 200.0 / 255.0))
    );
}

/// 0x0052DE5E..0x0052DE65, 0x0052DF10..0x0052DF14: a level at or past the meshes' count is the last.
#[test]
fn a_leaf_level_past_the_last_is_the_last() {
    let (tree, _assets) = levels(LodValues {
        leaves: [3, 9],
        leaf_alphas: [84.0, 84.0],
        ..LodValues::default()
    });
    let last = tree.leaves[2].as_ref().unwrap();
    assert_eq!(tree.part(LodSlot::Leaf(0), 0.5).map(|(m, _)| m), Some(last));
    assert_eq!(tree.part(LodSlot::Leaf(1), 0.5).map(|(m, _)| m), Some(last));
    assert_eq!(
        tree.part(LodSlot::LeafMesh(1), 0.5).map(|(m, _)| m),
        tree.leaf_meshes[2].as_ref()
    );
}

/// 0x0052DE69, 0x0052DF17: a level of -1 or below is not drawn.
#[test]
fn a_leaf_level_below_0_is_not_drawn() {
    let (tree, _assets) = levels(LodValues {
        leaves: [-1, -7],
        leaf_alphas: [84.0, 84.0],
        ..LodValues::default()
    });
    for slot in [
        LodSlot::Leaf(0),
        LodSlot::Leaf(1),
        LodSlot::LeafMesh(0),
        LodSlot::LeafMesh(1),
    ] {
        assert_eq!(tree.part(slot, 0.5), None, "{slot:?}");
    }
}

/// 0x0052DE82, 0x0052DF2F: a level whose mesh is none is not drawn; the other slot still is.
#[test]
fn a_level_without_a_mesh_is_not_drawn() {
    let (mut tree, _assets) = levels(LodValues {
        leaves: [1, 0],
        leaf_alphas: [84.0, 84.0],
        ..LodValues::default()
    });
    tree.leaves[1] = None;
    assert_eq!(tree.part(LodSlot::Leaf(0), 0.5), None);
    assert!(tree.part(LodSlot::Leaf(1), 0.5).is_some());
}

/// 0x0052CEA2, 0x0052DE94, 0x0052DEB0: the reference is alpha / 255 stored as a float, times 255, truncated; every
/// whole alpha comes back whole (a whole number over 255 always rounds up to a float), a part one is cut. The
/// fronds' (state 9, 0x0052CEC0, times 0x00AF6EA8, chopped at 0x00530D53) alike.
#[test]
fn the_alpha_reference_is_alpha_over_255_as_a_float_times_255_truncated() {
    use paragon_core::rendering::tree_lod::{ALPHA_REF_SCALE, draw_leaf_instance_alpha_ref};
    for a in 0..=255u8 {
        assert_eq!(draw_leaf_instance_alpha_ref(f32::from(a)), f32::from(a), "{a}");
    }
    assert_eq!(draw_leaf_instance_alpha_ref(126.5), 126.0);
    assert_eq!(draw_leaf_instance_alpha_ref(84.99), 84.0);
    let (tree, _assets) = levels(LodValues {
        leaves: [0, 0],
        leaf_alphas: [126.5, 254.9],
        ..LodValues::default()
    });
    assert_eq!(
        tree.part(LodSlot::Leaf(0), 0.5).map(|(_, r)| r),
        Some(126.0 / ALPHA_REF_SCALE)
    );
    assert_eq!(
        tree.part(LodSlot::Leaf(1), 0.5).map(|(_, r)| r),
        Some(254.0 / ALPHA_REF_SCALE)
    );
    let frond = |alpha: f32| {
        let (tree, _assets) = levels(LodValues {
            frond: 1,
            frond_alpha: alpha,
            ..LodValues::default()
        });
        tree.part(LodSlot::Frond, 0.5).map(|(_, r)| r)
    };
    assert_eq!(frond(126.5), Some(126.0 / ALPHA_REF_SCALE));
    assert_eq!(frond(126.99), Some(126.0 / ALPHA_REF_SCALE));
    // Multiplication rounds to a float before truncation, preserving every whole byte.
    for byte in 0..=255u32 {
        assert_eq!(frond(byte as f32), Some(byte as f32 / ALPHA_REF_SCALE), "alpha {byte}");
    }
}

/// GetKindLod (0x00530C20) for the branches and fronds: a level past the last is the last (count - 1, 0x00530CAC;
/// the fronds' is SetLod's, GetLodValues' less one, 0 at least, 0x0052CDBC); a level below 0 (0x00530CC6), a null
/// mesh at the level (0x00530CDA) and no current geometry (+0xBA0 0) are not drawn.
#[test]
fn get_kind_lod_0x00530c20_clamps_to_the_last_and_draws_nothing_missing() {
    for (branch, frond, want_branch, want_frond) in [(1, 2, 1, 1), (5, 9, 2, 2), (0, 0, 0, 0), (2, 1, 2, 0)] {
        let (tree, _assets) = levels(LodValues {
            branch,
            frond,
            ..LodValues::default()
        });
        let drawn = |slot| tree.part(slot, 1.0).map(|(m, _)| m);
        assert_eq!(
            drawn(LodSlot::Branch),
            tree.branches[want_branch].as_ref(),
            "branch {branch}"
        );
        assert_eq!(drawn(LodSlot::Frond), tree.fronds[want_frond].as_ref(), "frond {frond}");
    }
    let (mut tree, _assets) = levels(sample(-1, 84.0, 0.0));
    assert_eq!(tree.part(LodSlot::Branch, 1.0), None, "below 0");
    tree.branches[1] = None;
    tree.lods = vec![sample(1, 84.0, 0.0)];
    assert_eq!(tree.part(LodSlot::Branch, 1.0), None, "a null mesh at the level");
    tree.lods = vec![sample(0, 84.0, 0.0)];
    assert!(tree.part(LodSlot::Branch, 1.0).is_some());
    tree.branches.clear();
    tree.fronds.clear();
    assert_eq!(tree.part(LodSlot::Branch, 1.0), None, "no geometry");
    assert_eq!(tree.part(LodSlot::Frond, 1.0), None, "no geometry");
}

#[test]
fn branches_are_not_cut_by_an_alpha_reference() {
    // Kind 1 sets no state 9 (only kind 2 does, 0x00530D2D): the branch material is not alpha tested, the fronds'
    // is, by the instance's reference.
    use super::spawn::OPAQUE_ALPHA;
    use super::spawn::TreeAssets;
    use super::spawn::tree_materials;
    use crate::render::material::tree::{DaoTree, TreeInstances, TreePart};
    use crate::render::render_path::{AreaLook, Vanilla};
    let mut meshes = Assets::<Mesh>::default();
    let mut trees = Assets::<DaoTree>::default();
    let mut instances = TreeInstances::default();
    let mut image = |_: &str, _: bool| None;
    let mut assets = TreeAssets {
        meshes: &mut meshes,
        trees: &mut trees,
        instances: &mut instances,
        image: &mut image,
        shadow_techniques: [true; 5],
        flat_normal: Handle::default(),
        wind: Handle::default(),
        counter: &mut super::WindCounter::default(),
    };
    let look = AreaLook::default();
    let mut cut = |part| {
        let made = tree_materials(part, "", "", Vec4::ONE, None, &look, &mut assets);
        let Vanilla::Tree(handle) = made.vanilla else {
            panic!("a tree material")
        };
        assets.trees.get(&handle).expect("the material").params.variant.y
    };
    assert_eq!(cut(TreePart::Branch), 0.0);
    assert_eq!(cut(TreePart::Frond), OPAQUE_ALPHA);
}

#[test]
fn tree_materials_load_diffuse_and_normals_as_unorm() {
    use super::spawn::{TreeAssets, tree_materials};
    use crate::render::material::tree::{DaoTree, TreeInstances, TreePart};
    use crate::render::render_path::AreaLook;
    let mut meshes = Assets::<Mesh>::default();
    let mut trees = Assets::<DaoTree>::default();
    let mut instances = TreeInstances::default();
    let mut calls = Vec::new();
    let mut image = |name: &str, srgb: bool| {
        calls.push((name.to_owned(), srgb));
        None
    };
    let mut assets = TreeAssets {
        meshes: &mut meshes,
        trees: &mut trees,
        instances: &mut instances,
        image: &mut image,
        shadow_techniques: [true; 5],
        flat_normal: Handle::default(),
        wind: Handle::default(),
        counter: &mut super::WindCounter::default(),
    };
    tree_materials(
        TreePart::Branch,
        "bk_oak",
        "bk_oak_n",
        Vec4::ONE,
        None,
        &AreaLook::default(),
        &mut assets,
    );
    assert_eq!(
        calls,
        vec![("bk_oak".to_owned(), false), ("bk_oak_n".to_owned(), false)]
    );
}

#[test]
fn billboard_vertices_take_the_instance_fade() {
    // 0x0052CE50 writes the instance's fade (+0x70) unchanged into v1.w of all four of the quad's vertices: the
    // billboard part gives that fade, and the instance's tag, which every vertex reads, carries it.
    use paragon_core::rendering::tree_lod::lod_tag;
    let levels = TreeLevels {
        lods: vec![sample(0, 84.0, 0.5), sample(0, 84.0, 0.25)],
        branches: Vec::new(),
        fronds: Vec::new(),
        leaves: Vec::new(),
        leaf_meshes: Vec::new(),
        billboard: Some(Handle::default()),
        cut_away: false,
    };
    for level in [0.25, 0.375, 0.5] {
        let fade = LodValues::at(&levels.lods, level).billboard_fade;
        let (_, value) = levels
            .part(LodSlot::Billboard, level)
            .expect("a fading billboard is drawn");
        assert_eq!(value, fade);
        let carried = (lod_tag(value) & 0xffff) as f32 / 65535.0;
        assert!((carried - fade).abs() <= 0.5 / 65535.0);
    }
}

#[test]
fn indexed_levels_preserve_buffers_handedness_and_empty_slots() {
    use super::{bake::Indexed, mesh::indexed_meshes};
    let set = Indexed {
        positions: vec![[1.0, 2.0, 3.0]; 3],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        tangents: vec![[1.0, 0.0, 0.0]; 3],
        binormals: vec![[0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0; 3]],
        uv: vec![[0.25, 0.75]; 3],
        wind: vec![[3.0, 0.25, 5.0, 0.5]; 3],
        lods: vec![vec![], vec![0, 1, 2], vec![], vec![2, 1, 0], vec![]],
    };
    let expected_lods = set.lods.clone();
    let positions = set.positions.clone();
    let normals = set.normals.clone();
    let uv = set.uv.clone();
    let wind = set.wind.clone();
    let levels = indexed_meshes(&set);
    assert_eq!(levels.len(), 5);
    for (level, expected) in levels.iter().zip(&expected_lods) {
        if expected.is_empty() {
            assert!(level.is_none());
            continue;
        }
        let mesh = level.as_ref().unwrap();
        assert_eq!(indices(mesh), *expected);
        assert_eq!(f32x3(mesh, Mesh::ATTRIBUTE_POSITION), positions);
        assert_eq!(f32x3(mesh, Mesh::ATTRIBUTE_NORMAL), normals);
        assert_eq!(f32x2(mesh, Mesh::ATTRIBUTE_UV_0), uv);
        assert_eq!(f32x2(mesh, Mesh::ATTRIBUTE_UV_1), vec![[0.0; 2]; 3]);
        assert_eq!(f32x4(mesh, ATTRIBUTE_TREE_WIND), wind);
        assert_eq!(f32x4(mesh, ATTRIBUTE_TREE_LEAF), vec![[0.0; 4]; 3]);
        assert_eq!(
            f32x4(mesh, Mesh::ATTRIBUTE_TANGENT),
            vec![[1.0, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, -1.0], [1.0, 0.0, 0.0, 1.0],]
        );
    }
    assert!(indexed_meshes(&Indexed::default()).is_empty());
    let empty = Indexed {
        lods: vec![vec![], vec![]],
        ..Indexed::default()
    };
    assert!(indexed_meshes(&empty).iter().all(Option::is_none));
}

#[test]
fn cache_hashes_keep_existing_geometry_and_wind_keys() {
    use super::bake::{cache_hash, legacy_cache_hash};
    assert_eq!(cache_hash([]), 0xcee8_2b6d_ea24_eaf4);
    assert_eq!(cache_hash(b"tree bytes".iter().copied()), 0x0ffd_8f15_cc38_168f);
    let wind = [1.0f32, -0.0, f32::INFINITY];
    assert_eq!(
        cache_hash(wind.iter().flat_map(|v| v.to_bits().to_le_bytes())),
        0xd2b2_4eb2_b7ad_c7d4
    );
    // Legacy PTRE7 revision hashes remain pinned for offline fallback lookup when no baker is built.
    assert_eq!(legacy_cache_hash([]), 0xcee8_226d_ea24_dba9);
    assert_eq!(legacy_cache_hash(b"tree bytes".iter().copied()), 0x901c_1a7c_af14_2d86);
    assert_eq!(
        legacy_cache_hash(wind.iter().flat_map(|v| v.to_bits().to_le_bytes())),
        0x4043_852a_6081_a6f9
    );
}

#[test]
fn tree_levels_transitions_geometry_to_billboard_with_distance() {
    use super::lod::{TreeLod, TreeLodFactor};
    use crate::render::render_path::PathCamera;
    use bevy::mesh::MeshTag;

    let mut app = App::new();
    let factor = TreeLodFactor(paragon_core::rendering::tree_lod::TreeLodFactor {
        squared: 1.0,
        ..Default::default()
    });
    app.insert_resource(factor).add_systems(Update, super::lod::tree_levels);
    let camera = app
        .world_mut()
        .spawn((PathCamera, GlobalTransform::from_translation(Vec3::ZERO)))
        .id();

    let (mut tree, _assets) = levels(LodValues::default());
    tree.lods = vec![
        sample(2, 200.0, 1.0), // far: low-detail branch + full billboard
        sample(0, 84.0, 0.0),  // near / max LOD: LOD0 branch + no billboard
    ];
    let lod0_branch = tree.branches[0].clone().unwrap();
    let lod2_branch = tree.branches[2].clone().unwrap();
    let billboard_mesh = tree.billboard.clone().unwrap();
    let shared = std::sync::Arc::new(tree);

    let (near_d, far_d) = (20.0_f32, 80.0_f32);
    let tree_at = GlobalTransform::from_translation(Vec3::new(10.0, 0.0, 0.0));
    let branch = app
        .world_mut()
        .spawn((
            tree_at,
            Mesh3d(lod2_branch.clone()),
            Visibility::Hidden,
            MeshTag::with_type::<TreeLod>(0),
            TreeLod {
                near2: near_d * near_d,
                far2: far_d * far_d,
                wind: 0x1234_0000,
                slot: LodSlot::Branch,
                levels: shared.clone(),
            },
        ))
        .id();
    let billboard = app
        .world_mut()
        .spawn((
            tree_at,
            Mesh3d(billboard_mesh.clone()),
            Visibility::Hidden,
            MeshTag::with_type::<TreeLod>(0),
            TreeLod {
                near2: near_d * near_d,
                far2: far_d * far_d,
                wind: 0,
                slot: LodSlot::Billboard,
                levels: shared,
            },
        ))
        .id();

    // Near (10 m <= 20 m): LOD0 branch visible, billboard hidden.
    app.update();
    assert_eq!(app.world().get::<Mesh3d>(branch).unwrap().0, lod0_branch);
    assert_eq!(app.world().get::<Visibility>(branch), Some(&Visibility::Inherited));
    assert_eq!(app.world().get::<Visibility>(billboard), Some(&Visibility::Hidden));

    // Mid-far transition (70 m in 20..80 m): drops to lower-LOD branch and fades billboard in.
    *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() =
        GlobalTransform::from_translation(Vec3::new(-60.0, 0.0, 0.0));
    app.update();
    assert_eq!(app.world().get::<Mesh3d>(branch).unwrap().0, lod2_branch);
    assert_eq!(app.world().get::<Visibility>(branch), Some(&Visibility::Inherited));
    assert_eq!(app.world().get::<Visibility>(billboard), Some(&Visibility::Inherited));

    // Beyond far (100 m >= 80 m): branch hidden (skipped in main & shadow passes), billboard visible.
    *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() =
        GlobalTransform::from_translation(Vec3::new(-90.0, 0.0, 0.0));
    app.update();
    assert_eq!(app.world().get::<Visibility>(branch), Some(&Visibility::Hidden));
    assert_eq!(app.world().get::<Visibility>(billboard), Some(&Visibility::Inherited));
    assert_eq!(app.world().get::<Mesh3d>(billboard).unwrap().0, billboard_mesh);

    // Move back near: LOD0 branch restored, billboard hidden.
    *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() = GlobalTransform::from_translation(Vec3::ZERO);
    app.update();
    assert_eq!(app.world().get::<Mesh3d>(branch).unwrap().0, lod0_branch);
    assert_eq!(app.world().get::<Visibility>(branch), Some(&Visibility::Inherited));
    assert_eq!(app.world().get::<Visibility>(billboard), Some(&Visibility::Hidden));
}

#[test]
fn tree_levels_scales_distances_and_updates_live_with_lod_distance_mode() {
    use super::lod::{TreeLod, TreeLodFactor};
    use crate::render::enhancements::{GraphicsEnhancements, LodDistanceMode};
    use crate::render::render_path::PathCamera;
    use bevy::mesh::MeshTag;

    let mut app = App::new();
    let factor = TreeLodFactor(paragon_core::rendering::tree_lod::TreeLodFactor {
        squared: 1.0,
        ..Default::default()
    });
    app.insert_resource(factor)
        .insert_resource(GraphicsEnhancements {
            lod_distance: LodDistanceMode::X1,
            ..default()
        })
        .add_systems(Update, super::lod::tree_levels);
    app.world_mut()
        .spawn((PathCamera, GlobalTransform::from_translation(Vec3::ZERO)));

    let (mut tree, _assets) = levels(LodValues::default());
    tree.lods = vec![
        sample(2, 200.0, 1.0), // far: low-detail branch + full billboard
        sample(0, 84.0, 0.0),  // near / max LOD: LOD0 branch + no billboard
    ];
    let lod0_branch = tree.branches[0].clone().unwrap();
    let lod2_branch = tree.branches[2].clone().unwrap();
    let billboard_mesh = tree.billboard.clone().unwrap();
    let shared = std::sync::Arc::new(tree);

    // Vanilla near = 20 m, far = 40 m; tree sits stationary at 150 m from the camera.
    let (near_d, far_d) = (20.0_f32, 40.0_f32);
    let tree_at = GlobalTransform::from_translation(Vec3::new(150.0, 0.0, 0.0));
    let branch = app
        .world_mut()
        .spawn((
            tree_at,
            Mesh3d(lod2_branch.clone()),
            Visibility::Hidden,
            MeshTag::with_type::<TreeLod>(0),
            TreeLod {
                near2: near_d * near_d,
                far2: far_d * far_d,
                wind: 0,
                slot: LodSlot::Branch,
                levels: shared.clone(),
            },
        ))
        .id();
    let billboard = app
        .world_mut()
        .spawn((
            tree_at,
            Mesh3d(billboard_mesh),
            Visibility::Hidden,
            MeshTag::with_type::<TreeLod>(0),
            TreeLod {
                near2: near_d * near_d,
                far2: far_d * far_d,
                wind: 0,
                slot: LodSlot::Billboard,
                levels: shared,
            },
        ))
        .id();

    // 1x (far = 40 m): 150 m is beyond far -> billboard only.
    app.update();
    assert_eq!(app.world().get::<Visibility>(branch), Some(&Visibility::Hidden));
    assert_eq!(app.world().get::<Visibility>(billboard), Some(&Visibility::Inherited));

    // 2x (far = 80 m): 150 m is still beyond far -> billboard only.
    app.world_mut().resource_mut::<GraphicsEnhancements>().lod_distance = LodDistanceMode::X2;
    app.update();
    assert_eq!(app.world().get::<Visibility>(branch), Some(&Visibility::Hidden));
    assert_eq!(app.world().get::<Visibility>(billboard), Some(&Visibility::Inherited));

    // 4x (near = 80 m, far = 160 m): 150 m is in the transition band -> low-LOD branch + billboard.
    app.world_mut().resource_mut::<GraphicsEnhancements>().lod_distance = LodDistanceMode::X4;
    app.update();
    assert_eq!(app.world().get::<Mesh3d>(branch).unwrap().0, lod2_branch);
    assert_eq!(app.world().get::<Visibility>(branch), Some(&Visibility::Inherited));
    assert_eq!(app.world().get::<Visibility>(billboard), Some(&Visibility::Inherited));

    // 8x (near = 160 m, far = 320 m): 150 m is within near -> LOD0 branch, billboard hidden.
    app.world_mut().resource_mut::<GraphicsEnhancements>().lod_distance = LodDistanceMode::X8;
    app.update();
    assert_eq!(app.world().get::<Mesh3d>(branch).unwrap().0, lod0_branch);
    assert_eq!(app.world().get::<Visibility>(branch), Some(&Visibility::Inherited));
    assert_eq!(app.world().get::<Visibility>(billboard), Some(&Visibility::Hidden));

    // Drop back to 1x -> immediately hides branch and shows billboard without camera movement.
    app.world_mut().resource_mut::<GraphicsEnhancements>().lod_distance = LodDistanceMode::X1;
    app.update();
    assert_eq!(app.world().get::<Visibility>(branch), Some(&Visibility::Hidden));
    assert_eq!(app.world().get::<Visibility>(billboard), Some(&Visibility::Inherited));

    // Max -> locks to LOD0 branch and hides billboard at any distance.
    app.world_mut().resource_mut::<GraphicsEnhancements>().lod_distance = LodDistanceMode::Max;
    app.update();
    assert_eq!(app.world().get::<Mesh3d>(branch).unwrap().0, lod0_branch);
    assert_eq!(app.world().get::<Visibility>(branch), Some(&Visibility::Inherited));
    assert_eq!(app.world().get::<Visibility>(billboard), Some(&Visibility::Hidden));
}

#[test]
fn tree_shadow_kind_classifies_tree_bush_near_grass_and_skips_billboards() {
    use super::spawn::{TreeShadowKind, tree_shadow_kind};

    for (name, expected) in [
        ("tr_pine_01.spt", TreeShadowKind::Tree),
        ("f_bsh_fern_01.spt", TreeShadowKind::Bush),
    ] {
        for slot in [
            LodSlot::Branch,
            LodSlot::Frond,
            LodSlot::Leaf(0),
            LodSlot::Leaf(1),
            LodSlot::LeafMesh(0),
            LodSlot::LeafMesh(1),
        ] {
            assert_eq!(tree_shadow_kind(name, slot), expected, "{name} {slot:?}");
        }
        assert_eq!(tree_shadow_kind(name, LodSlot::Billboard), TreeShadowKind::None);
    }

    for slot in [LodSlot::Frond, LodSlot::Leaf(0), LodSlot::LeafMesh(0)] {
        assert_eq!(
            tree_shadow_kind("f_gra_meadow_01.spt", slot),
            TreeShadowKind::NearGrass,
            "{slot:?}"
        );
    }
    assert_eq!(
        tree_shadow_kind("f_gra_meadow_01.spt", LodSlot::Billboard),
        TreeShadowKind::None
    );
}

/// Minimal valid `PWND` v1 bytes (5 winds, 2 samples, 28 texels).
fn minimal_pwnd_bytes(samples: u32) -> Vec<u8> {
    let mut b = Bytes::default();
    b.0.extend(b"PWND");
    b.u32(1);
    b.u32(5);
    b.u32(samples);
    b.u32(super::wind::WIND_TEXELS);
    b.0.resize(20 + (5 * samples * super::wind::WIND_TEXELS) as usize * 16, 0);
    b.0
}

#[cfg(unix)]
#[test]
fn corrupt_tree_and_wind_cache_entries_are_rebuilt_and_partial_baker_outputs_never_persist() {
    use std::os::unix::fs::PermissionsExt;

    let root = std::env::temp_dir().join(format!("paragon_tree_cache_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let game = root.join("game");
    let cache = root.join("cache");
    std::fs::create_dir_all(game.join("packages/core/override")).unwrap();
    std::fs::create_dir_all(&cache).unwrap();

    // Put a fake tree .spt and wind .wnd into the install override folder.
    let spt_bytes = b"fake_spt_payload";
    std::fs::write(game.join("packages/core/override/oak.spt"), spt_bytes).unwrap();
    // Minimal GFF4 WND file with 0-value wind fields (reads via wind_read as 9 floats).
    let mut wnd = Vec::new();
    wnd.extend_from_slice(b"GFF V4.0PC  WND V0.1");
    wnd.extend_from_slice(&1u32.to_le_bytes()); // 1 template
    wnd.extend_from_slice(&(28u32 + 16).to_le_bytes()); // data offset = 44
    wnd.extend_from_slice(b"WIND");
    wnd.extend_from_slice(&0u32.to_le_bytes());
    wnd.extend_from_slice(&u32::MAX.to_le_bytes());
    wnd.extend_from_slice(&0u32.to_le_bytes());
    std::fs::write(game.join("packages/core/override/breeze.wnd"), &wnd).unwrap();

    let install = paragon_assets::Index::build(&game, None, None).unwrap();
    let valid_ptree = root.join("valid.ptree");
    std::fs::write(&valid_ptree, minimal_ptree_bytes()).unwrap();
    let valid_pwnd = root.join("valid.pwnd");
    std::fs::write(&valid_pwnd, minimal_pwnd_bytes(2)).unwrap();

    // Script 1: writes truncated garbage -> must NEVER persist into the live cache.
    let bad_baker = root.join("bad_baker.sh");
    std::fs::write(
        &bad_baker,
        "#!/bin/sh\nif [ \"$1\" = \"--wind\" ]; then\n  printf 'PWND_TRUNC' > \"$3\"\n  exit 0\nfi\nout_dir=\"$2\"\nshift 2\nfor f in \"$@\"; do\n  stem=$(basename \"$f\" .spt)\n  printf 'PTRE_TRUNC' > \"$out_dir/$stem.ptree\"\ndone\n",
    )
    .unwrap();
    std::fs::set_permissions(&bad_baker, std::fs::Permissions::from_mode(0o755)).unwrap();

    // Script 2: writes validated outputs.
    let good_baker = root.join("good_baker.sh");
    std::fs::write(
        &good_baker,
        format!(
            "#!/bin/sh\nif [ \"$1\" = \"--wind\" ]; then\n  cp '{}' \"$3\"\n  exit 0\nfi\nout_dir=\"$2\"\nshift 2\nfor f in \"$@\"; do\n  stem=$(basename \"$f\" .spt)\n  cp '{}' \"$out_dir/$stem.ptree\"\n  echo \"ok $stem\"\ndone\n",
            valid_pwnd.display(),
            valid_ptree.display(),
        ),
    )
    .unwrap();
    std::fs::set_permissions(&good_baker, std::fs::Permissions::from_mode(0o755)).unwrap();

    // 1. Bad baker producing truncated tree output must not leave a .ptree in cache.
    let baked_bad = super::bake::baked_trees_in(&cache, &install, &game, &["oak.spt"], Some(&bad_baker));
    assert!(baked_bad.is_empty());
    let tree_key = format!("oak-{:016x}.ptree", super::bake::cache_hash(spt_bytes.iter().copied()));
    assert!(
        !cache.join(&tree_key).exists(),
        "invalid baker output must not be published"
    );

    // 2. Pre-existing corrupt .ptree on disk must be deleted and rebuilt by good baker.
    std::fs::write(cache.join(&tree_key), b"corrupt_partial").unwrap();
    let baked_good = super::bake::baked_trees_in(&cache, &install, &game, &["oak.spt"], Some(&good_baker));
    assert!(
        baked_good.contains_key("oak.spt"),
        "corrupt tree cache entry must be rebuilt"
    );
    assert!(super::bake::Baked::read(&std::fs::read(cache.join(&tree_key)).unwrap()).is_ok());

    // 3. Bad baker producing truncated wind output must not leave a .pwnd in cache.
    let layout = paragon_assets::LevelLayout {
        wind: "breeze.wnd".into(),
        ..Default::default()
    };
    let wind_values = paragon_assets::wind_read(&wnd).expect("wind_read");
    let wind_key = format!(
        "wind-{:016x}.pwnd",
        super::bake::cache_hash(wind_values.iter().flat_map(|v| v.to_bits().to_le_bytes()))
    );
    let still = super::wind::wind_table_in(&cache, &install, &game, &layout, Some(&bad_baker));
    assert_eq!(still.texture_descriptor.size.height, 1);
    assert!(
        !cache.join(&wind_key).exists(),
        "invalid wind output must not be published"
    );

    // 4. Pre-existing corrupt .pwnd on disk must be deleted and rebuilt by good baker.
    std::fs::write(cache.join(&wind_key), b"PWND_BAD").unwrap();
    let rebuilt = super::wind::wind_table_in(&cache, &install, &game, &layout, Some(&good_baker));
    assert_eq!(rebuilt.texture_descriptor.size.height, 2);
    assert!(cache.join(&wind_key).exists());

    // 5. Valid pre-baked cache entries load with baker = None (offline-baked <game>/paragon/speedtree).
    let cached_only = super::bake::baked_trees_in(&cache, &install, &game, &["oak.spt"], None);
    assert!(cached_only.contains_key("oak.spt"));
    let wind_cached_only = super::wind::wind_table_in(&cache, &install, &game, &layout, None);
    assert_eq!(wind_cached_only.texture_descriptor.size.height, 2);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn cache_dir_lives_under_game_paragon_speedtree_and_wine_paths_prefix_z_on_unix() {
    let game = std::path::Path::new("/games/dao");
    assert_eq!(super::bake::cache_dir(game), game.join("paragon").join("speedtree"));

    let exe_baker = std::path::Path::new("/tmp/spt_bake.exe");
    let script_baker = std::path::Path::new("/tmp/spt_bake.sh");
    let target = std::path::Path::new("/games/dao/bin_ship/speedtreert.dll");
    #[cfg(not(windows))]
    {
        assert!(super::bake::uses_wine(exe_baker));
        assert!(!super::bake::uses_wine(script_baker));
        assert_eq!(
            super::bake::baker_path_arg(exe_baker, target),
            std::ffi::OsString::from("Z:/games/dao/bin_ship/speedtreert.dll")
        );
        assert_eq!(
            super::bake::baker_path_arg(script_baker, target),
            std::ffi::OsString::from("/games/dao/bin_ship/speedtreert.dll")
        );
    }
    #[cfg(windows)]
    {
        assert!(!super::bake::uses_wine(exe_baker));
        assert!(!super::bake::uses_wine(script_baker));
        assert_eq!(
            super::bake::baker_path_arg(exe_baker, target),
            target.as_os_str().to_os_string()
        );
    }
}

#[test]
fn merged_indexed_meshes_packs_per_tuft_transform_foot_height_and_instance_row() {
    use super::bake::Indexed;
    use super::mesh::{ChunkPlacement, merged_indexed_meshes};
    use crate::render::material::tree::ATTRIBUTE_TREE_LEAF;
    use bevy::mesh::{Indices, VertexAttributeValues};

    let base = Indexed {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 2.0]],
        normals: vec![[0.0, 1.0, 0.0]; 3],
        binormals: vec![[0.0, 0.0, 1.0]; 3],
        tangents: vec![[1.0, 0.0, 0.0]; 3],
        uv: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        wind: vec![[0.0, 0.0, 0.0, 0.0], [1.0, 0.2, 2.0, 0.1], [1.0, 0.8, 2.0, 0.4]],
        lods: vec![vec![0, 1, 2], vec![]],
    };
    let placements = [
        ChunkPlacement {
            offset: Vec3::new(-2.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: 1.5,
            instance_row: 7,
        },
        ChunkPlacement {
            offset: Vec3::new(3.0, -1.0, 0.5),
            rotation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            scale: 2.0,
            instance_row: 42,
        },
    ];
    let merged = merged_indexed_meshes(&base, &placements);
    assert_eq!(merged.len(), 2);
    assert!(merged[1].is_none());
    let mesh = merged[0].as_ref().expect("LOD 0 merged");

    let Some(VertexAttributeValues::Float32x3(pos)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
        panic!("expected Float32x3 positions");
    };
    assert_eq!(pos.len(), 6);
    assert!((Vec3::from_array(pos[2]) - Vec3::new(-2.0, 1.0, 3.0)).length() < 1e-5);
    assert!((Vec3::from_array(pos[4]) - Vec3::new(3.0, 1.0, 0.5)).length() < 1e-5);

    let Some(VertexAttributeValues::Float32x2(uv1)) = mesh.attribute(Mesh::ATTRIBUTE_UV_1) else {
        panic!("expected Float32x2 uv1");
    };
    assert_eq!(uv1[0], [7.0, 1.0]);
    assert_eq!(uv1[3], [42.0, 1.0]);

    let Some(VertexAttributeValues::Float32x4(leaf)) = mesh.attribute(ATTRIBUTE_TREE_LEAF) else {
        panic!("expected Float32x4 leaf");
    };
    assert_eq!(leaf[2], [-2.0, 1.0, 0.0, 3.0]);
    assert_eq!(leaf[5], [3.0, -1.0, 0.5, 4.0]);

    let Some(Indices::U32(indices)) = mesh.indices() else {
        panic!("expected U32 indices");
    };
    assert_eq!(indices, &[0, 1, 2, 3, 4, 5]);
}

/// `SpeedTreeModel::FillLeafCardVertices` (`0x0052C5B0`) and `spt_leafcards.vsh` (`c60..c63`):
/// leaf cards build an unrotated planar rectangle from `(width, height, pivot - 0.5)` so angle offsets
/// are applied once on the GPU with zero foreshortening or pivot-Y inversion.
#[test]
fn leaf_card_corners_match_spt_leafcards_vsh_width_height_and_pivot() {
    use super::bake::leaf_card_corners;

    // Centered pivot (0.5, 0.5): symmetric rectangle (+-w/2, +-h/2).
    assert_eq!(
        leaf_card_corners(4.0, 6.0, 0.5, 0.5),
        [[2.0, 3.0], [-2.0, 3.0], [-2.0, -3.0], [2.0, -3.0]]
    );

    // Asymmetric pivot matching `spt_leafcards.vsh`: (c[k] + (pivot - 0.5)) * (width, height).
    let card_def = TestCard {
        width: 2.28,
        height: 2.5811,
        pivot: [0.5179, 0.5845],
        degrees: [6.0, 15.0],
        ..card(false)
    };
    let tree = baked(&[vec![leaf([1.0, 2.0, 3.0], 0)]], [0.0, 0.0], &[card_def]);
    let mesh = leaf_mesh(&tree, 0).expect("leaf card mesh");
    let uv1 = f32x2(&mesh, Mesh::ATTRIBUTE_UV_1);
    let px = 0.5179_f32 - 0.5;
    let py = 0.5845_f32 - 0.5;
    let expected = [
        [(0.5 + px) * 2.28, (0.5 + py) * 2.5811],
        [(-0.5 + px) * 2.28, (0.5 + py) * 2.5811],
        [(-0.5 + px) * 2.28, (-0.5 + py) * 2.5811],
        [(0.5 + px) * 2.28, (-0.5 + py) * 2.5811],
    ];
    for (got, want) in uv1.iter().zip(expected) {
        assert!((got[0] - want[0]).abs() < 1e-6, "got {got:?}, want {want:?}");
        assert!((got[1] - want[1]).abs() < 1e-6, "got {got:?}, want {want:?}");
    }
    // Rectangle width and height are preserved exactly (no angle-offset foreshortening).
    assert!(((uv1[0][0] - uv1[1][0]) - 2.28).abs() < 1e-5);
    assert!(((uv1[0][1] - uv1[3][1]) - 2.5811).abs() < 1e-5);
    // Angle offsets are carried in ATTRIBUTE_TREE_LEAF.xy (applied once in dao_tree.wesl).
    let turns = f32x4(&mesh, ATTRIBUTE_TREE_LEAF);
    assert_eq!(turns[0][0].to_bits(), (6.0 * RADIANS_PER_DEGREE).to_bits());
    assert_eq!(turns[0][1].to_bits(), (15.0 * RADIANS_PER_DEGREE).to_bits());
}

/// `SpeedTreeModel::FillLeafCardVertices` (`0x0052C5B0`) reads `SLeaf[lod].m_pCards` per LOD,
/// preserving coarser-LOD leaf card and leaf mesh upscaling (`1 + lod * LeafSizeIncreaseFactor`).
#[test]
fn each_leaf_lod_uses_its_own_card_table_and_mesh_scaling() {
    let lod0_card = TestCard {
        width: 2.0,
        height: 3.0,
        pivot: [0.5, 0.5],
        ..card(false)
    };
    let lod1_card = TestCard {
        width: 2.8,
        height: 4.2,
        pivot: [0.5, 0.5],
        ..card(false)
    };
    let scaled_mesh = |scale: f32| {
        mesh_card(TestMesh {
            positions: vec![[scale, 0.0, 0.0], [0.0, scale, 0.0], [0.0, 0.0, scale]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            uv: vec![[0.0, 0.0]; 3],
            indices: vec![0, 1, 2],
        })
    };
    let mut l0_mesh = leaf([0.0; 3], 1);
    l0_mesh.tangent = [1.0, 0.0, 0.0];
    l0_mesh.binormal = [0.0, 1.0, 0.0];
    let mut l1_mesh = leaf([0.0; 3], 1);
    l1_mesh.tangent = [1.0, 0.0, 0.0];
    l1_mesh.binormal = [0.0, 1.0, 0.0];

    let lod0_leaves = vec![leaf([0.0; 3], 0), l0_mesh];
    let lod1_leaves = vec![leaf([0.0; 3], 0), l1_mesh];
    let lod0_cards = vec![lod0_card, scaled_mesh(1.0)];
    let lod1_cards = vec![lod1_card, scaled_mesh(1.4)];
    let bytes = ptree_v8_bytes(
        [0.0; 3],
        [0.0; 3],
        &[(&lod0_leaves, &lod0_cards), (&lod1_leaves, &lod1_cards)],
        [0.0, 0.0],
    );
    let tree = Baked::read(&bytes).expect("PTRE v8 reads");

    let cards0 = f32x2(&leaf_mesh(&tree, 0).expect("LOD 0 cards"), Mesh::ATTRIBUTE_UV_1);
    let cards1 = f32x2(&leaf_mesh(&tree, 1).expect("LOD 1 cards"), Mesh::ATTRIBUTE_UV_1);
    assert_eq!(cards0[0], [1.0, 1.5]);
    assert!((cards1[0][0] - 1.4).abs() < 1e-6);
    assert!((cards1[0][1] - 2.1).abs() < 1e-6);

    let solid0 = f32x3(
        &leaf_solid_mesh(&tree, 0).expect("LOD 0 solid"),
        Mesh::ATTRIBUTE_POSITION,
    );
    let solid1 = f32x3(
        &leaf_solid_mesh(&tree, 1).expect("LOD 1 solid"),
        Mesh::ATTRIBUTE_POSITION,
    );
    assert_eq!(solid0[0], [1.0, 0.0, 0.0]);
    assert!((solid1[0][0] - 1.4).abs() < 1e-6);
}

/// PTRE v7 files are rejected by `Baked::read` (forcing auto-rebake when a baker is present),
/// while offline runs with `baker = None` fall back cleanly to legacy PTRE v7 / PWND caches on disk.
#[test]
fn legacy_v7_ptree_is_rejected_by_v8_reader_and_loads_as_offline_fallback() {
    let card_def = TestCard {
        width: 4.0,
        height: 2.0,
        pivot: [0.5, 0.5],
        ..card(false)
    };
    let v7_bytes = ptree_v7_bytes([-1.0; 3], [1.0; 3], &[vec![leaf([0.0; 3], 0)]], [0.2, 0.4], &[card_def]);
    assert!(Baked::read(&v7_bytes).is_err(), "v8 reader must reject legacy v7");
    let legacy = Baked::read_legacy_v7(&v7_bytes).expect("legacy v7 fallback decodes");
    let legacy_corners = f32x2(&leaf_mesh(&legacy, 0).expect("legacy card mesh"), Mesh::ATTRIBUTE_UV_1);
    assert_eq!(legacy_corners, vec![[2.0, 1.0], [-2.0, 1.0], [-2.0, -1.0], [2.0, -1.0]]);

    let root = std::env::temp_dir().join(format!("paragon_tree_legacy_v7_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let game = root.join("game");
    let cache = root.join("cache");
    std::fs::create_dir_all(game.join("packages/core/override")).unwrap();
    std::fs::create_dir_all(&cache).unwrap();

    let spt_bytes = b"legacy_oak_spt";
    std::fs::write(game.join("packages/core/override/oak.spt"), spt_bytes).unwrap();
    let mut wnd = Vec::new();
    wnd.extend_from_slice(b"GFF V4.0PC  WND V0.1");
    wnd.extend_from_slice(&1u32.to_le_bytes());
    wnd.extend_from_slice(&(28u32 + 16).to_le_bytes());
    wnd.extend_from_slice(b"WIND");
    wnd.extend_from_slice(&0u32.to_le_bytes());
    wnd.extend_from_slice(&u32::MAX.to_le_bytes());
    wnd.extend_from_slice(&0u32.to_le_bytes());
    std::fs::write(game.join("packages/core/override/breeze.wnd"), &wnd).unwrap();

    let legacy_tree_file = format!(
        "oak-{:016x}.ptree",
        super::bake::legacy_cache_hash(spt_bytes.iter().copied())
    );
    std::fs::write(cache.join(&legacy_tree_file), &v7_bytes).unwrap();

    let wind_values = paragon_assets::wind_read(&wnd).expect("wind_read");
    let legacy_wind_file = format!(
        "wind-{:016x}.pwnd",
        super::bake::legacy_cache_hash(wind_values.iter().flat_map(|v| v.to_bits().to_le_bytes()))
    );
    std::fs::write(cache.join(&legacy_wind_file), minimal_pwnd_bytes(3)).unwrap();

    let install = paragon_assets::Index::build(&game, None, None).unwrap();
    let loaded = super::bake::baked_trees_in(&cache, &install, &game, &["oak.spt"], None);
    assert!(
        loaded.contains_key("oak.spt"),
        "offline run falls back to legacy v7 cache"
    );

    let layout = paragon_assets::LevelLayout {
        wind: "breeze.wnd".into(),
        ..Default::default()
    };
    let wind_img = super::wind::wind_table_in(&cache, &install, &game, &layout, None);
    assert_eq!(wind_img.texture_descriptor.size.height, 3);

    let _ = std::fs::remove_dir_all(&root);
}

/// `billboard_mesh` emits a single 4-vertex, 6-index camera-facing quad (no duplicate coplanar overdraw)
/// whose local positions span the 360-degree rotation-invariant bounding volume `[-w, w] x [-w, w] x [0, h]`.
#[test]
fn billboard_mesh_emits_single_quad_with_rotation_invariant_bounds() {
    use super::bake::Billboard;
    use super::mesh::billboard_mesh;

    let bb = Billboard {
        width: 6.0,
        height: 10.0,
        images: vec![[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
        transition: 0.15,
        light: [1.0, 0.5],
    };
    let mesh = billboard_mesh(&bb);
    let positions = f32x3(&mesh, Mesh::ATTRIBUTE_POSITION);
    let corners = f32x2(&mesh, Mesh::ATTRIBUTE_UV_1);
    assert_eq!(positions.len(), 4);
    assert_eq!(indices(&mesh), vec![0, 1, 2, 0, 2, 3]);
    assert_eq!(corners, vec![[3.0, 10.0], [-3.0, 10.0], [-3.0, 0.0], [3.0, 0.0]]);

    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for p in positions {
        let v = Vec3::from_array(p);
        min = min.min(v);
        max = max.max(v);
    }
    assert_eq!(min, Vec3::new(-3.0, -3.0, 0.0));
    assert_eq!(max, Vec3::new(3.0, 3.0, 10.0));
}
