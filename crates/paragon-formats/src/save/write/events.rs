use super::builder::{Builder, Node};
use super::effects::write_data_arrays;
use super::templates::{TMPL_EBAS, TMPL_ESCR};

use crate::save::events::{SavedEvent, SavedScriptEvent};
use crate::save::labels as l;

pub(super) fn write_events(b: &mut Builder, aims: Node, events: &[SavedEvent]) {
    b.write_generic_list(
        aims,
        l::EVENT_QUEUE,
        events,
        |ev| if ev.script.is_some() { TMPL_ESCR } else { TMPL_EBAS },
        write_event,
    );
}

fn write_event(b: &mut Builder, node: Node, ev: &SavedEvent) {
    b.put_i32(node, l::EVENT_DAY, ev.day);
    b.put_i32(node, l::EVENT_TIME, ev.time);
    b.put_u32(node, l::EVENT_CALLER_ID, ev.caller);
    b.put_u32(node, l::EVENT_TARGET_ID, ev.target);
    b.put_i32(node, l::EVENT_ID, ev.id);
    if let Some(se) = &ev.script
        && let Some(sc) = b.inline_child(node, l::EVENT_SCRIPT)
    {
        write_script_event(b, sc, se);
    }
}

fn write_script_event(b: &mut Builder, n: Node, se: &SavedScriptEvent) {
    b.put_i32(n, l::SCRIPT_EVENT_TYPE, se.kind);
    b.put_u32(n, l::SCRIPT_EVENT_CREATOR, se.creator);
    b.put_u32(n, l::SCRIPT_EVENT_TARGET, se.target);
    if let Some(d) = b.inline_child(n, l::SCRIPT_EVENT_DATA) {
        write_data_arrays(b, d, &se.data.arrays);
    }
    b.put_str(n, l::SCRIPT_EVENT_SCRIPT_NAME, &se.script);
    b.put_str_list(n, l::SCRIPT_EVENT_RESOURCE_LIST, &se.data.resources);
}
