//! A saved game written in the original's format (`.das`, GFF4 type `SAVE`) and its metadata (`.das.met`, GFF4 type
//! `SVMT`), in pure Rust through [`paragon_formats::save`].
//!
//! Paragon's model of a save (the `Saved*` structs, which capture.rs builds from the running game) is overlaid onto the
//! parsed `original` file: what the model does not carry (the story so far, add-ins, optional fields that the file left
//! absent and the model did not change) stays as the file has it. When the overlaid save equals the parsed original,
//! the original bytes are returned unchanged.

use super::{Meta, Save, SavedAddIn};
use crate::{Error, Result};
use paragon_formats::save as fmt;

mod area;
mod campaign;
mod creature;
mod object_ids;
mod overlay;
mod state;

use area::area;
use campaign::{campaign, party};
use creature::creature;
use object_ids::{IdAlloc, OBJECT_IDS, collect_duplicate_ids};
use state::event;

const NO_OBJECT: u32 = fmt::NO_OBJECT;
const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const NO_TEAM: i32 = -1;
const LOADER_IMPORTANCE: i32 = -1;
const LOADER_NEXT_EFFECT_ID: i32 = 1;
const OBJECT_GROUP: u32 = 0;

/// A save written: its bytes and what the writing could not do.
#[derive(Clone, Debug, Default)]
pub struct Written {
    pub bytes: Vec<u8>,
    /// Notes from writing, empty on a clean pure-Rust write.
    pub report: String,
    /// The object ids the written save holds more than once.
    pub duplicate_ids: Vec<u32>,
    /// Objects made that the file had not, objects left out that the model no longer has, objects given a fresh id
    /// because their own was taken, and members that could not be written.
    pub created: u32,
    pub removed: u32,
    pub renumbered: u32,
    pub unwritten: u32,
}

