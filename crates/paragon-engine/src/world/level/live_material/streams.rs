//! Mesh streams consumed by a figure's selected pass.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ModelStreams {
    skinned: bool,
    two_bone: bool,
    gore_uv: bool,
}

impl ModelStreams {
    pub(super) fn of(loader: &Loader, object: Option<&MaterialObject>, material: &Vanilla, skinned: bool) -> Self {
        // Char2.vsh and Hair2.vsh normalize the first two bone weights. Body shaders
        // read model-space xy from TEXCOORD1 for gore, whereas the face uses UVs.
        let two_bone = skinned && object.is_some_and(|o| matches!(o.vertex_shader.as_str(), "char2.vsh" | "hair2.vsh"));
        let gore_uv = matches!(material, Vanilla::Character(h) if loader.characters.get(h).is_some_and(|m| !matches!(m.params.variant.x as u8, 3 | 4 | 6 | 7 | 8)));
        Self {
            skinned,
            two_bone,
            gore_uv,
        }
    }

    pub(super) fn build(self, loader: &mut Loader, original: &Handle<Mesh>) -> Handle<Mesh> {
        let mut handle = if self.two_bone {
            loader.two_bone(original)
        } else {
            original.clone()
        };
        if self.gore_uv {
            handle = loader.gore_coordinates(&handle);
        }
        // Recompute skinned bounds on the mesh the pass actually draws (#224).
        if self.skinned
            && loader
                .meshes
                .get(&handle)
                .is_some_and(|m| m.skinned_mesh_bounds().is_none())
            && let Some(mut mesh) = loader.meshes.get_mut(&handle)
            && let Err(e) = mesh.generate_skinned_mesh_bounds()
        {
            warn!("no skinned bounds: {e}");
        }
        handle
    }
}

impl LiveMaterial {
    pub(super) fn rebind_geometry(
        &mut self,
        loader: &mut Loader,
        commands: &mut Commands,
        mesh: PassMesh,
        material: &Vanilla,
        replacements: &mut Replacements,
    ) {
        let changed = self.model_mesh.as_mut().and_then(|(original, streams)| {
            let selected = ModelStreams::of(loader, self.object.as_deref(), material, mesh.skin.is_some());
            if *streams == selected {
                return None;
            }
            *streams = selected;
            Some(selected.build(loader, original))
        });
        let mesh = PassMesh {
            mesh: changed.as_ref().unwrap_or(mesh.mesh),
            ..mesh
        };
        let drawn = self.object.as_ref().is_none_or(|o| o.drawn);
        if drawn {
            let dormant = self.dormant.take();
            if changed.is_some() || dormant.is_some() {
                commands.entity(mesh.parent).insert(Mesh3d(mesh.mesh.clone()));
                for (child, _) in self.passes.iter().flatten() {
                    commands.entity(*child).insert(Mesh3d(mesh.mesh.clone()));
                }
            }
        } else {
            self.dormant = Some(mesh.mesh.clone());
            commands.entity(mesh.parent).remove::<Mesh3d>();
        }
        if self.passes.is_some() {
            let passes = if drawn {
                self.selected_passes(loader, material)
            } else {
                Vec::new()
            };
            self.update_passes(loader, commands, mesh, passes, replacements);
        }
    }

    pub(in crate::world::level) fn model_mesh(
        &mut self,
        loader: &mut Loader,
        original: Handle<Mesh>,
        skinned: bool,
    ) -> Handle<Mesh> {
        let streams = ModelStreams::of(loader, self.object.as_deref(), &self.base.vanilla, skinned);
        let mesh = streams.build(loader, &original);
        self.model_mesh = Some((original, streams));
        mesh
    }
}
