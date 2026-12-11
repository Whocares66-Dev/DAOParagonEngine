//! The remote control's memory census (`paragon/memory`): what a running game holds that can grow, for finding a
//! leak by sampling it over time. Counts only, no sizes: the entities, the ECS's archetypes and tables, each
//! component's entities, and each asset collection's length.

use crate::audio::{Pcm, mixer::Clip as SoundClip};
use crate::render::material::{
    character::DaoCharacter,
    distortion::DaoDistortion,
    effects::{DaoVfx, DaoVfxMesh},
    sky::{DaoClouds, DaoSky},
    static_mesh::DaoStatic,
    terrain::{DaoTerrain, DaoVista},
    tree::DaoTree,
    water::{DaoFlowingWater, DaoLava, DaoWater},
};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use bevy::render::storage::ShaderBuffer;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// How many components the census lists, the ones on most entities first.
const TOP_COMPONENTS: usize = 60;

/// Each asset collection's length, by its type's name, for the types given.
macro_rules! asset_lengths {
    ($world:expr, $($ty:ty),* $(,)?) => {{
        let mut lengths = Map::new();
        $(
            if let Some(assets) = $world.get_resource::<Assets<$ty>>() {
                lengths.insert(stringify!($ty).to_owned(), json!(assets.len()));
            }
        )*
        lengths
    }};
}

/// The census: entities, archetypes, tables and their rows, the components on most entities, and every asset
/// collection's length.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a remote method's handler, registered with Bevy's remote plugin, answers a BrpResult whether or not it can fail"
)]
pub(super) fn memory(In(_): In<Option<Value>>, world: &mut World) -> BrpResult {
    let entities = world.entities().count_spawned();
    let archetypes = world.archetypes().len();
    let tables = world.storages().tables.len();
    let table_rows: u64 = world
        .storages()
        .tables
        .iter()
        .map(|t| u64::from(t.entity_count()))
        .sum();
    let mut per_component: HashMap<String, u64> = HashMap::new();
    for archetype in world.archetypes().iter() {
        let count = u64::from(archetype.len());
        if count == 0 {
            continue;
        }
        for id in archetype.components() {
            if let Some(info) = world.components().get_info(*id) {
                *per_component.entry(info.name().to_string()).or_default() += count;
            }
        }
    }
    let mut components: Vec<(String, u64)> = per_component.into_iter().collect();
    components.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    components.truncate(TOP_COMPONENTS);
    let assets = asset_lengths!(
        world,
        Mesh,
        Image,
        StandardMaterial,
        AnimationClip,
        AnimationGraph,
        SkinnedMeshInverseBindposes,
        ShaderBuffer,
        Shader,
        Pcm,
        SoundClip,
        DaoStatic,
        DaoCharacter,
        DaoTree,
        DaoTerrain,
        DaoVista,
        DaoSky,
        DaoClouds,
        DaoVfx,
        DaoVfxMesh,
        DaoDistortion,
        DaoWater,
        DaoFlowingWater,
        DaoLava,
    );
    Ok(json!({
        "entities": entities,
        "archetypes": archetypes,
        "tables": tables,
        "tableRows": table_rows,
        "components": components.into_iter().map(|(n, c)| json!([n, c])).collect::<Vec<_>>(),
        "assets": assets,
    }))
}
