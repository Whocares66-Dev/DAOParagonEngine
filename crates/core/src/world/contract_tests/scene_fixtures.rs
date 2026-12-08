//! Visibility, fades, and the client scene.

use super::update_fixtures::shown_at_once;
use super::{area_of, bare_world, object};
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The length of a fade, 500 ms (`CCObject::UpdateFade` 0x00695A90 divides the frame's whole milliseconds by the double
/// 500 at 0x00695B8B).
pub(super) const FADE_MS: f64 = 500.0;

/// A world in explore (a hide fades there, `CCObject::SetVisible` 0x0069A950) with one placeable of the hero's area,
/// shown and whole.
pub(super) fn fading_world() -> (World, u32) {
    let mut w = bare_world();
    w.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Explore);
    let here = area_of(&w, w.hero());
    let p = object(&mut w, here, ObjectType::Placeable, "p", Vec3::ZERO);
    (w, p)
}

/// A world in explore with `n` placeables of the hero's area, each shown and on the client master's list, in order.
pub(super) fn shown_placeables(n: usize) -> (World, Vec<u32>) {
    let (mut w, first) = fading_world();
    let here = area_of(&w, w.hero());
    let mut ids = vec![first];
    for i in 1..n {
        ids.push(object(
            &mut w,
            here,
            ObjectType::Placeable,
            &format!("p{i}"),
            Vec3::ZERO,
        ));
    }
    ids.truncate(n);
    for &p in &ids {
        shown_at_once(&mut w, p, true);
        show(&mut w, p, true);
    }
    (w, ids)
}

/// The engine's `SetVisible(o, shown)` (`CCObject::SetVisible` 0x0069A950, a creature's own first), in a frame of no
/// millisecond.
pub(super) fn show(w: &mut World, o: u32, shown: bool) {
    crate::world::objects::scene::set_visible(&mut crate::scripting::delivery::functions(w).game, o, shown, 0.0, 0.0);
}

/// The band pass's `SetVisible(o, shown)` made in a frame of `seconds` (`LodManager::PutInBand` 0x006184E0).
pub(super) fn show_in_frame(w: &mut World, o: u32, shown: bool, seconds: f32) {
    crate::world::objects::scene::set_visible(
        &mut crate::scripting::delivery::functions(w).game,
        o,
        shown,
        seconds,
        seconds,
    );
}

/// The engine's `SetVisibilityTarget(o, shown)` (`CCObject::SetVisibilityTarget` 0x00695C00).
pub(super) fn fade_toward(w: &mut World, o: u32, shown: bool) {
    crate::world::objects::scene::set_visibility_target(w, o, shown);
}

/// A seconds' delta the render timer reads as `ms` whole milliseconds (`EC::ITimer::GetDeltaMilliseconds` 0x004CB240):
/// half a millisecond over, so a float's rounding cannot take it below.
pub(super) fn frame_of(ms: u32) -> f32 {
    ((f64::from(ms) + 0.5) / 1000.0) as f32
}

/// One client update of the fades in a frame of `ms` whole milliseconds, each a millisecond of game time too.
pub(super) fn fade_frame(w: &mut World, ms: u32) {
    fade_frame_of(w, frame_of(ms), frame_of(ms));
}

/// One client update of the fades in a frame of `seconds` of render time and `game_seconds` of game time
/// (`ClientAIMaster::Update` 0x0064A2D0 runs each listed object's `UpdateFade` 0x00695A90).
pub(super) fn fade_frame_of(w: &mut World, seconds: f32, game_seconds: f32) {
    crate::world::objects::scene::tick_scene(w, seconds, game_seconds);
}

/// `c`'s corpse fade as the decay last left it (`CCCreature::UpdateCorpseDecay` 0x006BC670), or none.
pub(super) fn corpse_faded_to(w: &mut World, c: u32, fade: Option<f32>) {
    w.creature_data_mut(c).decay.fade = fade;
}

/// The graphics detail level set in the options (`SetGraphicsDetailLevel` 0x00458EB0).
pub(super) fn graphics_detail(w: &mut World, level: i32) {
    w.interface_mut().creature_show_distance = crate::world::objects::scene::creature_show_distance(level);
}

/// `c` fighting `target` (its combat data's attack target), or no one.
pub(super) fn fighting(w: &mut World, c: u32, target: Option<u32>) {
    w.creature_data_mut(c).combat.set_attack_target(target);
}

