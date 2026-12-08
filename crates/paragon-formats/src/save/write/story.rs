use super::builder::{Builder, Node};

use crate::save::labels as l;
use crate::save::story::{StoryEvent, StoryItem, StoryLevelUp, StorySoFar};

pub(super) fn write_story(b: &mut Builder, ssf: Node, story: &StorySoFar) {
    let ev_nodes = b.alloc_struct_list(ssf, l::SSF_EVENT_LIST, story.events.len());
    for (node, ev) in ev_nodes.zip(&story.events) {
        write_story_event(b, node, ev);
    }
    let lu_nodes = b.alloc_struct_list(ssf, l::SSF_LEVEL_UP_LIST, story.level_ups.len());
    for (node, lu) in lu_nodes.zip(&story.level_ups) {
        write_story_level_up(b, node, lu);
    }
}

fn write_story_event(b: &mut Builder, n: Node, ev: &StoryEvent) {
    b.put_u32(n, l::SSF_EVENT_ID, ev.id);
    b.put_u32(n, l::SSF_GAME_TIME, ev.play_time);
    b.put_u64(n, l::SSF_UTC, ev.logged_at);
    b.put_str(n, l::SSF_SCREENSHOT, &ev.screenshot);
}

fn write_story_level_up(b: &mut Builder, n: Node, lu: &StoryLevelUp) {
    b.put_u32(n, l::SSF_EVENT_ID, lu.id);
    b.put_u32(n, l::SSF_GAME_TIME, lu.play_time);
    b.put_u64(n, l::SSF_UTC, lu.logged_at);
    b.put_str(n, l::SSF_AREA, &lu.area);
    b.put_i32(n, l::SSF_LEVEL, lu.level);
    b.put_i32(n, l::SSF_MONEY, lu.money);
    b.put_i32(n, l::SSF_CURRENT_HEALTH, lu.current_health);
    b.put_i32(n, l::SSF_TOTAL_HEALTH, lu.total_health);
    b.put_i32(n, l::SSF_CURRENT_STAMINA, lu.current_stamina);
    b.put_i32(n, l::SSF_TOTAL_STAMINA, lu.total_stamina);
    b.put_i32(n, l::SSF_CURRENT_XP, lu.current_xp);
    b.put_u32_list(n, l::SSF_SPELL_LIST, &lu.spells);
    b.put_u32_list(n, l::SSF_TALENT_LIST, &lu.talents);
    b.put_u32_list(n, l::SSF_SKILL_LIST, &lu.skills);
    let attr_nodes = b.alloc_struct_list(n, l::SSF_ATTRIBUTE_LIST, lu.attributes.len());
    for (node, &(base, modifier)) in attr_nodes.zip(&lu.attributes) {
        b.put_i32(node, l::SSF_ATTRIBUTE_BASE, base);
        b.put_i32(node, l::SSF_ATTRIBUTE_MODIFIER, modifier);
    }
    let eq_nodes = b.alloc_struct_list(n, l::SSF_EQUIPMENT_LIST, lu.equipment.len());
    for (node, item) in eq_nodes.zip(&lu.equipment) {
        write_story_item(b, node, item);
    }
}

fn write_story_item(b: &mut Builder, n: Node, item: &StoryItem) {
    b.put_u32(n, l::SSF_EQUIPMENT_SLOT_ID, item.slot);
    b.put_str(n, l::SSF_EQUIPMENT_RESREF, &item.resref);
    b.put_i32(n, l::SSF_EQUIPMENT_STACK_SIZE, item.stack);
    let prop_nodes = b.alloc_struct_list(n, l::SSF_ITEM_DATA, item.properties.len());
    for (node, &(prop, power)) in prop_nodes.zip(&item.properties) {
        b.put_u32(node, l::SSF_ITEM_PROPERTY, prop);
        b.put_u32(node, l::SSF_ITEM_POWER, power);
    }
}
