//! The extra draw entities belonging to a mesh, reconciled when its selected technique changes.
use super::*;
use crate::render::render_path::insert_rendered_mesh;

pub(in crate::world::level) struct PassMesh<'a> {
    pub(in crate::world::level) parent: Entity,
    pub(in crate::world::level) mesh: &'a Handle<Mesh>,
    pub(in crate::world::level) skin: Option<&'a SkinnedMesh>,
    pub(in crate::world::level) name: &'a str,
    pub(in crate::world::level) cut_away: bool,
    pub(in crate::world::level) layers: Option<&'a RenderLayers>,
}

impl PassMesh<'_> {
    fn spawn(&self, commands: &mut Commands, pass: usize, material: Vanilla) -> Entity {
        let mut child = commands.spawn_empty();
        let name = match material {
            Vanilla::Distortion(_) => format!("{} distortion", self.name),
            _ => format!("{} pass {}", self.name, pass + 2),
        };
        insert_rendered_mesh(
            &mut child,
            (
                Name::new(name),
                Transform::default(),
                Visibility::default(),
                ChildOf(self.parent),
                Mesh3d(self.mesh.clone()),
            ),
            PathMaterials {
                vanilla: material,
                instance: None,
            },
            None,
            false,
        );
        if let Some(skin) = self.skin {
            child.insert((skin.clone(), bevy::camera::visibility::DynamicSkinnedMeshBounds));
        }
        if self.cut_away {
            child.insert(crate::camera::cutoff::CutAway);
        }
        if let Some(layers) = self.layers {
            child.insert(layers.clone());
        }
        child.id()
    }
}

impl LiveMaterial {
    pub(super) fn selected_passes(&self, loader: &mut Loader, base: &Vanilla) -> Vec<Vanilla> {
        if self.room.is_some() {
            loader
                .distortion_over(&self.name)
                .map(Vanilla::Distortion)
                .into_iter()
                .collect()
        } else if let Vanilla::Character(handle) = base {
            let later = loader.later_passes(&self.name);
            loader
                .hair_passes(handle, &later)
                .into_iter()
                .map(Vanilla::Character)
                .collect()
        } else {
            Vec::new()
        }
    }

    pub(in crate::world::level) fn spawn_passes(
        &mut self,
        loader: &mut Loader,
        commands: &mut Commands,
        mesh: PassMesh,
    ) {
        self.passes = Some(
            self.selected_passes(loader, &self.base.vanilla)
                .into_iter()
                .enumerate()
                .map(|(at, pass)| {
                    loader.mark_origin(&pass);
                    (mesh.spawn(commands, at, pass.clone()), pass)
                })
                .collect(),
        );
    }

    pub(super) fn update_passes(
        &mut self,
        loader: &mut Loader,
        commands: &mut Commands,
        mesh: PassMesh,
        new: Vec<Vanilla>,
        replacements: &mut Replacements,
    ) {
        let passes = self.passes.as_mut().expect("mesh draws additional passes");
        for (child, _) in passes.drain(new.len().min(passes.len())..) {
            commands.entity(child).try_despawn();
        }
        for (at, pass) in new.into_iter().enumerate() {
            if let Some((_, previous)) = passes.get(at) {
                replacements.replace(loader, previous, &pass);
            } else {
                loader.mark_origin(&pass);
                passes.push((mesh.spawn(commands, at, pass.clone()), pass));
            }
        }
    }
}
