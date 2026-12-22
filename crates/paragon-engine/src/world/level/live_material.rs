//! Re-select the pass of a live mesh from the same object and instance inputs used at spawn.

use super::drawing::DrawAssets;
use super::lights::{LevelLamp, LevelProbe, ObjectLighting};
use super::loader::Loader;
use super::material_object::MaterialObject;
use super::model_tree::MorphNodeParameters;
use super::{Install, MaterialDefinitions};
use crate::render::material::{DefaultTextures, character::DaoCharacter, static_mesh::DaoStatic};
use crate::render::render_path::{AreaLook, PathMaterials, Vanilla};
use bevy::camera::visibility::RenderLayers;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::LightmapPart;
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct FigureOverrides {
    pub(super) face: Option<crate::convert::FaceLook>,
    pub(super) own: MorphNodeParameters,
    pub(super) mask: Option<String>,
    pub(super) tint: Option<[Vec4; 10]>,
    pub(super) skin: Option<[[f32; 4]; 4]>,
    pub(super) heraldry: Option<String>,
    /// The held item whose own PBR maps are drawn instead of its texture's.
    pub(super) held_item: Option<String>,
}

/// Shared by meshes built in the same area or portrait stage. Lamp and probe indices are local to that scene.
pub(super) struct MaterialContext {
    look: AreaLook,
    lamps: Vec<LevelLamp>,
    probes: Vec<LevelProbe>,
    first_scene_light: Option<u32>,
}

#[derive(Component, Clone)]
#[component(map_entities = remap_passes)]
pub(crate) struct LiveMaterial {
    context: Arc<MaterialContext>,
    name: String,
    part: Option<LightmapPart>,
    lighting: ObjectLighting,
    figure: Option<Box<FigureOverrides>>,
    object: Option<Arc<MaterialObject>>,
    base: PathMaterials,
    // When a pass crosses Bevy material types (e.g. a shader with a StandardMaterial stand-in),
    // keep the previous family's handles so that private overrides resume when switching back.
    model_mesh: Option<streams::ModelMeshState>,
    dormant: Option<Handle<Mesh>>,
    passes: Option<Vec<(Entity, Vanilla)>>,
    room: Option<(super::lights::LevelBody, Option<Entity>)>,
    other_families: Vec<(PathMaterials, PathMaterials)>,
}

fn remap_passes(material: &mut LiveMaterial, mapper: &mut impl bevy::ecs::entity::EntityMapper) {
    for (child, _) in material.passes.iter_mut().flatten() {
        *child = mapper.get_mapped(*child);
    }
}

/// Private material copies inherit their original handle's identity and authored values. These
/// survive even when the drawable currently uses only a faded copy.
#[derive(Debug)]
pub(crate) struct Origin<A: Asset> {
    id: AssetId<A>,
    authored: A,
}

impl Loader<'_> {
    fn mark_origin(&mut self, base: &Vanilla) {
        macro_rules! mark {
            ($assets:expr, $handle:expr) => {
                if let Some(asset) = $assets.get($handle)
                    && asset
                        .origin
                        .as_ref()
                        .is_none_or(|origin| origin.id != $handle.id())
                {
                    let mut authored = asset.clone();
                    authored.origin = None;
                    let origin = Arc::new(Origin {
                        id: $handle.id(),
                        authored,
                    });
                    $assets.get_mut($handle).unwrap().origin = Some(origin);
                }
            };
        }
        match base {
            Vanilla::Static(h) => mark!(self.statics, h),
            Vanilla::Character(h) => mark!(self.characters, h),
            _ => {}
        }
    }

    pub(super) fn bind_material(
        &mut self,
        name: &str,
        part: Option<&LightmapPart>,
        lighting: &ObjectLighting,
        figure: Option<Box<FigureOverrides>>,
        private_static: bool,
    ) -> (PathMaterials, LiveMaterial) {
        let mut base = self.build_materials(name, part, lighting, None);
        if let Some(figure) = &figure {
            base = figure.apply(self, name, lighting, base);
        }
        // A moving Object's sun and cube are private even when its static surface is shared elsewhere.
        if private_static && let Vanilla::Static(handle) = &mut base.vanilla {
            let material = self.statics.get(&*handle).expect("new static material").clone();
            *handle = self.statics.add(material);
        }
        let name = name.to_ascii_lowercase();
        let key = name.strip_suffix(".mao").unwrap_or(&name);
        let object = self.object(key);
        self.mark_origin(&base.vanilla);
        let source = LiveMaterial {
            context: self
                .cache
                .material_context
                .get_or_insert_with(|| {
                    Arc::new(MaterialContext {
                        look: self.look,
                        lamps: self.lamps.clone(),
                        probes: self.probes.clone(),
                        first_scene_light: self.first_scene_light,
                    })
                })
                .clone(),
            name: key.to_owned(),
            part: part.cloned(),
            lighting: lighting.clone(),
            figure,
            object,
            base: base.clone(),
            model_mesh: None,
            dormant: None,
            passes: None,
            room: None,
            other_families: Vec::new(),
        };
        (base, source)
    }
}

