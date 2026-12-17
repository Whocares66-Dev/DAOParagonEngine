//! Selecting a holder's pictures and restoring visuals after loading.

use super::super::death::has_top_death_effect;
use super::super::life::EngineType;
use super::super::{DURATION_INSTANT, EffectData, EffectList};
use super::Visual;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The effect of a holder's list (`effects`) whose visual lays its material over the holder, none where none does: step 5 of the
/// module's head (`EffectsManager::SelectTopEffectVisual` 0x0079F7A0; the laying itself,
/// `VfxManager::ApplyRemoteMaterial` 0x0079ECA0, is the host's).
///
/// Of the holder's valid effects that name a visual (`EffectMatcher::VfxIs` row 0 excluded, 0x0079F7E8; `InvalidWordIs`
/// 0 required, 0x0079F80B), the one whose row's Priority (`CCVisualEffect::GetRowPriority` 0x007E9CA0, 0x0079F8A8) is
/// highest and above the bar, the first of equals in list order (`JLE` at 0x0079F8BD). `applying` says `effect`'s
/// visual has just been made: the bar is then its own Priority (0x0079F86C), so it and its equals cannot win.
/// Otherwise its visual is going: the bar is 0 and `effect` is passed over by its id (0x0079F82F). A top whose visual
/// is not made is answered as none: the manager finds no visual of its handle (0x0079ECB4) and nothing is laid.
pub fn covering_visual(
    data: &dyn crate::world::game::Data,
    effects: &EffectList,
    effect: Option<&EffectData>,
    applying: bool,
) -> Option<i32> {
    let effects = &effects.list;
    let exclude = effect.filter(|_| !applying).map(|e| e.id);
    let priority = |row: i32| crate::rendering::emitter::get_row_priority(data, row as u32);
    let mut best = effect
        .filter(|_| applying)
        .map_or(0, |e| priority(e.visual_row_named()));
    let mut top = None;
    for e in effects.iter().filter(|e| !e.invalid && Some(e.id) != exclude) {
        let row = e.visual_row_named();
        if row == 0 {
            continue;
        }
        let p = priority(row);
        if p > best {
            best = p;
            top = Some(e);
        }
    }
    top.filter(|e| e.visual.is_made()).map(|e| e.id)
}

impl EffectList {
    /// Pictures to restore on placement, activation or wielding, in holder order. Instant visuals play only on
    /// apply. [`EffectData::shown_row`] excludes invalid effects and visuals that have stopped or have yet to start.
    pub fn held_pictures(&self) -> impl Iterator<Item = (i32, i32)> {
        self.list
            .iter()
            .filter(|e| e.duration_type != DURATION_INSTANT)
            .filter_map(|e| e.shown_row().map(|row| (e.id, row)))
    }
}

/// Collect [`EffectList::held_pictures`] for an object, with the rows as table keys.
pub fn held_pictures(world: &World, object: u32) -> Vec<(i32, i64)> {
    world
        .effects(object)
        .into_iter()
        .flat_map(EffectList::held_pictures)
        .map(|(id, row)| (id, i64::from(row)))
        .collect()
}

/// Whether an object's effect makes its picture on the object (`CCObject::SEffectsHolder_CreateVisual` 0x00697830):
/// the object must be in an area (its slot 0xA0, tested at 0x0069786C) and have its graphics placed
/// (`HasAnimationModel` 0x00694FC0, or its slot +0x14; tested at 0x00697879).
///
/// The area is the object's own (`CCObject::GetArea` 0x00695CD0) for every kind but an item, whose `CCItem::GetArea`
/// (0x00753030) asks the object holding it, and answers none for an item nobody holds (0x0075303B) or whose holder is
/// no game object (the party's pool, 0x0075304E). So a wielded weapon's effect is drawn where its wielder is in an
/// area, whatever area the item itself was made in.
///
/// Not ported: the area's +0x234 refusal (0x0069786E), which holds only while a save is read (0x0068B36D), when the
/// host asks for no pictures; and the answer (the visual's handle), which no caller here reads.
pub fn draws_its_visuals(world: &World, object: u32, graphics_placed: bool) -> bool {
    let Some(o) = world.get(object) else { return false };
    let area = match (o.kind, world.item(object)) {
        (ObjectType::Item, Some(item)) => world.object(item.owner).and_then(|_| world.area(item.owner)),
        (ObjectType::Item, None) => None,
        _ => world.area(object),
    };
    area.is_some() && graphics_placed
}

/// The visuals of the effects a load has just filled an object's list with. A load only fills the list
/// (`EffectList::ReadFromSave` 0x00A64B10); in the exe the loaded object's placement then applies every effect again
/// (`SEffectsHolder::ApplyAllEffects` 0x007A17D0), and that apply makes each visual. Of that apply this is the
/// visual's share, by what a save keeps of a visual: each valid, lasting effect that names a row in its engine
/// arguments, where its maker left it when the effect was applied, shows that row again; but not an innate visual
/// effect of a dead holder (`ApplyVisualEffect` 0x007A00A0 makes none, 0x007A00D6). The effect itself is left as the
/// save has it. The host draws the visuals when the object's graphics are placed ([`held_pictures`]).
///
/// Left to others: a marker's visual, which its holder's first update makes; an instant effect's, which was played
/// before the save; the visual of an effect that was never applied (one stored on an item that is not worn), which
/// its apply makes. A loaded effect is not started (the started byte is not saved), so its holder's first update
/// after the load fits its duration to its visual again, as the exe's does ([`super::start`]).
pub fn make_loaded(effects: &mut EffectList) {
    let dead = has_top_death_effect(effects, false);
    for e in effects.valid_mut().filter(|e| e.duration_type != DURATION_INSTANT) {
        let is_marker = EngineType::of(e.kind) == Some(EngineType::Marker);
        if e.visual_row_named() > 0 && !is_marker && !(e.is_innate_visual() && dead) {
            e.visual = Visual::Made;
        }
    }
}
