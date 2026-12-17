//! XML NXU streams found in level OPF files.

use std::collections::{BTreeMap, btree_map::Entry};

use super::{link_actor, xml_space};
use crate::collision::{Actor, Kind, Pose, StaticPhysics, StaticShape, TriangleMesh};
use crate::tags;

fn trimmed(text: &str) -> &str {
    let b = text.as_bytes();
    let mut start = 0;
    let mut end = b.len();
    while start < end && tags::space(b[start]) {
        start += 1;
    }
    while end > start && tags::space(b[end - 1]) {
        end -= 1;
    }
    &text[start..end]
}

fn parse_f32(word: &str) -> Option<f32> {
    tags::from_chars(word)
        .filter(|&(_, len)| len == word.len())
        .map(|(v, _)| v)
}

fn parse_u32(word: &str) -> Option<u32> {
    if word.starts_with('+') {
        return None;
    }
    word.parse::<u32>().ok()
}

fn take_numbers<T: Default + Copy, const N: usize>(numbers: &mut impl Iterator<Item = T>) -> Option<[T; N]> {
    let mut values = [T::default(); N];
    for value in &mut values {
        *value = numbers.next()?;
    }
    Some(values)
}

fn attribute_f32(tag: &str, name: &str, otherwise: f32) -> f32 {
    tags::attribute(tag, name)
        .as_deref()
        .and_then(parse_f32)
        .unwrap_or(otherwise)
}

fn attribute_u32(tag: &str, name: &str, otherwise: u32) -> u32 {
    tags::attribute(tag, name)
        .as_deref()
        .and_then(parse_u32)
        .unwrap_or(otherwise)
}

/// A pose's twelve numbers: the turn's rows, then the translation. Fewer leave it as it was.
fn read_pose(text: &str, pose: &mut Pose) {
    let Some(numbers) = take_numbers::<_, 12>(&mut text.split(xml_space).filter_map(parse_f32)) else {
        return;
    };
    pose.rotation.copy_from_slice(&numbers[..9]);
    pose.translation = [numbers[9], numbers[10], numbers[11]];
}

fn kind_of(element: &str) -> Kind {
    match element {
        "NxBoxShapeDesc" => Kind::Box,
        "NxCapsuleShapeDesc" => Kind::Capsule,
        "NxSphereShapeDesc" => Kind::Sphere,
        "NxTriangleMeshShapeDesc" => Kind::Mesh,
        "NxConvexShapeDesc" => Kind::Convex,
        _ => Kind::Unknown,
    }
}

/// A shape's element, `NxBoxShapeDesc` and kin, as against `NxShapeDesc` within it.
fn is_shape_element(element: &str) -> bool {
    element != "NxShapeDesc" && element.starts_with("Nx") && element.ends_with("ShapeDesc")
}

struct XmlReader<'a> {
    text: &'a str,
    out: &'a mut StaticPhysics,
    open: Vec<&'a str>,
    mesh_ids: BTreeMap<String, usize>,
    user_properties: Vec<String>,
    actor: Option<usize>,
    shape: Option<usize>,
}

impl<'a> XmlReader<'a> {
    fn new(text: &'a str, out: &'a mut StaticPhysics) -> Self {
        Self {
            text,
            out,
            open: Vec::new(),
            mesh_ids: BTreeMap::new(),
            user_properties: Vec::new(),
            actor: None,
            shape: None,
        }
    }

    fn run(mut self) {
        for tag in tags::tags(self.text) {
            self.take(tag);
        }
        for (id, mesh) in self.mesh_ids {
            self.out.meshes[mesh].id = id;
        }
        let mut next = [0; 2];
        for (actor, props) in self.out.actors.iter_mut().zip(self.user_properties) {
            link_actor(actor, &self.out.actor_records, &props, &mut next);
        }
    }

    fn text_after(&self, tag: &'a str) -> &'a str {
        let tag_offset = tag.as_ptr() as usize - self.text.as_ptr() as usize;
        let from = tag_offset + tag.len() + 1;
        if from >= self.text.len() {
            return "";
        }
        let rest = &self.text[from..];
        let to = rest.find('<').unwrap_or(rest.len());
        trimmed(&rest[..to])
    }

    fn parent(&self) -> &'a str {
        self.open.last().copied().unwrap_or("")
    }

    fn take(&mut self, tag: &'a str) {
        if tag.starts_with('/') {
            if let Some(popped) = self.open.pop() {
                if popped == "NxActorDesc" {
                    self.actor = None;
                } else if is_shape_element(popped) {
                    self.shape = None;
                }
            }
            return;
        }
        let element = tags::element_of(tag);
        self.open_element(element, tag);
        if !tag.ends_with('/') {
            self.open.push(element);
        }
    }