#[derive(Default)]
struct Replacements {
    statics: HashMap<AssetId<DaoStatic>, Arc<Origin<DaoStatic>>>,
    characters: HashMap<AssetId<DaoCharacter>, Arc<Origin<DaoCharacter>>>,
}

impl Replacements {
    fn replace(&mut self, loader: &mut Loader, old: &Vanilla, new: &Vanilla) {
        macro_rules! copy {
            ($assets:expr, $a:expr, $b:expr $(, $($field:ident).+ )*) => {{
                let mut fresh = $assets.get($b).expect("rebuilt material").clone();
                let mut live = $assets.get_mut($a).expect("live material");
                // These fields belong to the live atmosphere and camera.
                $(std::mem::swap(&mut fresh.$($field).+, &mut live.$($field).+);)*
                std::mem::swap(&mut *live, &mut fresh);
            }
            };
        }
        match (old, new) {
            (Vanilla::Static(a), Vanilla::Static(b)) => {
                self.statics.entry(a.id()).or_insert_with(|| {
                    Arc::new(Origin {
                        id: a.id(),
                        authored: loader.statics.get(b).unwrap().clone(),
                    })
                });
            }
            (Vanilla::Character(a), Vanilla::Character(b)) => {
                self.characters.entry(a.id()).or_insert_with(|| {
                    Arc::new(Origin {
                        id: a.id(),
                        authored: loader.characters.get(b).unwrap().clone(),
                    })
                });
            }
            (Vanilla::Terrain(a), Vanilla::Terrain(b)) => copy!(loader.terrains, a, b, params.fog_scene),
            (Vanilla::Sky(a), Vanilla::Sky(b)) => copy!(loader.skies, a, b, params),
            (Vanilla::Clouds(a), Vanilla::Clouds(b)) => copy!(loader.clouds, a, b, params.sky, params.cloud),
            (Vanilla::Water(a), Vanilla::Water(b)) => copy!(loader.waters, a, b),
            (Vanilla::FlowingWater(a), Vanilla::FlowingWater(b)) => copy!(loader.flows, a, b),
            (Vanilla::Lava(a), Vanilla::Lava(b)) => copy!(loader.lavas, a, b),
            (Vanilla::Vista(a), Vanilla::Vista(b)) => copy!(loader.vistas, a, b, params.fog_scene),
            (Vanilla::Distortion(a), Vanilla::Distortion(b)) => copy!(loader.distortions, a, b),
            (Vanilla::Standard(a), Vanilla::Standard(b)) => copy!(loader.standard, a, b),
            _ => unreachable!("material family checked by caller"),
        }
    }

    fn apply(self, assets: &mut DrawAssets) {
        macro_rules! refresh {
            ($assets:expr, $changes:expr) => {
                if !$changes.is_empty() {
                    for (_, live) in $assets.iter_mut() {
                        if let Some(old) = live.origin.clone()
                            && let Some(new) = $changes.get(&old.id)
                        {
                            live.rebind(&old.authored, &new.authored);
                            live.origin = Some(new.clone());
                        }
                    }
                }
            };
        }
        refresh!(assets.statics, self.statics);
        refresh!(assets.characters, self.characters);
    }
}

// Carry changes to authored fields into copies while preserving the instance's lighting, tint,
// fade, gore and portrait overrides. Vector components can be written independently at runtime.
macro_rules! inherit {
    ($live:expr, $old:expr, $new:expr; $($field:ident),+) => {
        $(if $old.$field != $new.$field && $live.$field == $old.$field {
            $live.$field = $new.$field.clone();
        })+
    }
}

