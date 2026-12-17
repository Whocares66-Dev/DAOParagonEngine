use super::fields::{flag, text, variables};
use super::{Creature, EventListener, NO_OBJECT_ID, NO_ROOM, Placeable, Placed, Sound, Trigger, Waypoint};
use crate::gff3;
use crate::template::resref;

/// The w of a turn the struct lacks: no turn.
const NO_TURN_W: f32 = 1.0;

/// A struct's EventScripts block: its EventListeners and its EnabledEvents' EventIds (0 for one without), empty where
/// it has none.
pub(super) fn event_scripts(s: &gff3::Struct<'_>) -> (Vec<EventListener>, Vec<i32>) {
    let Some(scripts) = s.child("EventScripts") else {
        return Default::default();
    };
    let listeners = scripts
        .map_list("EventListeners", |listener| EventListener {
            event_type: listener.i32("EventType").unwrap_or(0),
            object_ids: listener
                .map_list("OjbectList", |object| object.i32("ObjectId").unwrap_or(0))
                .collect(),
        })
        .collect();
    let enabled = scripts
        .map_list("EnabledEvents", |event| event.i32("EventId").unwrap_or(0))
        .collect();
    (listeners, enabled)
}

pub(super) fn placed(s: &gff3::Struct<'_>) -> Placed {
    let float = |label| s.f32(label).unwrap_or(0.0);
    let (event_listeners, enabled_events) = event_scripts(s);
    Placed {
        tag: text(s, "Tag"),
        template_res_ref: resref(s, "TemplateResRef").unwrap_or_default(),
        at: [float("XPosition"), float("YPosition"), float("ZPosition")],
        turn: [
            float("XOrientation"),
            float("YOrientation"),
            float("ZOrientation"),
            s.f32("WOrientation").unwrap_or(NO_TURN_W),
        ],
        active: s.i32("Active"),
        importance: s.i32("Importance").unwrap_or(0),
        variables: variables(s),
        last_hostile_actor: s.u32("LastHostileActor"),
        group_overridden: s.u8("GroupOverridden"),
        group_force_hostile: s.u8("GroupForceHsti"),
        event_listeners,
        event_script: resref(s, "EventScript").filter(|script| !script.is_empty()),
        is_destroyable: flag(s, "IsDestroyable"),
        plot: flag(s, "Plot"),
        immortal: s.u8("Immortal"),
        enabled_events,
        group_id: s.u32("GroupId"),
        ai_level: s.i32("AILevel"),
        conversation: resref(s, "Conversation"),
    }
}

pub(super) fn creature(s: &gff3::Struct<'_>) -> Creature {
    Creature {
        placed: placed(s),
        team_id: s.i32("TeamId"),
        rank: s.i32("Rank"),
        treasure_category: s.i32("TreasureCategory"),
        interact_radius: s.f32("InteractRadius"),
        is_selectable: flag(s, "IsSelectable"),
        trackable: s.i32("Trackable"),
        weapons_drawn: flag(s, "WeaponsDrawn"),
    }
}

pub(super) fn placeable(s: &gff3::Struct<'_>) -> Placeable {
    Placeable {
        placed: placed(s),
        team_id: s.i32("TeamId"),
        rank: s.i32("Rank"),
        pick_lock: s.i32("PickLock"),
        treasure_category: s.i32("TreasureCategory"),
        interact_radius: s.f32("InteractRadius"),
        trap_detection: s.i32("TrapDetection"),
        trap_disarm: s.i32("TrapDisarm"),
        useable: flag(s, "Useable"),
        rooms: [s.i32("RoomID1").unwrap_or(NO_ROOM), s.i32("RoomID2").unwrap_or(NO_ROOM)],
        initial_state: s.i32("InitialState"),
    }
}

pub(super) fn sound(s: &gff3::Struct<'_>) -> Sound {
    Sound {
        placed: placed(s),
        sound: text(s, "Sound"),
        volume: s.f32("Volume").unwrap_or(0.0),
        pitch: s.f32("Pitch").unwrap_or(0.0),
        fade_in: s.i32("FadeIn").unwrap_or(0),
        fade_out: s.i32("FadeOut").unwrap_or(0),
        max_distance_mult: s.f32("MaxDistanceMult"),
        cone_inside: s.f32("ConeInside"),
        cone_outside: s.f32("ConeOutside"),
        cone_volume: s.f32("ConeVolume"),
        priority: s.i32("Priority").unwrap_or(0),
        occludable: s.i32("Occludable").unwrap_or(0) != 0,
        // CCArea::ReadSoundList (0x0067DA40) and CCTriggerAudioVolume::ReadSoundList (0x0079A000) read a DWORD.
        object_id: s.u32("ObjectId").map_or(NO_OBJECT_ID, |id| id as i32),
    }
}

pub(super) fn trigger(s: &gff3::Struct<'_>) -> Trigger {
    let int = |label| s.i32(label).unwrap_or(0);
    Trigger {
        placed: placed(s),
        kind: s.i32("Type"),
        geometry: s
            .map_list("Geometry", |corner| {
                let float = |label| corner.f32(label).unwrap_or(0.0);
                [float("XPoint"), float("YPoint"), float("ZPoint")]
            })
            .collect(),
        reverb_preset: text(s, "ReverbPreset"),
        priority: s.i32("Priority"),
        sounds: s.map_list("SoundList", |entry| sound(&entry)).collect(),
        script: s.text("ScriptResRefID").unwrap_or_default(),
        script_delay: int("ScriptDelay"),
        enter_state: int("EnterState"),
        enter_state_delay: int("EnterStateDelay"),
        exit_state: int("ExitState"),
        exit_state_delay: int("ExitStateDelay"),
    }
}

pub(super) fn waypoint(s: &gff3::Struct<'_>) -> Waypoint {
    Waypoint {
        placed: placed(s),
        group: s.i32("Group").unwrap_or(0),
        // CCWayPoint::Load (0x007C4520) keeps the note only after its LocString reads.
        map_note: flag(s, "HasMapNote")
            .filter(|&has| has)
            .and_then(|_| s.loc_strref("MapNote"))
            .map(|text| super::MapNote {
                enabled: flag(s, "MapNoteEnabled").unwrap_or(false),
                kind: s.i32("MapNoteType").unwrap_or(0),
                text,
            }),
    }
}