/// The band pass's taking of the request `SetActive` made, as its frame does.
pub(super) fn band_pass_taken(w: &mut World) {
    w.forget_band_pass();
}

/// `o` held by the conversation running in the dialogue mode (`Conversation::HasParticipant`), or by a cutscene.
pub(super) fn held_by_scene(w: &mut World, o: u32, mode: crate::gui::GameMode) {
    w.game_mode_controller_mut().set_mode_for_test(mode);
    w.insert_scene_bound(o);
}

/// `o`'s alpha effects' scale (`SEffectsHolder::SetFadeScale` 0x00699F60, +0x94), as an alpha effect's apply leaves it.
pub(super) fn alpha_effects_scale(w: &mut World, o: u32, scale: f32) {
    w.model_state_mut(o).expect("the object").fade_scale = scale;
}

/// The controlled creature (`CClientExoApp::GetControlledCreature` 0x005D5CC0).
pub(super) fn controlled_creature(w: &World) -> u32 {
    crate::game::party::selection::controlled(w.party_state())
}

/// `o`'s alpha as the camera reads it (`CCObject::GetAppliedFade` 0x00695140, `CameraRig::GetObjectFade` 0x006C2550).
pub(super) fn alpha(w: &World, o: u32) -> f32 {
    crate::world::objects::scene::scene_alpha(w, o)
}

/// The alpha `o`'s fade goes toward (`CCObject::GetFadeTargetAlpha` 0x00695A60).
pub(super) fn fade_target(w: &World, o: u32) -> f32 {
    crate::world::objects::scene::get_fade_target_alpha(w, o)
}

/// Whether `o`'s model is in the host's scene.
pub(super) fn in_scene(w: &World, o: u32) -> bool {
    crate::world::objects::scene::in_scene(w, o)
}

/// Whether `o` is on the client master's shown list.
pub(super) fn client_listed(w: &World, o: u32) -> bool {
    crate::world::objects::scene::client_listed(w, o)
}

/// The client master's shown list, in its order, of `among` alone.
pub(super) fn shown_list(w: &World, among: &[u32]) -> Vec<u32> {
    w.visible_order()
        .iter()
        .copied()
        .filter(|o| among.contains(o))
        .collect()
}

/// Whether `o` is asked shown (its visible byte, `CCObject` +0x1AC).
pub(super) fn shown(w: &World, o: u32) -> bool {
    w.model_state(o).expect("the object").scene.shown()
}

/// Whether the host draws `o`'s model.
pub(super) fn drawn(w: &World, o: u32) -> bool {
    crate::world::objects::scene::drawn(w, o)
}

/// The game seconds `o` has spent out of the scene.
pub(super) fn time_away(w: &World, o: u32) -> f64 {
    crate::world::objects::scene::away(w, o)
}

/// `c`'s corpse fade, none for a creature drawn whole.
pub(super) fn corpse_fade(w: &World, c: u32) -> Option<f32> {
    crate::game::combat::decay::corpse_fade(w, c)
}

/// The scene-controlled list, the placeables of `loaded` having their models loaded (`CCObject::SetSceneControlled`
/// 0x00698E50).
pub(super) fn scene_controlled(w: &World, loaded: &[u32]) -> Vec<u32> {
    crate::world::objects::scene::scene_controlled_list(w, |id| loaded.contains(&id))
}

/// Whether the band pass placing `o` at `distance` from the camera shows it (`LodManager::PutInBand` 0x006184E0).
pub(super) fn shown_at(w: &World, o: u32, distance: f32) -> bool {
    crate::world::objects::scene::shown_at(w, o, distance)
}

/// Whether a band pass has been asked for and not yet taken.
pub(super) fn band_pass_asked(w: &World) -> bool {
    w.band_pass_asked()
}

/// The band the host is handed for `o`, none where none was.
pub(super) fn band(w: &World, o: u32) -> Option<i32> {
    crate::rendering::lod_band::band(w, o)
}

/// A local of `o` set by the engine: the ambient pattern a conversation's end restores (`restore_ambient`).
pub(super) fn ambient_restored(w: &mut World, o: u32) {
    assert!(crate::conversation::scene_objects::restore_ambient(w, o, 4));
}
