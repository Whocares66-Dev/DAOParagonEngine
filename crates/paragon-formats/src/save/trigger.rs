//! A trigger as a save keeps it (an area's 16012), of any of its six templates: `TRGR` a plain trigger, `TRAT` a
//! transition, `TRTP` a trap, `TRAR` a reverb region, `TRAV` a reverb region with sounds, `TRAM` a music region.
//!
//! The area's list (0x00687AC0) makes the trigger's class by SavegameAreaTriggerType (16112, through
//! `CCTrigger::Create` 0x0067A690: 0 plain, 1 transition, 2 trap, 3 reverb, 4 reverb with sounds, 5 music, any other
//! plain; an absent one reads 0 at 0x00687B9D), not by the struct's label, and loads it from its template, then the
//! save over it (0x0079A7E0 and its kin). The outline's points (16101) are each less the trigger's position, as the
//! writer (0x00799E10) makes them, and the load adds the position back. The ObjectID is written and ignored on load (a
//! trigger gets a new id at each load), nor are a trap's 16103, 16104, 16107 or a transition's 16110. A field that is none
//! keeps the template's value.

use super::area::SavedSound;
use super::effect::{SavedCommand, SavedSubaction, action_queue, commands};
use super::fields;
use super::labels as l;
use super::variables::{self, Var};
use crate::gff4::Struct;

/// A music region's states and delays as its save holds them (16113 to 16116; `CCTriggerAudioMusicVolume` +0x510 to
/// +0x51C, the delays seconds as 0x0079AAA0 reads them).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedMusic {
    pub enter_state: Option<i32>,
    pub exit_state: Option<i32>,
    pub enter_delay_s: Option<f32>,
    pub exit_delay_s: Option<f32>,
}

/// A trigger (`TRGR` and its kinds).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedTrigger {
    /// The ObjectID as written; the engine's load ignores it.
    pub id: Option<u32>,
    /// The struct's template label (`TRGR`, `TRAT`, ...), a cross-check of `trigger_type`.
    pub kind: String,
    pub template: Option<String>,
    pub tag: Option<String>,
    pub position: Option<[f32; 3]>,
    pub orientation: Option<[f32; 4]>,
    pub active: Option<bool>,
    pub event_script: Option<String>,
    /// The outline (16101): each point less `position`.
    pub geometry: Vec<[f32; 3]>,
    pub vars: Vec<Var>,
    pub commands: Vec<SavedCommand>,
    pub current_command: Option<SavedCommand>,
    pub current_subactions: Option<Vec<SavedSubaction>>,
    /// A reverb region's preset (16108).
    pub reverb: Option<String>,
    /// A sounds region's sound objects (16111).
    pub sounds: Vec<SavedSound>,
    /// A music region's states and delays; none where the struct has none of the four.
    pub music: Option<SavedMusic>,
    /// SavegameAreaTriggerType (16112), the class the engine makes it by.
    pub trigger_type: Option<i32>,
    /// SavegameAreaTriggerDCDetectCheck (16105) and SavegameAreaTriggerDCDisarmCheck (16106): a trap trigger's
    /// difficulties (`TRTP`, `CCTriggerTrap::SaveToStruct` 0x00799EE0).
    pub detect_check: Option<i32>,
    pub disarm_check: Option<i32>,
}

impl SavedTrigger {
    /// The class `CCTrigger::Create` (0x0067A690) makes for a trigger's type: 0 a plain trigger to 5 a music region as
    /// they are, any other (and an absent one, 0x00687B9D) a plain trigger.
    pub fn trigger_class(&self) -> i32 {
        const MUSIC_REGION: i32 = 5;
        self.trigger_type
            .filter(|t| (0..=MUSIC_REGION).contains(t))
            .unwrap_or(0)
    }

    pub(super) fn read(s: &Struct<'_>) -> Self {
        let (current_command, current_subactions) = action_queue(s);
        let music = SavedMusic {
            enter_state: fields::int(s, l::AREA_TRIGGER_MUSIC_VOLUME_ENTER_STATE),
            exit_state: fields::int(s, l::AREA_TRIGGER_MUSIC_VOLUME_EXIT_STATE),
            enter_delay_s: fields::float(s, l::AREA_TRIGGER_MUSIC_VOLUME_ENTER_STATE_DELAY),
            exit_delay_s: fields::float(s, l::AREA_TRIGGER_MUSIC_VOLUME_EXIT_STATE_DELAY),
        };
        Self {
            id: fields::dword(s, l::OBJECT_ID),
            kind: s.label().to_owned(),
            template: fields::text(s, l::TEMPLATE_RES_REF),
            tag: fields::text(s, l::OBJECT_TAG),
            position: fields::vec3(s, l::POSITION),
            orientation: fields::quat(s, l::ORIENTATION),
            active: fields::flag(s, l::OBJECT_ACTIVE),
            event_script: fields::text(s, l::OBJECT_EVENT_SCRIPT),
            geometry: fields::vectors(s, l::AREA_TRIGGER_GEOMETRY),
            vars: variables::read(s),
            commands: commands(s),
            current_command,
            current_subactions,
            reverb: fields::text(s, l::AREA_TRIGGER_REVERB_PRESET),
            sounds: s.structs(l::AREA_TRIGGER_SOUNDS).iter().map(SavedSound::read).collect(),
            music: (music != SavedMusic::default()).then_some(music),
            trigger_type: fields::int(s, l::AREA_TRIGGER_TYPE),
            detect_check: fields::int(s, l::AREA_TRIGGER_DC_DETECT_CHECK),
            disarm_check: fields::int(s, l::AREA_TRIGGER_DC_DISARM_CHECK),
        }
    }
}
