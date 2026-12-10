//! Scene light storage: fixed-array list buckets, generational slab lookup, dense flicker waves, and flattened
//! light-subset tables.

use super::super::LightId;
use super::super::choice::MAX_GROUP_LIGHTS;
use super::super::flicker::{Wave, WaveSeed};
use super::super::node::{Domain, LightKind, SceneLight};

/// The lists a light joins (`LightManagerDefault` +0x0C to +0x84), by `AddLights` (0x00464E30).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ListKind {
    /// The level's point lights that are not static (+0x0C): an effect's, a layout's that is not static.
    LevelDynamic,
    /// The level's static point lights (+0x24): a layout's lamps.
    LevelStatic,
    /// The probes (+0x3C).
    Probes,
    /// The ambient lights (+0x54).
    Ambient,
    /// The figures' static point lights (+0x6C): a room's figure lamps.
    FigureStatic,
    /// The figures' point lights that are not static (+0x84): an effect's figure lights.
    FigureDynamic,
}

impl ListKind {
    pub(super) const COUNT: usize = 6;

    pub(super) const fn index(self) -> usize {
        match self {
            Self::LevelDynamic => 0,
            Self::LevelStatic => 1,
            Self::Probes => 2,
            Self::Ambient => 3,
            Self::FigureStatic => 4,
            Self::FigureDynamic => 5,
        }
    }

    /// The list a light joins (`AddLights` 0x00464E30): a point light by its domain and staticness; an ambient light or
    /// a probe of the level to its own list; an ambient light or a probe of the figures' domain to none.
    pub fn of(light: &SceneLight) -> Option<Self> {
        match (light.domain, &light.kind) {
            (Domain::Figures, LightKind::Point(p)) if p.is_static => Some(Self::FigureStatic),
            (Domain::Figures, LightKind::Point(_)) => Some(Self::FigureDynamic),
            (Domain::Figures, _) => None,
            (Domain::Level, LightKind::Point(p)) if p.is_static => Some(Self::LevelStatic),
            (Domain::Level, LightKind::Point(_)) => Some(Self::LevelDynamic),
            (Domain::Level, LightKind::Ambient { .. }) => Some(Self::Ambient),
            (Domain::Level, LightKind::Probe) => Some(Self::Probes),
        }
    }

    /// Whether a light joining this list changes what a level renderable's static, probe or ambient groups may hold
    /// (0x00465165): the level's static lights, its ambient lights and its probes.
    pub(super) fn raises_lights_stamp(self) -> bool {
        matches!(self, Self::LevelStatic | Self::Ambient | Self::Probes)
    }

    /// The most lights a group chosen from this list holds (`ApplyQuality` 0x00462210): three static and two dynamic
    /// lights above graphics detail 0, one and none at it; one probe and one ambient light at any detail.
    pub fn capacity(self, detail: i32) -> usize {
        let lowest = detail == 0;
        match self {
            Self::LevelStatic | Self::FigureStatic if lowest => 1,
            Self::LevelStatic | Self::FigureStatic => MAX_GROUP_LIGHTS,
            Self::LevelDynamic | Self::FigureDynamic if lowest => 0,
            Self::LevelDynamic | Self::FigureDynamic => 2,
            Self::Probes | Self::Ambient => 1,
        }
    }
}

#[derive(Clone, Debug)]
struct LiveLight {
    list: ListKind,
    has_wave: bool,
    light: SceneLight,
}

#[derive(Clone, Debug)]
struct LightSlot {
    generation: u32,
    entry: Option<LiveLight>,
}

fn pack_id(slot: u32, generation: u32) -> LightId {
    LightId((u64::from(generation) << 32) | u64::from(slot))
}

fn unpack_id(id: LightId) -> (usize, u32) {
    ((id.0 & 0xFFFF_FFFF) as usize, (id.0 >> 32) as u32)
}

fn is_alive_in(slots: &[LightSlot], id: LightId) -> bool {
    let (idx, generation) = unpack_id(id);
    slots
        .get(idx)
        .is_some_and(|slot| slot.generation == generation && slot.entry.is_some())
}

/// Generational slab of scene lights, their six domain/staticness lists, and their dense flicker waves.
#[derive(Clone, Debug, Default)]
pub(super) struct LightStore {
    slots: Vec<LightSlot>,
    free: Vec<u32>,
    lists: [Vec<LightId>; ListKind::COUNT],
    waves: Vec<(LightId, Wave)>,
}

impl LightStore {
    pub(super) fn insert(&mut self, list: ListKind, light: SceneLight, wave: Option<Wave>) -> LightId {
        let has_wave = wave.is_some();
        let live = LiveLight { list, has_wave, light };
        let id = if let Some(slot_idx) = self.free.pop() {
            let slot = &mut self.slots[slot_idx as usize];
            slot.entry = Some(live);
            pack_id(slot_idx, slot.generation)
        } else {
            let slot_idx = u32::try_from(self.slots.len()).expect("scene light count fits u32");
            self.slots.push(LightSlot {
                generation: 0,
                entry: Some(live),
            });
            pack_id(slot_idx, 0)
        };
        self.lists[list.index()].push(id);
        if let Some(wave) = wave {
            self.waves.push((id, wave));
        }
        id
    }

