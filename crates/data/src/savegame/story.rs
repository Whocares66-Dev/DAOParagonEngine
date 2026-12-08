//! Story-so-far records in core and on disk.

use paragon_core::save::story_so_far::{StoryEvent, StoryItem, StoryLevelUp, StorySoFar};
use paragon_formats::save as read;

/// A save's bytes with the story so far written over them (paragon-formats' `story::write`): a list that reads as given
/// is left byte for byte, one that does not is written anew at the end of the data.
pub fn write_story_so_far(bytes: &[u8], story: &StorySoFar) -> Result<Vec<u8>, String> {
    read::story::write(bytes, &story_for_file(story)).map_err(|e| e.to_string())
}

/// The file's story so far as core holds it, field for field.
pub(super) fn story_of(s: read::story::StorySoFar) -> StorySoFar {
    StorySoFar {
        events: s
            .events
            .into_iter()
            .map(|e| StoryEvent {
                id: e.id,
                play_time: e.play_time,
                logged_at: e.logged_at,
                screenshot: e.screenshot,
            })
            .collect(),
        level_ups: s
            .level_ups
            .into_iter()
            .map(|u| StoryLevelUp {
                id: u.id,
                play_time: u.play_time,
                logged_at: u.logged_at,
                area: u.area,
                level: u.level,
                money: u.money,
                current_health: u.current_health,
                total_health: u.total_health,
                current_stamina: u.current_stamina,
                total_stamina: u.total_stamina,
                current_xp: u.current_xp,
                spells: u.spells,
                talents: u.talents,
                skills: u.skills,
                attributes: u.attributes,
                equipment: u
                    .equipment
                    .into_iter()
                    .map(|i| StoryItem {
                        slot: i.slot,
                        resref: i.resref,
                        stack: i.stack,
                        properties: i.properties,
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// Core's story so far as the file's records, field for field ([`story_of`]'s inverse).
fn story_for_file(s: &StorySoFar) -> read::story::StorySoFar {
    read::story::StorySoFar {
        events: s
            .events
            .iter()
            .map(|e| read::story::StoryEvent {
                id: e.id,
                play_time: e.play_time,
                logged_at: e.logged_at,
                screenshot: e.screenshot.clone(),
            })
            .collect(),
        level_ups: s
            .level_ups
            .iter()
            .map(|u| read::story::StoryLevelUp {
                id: u.id,
                play_time: u.play_time,
                logged_at: u.logged_at,
                area: u.area.clone(),
                level: u.level,
                money: u.money,
                current_health: u.current_health,
                total_health: u.total_health,
                current_stamina: u.current_stamina,
                total_stamina: u.total_stamina,
                current_xp: u.current_xp,
                spells: u.spells.clone(),
                talents: u.talents.clone(),
                skills: u.skills.clone(),
                attributes: u.attributes.clone(),
                equipment: u
                    .equipment
                    .iter()
                    .map(|i| read::story::StoryItem {
                        slot: i.slot,
                        resref: i.resref.clone(),
                        stack: i.stack,
                        properties: i.properties.clone(),
                    })
                    .collect(),
            })
            .collect(),
    }
}
