use super::binary::{BLOCK_END, BLOCK_HEAD, BLOCK_MAGIC, MESH_FLAG_16_BIT};
use super::*;
use crate::collision::{Kind, Pose, STATIC_GEOMETRY};

fn frame_opf(stream: &[u8], actors: &[ActorRecord], shapes: &[ShapeRecord]) -> Vec<u8> {
    let total = 8 + stream.len() + 4 + actors.len() * ACTOR_RECORD_SIZE + 4 + shapes.len() * SHAPE_RECORD_SIZE;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(stream.len() as u32).to_le_bytes());
    out.extend_from_slice(stream);
    out.extend_from_slice(&(actors.len() as u32).to_le_bytes());
    for a in actors {
        out.extend_from_slice(&a.first.to_le_bytes());
        out.extend_from_slice(&a.second.to_le_bytes());
        out.extend_from_slice(&a.room.to_le_bytes());
        out.extend_from_slice(&a.sound.to_le_bytes());
    }
    out.extend_from_slice(&(shapes.len() as u32).to_le_bytes());
    for s in shapes {
        for w in s.words {
            out.extend_from_slice(&w.to_le_bytes());
        }
    }
    assert_eq!(out.len(), total);
    out
}

fn nxu_block(kind: u32, body: &[u8]) -> Vec<u8> {
    let len = (BLOCK_HEAD + body.len()) as u32;
    let mut out = Vec::with_capacity(len as usize);
    out.extend_from_slice(&BLOCK_MAGIC.to_le_bytes());
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&BLOCK_END.to_le_bytes());
    out.extend_from_slice(body);
    out
}

fn nxu_string(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    if !s.is_empty() {
        out.extend_from_slice(s.as_bytes());
        out.push(0);
    }
    out
}

fn nxu_pose(pose: Pose) -> Vec<u8> {
    let mut out = Vec::with_capacity(48);
    for row in 0..3 {
        for col in 0..3 {
            out.extend_from_slice(&pose.rotation[row * 3 + col].to_le_bytes());
        }
        out.extend_from_slice(&pose.translation[row].to_le_bytes());
    }
    out
}

#[test]
fn xml_opf_parses_meshes_actors_shapes_and_links_records() {
    let xml = r#"
<NXUSTREAM2>
  <NxuPhysicsCollection>
    <NxTriangleMeshDesc id="mesh_0">
      <NxSimpleTriangleMesh>
        <points>0 0 0  1 0 0  0 1 0</points>
        <triangles>0 1 2</triangles>
      </NxSimpleTriangleMesh>
    </NxTriangleMeshDesc>
    <NxSceneDesc>
      <NxActorDesc id="Actor_0" name="wall.GOB" hasBody="false" userProperties="0,0,1">
        <globalPose>1 0 0  0 1 0  0 0 1  10 20 30</globalPose>
        <group>5</group>
        <NxBoxShapeDesc dimensions="1 2 3">
          <NxShapeDesc name="box0">
            <localPose>1 0 0  0 1 0  0 0 1  0 0 1</localPose>
            <group>2</group>
            <NxGroupsMask bits0="32" bits1="0" bits2="0" bits3="0"/>
          </NxShapeDesc>
        </NxBoxShapeDesc>
        <NxTriangleMeshShapeDesc meshData="mesh_0">
          <NxMeshShapeFlag id="meshFlags">
            <NX_MESH_SMOOTH_SPHERE_COLLISIONS>false</NX_MESH_SMOOTH_SPHERE_COLLISIONS>
            <NX_MESH_DOUBLE_SIDED>true</NX_MESH_DOUBLE_SIDED>
          </NxMeshShapeFlag>
          <NxShapeDesc name="mesh0">
            <NxGroupsMask bits0="36"/>
          </NxShapeDesc>
        </NxTriangleMeshShapeDesc>
      </NxActorDesc>
    </NxSceneDesc>
  </NxuPhysicsCollection>
</NXUSTREAM2>"#;
    let bytes = frame_opf(
        xml.as_bytes(),
        &[ActorRecord {
            first: -1,
            second: 0,
            room: 1101,
            sound: 3,
        }],
        &[ShapeRecord { words: [1, 2, 3] }, ShapeRecord { words: [4, 5, 6] }],
    );
    let phys = static_physics_of(&bytes).expect("valid xml opf");
    assert!(phys.xml);
    assert!(!phys.binary);
    assert_eq!(phys.meshes.len(), 1);
    assert_eq!(phys.meshes[0].id, "mesh_0");
    assert_eq!(phys.meshes[0].points.len(), 3);
    assert_eq!(phys.meshes[0].triangles, vec![[0, 1, 2]]);
    assert_eq!(phys.actors.len(), 1);
    let a = &phys.actors[0];
    assert_eq!(
        (a.id.as_str(), a.name.as_str(), a.has_body),
        ("Actor_0", "wall.GOB", false)
    );
    assert_eq!((a.record, a.room, a.group), (0, 1101, 5));
    assert_eq!(a.global_pose.translation, [10.0, 20.0, 30.0]);
    assert_eq!(a.shapes.len(), 2);
    assert_eq!(a.shapes[0].kind, Kind::Box);
    assert_eq!(a.shapes[0].dimensions, [1.0, 2.0, 3.0]);
    assert_eq!(a.shapes[0].name, "box0");
    assert_eq!(a.shapes[0].groups_mask[0], 32);
    assert_eq!(a.shapes[0].record, 0);
    assert_eq!(a.shapes[1].kind, Kind::Mesh);
    assert_eq!(a.shapes[1].mesh, 0);
    assert_eq!(a.shapes[1].record, 1);
    assert!(a.shapes[1].double_sided, "the mesh shape's NX_MESH_DOUBLE_SIDED");
    assert!(!a.shapes[0].double_sided);
}

