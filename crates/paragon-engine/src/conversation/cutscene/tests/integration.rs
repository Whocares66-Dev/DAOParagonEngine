use super::super::{CutscenePlugin, frame_update, line_following::follow_dialogue, loading};
use crate::conversation::schedule_order::{id_of, order_of};
use bevy::prelude::*;

/// The cutscene mode's update follows `World_Update` (`GameModeController::Update` 0x00641F90 runs the mode's
/// update at 0x00641FEA, after the world's frame): when a frame runs, the cut's enter (`load`), its line binds
/// (`follow_dialogue`) and its update shall come after the world pass; and a creature a cut binds shall be stopped
/// in the frame it is bound, before the cut's first update (`bound_to_cut`, as `BindLookAt` 0x007F2460 stops it
/// inside the bind), its sounds stopped in that frame too (`StopAllSounds` 0x0069E590).
#[test]
fn a_cut_binds_its_actors_in_the_frame_it_starts_after_the_world_pass() {
    use crate::scripting::performer::combat_moves::bound_to_cut;
    let mut app = App::new();
    app.add_plugins((
        bevy::time::TimePlugin,
        crate::frame::FrameOrderPlugin,
        crate::audio::creature_sound::CreatureSoundPlugin,
        crate::conversation::dialogue::DialoguePlugin,
        CutscenePlugin,
    ))
    .add_systems(
        Update,
        crate::scripting::world_pass::world_frame.in_set(crate::frame::WorldPassSet),
    );
    let order = order_of(&mut app, Update);
    let at = |id: std::any::TypeId| order.iter().position(|t| *t == id).expect("registered");
    let (frame, load, follow, bound, cut_update) = (
        at(id_of(crate::scripting::world_pass::world_frame)),
        at(id_of(loading::load)),
        at(id_of(follow_dialogue)),
        at(id_of(bound_to_cut)),
        at(id_of(frame_update::update)),
    );
    assert!(
        frame < load && load < follow,
        "the enter and the line binds after the world pass"
    );
    assert!(
        follow < bound && bound < cut_update,
        "the bound stopped in the frame, before the cut's update"
    );
    assert!(
        bound < at(id_of(crate::audio::creature_sound::stop_all_sounds)),
        "their sounds stopped in the frame"
    );
}

/// Cutscene binds set `cut_worn` (hiding helmets/hoods) and spawn cutscene figures; dressing (`redraw_hero`,
/// `redraw_worn`, `draw_figures`) shall run between `follow_dialogue` and `prepare`/`update` so actors are redrawn
/// and positioned at `t = 0` in the very same frame before `PostUpdate` renders.
#[test]
fn cutscene_dressing_runs_between_bind_and_step() {
    use crate::world::level::figures::draw_figures;
    use crate::world::level::redraw::{redraw_hero, redraw_worn};
    let mut app = App::new();
    app.add_plugins((
        bevy::time::TimePlugin,
        crate::frame::FrameOrderPlugin,
        crate::conversation::dialogue::DialoguePlugin,
        crate::world::transition::TransitionPlugin,
        CutscenePlugin,
    ))
    .add_systems(
        Update,
        crate::scripting::world_pass::world_frame.in_set(crate::frame::WorldPassSet),
    );
    let order = order_of(&mut app, Update);
    let at = |id: std::any::TypeId| order.iter().position(|t| *t == id).expect("registered");
    let follow = at(id_of(follow_dialogue));
    let dress_worn = at(id_of(redraw_worn));
    let dress_fig = at(id_of(draw_figures));
    let dress_hero = at(id_of(redraw_hero));
    let prep = at(id_of(loading::prepare));
    let upd = at(id_of(frame_update::update));
    assert!(
        follow < dress_worn && dress_worn < prep,
        "redraw_worn between bind and prepare"
    );
    assert!(
        follow < dress_fig && dress_fig < prep,
        "draw_figures between bind and prepare"
    );
    assert!(
        follow < dress_hero && dress_hero < prep,
        "redraw_hero between bind and prepare"
    );
    assert!(prep < upd, "prepare before step");
}