impl Save {
    /// The save as the original's file: `original` (the `.das` this save was read from, or the one it is to be laid
    /// over) with this model's state written into it. The areas laid over are those the model holds whole and, for the
    /// kept areas it reads from a file, those the file gives.
    pub fn write_original(&self, original: &[u8]) -> Result<Written> {
        let _phase = crate::profile::phase("savegame::write");
        let base = fmt::Save::parse(original).map_err(|e| Error(e.to_string()))?;
        let mut alloc = IdAlloc::new(self, &base);

        let hero = creature(&self.hero, base.hero.as_ref(), &mut alloc, true);
        let party = self
            .has_party
            .then(|| party(&self.party, base.party.as_ref(), &mut alloc));

        // Preserve base areas in order, overlaying any area held by the model, then append new areas.
        let mut areas = Vec::with_capacity(base.areas.len().max(self.areas.len()));
        for ba in &base.areas {
            if let Some(sa) = self
                .areas
                .iter()
                .find(|a| a.tag.eq_ignore_ascii_case(&ba.tag))
                .filter(|a| a.used())
            {
                areas.push(area(sa, Some(ba), &mut alloc));
            } else {
                areas.push(ba.clone());
            }
        }
        for sa in &self.areas {
            if sa.used() && !areas.iter().any(|a| a.tag.eq_ignore_ascii_case(&sa.tag)) {
                areas.push(area(sa, None, &mut alloc));
            }
        }

        let build = if self.build != 0 {
            self.build
        } else if base.version.build != -1 {
            base.version.build
        } else {
            fmt::write::DEFAULT_BUILD_NUMBER
        };
        let save_version = if self.save_version != 0 {
            self.save_version
        } else if base.version.save_version != -1 {
            base.version.save_version
        } else {
            fmt::write::DEFAULT_SAVE_VERSION
        };

        let (map_zoom, map_legend) = if base.map_zoom.is_none() && self.map_zoom == 1.0 && !self.map_legend {
            (None, None)
        } else {
            let legend = if base.map_zoom.is_some() && base.map_legend.is_none() && !self.map_legend {
                None
            } else {
                Some(self.map_legend)
            };
            (Some(self.map_zoom), legend)
        };

        let next_effect_id = if base.next_effect_id.is_none()
            && (self.next_effect_id == LOADER_NEXT_EFFECT_ID || self.next_effect_id == 0)
        {
            None
        } else {
            Some(self.next_effect_id)
        };

        let add_ins = if base.add_ins.is_empty() {
            self.add_ins
                .iter()
                .map(|a: &SavedAddIn| fmt::meta::SavedAddIn {
                    uid: a.uid.clone(),
                    names: a.names.clone(),
                })
                .collect()
        } else {
            base.add_ins.clone()
        };

        let mut id_pools = if base.id_pools.is_empty() {
            self.id_pools.clone()
        } else {
            let mut pools = base.id_pools.clone();
            for &(group, last_id) in &self.id_pools {
                let matched = if group == OBJECT_GROUP {
                    pools
                        .iter()
                        .rposition(|(g, last)| *g == OBJECT_GROUP && OBJECT_IDS.contains(last))
                        .or_else(|| pools.iter().rposition(|(g, _)| *g == OBJECT_GROUP))
                } else {
                    pools.iter().rposition(|(g, _)| *g == group)
                };
                if let Some(index) = matched {
                    if last_id > pools[index].1 {
                        pools[index].1 = last_id;
                    }
                } else {
                    pools.push((group, last_id));
                }
            }
            pools
        };
        if alloc.allocated > 0 || self.last_object_id != base.last_object_id() {
            let target = alloc.last_id;
            if target > 0 {
                if let Some(entry) = id_pools
                    .iter_mut()
                    .rev()
                    .find(|(g, last)| *g == OBJECT_GROUP && OBJECT_IDS.contains(last))
                {
                    entry.1 = target;
                } else if let Some(entry) = id_pools.iter_mut().rev().find(|(g, _)| *g == OBJECT_GROUP) {
                    entry.1 = target;
                } else {
                    id_pools.push((OBJECT_GROUP, target));
                }
            }
        }

        let out = fmt::Save {
            campaign: campaign(&self.campaign, &base.campaign),
            hero: Some(hero),
            party,
            areas,
            seconds_played: self.seconds_played,
            version: fmt::meta::Version {
                build,
                save_version,
                cheat_used: self.cheat_used,
            },
            map_zoom,
            map_legend,
            add_ins,
            world_timer: self.world_timer,
            next_effect_id,
            id_pools,
            events: self.events.iter().map(event).collect(),
            story: self.story.clone().unwrap_or_else(|| base.story.clone()),
        };

        if out == base {
            return Ok(Written {
                bytes: original.to_vec(),
                ..Written::default()
            });
        }

        let duplicate_ids = collect_duplicate_ids(&out);
        let bytes = fmt::write::write_save(&out);
        Ok(Written {
            bytes,
            report: String::new(),
            duplicate_ids,
            created: alloc.allocated,
            removed: 0,
            renumbered: 0,
            unwritten: 0,
        })
    }
}

/// A save with nothing in it (`paragon_formats::save::write::blank`): the `original` of [`Save::write_original`] for a
/// game that was not loaded from a save, with every scalar the engine writes for the caller to set.
pub fn blank() -> Result<Vec<u8>> {
    Ok(fmt::write::blank())
}