#[test]
fn xml_mesh_ids_resolve_to_the_latest_definition_at_each_reference() {
    let xml = br#"<NXUSTREAM2>
      <NxTriangleMeshDesc id="mesh&amp;0"/>
      <NxActorDesc><NxTriangleMeshShapeDesc meshData="mesh&amp;0"/></NxActorDesc>
      <NxTriangleMeshDesc id="mesh&amp;0"/>
      <NxActorDesc><NxTriangleMeshShapeDesc meshData="mesh&amp;0"/></NxActorDesc>
    </NXUSTREAM2>"#;
    let bytes = frame_opf(xml, &[], &[]);
    let phys = static_physics_of(&bytes).expect("valid XML opf");
    assert_eq!(phys.meshes.len(), 2);
    assert_eq!(phys.meshes[0].id, "mesh&0");
    assert_eq!(phys.meshes[1].id, "mesh&0");
    assert_eq!(phys.actors[0].shapes[0].mesh, 0);
    assert_eq!(phys.actors[1].shapes[0].mesh, 1);
}

#[test]
fn binary_nxu_sdk_272_parses_actor_and_mesh() {
    let mut simple = Vec::new();
    simple.extend_from_slice(&3u32.to_le_bytes());
    for p in [[0.0f32, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]] {
        for f in p {
            simple.extend_from_slice(&f.to_le_bytes());
        }
    }
    simple.extend_from_slice(&1u32.to_le_bytes());
    for idx in [0u16, 1, 2] {
        simple.extend_from_slice(&idx.to_le_bytes());
    }
    simple.extend_from_slice(&MESH_FLAG_16_BIT.to_le_bytes());
    let simple_blk = nxu_block(7, &simple);

    let mut mesh_body = nxu_string("m0");
    mesh_body.extend_from_slice(&simple_blk);
    let mesh_blk = nxu_block(9, &mesh_body);

    let mut mask_body = Vec::new();
    for w in [STATIC_GEOMETRY, 0, 0, 0] {
        mask_body.extend_from_slice(&w.to_le_bytes());
    }
    let mask_blk = nxu_block(17, &mask_body);

    let mut sdesc_body = nxu_string("");
    sdesc_body.extend_from_slice(&nxu_string("floor"));
    sdesc_body.extend_from_slice(&nxu_pose(Pose::default()));
    sdesc_body.extend_from_slice(&[0u8; 20]);
    sdesc_body.extend_from_slice(&5u32.to_le_bytes());
    sdesc_body.extend_from_slice(&mask_blk);
    let sdesc_blk = nxu_block(31, &sdesc_body);

    // A mesh shape's id, its mesh flags (NX_MESH_DOUBLE_SIDED, bit 1) and its paging mode, then its description.
    let mut mshape_body = nxu_string("m0");
    mshape_body.extend_from_slice(&2u32.to_le_bytes());
    mshape_body.extend_from_slice(&0u32.to_le_bytes());
    mshape_body.extend_from_slice(&sdesc_blk);
    let mshape_blk = nxu_block(38, &mshape_body);

    let mut actor_body = nxu_string("Actor_0");
    actor_body.extend_from_slice(&nxu_string("0,0"));
    actor_body.extend_from_slice(&0u32.to_le_bytes());
    actor_body.extend_from_slice(&nxu_string("floor.GOB"));
    actor_body.extend_from_slice(&nxu_pose(Pose {
        translation: [1.0, 2.0, 3.0],
        ..Pose::default()
    }));
    actor_body.extend_from_slice(&[0u8; 24]);
    actor_body.extend_from_slice(&5u32.to_le_bytes());
    actor_body.extend_from_slice(&mshape_blk);
    let actor_blk = nxu_block(41, &actor_body);

    let mut stream = Vec::new();
    stream.extend_from_slice(b"NXUSTREAM\0\0");
    stream.extend_from_slice(&272u32.to_le_bytes());
    stream.extend_from_slice(&102u32.to_le_bytes());
    stream.extend_from_slice(&mesh_blk);
    stream.extend_from_slice(&actor_blk);

    let bytes = frame_opf(
        &stream,
        &[ActorRecord {
            first: -1,
            second: 0,
            room: 42,
            sound: 1,
        }],
        &[ShapeRecord { words: [7, 8, 9] }],
    );
    let phys = static_physics_of(&bytes).expect("valid binary opf");
    assert!(!phys.xml);
    assert!(phys.binary);
    assert_eq!(phys.meshes.len(), 1);
    assert_eq!(phys.meshes[0].triangles, vec![[0, 1, 2]]);
    assert_eq!(phys.actors.len(), 1);
    assert_eq!(phys.actors[0].room, 42);
    assert_eq!(phys.actors[0].shapes.len(), 1);
    assert_eq!(phys.actors[0].shapes[0].kind, Kind::Mesh);
    assert_eq!(phys.actors[0].shapes[0].mesh, 0);
    assert_eq!(phys.actors[0].shapes[0].groups_mask[0], STATIC_GEOMETRY);
    assert!(phys.actors[0].shapes[0].double_sided);
}

