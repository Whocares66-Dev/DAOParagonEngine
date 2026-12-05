//! The oracle for paragon-formats' readers of models and their animation (#565, stage 8): every file of each kind in
//! the player's install read both ways, by DAOLib (through daolib-sys) and by `paragon_formats`, and every value
//! daolib-sys gives compared, the first files and fields that differ named. A vertex element's values, a chunk's
//! indices and a channel's keys are compared by a hash of their bits. Skipped where there is no install
//! (PARAGON_GAME names another). The counts are printed (`-- --nocapture`).

use std::collections::BTreeSet;
use std::path::PathBuf;

use daolib_sys::Index;
use paragon_formats::mesh;

fn install() -> Option<Index> {
    let game = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
    if !game.join("bin_ship").exists() {
        return None;
    }
    let cache = std::env::temp_dir().join("paragon-index");
    Some(Index::build(&game, None, Some(&cache)).expect("index"))
}

/// The resources of an extension, each name once.
fn names(index: &Index, extension: &str) -> BTreeSet<String> {
    index
        .names()
        .filter(|n| {
            n.rsplit_once('.')
                .is_some_and(|(_, e)| e.eq_ignore_ascii_case(extension))
        })
        .collect()
}

/// FNV-1a over a run of 32-bit words: the bits of a vertex element's floats, a chunk's indices, a channel's keys.
fn hash(words: impl IntoIterator<Item = u32>) -> u64 {
    /// FNV-1a's 64-bit offset basis and prime.
    const BASIS: u64 = 0xCBF2_9CE4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01B3;
    let mut h = BASIS;
    for word in words {
        for byte in word.to_le_bytes() {
            h = (h ^ u64::from(byte)).wrapping_mul(PRIME);
        }
    }
    h
}

fn float_bits(values: &[[f32; 4]]) -> u64 {
    hash(values.iter().flatten().map(|f| f.to_bits()))
}

/// What one kind's comparison found: files read both ways, files neither reads, faults.
#[derive(Default)]
struct Tally {
    files: usize,
    unread: usize,
    refused_both: usize,
    compared: usize,
    faults: Vec<String>,
}

impl Tally {
    fn fault(&mut self, file: &str, what: String) {
        self.faults.push(format!("{file}: {what}"));
    }

    /// Prints the counts and fails on the first faults, after at least `least` files compared.
    fn finish(self, kind: &str, least: usize) {
        println!(
            "{kind}: {} files, {} not readable from the install, {} refused by both, {} values compared, {} faults",
            self.files,
            self.unread,
            self.refused_both,
            self.compared,
            self.faults.len()
        );
        assert!(
            self.faults.is_empty(),
            "{kind}: {} faults, the first: {:#?}",
            self.faults.len(),
            &self.faults[..self.faults.len().min(12)]
        );
        assert!(self.files >= least, "{kind}: only {} files read", self.files);
    }
}

/// The usages daolib-sys asks of a chunk, as both readers number them.
const USAGES: [(daolib_sys::Usage, mesh::Usage); 8] = [
    (daolib_sys::Usage::Position, mesh::Usage::Position),
    (daolib_sys::Usage::BlendWeight, mesh::Usage::BlendWeight),
    (daolib_sys::Usage::BlendIndices, mesh::Usage::BlendIndices),
    (daolib_sys::Usage::Normal, mesh::Usage::Normal),
    (daolib_sys::Usage::TexCoord, mesh::Usage::TexCoord),
    (daolib_sys::Usage::Tangent, mesh::Usage::Tangent),
    (daolib_sys::Usage::Binormal, mesh::Usage::Binormal),
    (daolib_sys::Usage::Color, mesh::Usage::Color),
];

/// The usage indices asked of each usage: the game's meshes use 0 to 3 (texture coordinates), past them none.
const USAGE_INDICES: u8 = 8;

/// The `.msh` files the install reads, at the least (DAOLib's survey: 12,139 the game takes).
const MESHES_AT_LEAST: usize = 10_000;

/// Every mesh the install reads shall be read alike by both readers: the same chunks with the same names, vertex
/// counts and boxes; for each usage daolib-sys asks, the same format and the same values for every vertex; the same
/// blend indices; the same indices. A file one refuses the other shall refuse.
#[test]
fn the_installs_meshes_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let mut t = Tally::default();
    for name in names(&index, "msh") {
        let Ok(bytes) = index.read(&name) else {
            t.unread += 1;
            continue;
        };
        t.files += 1;
        let (theirs, ours) = match (daolib_sys::Mesh::parse(&bytes), mesh::read(&bytes)) {
            (Ok(theirs), Ok(ours)) => (theirs, ours),
            (Err(_), Err(_)) => {
                t.refused_both += 1;
                continue;
            }
            (theirs, ours) => {
                t.fault(&name, format!("DAOLib read: {}, ours: {:?}", theirs.is_ok(), ours.err()));
                continue;
            }
        };
        if theirs.chunk_count() as usize != ours.chunks.len() {
            t.fault(&name, format!("{} chunks, ours {}", theirs.chunk_count(), ours.chunks.len()));
            continue;
        }
        for (at, chunk) in ours.chunks.iter().enumerate() {
            let c = at as u32;
            let mut differs = |field: &str| t.fault(&name, format!("chunk {at} ({}): {field}", chunk.name));
            if theirs.chunk_name(c) != chunk.name {
                differs("name");
            }
            if theirs.vertex_count(c) != chunk.vertex_count {
                differs("vertex count");
            }
            let bounds = chunk.bounds.map(|b| (b.box_min, b.box_max));
            if theirs.bounds(c) != bounds {
                differs("bounds");
            }
            let indices = theirs.indices(c).ok();
            if indices.as_deref().map(|i| hash(i.iter().copied())) != Some(hash(chunk.indices())) {
                differs("indices");
            }
            for (their_usage, our_usage) in USAGES {
                for usage_index in 0..USAGE_INDICES {
                    let element = chunk.find(our_usage, usage_index);
                    if theirs.format(c, their_usage, usage_index) != element.map(|e| e.format as u8) {
                        differs(&format!("{our_usage:?} {usage_index}'s format"));
                    }
                    let their_values = theirs.floats(c, their_usage, usage_index);
                    let our_values = element.and_then(|e| chunk.floats(e));
                    let same = match (&their_values, &our_values) {
                        (Some(a), Some(b)) => float_bits(a) == float_bits(b),
                        (None, None) => true,
                        // A chunk of no vertices gives no values either way.
                        (Some(a), None) | (None, Some(a)) => chunk.vertex_count == 0 && a.is_empty(),
                    };
                    if !same {
                        differs(&format!("{our_usage:?} {usage_index}'s values"));
                    }
                }
            }
            let blend = chunk
                .find(mesh::Usage::BlendIndices, 0)
                .and_then(|e| chunk.shorts(e));
            let their_blend = theirs.blend_indices(c);
            let blend_hash = |v: &[[i16; 4]]| hash(v.iter().flatten().map(|s| *s as u16 as u32));
            if their_blend.as_deref().map(blend_hash) != blend.as_deref().map(blend_hash)
                && !(chunk.vertex_count == 0 && their_blend.is_some_and(|b| b.is_empty()))
            {
                differs("blend indices");
            }
            t.compared += 1;
        }
    }
    t.finish("meshes", MESHES_AT_LEAST);
}