impl Meta {
    /// The metadata of a save written: `original`'s (the base slot's `.das.met`) with this one's fields set, or with no
    /// original blank metadata with them set.
    pub fn write(&self, original: Option<&[u8]>) -> Result<Vec<u8>> {
        let base = match original {
            Some(bytes) if !bytes.is_empty() => {
                Some((bytes, fmt::meta::Meta::parse(bytes).map_err(|e| Error(e.to_string()))?))
            }
            _ => None,
        };
        let (default_story, default_modules, default_overrides) = match &base {
            Some((_, b)) => (b.story.clone(), b.modules.clone(), b.module_overrides.clone()),
            None => (String::new(), "single player;".to_owned(), "SP;".to_owned()),
        };
        let story = if self.story.is_empty() {
            default_story
        } else {
            self.story.clone()
        };
        let (modules, module_overrides) = if self.modules.is_empty() {
            (default_modules, default_overrides)
        } else {
            (self.modules.clone(), self.module_overrides.clone())
        };
        let out = fmt::meta::Meta {
            area: self.area.clone(),
            character: self.character.clone(),
            name: self.name.clone(),
            seconds_played: self.seconds_played,
            level: self.level,
            class: self.class,
            gender: self.gender,
            race: self.race,
            background: self.background,
            story,
            modules,
            module_overrides,
        };
        if let Some((orig, b)) = base
            && out == b
        {
            return Ok(orig.to_vec());
        }
        Ok(fmt::write::write_metadata(&out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::{SavedAoe, SavedArea, SavedCampaign, SavedCreature, SavedParty, SavedPlaceable};

    fn make_save(hero: SavedCreature, areas: Vec<SavedArea>) -> Save {
        let tags = areas.iter().map(|a| a.tag.clone()).collect();
        Save::from_parts(SavedCampaign::default(), hero, SavedParty::default(), areas, tags, 0, 0)
    }

    #[test]
    fn unlinked_objects_without_base_write_no_object() {
        let blank_bytes = blank().expect("blank");
        let save = make_save(
            SavedCreature {
                id: 100,
                template: "player".into(),
                tag: "player".into(),
                body_bag_id: None,
                ..Default::default()
            },
            vec![SavedArea {
                tag: "test_area".into(),
                id: 200,
                whole: true,
                creatures: vec![SavedCreature {
                    id: 201,
                    template: "gen_cr_enemy".into(),
                    body_bag_id: None,
                    ..Default::default()
                }],
                placeables: vec![SavedPlaceable {
                    id: 202,
                    template: "plc_chest".into(),
                    lootable_object: None,
                    ..Default::default()
                }],
                aoe_objects: vec![
                    SavedAoe {
                        id: 203,
                        creator: NO_OBJECT,
                        ..Default::default()
                    },
                    SavedAoe {
                        id: 204,
                        creator: 0,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }],
        );

        let written = save.write_original(&blank_bytes).expect("written");
        let parsed = fmt::Save::parse(&written.bytes).expect("parsed");
        assert_eq!(parsed.hero.as_ref().unwrap().body_bag_id, Some(NO_OBJECT));
        assert_eq!(parsed.areas[0].creatures[0].body_bag_id, Some(NO_OBJECT));
        assert_eq!(parsed.areas[0].placeables[0].lootable_object, Some(NO_OBJECT));
        assert_eq!(parsed.areas[0].aoe_objects[0].creator, Some(NO_OBJECT));
        assert_eq!(parsed.areas[0].aoe_objects[1].creator, Some(NO_OBJECT));
    }

    #[test]
    fn clearing_linked_object_ids_writes_no_object_over_base() {
        let blank_bytes = blank().expect("blank");
        let linked = make_save(
            SavedCreature {
                id: 100,
                template: "player".into(),
                tag: "player".into(),
                body_bag_id: Some(202),
                ..Default::default()
            },
            vec![SavedArea {
                tag: "test_area".into(),
                id: 200,
                whole: true,
                creatures: vec![SavedCreature {
                    id: 201,
                    template: "gen_cr_enemy".into(),
                    body_bag_id: Some(202),
                    ..Default::default()
                }],
                placeables: vec![SavedPlaceable {
                    id: 202,
                    template: "gen_ip_bodybag".into(),
                    body_bag: true,
                    lootable_object: Some(201),
                    ..Default::default()
                }],
                ..Default::default()
            }],
        );
        let first = linked.write_original(&blank_bytes).expect("linked written");

        let mut cleared = linked;
        cleared.hero.body_bag_id = None;
        cleared.areas[0].creatures[0].body_bag_id = None;
        cleared.areas[0].placeables[0].lootable_object = None;
        let second = cleared.write_original(&first.bytes).expect("cleared written");
        let parsed = fmt::Save::parse(&second.bytes).expect("parsed");
        assert_eq!(parsed.hero.as_ref().unwrap().body_bag_id, Some(NO_OBJECT));
        assert_eq!(parsed.areas[0].creatures[0].body_bag_id, Some(NO_OBJECT));
        assert_eq!(parsed.areas[0].placeables[0].lootable_object, Some(NO_OBJECT));
    }
}