#[test]
fn proof_nxu_uses_record_order_for_nonnegative_tokens() {
    // NXU_notifyActor 0x0082A6F0 tests each token against -1 and takes the next packed
    // record. The first populated actor and shape use slot zero even if the tokens say 1.
    let xml = br#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
        <NxSceneDesc><NxActorDesc hasBody="false" userProperties="1,1">
        <NxBoxShapeDesc dimensions="1 1 1"><NxShapeDesc><NxGroupsMask bits0="32"/></NxShapeDesc></NxBoxShapeDesc>
        </NxActorDesc></NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#;
    let actors = [
        ActorRecord {
            room: 17,
            ..Default::default()
        },
        ActorRecord::default(),
    ];
    let bytes = frame_opf(
        xml,
        &actors,
        &[ShapeRecord { words: [0; 3] }, ShapeRecord { words: [1; 3] }],
    );
    let parsed = static_physics_of(&bytes).unwrap();
    let a = &parsed.actors[0];
    assert_eq!((a.record, a.room, a.shapes[0].record), (0, 17, 0));
}

/// A shape's `NxShapeFlag` in the XML stream: the trigger and ray bits the scene's queries read
/// (`NX_TRIGGER_ON_ENTER` 1, `NX_SF_DISABLE_RAYCASTING` 0x40; PhysXCore.dll 2.8.1.21 0x100D0DCB, 0x100CD0FB).
#[test]
fn xml_shape_flags_keep_the_trigger_and_ray_bits() {
    let xml = br#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
        <NxSceneDesc><NxActorDesc hasBody="false" userProperties="0,0">
        <NxBoxShapeDesc dimensions="1 1 1"><NxShapeDesc><NxShapeFlag id="shapeFlags">
        <NX_TRIGGER_ON_ENTER>true</NX_TRIGGER_ON_ENTER><NX_TRIGGER_ON_LEAVE>false</NX_TRIGGER_ON_LEAVE>
        <NX_SF_DISABLE_RAYCASTING>true</NX_SF_DISABLE_RAYCASTING></NxShapeFlag>
        <NxGroupsMask bits0="32"/></NxShapeDesc></NxBoxShapeDesc>
        </NxActorDesc></NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#;
    let bytes = frame_opf(xml, &[ActorRecord::default()], &[ShapeRecord { words: [0; 3] }]);
    let parsed = static_physics_of(&bytes).unwrap();
    assert_eq!(parsed.actors[0].shapes[0].flags, 0x41);
}
