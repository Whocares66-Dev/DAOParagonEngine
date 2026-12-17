use super::AreaVars;
use paragon_formats::{area as file, gff3};

/// Something an area places (core's area::Placed): its template (empty for a waypoint), tag,
/// place and turn (x, y, z, w) in the level, whether it is active, and the ints of its own
/// VarTable, which the area sets over its template's.
#[derive(Clone, Debug)]
pub struct AreaObject {
    pub template: String,
    pub tag: String,
    pub at: [f32; 3],
    pub turn: [f32; 4],
    pub active: bool,
    /// Its Importance (0, or 1 for a creature only the harder difficulties add: CCArea::ReadCreatureList 0x00683820); 0
    /// where the instance has none.
    pub importance: i32,
    pub vars: Vec<(String, i64)>,
    /// The floats of its own VarTable (type 2).
    pub floats: Vec<(String, f32)>,
    /// The texts of its own VarTable: (name, type, text), type 3 a string and 12 a resource (a talk
    /// trigger's TRIG_TALK_SPEAKER, an ambient trigger's AMBIENT_TARGET_FILTER).
    pub texts: Vec<(String, u8, String)>,
    /// A placeable's InitialState; 0 for the other kinds and for an instance without the field (no .utp has one, DAOLib
    /// dev/PLACEABLES.md; inferred: the constructor's value of +0x658 is unread, taken as 0).
    pub state: i32,
    /// A placeable's RoomIDs (the rooms it stands between), -1 for none; (-1, -1) for the other kinds.
    pub rooms: (i32, i32),
    /// A creature's WeaponsDrawn as the area places it (core's area::Creature::weaponsDrawn); false for the other kinds
    /// and for an instance without the field (no template has it).
    pub weapons_drawn: bool,
    /// A waypoint's map note (HasMapNote, MapNoteEnabled, MapNoteType, the note's string reference); none for the other
    /// kinds and for a waypoint with no note.
    pub map_note: Option<MapNote>,
    /// A creature's or placeable's own fields which the engine takes over its template's (#275); all none for the other
    /// kinds.
    pub fields: InstanceFields,
    /// What `CCObject::ReadFields` (0x0069AAD0) reads of the instance besides: its reaction override, last hostile
    /// actor and event listeners.
    pub reactions: ObjectReactions,
}

/// A creature's or placeable's own fields as the area places it, each of which the engine's field reader takes over the
/// template's where the instance has it (CCPlaceable::ReadFields 0x00750370 and CCCreature::ReadFields 0x006C06F0 over
/// the .are instance after the template's load, every field read with the current value as its default, 0x00A37050 and
/// 0x00A370C0); none where it has none (core's area::Creature and area::Placeable, DAOLib cc9b742).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InstanceFields {
    /// TreasureCategory (a placeable's +0x6C0, a creature's +0xBD0).
    pub treasure_category: Option<i32>,
    /// InteractRadius (CCObject::ReadFields 0x0069AAD0, +0x3CC).
    pub interact_radius: Option<f32>,
    /// A placeable's PickLock (+0x5E0), its lock's difficulty.
    pub pick_lock: Option<i32>,
    /// A placeable's TrapDetection (+0x644) and TrapDisarm (+0x648), its trap's difficulties.
    pub trap_detection: Option<i32>,
    pub trap_disarm: Option<i32>,
    /// A creature's IsSelectable: its interactive flag (SetObjectInteractive, +0x42C).
    pub is_selectable: Option<bool>,
    /// A creature's Trackable (+0xB94).
    pub trackable: Option<i32>,
    /// TeamId (CCObject::ReadFields 0x0069AAD0, +0x3C0/+0x3C4) and Rank (a placeable's +0x6BC): the plots find a team
    /// by GetTeam (the Fade's spirit wolves are team 4 in the .are, -1 in their template).
    pub team: Option<i32>,
    pub rank: Option<i32>,
    /// A placeable's Useable: its interactive flag (SetObjectInteractive, +0x42C; the Fade's weapon racks, fire and
    /// portal are 0 in the .are).
    pub useable: Option<bool>,
}