fn inherit_vector(live: &mut Vec4, old: Vec4, new: Vec4) {
    inherit!(live, old, new; x, y, z, w);
}

impl DaoStatic {
    fn rebind(&mut self, old: &Self, new: &Self) {
        inherit!(self, old, new; decal, lightmap, normal_map, specular_mask, emissive_mask, reflection, relief_map, pbr_mask);
        self.state.rebind(old.state, new.state);
        let (p, a, b) = (&mut self.params, &old.params, &new.params);
        inherit!(p,a,b; tint, falloff, ambient, alpha_test);
        inherit_vector(&mut p.misc, a.misc, b.misc);
        inherit_vector(&mut p.variant, a.variant, b.variant);
    }
}

impl DaoCharacter {
    fn rebind(&mut self, old: &Self, new: &Self) {
        inherit!(self,old,new; decal,tint_mask,normal_map,specular_mask,noise,reflection,emissive,emotions_mask0,emotions_mask1,emotions_normal,age_normal,brow_stubble,brow_stubble_normal,gore,order);
        self.state.rebind(old.state, new.state);
        let (p, a, b) = (&mut self.params, &old.params, &new.params);
        inherit!(p,a,b; tint, falloff, tint_mask, hair, scatter, face, specular_exponents, eye, facial_hair, age_normal, alpha_test);
        inherit_vector(&mut p.misc, a.misc, b.misc);
        inherit!(p,a,b; light_position_reach, light_color, extra_lights);
        inherit_vector(&mut p.family, a.family, b.family);
        inherit_vector(&mut p.variant, a.variant, b.variant);
    }
}

impl crate::render::state::Draw {
    fn rebind(&mut self, old: Self, new: Self) {
        inherit!(self, old, new; depth_test, depth_write, depth_compare, cull, blend, color_write_mask, depth_bias, slope_bias, alpha_test);
    }
}

impl LiveMaterial {
    /// Keep the geometry of a semantic with no valid pass so it can become drawable at another level.
    pub(super) fn attach(mut self, entity: &mut EntityCommands, mesh: Handle<Mesh>) -> bool {
        let drawn = self.object.as_ref().is_none_or(|object| object.drawn);
        if !drawn {
            self.dormant = Some(mesh);
            entity.remove::<Mesh3d>();
        }
        entity.insert(self);
        drawn
    }
    pub(super) fn in_room(mut self, body: super::lights::LevelBody, stage: Option<Entity>) -> Self {
        self.room = Some((body, stage));
        self
    }

    fn refresh(
        &mut self,
        live: &mut Mut<PathMaterials>,
        loader: &mut Loader,
        replacements: &mut Replacements,
        scene: Option<&super::lights::SceneLights>,
        extra: Option<(PassMesh, &mut Commands)>,
    ) {
        let mut relit = false;
        if let Some((body, _)) = self.room
            && let Some(scene) = scene
        {
            let choice = scene.level_choice(body);
            if choice.lamps != self.lighting.lamps {
                self.lighting.lamps = choice.lamps;
                if let Some(tag) = self.base.instance
                    && let Some(first) = loader.first_scene_light
                {
                    loader
                        .instances
                        .set_level_lamps(tag, self.lighting.lamps.iter().map(|i| first + *i as u32).collect());
                }
                relit = matches!(self.base.vanilla, Vanilla::Character(_) | Vanilla::Terrain(_));
            }
        }
        let next = loader.object(&self.name);
        if !relit && self.object == next {
            return;
        }
        self.object = next;
        let instance = self
            .base
            .instance
            .or_else(|| self.other_families.iter().find_map(|(base, _)| base.instance));
        let mut new = loader.build_materials(&self.name, self.part.as_ref(), &self.lighting, instance);
        if let Some(figure) = &self.figure {
            new = figure.apply(loader, &self.name, &self.lighting, new);
        }
        if let Some((mesh, commands)) = extra {
            if std::mem::discriminant(&self.base.vanilla) != std::mem::discriminant(&new.vanilla) {
                // A draw spawned earlier this frame already has its old concrete material attached.
                commands
                    .entity(mesh.parent)
                    .remove::<crate::render::render_path::AppliedMaterial>();
            }
            self.rebind_geometry(loader, commands, mesh, &new.vanilla, replacements);
        }
        let family = std::mem::discriminant(&new.vanilla);
        if family == std::mem::discriminant(&self.base.vanilla) {
            replacements.replace(loader, &self.base.vanilla, &new.vanilla);
        } else {
            let parked = self
                .other_families
                .iter()
                .position(|(base, _)| std::mem::discriminant(&base.vanilla) == family);
            let (base, active) = if let Some(at) = parked {
                let (base, active) = self.other_families.swap_remove(at);
                replacements.replace(loader, &base.vanilla, &new.vanilla);
                (base, active)
            } else {
                loader.mark_origin(&new.vanilla);
                (new.clone(), new)
            };
            self.other_families.push((
                std::mem::replace(&mut self.base, base),
                std::mem::replace(&mut **live, active),
            ));
        }
    }
}

