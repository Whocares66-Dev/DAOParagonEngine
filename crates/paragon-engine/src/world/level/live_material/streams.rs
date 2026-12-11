//! Mesh streams consumed by a figure's selected pass.
use super::*;
use bevy::asset::RenderAssetUsages;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct ModelStreams {
    pub(super) skinned: bool,
    pub(super) two_bone: bool,
    pub(super) gore_uv: bool,
}

#[derive(Clone)]
pub(super) struct ModelMeshState {
    original: Handle<Mesh>,
    active: ModelStreams,
    derived: Vec<(ModelStreams, Handle<Mesh>)>,
}

impl ModelMeshState {
    fn resolve(&mut self, loader: &mut Loader, selected: ModelStreams) -> Option<Handle<Mesh>> {
        if self.active == selected {
            return None;
        }
        self.active = selected;
        if let Some((_, cached)) = self.derived.iter().find(|(streams, _)| *streams == selected) {
            return Some(cached.clone());
        }
        let built = selected.build(loader, &self.original);
        self.derived.push((selected, built.clone()));
        Some(built)
    }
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
        let changed = self.model_mesh.as_mut().and_then(|state| {
            let selected = ModelStreams::of(loader, self.object.as_deref(), material, mesh.skin.is_some());
            state.resolve(loader, selected)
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
        // Retain CPU vertex data on rebindable figure original meshes so later graphics-detail rebinds
        // (`two_bone` / `gore_coordinates` / `generate_skinned_mesh_bounds`) never panic after Bevy's
        // render-world extraction strips `RENDER_WORLD`-only meshes.
        if let Some(mut mesh) = loader.meshes.get_mut(&original) {
            mesh.asset_usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
        }
        let streams = ModelStreams::of(loader, self.object.as_deref(), &self.base.vanilla, skinned);
        let mesh = streams.build(loader, &original);
        self.model_mesh = Some(ModelMeshState {
            original,
            active: streams,
            derived: vec![(streams, mesh.clone())],
        });
        mesh
    }

    #[cfg(test)]
    pub(super) fn active_streams_for_test(&self) -> Option<ModelStreams> {
        self.model_mesh.as_ref().map(|state| state.active)
    }

    #[cfg(test)]
    pub(super) fn resolve_streams_for_test(
        &mut self,
        loader: &mut Loader,
        selected: ModelStreams,
    ) -> Option<Handle<Mesh>> {
        self.model_mesh.as_mut()?.resolve(loader, selected)
    }
}