    fn open_element(&mut self, element: &'a str, tag: &'a str) {
        let parent = self.parent();
        if element == "NxTriangleMeshDesc" {
            let id = tags::attribute(tag, "id").unwrap_or_default();
            let mesh = self.out.meshes.len();
            match self.mesh_ids.entry(id) {
                Entry::Vacant(entry) => {
                    entry.insert(mesh);
                }
                Entry::Occupied(mut entry) => {
                    // Subsequent references see the new mesh. The previous mesh keeps its ID.
                    let previous = entry.insert(mesh);
                    self.out.meshes[previous].id = entry.key().clone();
                }
            }
            self.out.meshes.push(TriangleMesh::default());
        } else if parent == "NxSimpleTriangleMesh" && !self.out.meshes.is_empty() {
            self.mesh(element, tag);
        } else if element == "NxActorDesc" {
            self.open_actor(tag);
        } else if self.actor.is_some() && parent == "NxActorDesc" {
            self.actor_child(element, tag);
        } else if self.shape.is_some() && parent == "NxShapeDesc" {
            self.shape_child(element, tag);
        } else if let (Some(a), Some(s)) = (self.actor, self.shape)
            && element == "NxShapeDesc"
        {
            self.out.actors[a].shapes[s].name = tags::attribute(tag, "name").unwrap_or_default();
        } else if let (Some(a), Some(s)) = (self.actor, self.shape)
            && element == "NX_MESH_DOUBLE_SIDED"
            && parent == "NxMeshShapeFlag"
        {
            self.out.actors[a].shapes[s].double_sided = self.text_after(tag).trim() == "true";
        } else if let (Some(a), Some(s)) = (self.actor, self.shape)
            && parent == "NxShapeFlag"
            && self.text_after(tag).trim() == "true"
        {
            // The NxShapeFlag bits the scene's queries read: the triggers' and NX_SF_DISABLE_RAYCASTING.
            const READ: [(&str, u32); 4] = [
                ("NX_TRIGGER_ON_ENTER", 1),
                ("NX_TRIGGER_ON_LEAVE", 2),
                ("NX_TRIGGER_ON_STAY", 4),
                ("NX_SF_DISABLE_RAYCASTING", 0x40),
            ];
            self.out.actors[a].shapes[s].flags |= READ.iter().find(|(name, _)| *name == element).map_or(0, |f| f.1);
        }
    }

    fn mesh(&mut self, element: &str, tag: &'a str) {
        let text = self.text_after(tag);
        let mesh = self.out.meshes.last_mut().expect("non-empty meshes");
        if element == "points" {
            let mut numbers = text.split(xml_space).filter_map(parse_f32);
            while let Some(chunk) = take_numbers(&mut numbers) {
                mesh.points.push(chunk);
            }
        } else if element == "triangles" {
            let mut numbers = text.split(xml_space).filter_map(parse_u32);
            while let Some(chunk) = take_numbers(&mut numbers) {
                mesh.triangles.push(chunk);
            }
        }
    }

    fn open_actor(&mut self, tag: &str) {
        let actor = Actor {
            id: tags::attribute(tag, "id").unwrap_or_default(),
            name: tags::attribute(tag, "name").unwrap_or_default(),
            has_body: tags::attribute(tag, "hasBody").as_deref() == Some("true"),
            ..Actor::default()
        };
        self.user_properties
            .push(tags::attribute(tag, "userProperties").unwrap_or_default());
        self.out.actors.push(actor);
        self.actor = Some(self.out.actors.len() - 1);
        self.shape = None;
    }

    fn actor_child(&mut self, element: &str, tag: &'a str) {
        let a = self.actor.expect("active actor");
        if element == "globalPose" {
            let text = self.text_after(tag);
            read_pose(text, &mut self.out.actors[a].global_pose);
        } else if element == "group" {
            let text = self.text_after(tag);
            self.out.actors[a].group = parse_u32(text).unwrap_or(0);
        } else if is_shape_element(element) {
            let mut shape = StaticShape {
                kind: kind_of(element),
                radius: attribute_f32(tag, "radius", 0.0),
                height: attribute_f32(tag, "height", 0.0),
                ..StaticShape::default()
            };
            if let Some(dimensions) = tags::attribute(tag, "dimensions") {
                let mut numbers = dimensions.split(xml_space).filter_map(parse_f32);
                if let Some(dimensions) = take_numbers(&mut numbers)
                    && numbers.next().is_none()
                {
                    shape.dimensions = dimensions;
                }
            }
            if let Some(mesh) = tags::attribute(tag, "meshData") {
                shape.mesh = self.mesh_ids.get(&mesh).map_or(-1, |&i| i as i32);
            }
            self.out.actors[a].shapes.push(shape);
            self.shape = Some(self.out.actors[a].shapes.len() - 1);
        }
    }

    fn shape_child(&mut self, element: &str, tag: &'a str) {
        let a = self.actor.expect("active actor");
        let s = self.shape.expect("active shape");
        if element == "localPose" {
            let text = self.text_after(tag);
            read_pose(text, &mut self.out.actors[a].shapes[s].local_pose);
        } else if element == "group" {
            let text = self.text_after(tag);
            self.out.actors[a].shapes[s].group = parse_u32(text).unwrap_or(0);
        } else if element == "NxGroupsMask" {
            self.out.actors[a].shapes[s].groups_mask = [
                attribute_u32(tag, "bits0", 0),
                attribute_u32(tag, "bits1", 0),
                attribute_u32(tag, "bits2", 0),
                attribute_u32(tag, "bits3", 0),
            ];
        }
    }
}

pub(super) fn read_xml(text: &str, out: &mut StaticPhysics) {
    XmlReader::new(text, out).run();
}