impl MaterialDefinitions {
    /// SetGraphicsDetailLevel calls RebindMaterials once per changed level.
    #[cfg(any(feature = "gui", test))]
    pub(crate) fn set_detail(&self, detail: i32, commands: &mut Commands) {
        if self.0.detail() != detail {
            self.0.set_detail(detail);
            commands.trigger(RebindMaterials);
        }
    }
}

#[derive(Event)]
pub(crate) struct RebindMaterials;

pub(crate) fn rebind(
    _: On<RebindMaterials>,
    mut commands: Commands,
    geometry: Query<(
        Option<&Mesh3d>,
        Option<&SkinnedMesh>,
        Option<&Name>,
        Has<crate::camera::cutoff::CutAway>,
        Option<&RenderLayers>,
    )>,
    mut trees: ResMut<Assets<crate::render::material::tree::DaoTree>>,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    mut assets: DrawAssets,
    mut lights: Option<ResMut<super::lights::LevelLights>>,
    mut stages: Query<&mut crate::render::lights::StageLampFlicker>,
    mut meshes: Query<(Entity, &mut LiveMaterial, &mut PathMaterials)>,
) {
    let shadows = crate::render::material::tree::shadow_techniques(&definitions.0, &install.0);
    let changed: Vec<_> = trees
        .iter()
        .filter_map(|(id, tree)| {
            let shadow = u32::from(*shadows.get(tree.params.variant.x as usize)?);
            (tree.params.receives_sun_shadow != shadow).then_some((id, shadow))
        })
        .collect();
    for (id, shadow) in changed {
        trees.get_mut(id).unwrap().params.receives_sun_shadow = shadow;
    }
    if let Some(lights) = &mut lights {
        lights.scene.manager.set_graphics_detail(definitions.0.detail());
    }
    for mut stage in &mut stages {
        stage.scene.manager.set_graphics_detail(definitions.0.detail());
    }
    assets.area_cache.clear_for_rebind();
    let mut replacements = Replacements::default();
    let mut meshes: Vec<_> = meshes.iter_mut().collect();
    meshes.sort_unstable_by_key(|(_, source, _)| Arc::as_ptr(&source.context));
    for group in meshes.chunk_by_mut(|a, b| Arc::ptr_eq(&a.1.context, &b.1.context)) {
        let context = group[0].1.context.clone();
        let mut loader = assets.scene_loader(&install.0, &definitions.0, &defaults, context.look);
        loader.lamps.clone_from(&context.lamps);
        loader.probes.clone_from(&context.probes);
        loader.first_scene_light = context.first_scene_light;
        for (entity, source, live) in group {
            let scene = match source.room {
                Some((_, Some(stage))) => stages.get(stage).ok().map(|s| &s.scene),
                Some((_, None)) => lights.as_ref().map(|lights| &lights.scene),
                None => None,
            };
            let dormant = source.dormant.clone();
            let extra = geometry
                .get(*entity)
                .ok()
                .and_then(|(mesh, skin, name, cut_away, layers)| {
                    let mesh = mesh.map(|m| &m.0).or(dormant.as_ref())?;
                    Some((
                        PassMesh {
                            parent: *entity,
                            mesh,
                            skin,
                            name: name.map_or("mesh", Name::as_str),
                            cut_away,
                            layers,
                        },
                        &mut commands,
                    ))
                });
            source.refresh(live, &mut loader, &mut replacements, scene, extra);
        }
    }
    replacements.apply(&mut assets);
}

mod passes;
mod streams;
pub(super) use passes::PassMesh;

#[cfg(test)]
mod tests;
