use crate::conversation::cutscene::Acted;
use paragon_formats::cutscene::Actor;

/// `EC::Cutscene::Actor::SetVisible` (0x007D4220) for what of it reaches the creature's effects: an actor whose model
/// is a crust parent (another actor's crust parent id, +0x508, is its id; the first branch, 0x007D4262 on) only has the
/// model's own show or hide flag changed (slot 0xA4 asked at 0x007D42DC, then 0x9C or 0xA0 and 0x130, and the call
/// ends): no scene membership, no effects. One with no model (holder slot 0x60 null) is only added to or taken from the
/// scene's list (`ISceneInstance::AddObject` 0x0053A260, which appends it to the scene's list, CALL at 0x007D43EF;
/// `RemoveObject`, CALL at 0x007D4401) with no effects run (0x007D43A1): `acted.entity`, the model, is that test here.
/// The flag is `CutHidden` and the figure's visibility (`update`), so here it does nothing. Any other, with its model
/// put into the scene or taken out of it (the model's membership of the scene's list not as asked,
/// `Acted::out_of_scene`) and a creature mapped (not a placeable) with a model in the area, has the creature's
/// effects run (`visible`, CALL at 0x007D43BA) or taken off (CALL at 0x007D43D6) through `CCCreature::SetEffectsActive`
/// (0x006A0F10, [`paragon_core::game::effects::suspend::set_effects_active`]), inside the call over `game`, whose
/// tables an apply reads. The model's own show and hide is `CutHidden` and the figure's visibility (`update`).
pub(in super::super) fn set_visible(
    game: &mut paragon_core::game::Game<'_>,
    actors: &[Actor],
    i: usize,
    acted: &mut Acted,
    visible: bool,
) {
    let id = actors[i].id;
    let is_crust_parent = actors.iter().any(|a| a.crust_target == Some(id));
    let (Some(object), Some(_model)) = (acted.object, acted.entity) else {
        return;
    };
    if is_crust_parent || acted.out_of_scene != visible {
        return;
    }
    acted.out_of_scene = !visible;
    // Only the mapped creature's (`GetMappedCreature` 0x007CDD10, its id kept for a creature alone): a placeable's
    // actor has its model added to or taken from the scene and no effects run (daodecomp Cutscene.cpp:4185-4220).
    if game
        .world
        .get(object)
        .is_some_and(|o| o.kind == paragon_core::world::state::object::ObjectType::Creature)
    {
        paragon_core::game::effects::suspend::set_effects_active(game, object, visible);
    }
}
