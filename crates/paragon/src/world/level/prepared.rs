//! What the creatures about to be drawn read and build from the install ahead, on the pool.

use crate::world::level::loader::{Loader, Made, build_named_chunk, read_mesh, read_model};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::{Index, Model};
use std::sync::Arc;

/// What the creatures about to be drawn read and build from the install that is theirs alone and needs no world (issue
/// #93): their templates assembled, their models and mesh files parsed and their chunks made Bevy meshes, on the pool,
/// so that the main thread only spawns. Each is taken where the drawing would have read or built it, under the same
/// caches, so the drawing, its assets' order and what it logs are as they were.
#[derive(Default)]
pub(super) struct Prepared {
    /// Each creature asked for: its template or model, its looks, and the pool's work on it.
    asked: Vec<(
        String,
        Option<daolib_sys::Look>,
        crate::world::pool::Waiting<PreparedCreature>,
    )>,
    /// By the keys of [`Cache::models`] and [`Cache::meshes`], and of [`Cache::chunks`] with whether it takes colours.
    pub(super) models: HashMap<String, Made<Arc<Model>>>,
    pub(super) meshes: HashMap<String, Made<Arc<daolib_sys::Mesh>>>,
    pub(super) chunks: HashMap<(String, String, bool), Option<(Mesh, Vec3, Vec3)>>,
}

/// One creature's part of [`Prepared`].
struct PreparedCreature {
    /// What `spawn_creature` assembles it from: none for a model drawn alone.
    parts: Option<Result<crate::creature::character::CharacterParts, String>>,
    models: Vec<(String, Made<Arc<Model>>)>,
    meshes: Vec<(String, Made<Arc<daolib_sys::Mesh>>)>,
    chunks: Vec<((String, String, bool), Option<(Mesh, Vec3, Vec3)>)>,
}

/// What `spawn_creature` reads and builds for a creature (`file` its template or model, `look` its looks): its parts as
/// it assembles them, and the models it spawns (each part, its levels of detail and its weapons) with their mesh files and
/// chunks. The levels of detail are made whether or not the drawing takes them (`lod_drawable` asks the materials).
fn prepare_creature(install: &Index, file: &str, look: Option<&daolib_sys::Look>) -> PreparedCreature {
    let _phase = daolib_sys::profile::phase("prepare creature");
    let parts = match look {
        Some(look) => Some(crate::creature::character::assemble_look(install, look)),
        None => crate::creature::character::has_template(install, file)
            .then(|| crate::creature::character::assemble(install, file)),
    };
    let mut names: Vec<String> = match &parts {
        Some(Ok(p)) => p
            .skeleton
            .iter()
            .chain(&p.pieces)
            .chain(p.head.iter().flat_map(|h| h.parts.iter().filter(|n| !n.is_empty())))
            .chain(p.weapons.iter().map(|w| &w.model))
            .cloned()
            .collect(),
        _ => vec![file.to_owned()],
    };
    let no_undrawn = paragon_core::rendering::model_node::LodUndrawn::default();
    let undrawn = match &parts {
        Some(Ok(p)) => &p.lod_undrawn,
        _ => &no_undrawn,
    };
    for at0 in names.clone() {
        for lod in [2, 3] {
            names.extend(crate::creature::character::lod_file(install, undrawn, &at0, lod));
        }
    }
    let mut made = PreparedCreature {
        parts,
        models: Vec::new(),
        meshes: Vec::new(),
        chunks: Vec::new(),
    };
    let mut meshes: HashMap<String, Made<Arc<daolib_sys::Mesh>>> = HashMap::default();
    let mut chunks = std::collections::HashSet::new();
    for name in names {
        let key = name.to_ascii_lowercase();
        if made.models.iter().any(|(k, _)| *k == key) {
            continue;
        }
        let model = read_model(install, &key);
        if let Ok(model) = &model {
            let file_name = model.mesh_file();
            let mut mesh_key = file_name.to_ascii_lowercase();
            if !mesh_key.ends_with(".msh") {
                mesh_key.push_str(".msh");
            }
            let mesh = meshes
                .entry(mesh_key.clone())
                .or_insert_with(|| read_mesh(install, &mesh_key));
            if let Ok(mesh) = mesh {
                for node in model.nodes() {
                    let Some(m) = &node.mesh else { continue };
                    let chunk_key = (file_name.to_ascii_lowercase(), m.chunk.to_ascii_lowercase(), false);
                    if chunks.insert(chunk_key.clone()) {
                        made.chunks.push((chunk_key, build_named_chunk(mesh, &m.chunk, false)));
                    }
                }
            }
        }
        made.models.push((key, model));
    }
    made.meshes = meshes.into_iter().collect();
    made
}

impl Loader<'_> {
    /// The creatures about to be drawn (each its template or model and its looks, as `spawn_creature` is given them) made
    /// ready on the pool, one piece of work a creature not asked for already.
    pub(super) fn prepare_creatures(
        &mut self,
        creatures: impl IntoIterator<Item = (String, Option<daolib_sys::Look>)>,
    ) {
        for (file, look) in creatures {
            if self
                .cache
                .prepared
                .asked
                .iter()
                .any(|(f, l, _)| *f == file && *l == look)
            {
                continue;
            }
            let (install, f, l) = (self.shared.clone(), file.clone(), look.clone());
            let waiting = crate::world::pool::spawn(move || {
                daolib_sys::profile::on_pool(|| prepare_creature(&install, &f, l.as_ref()))
            });
            self.cache.prepared.asked.push((file, look, waiting));
        }
    }

    /// A creature's parts as [`Self::prepare_creatures`] made them, waited for, its files put where the drawing takes
    /// them; none where it was not asked for (or its work failed): the drawing assembles it itself.
    pub(super) fn prepared_parts(
        &mut self,
        file: &str,
        look: Option<&daolib_sys::Look>,
    ) -> Option<Option<Result<crate::creature::character::CharacterParts, String>>> {
        let prepared = &mut self.cache.prepared;
        let at = prepared
            .asked
            .iter()
            .position(|(f, l, _)| f == file && l.as_ref() == look)?;
        let made = {
            let _phase = daolib_sys::profile::phase("waiting for the prepared creature");
            prepared.asked.remove(at).2.wait()?
        };
        for (key, model) in made.models {
            prepared.models.entry(key).or_insert(model);
        }
        for (key, mesh) in made.meshes {
            prepared.meshes.entry(key).or_insert(mesh);
        }
        for (key, chunk) in made.chunks {
            prepared.chunks.entry(key).or_insert(chunk);
        }
        Some(made.parts)
    }
}