    pub(super) fn remove_batch(&mut self, ids: &[LightId]) {
        let mut touched_lists = 0u8;
        let mut touched_waves = false;
        for &id in ids {
            let (idx, generation) = unpack_id(id);
            if let Some(slot) = self.slots.get_mut(idx)
                && slot.generation == generation
                && let Some(live) = slot.entry.take()
            {
                slot.generation = slot.generation.wrapping_add(1);
                self.free.push(idx as u32);
                touched_lists |= 1 << live.list.index();
                touched_waves |= live.has_wave;
            }
        }
        if touched_lists != 0 {
            let slots = &self.slots;
            for (kind_idx, list) in self.lists.iter_mut().enumerate() {
                if touched_lists & (1 << kind_idx) != 0 {
                    list.retain(|&id| is_alive_in(slots, id));
                }
            }
        }
        if touched_waves {
            let slots = &self.slots;
            self.waves.retain(|&(id, _)| is_alive_in(slots, id));
        }
    }

    pub(super) fn get(&self, id: LightId) -> Option<&SceneLight> {
        let (idx, generation) = unpack_id(id);
        let slot = self.slots.get(idx)?;
        if slot.generation != generation {
            return None;
        }
        slot.entry.as_ref().map(|live| &live.light)
    }

    pub(super) fn get_mut(&mut self, id: LightId) -> Option<&mut SceneLight> {
        let (idx, generation) = unpack_id(id);
        let slot = self.slots.get_mut(idx)?;
        if slot.generation != generation {
            return None;
        }
        slot.entry.as_mut().map(|live| &mut live.light)
    }

    pub(super) fn contains(&self, id: LightId) -> bool {
        is_alive_in(&self.slots, id)
    }

    pub(super) fn is_flickering(&self, id: LightId) -> bool {
        let (idx, generation) = unpack_id(id);
        self.slots
            .get(idx)
            .filter(|slot| slot.generation == generation)
            .and_then(|slot| slot.entry.as_ref())
            .is_some_and(|live| live.has_wave)
    }

    pub(super) fn list(&self, kind: ListKind) -> &[LightId] {
        &self.lists[kind.index()]
    }

    pub(super) fn for_each_dynamic_mut(&mut self, mut f: impl FnMut(&mut SceneLight)) {
        for kind in [ListKind::LevelDynamic, ListKind::FigureDynamic] {
            for &id in &self.lists[kind.index()] {
                let (idx, generation) = unpack_id(id);
                if let Some(slot) = self.slots.get_mut(idx)
                    && slot.generation == generation
                    && let Some(live) = slot.entry.as_mut()
                {
                    f(&mut live.light);
                }
            }
        }
    }

    pub(super) fn advance_flicker(&mut self, dt: f32, seed: &mut WaveSeed) {
        for (id, wave) in &mut self.waves {
            let flicker = wave.update(dt, seed);
            let (idx, generation) = unpack_id(*id);
            if let Some(slot) = self.slots.get_mut(idx)
                && slot.generation == generation
                && let Some(point) = slot.entry.as_mut().and_then(|live| live.light.point_mut())
            {
                point.flicker = flicker;
            }
        }
    }
}

/// The first entry of a light subset that lets the sun in (`CMP dword ptr [EAX], -1` at 0x00462491).
const SUBSET_LETS_SUN_IN: i32 = -1;

#[derive(Clone, Copy, Debug)]
struct SubsetSpan {
    start: u32,
    len: u32,
    lets_sun_in: bool,
}

/// Flattened light-subset table (`LvlLightSubsetList`, field 3800, the layout's +0x4A0): each subset stored sorted in a
/// single contiguous buffer so per-frame occlusion tests run in O(log n) without pointer chasing.
#[derive(Clone, Debug, Default)]
pub(super) struct SubsetTable {
    spans: Vec<SubsetSpan>,
    ids: Vec<i32>,
}

/// One subset view handed to sun shading and candidate scoring.
#[derive(Clone, Copy, Debug)]
pub(super) struct SubsetRef<'a> {
    lets_sun_in: bool,
    ids: &'a [i32],
}

impl SubsetRef<'_> {
    const EMPTY: Self = Self {
        lets_sun_in: false,
        ids: &[],
    };

    pub(super) fn lets_sun_in(self) -> bool {
        self.lets_sun_in
    }

    pub(super) fn contains(self, light_id: i32) -> bool {
        self.ids.binary_search(&light_id).is_ok()
    }
}

impl SubsetTable {
    pub(super) fn from_vecs(subsets: Vec<Vec<i32>>) -> Self {
        if subsets.is_empty() {
            return Self::default();
        }
        let total: usize = subsets.iter().map(Vec::len).sum();
        let mut spans = Vec::with_capacity(subsets.len());
        let mut ids = Vec::with_capacity(total);
        for mut list in subsets {
            let lets_sun_in = list.first() == Some(&SUBSET_LETS_SUN_IN);
            if !list.is_sorted() {
                list.sort_unstable();
            }
            let start = u32::try_from(ids.len()).expect("light subset table fits u32");
            let len = u32::try_from(list.len()).expect("light subset fits u32");
            ids.extend_from_slice(&list);
            spans.push(SubsetSpan {
                start,
                len,
                lets_sun_in,
            });
        }
        Self { spans, ids }
    }

    pub(super) fn get(&self, index: usize) -> SubsetRef<'_> {
        let Some(span) = self.spans.get(index) else {
            return SubsetRef::EMPTY;
        };
        let start = span.start as usize;
        SubsetRef {
            lets_sun_in: span.lets_sun_in,
            ids: &self.ids[start..start + span.len as usize],
        }
    }
}
