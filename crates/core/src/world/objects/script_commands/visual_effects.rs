use super::VFX_INSTANT_LAST_MODEL_LEVEL;
use crate::game::Game;
use crate::game::effects::record;
use crate::scripting::strings;
use crate::world::World;
use crate::world::creature::effect_queries;
use crate::world::game::Data;
use crate::world::objects::placeables;
use crate::world::state::object::ObjectType;

/// `CCObject::OnAnimEventVFXInstant` (0x00696DE0), the animation event 38 "VFXInstant" of a clip: the event's string is
/// the visual effect's row (`ForScript_StringToInt`, 0x004C0950, `wcstol` with base 0); a row of 0, or a model whose
/// level of detail is above 2 (`Lod::IsModelLevelAtMost2` 0x007C4990: the object's slot 0x64 on its +0x70 interface,
/// `GetModelLodLevel` 0x00695DE0, [`World::get_model_lod_level`], at most [`VFX_INSTANT_LAST_MODEL_LEVEL`]; no model's
/// -1 passes), does nothing. Else an instant type-4 effect (duration type 1, int 0 the row, duration 0) with the object
/// as its creator is added to the object's effects holder (`SEffectsHolder::AddEffect` 0x007A1A20, the holder's
/// 0x007A1920): an instant visual is never kept, so it goes to the host to play once (`visuals::Order::PlayOnce`). The
/// host calls this where its clip raises the event.
pub fn anim_event_vfx_instant(game: &mut Game<'_>, object: u32, text: &str) {
    let row = strings::wcstol(text);
    if row == 0 || game.world.get_model_lod_level(object) > VFX_INSTANT_LAST_MODEL_LEVEL {
        return;
    }
    // 0x00696E9D `SetCreatorFromObjectId` (0x0079F410): an area of effect stands for its own creator.
    let creator = crate::game::effects::creator_of(game.world, object);
    let mut e = record::new_effect(
        game.world,
        game.tables,
        crate::game::effects::TYPE_VISUAL_EFFECT,
        creator,
    );
    e.duration_type = crate::game::effects::DURATION_INSTANT;
    e.script.set_ints(vec![row]);
    crate::game::effects::life::apply_effect_on_object(game, object, e);
}

impl World {
    /// `GameModes::ClearType2EffectVisualsInArea` (0x007F2FF0), run by dialogue mode's enter (0x0068FE40) and the
    /// cutscene's (0x00692980): each object of the module's current area (`CurrentArea` 0x005FE470, the caller's:
    /// [`crate::game::party::selection::current_area`]) that its slot 0x94 (`ShouldShowInteractiveEffect`, `CALL EAX`
    /// at 0x007F309D) answers for has the visuals of its valid type 2 effects stopped (`StopEffectVisualsMatching`
    /// 0x007A07F0 with `TypeIs` 2, CALL at 0x007F30E3: [`crate::game::effects::shimmer::hide`]). An object the slot
    /// answers false for keeps its visuals (`JZ` at 0x007F30A1). The slot by class:
    /// - a creature's (`CCCreature::ShouldShowInteractiveEffect` 0x006BA840,
    ///   [`crate::world::creature::effect_queries::creature_should_show_interactive_effect`]) is answered from the
    ///   world, so its visuals are stopped here: a lootable corpse's, a live creature's never;
    /// - a placeable's (`CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940,
    ///   [`crate::world::objects::placeables::placeable_should_show_interactive_effect`]) asks its state's primary
    ///   action of the placeable state table, `data` (the frame host's), so its visuals are stopped here too, in the
    ///   same walk;
    /// - any other class's is `CCObject`'s `ReturnFalse` (0x005C5E80): nothing of it is stopped.
    ///
    /// The exe's list is the area's +0x690, here the objects whose area is this one (the same set unless an object's
    /// area field and that list differ, which nothing makes).
    pub(crate) fn clear_type2_effect_visuals_in_area(&mut self, area: u32, data: Option<&dyn Data>) {
        let objects: Vec<(u32, ObjectType)> = self
            .objects()
            .filter(|o| self.place(o.id).is_some_and(|at| at.area == area))
            .map(|o| (o.id, o.kind))
            .collect();
        for (id, kind) in objects {
            match kind {
                ObjectType::Creature if effect_queries::creature_should_show_interactive_effect(self, id) => {
                    crate::game::effects::shimmer::hide(self, id);
                }
                ObjectType::Placeable if placeables::placeable_should_show_interactive_effect(self, data, id) => {
                    crate::game::effects::shimmer::hide(self, id);
                }
                _ => {}
            }
        }
    }
}