/// The fields `CCObject::ReadFields` (0x0069AAD0) reads of an instance with the object's own value as the default, none
/// where the instance lacks one (core's area::Placed, DAOLib 2e5037f).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectReactions {
    /// LastHostileActor (+0x3B4).
    pub last_hostile_actor: Option<u32>,
    /// GroupOverridden (+0x3B8).
    pub group_overridden: Option<i32>,
    /// GroupForceHsti (+0x3BC).
    pub group_force_hostile: Option<i32>,
    /// EventListeners (+0x298): each record's event type and the ids listening to it, in the file's order.
    pub listeners: Vec<(i32, Vec<u32>)>,
    /// EventScript, where written and not empty (DAOLib 2b52bba).
    pub event_script: Option<String>,
    /// IsDestroyable (+0x2BC).
    pub is_destroyable: Option<bool>,
    /// Plot.
    pub plot: Option<bool>,
    /// Immortal.
    pub immortal: Option<u8>,
    /// The EventScripts' EnabledEvents' EventIds, in the file's order: added to the object's set (+0x28C).
    pub enabled_events: Vec<i32>,
    /// GroupId.
    pub group_id: Option<u32>,
    /// AILevel: one written is also locked against later changes.
    pub ai_level: Option<i32>,
    /// Conversation.
    pub conversation: Option<String>,
}

impl ObjectReactions {
    fn of(placed: file::Placed) -> Self {
        Self {
            last_hostile_actor: placed.last_hostile_actor,
            group_overridden: placed.group_overridden.map(i32::from),
            group_force_hostile: placed.group_force_hostile.map(i32::from),
            event_script: placed.event_script,
            is_destroyable: placed.is_destroyable,
            plot: placed.plot,
            immortal: placed.immortal,
            group_id: placed.group_id,
            ai_level: placed.ai_level,
            conversation: placed.conversation,
            ..Self::of_events(placed.event_listeners, placed.enabled_events)
        }
    }

    /// An EventScripts block's listeners and switched-off events alone: an area's (`CCArea::ReadFromSave` 0x006882C0
    /// reads nothing else of the block's object fields).
    pub(super) fn of_events(listeners: Vec<file::EventListener>, enabled_events: Vec<i32>) -> Self {
        Self {
            listeners: listeners
                .into_iter()
                .map(|l| (l.event_type, l.object_ids.into_iter().map(|id| id as u32).collect()))
                .collect(),
            enabled_events,
            ..Self::default()
        }
    }
}

impl InstanceFields {
    pub(super) fn of_creature(c: &file::Creature) -> Self {
        Self {
            treasure_category: c.treasure_category,
            interact_radius: c.interact_radius,
            is_selectable: c.is_selectable,
            trackable: c.trackable,
            team: c.team_id,
            rank: c.rank,
            ..Self::default()
        }
    }

    pub(super) fn of_placeable(p: &file::Placeable) -> Self {
        Self {
            treasure_category: p.treasure_category,
            interact_radius: p.interact_radius,
            pick_lock: p.pick_lock,
            trap_detection: p.trap_detection,
            trap_disarm: p.trap_disarm,
            team: p.team_id,
            rank: p.rank,
            useable: p.useable,
            ..Self::default()
        }
    }
}

/// A waypoint's map note, as its area places it (core's area::Waypoint).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct MapNote {
    pub enabled: bool,
    /// A row of waypointtypes (table 106): its Icon is the pin's picture.
    pub kind: i32,
    /// The note's text, a string reference (u32::MAX for none).
    pub text: u32,
}

/// An object of an area: its placed part, its VarTable (read off its struct) and its kind's own fields.
pub(super) fn object(mut placed: file::Placed, vars: Option<gff3::Struct<'_>>) -> AreaObject {
    let (AreaVars { ints, floats, texts }, _) = vars.as_ref().map_or_default(AreaVars::read);
    AreaObject {
        template: std::mem::take(&mut placed.template_res_ref),
        tag: std::mem::take(&mut placed.tag),
        at: placed.at,
        turn: placed.turn,
        // CCObject::CCObject sets +0x2C5 = 1 (0x00699BA4); ReadFields writes it only where Active is found (0x0069AD39).
        active: placed.active.unwrap_or(1) != 0,
        importance: placed.importance,
        vars: ints,
        floats,
        texts,
        state: 0,
        rooms: (-1, -1),
        weapons_drawn: false,
        map_note: None,
        fields: InstanceFields::default(),
        reactions: ObjectReactions::of(placed),
    }
}
