use super::tick_approach;
use crate::scripting::performer::Performer;
use bevy::prelude::*;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::World;

use bevy::animation::graph::AnimationNodeIndex;
use paragon_core::game::approach::Approach;
use paragon_core::world::state::object::ObjectType;

/// A move to an object's countdown (+0xCEC) runs by the creature's update in its statue block (`TickApproachTimer`
/// 0x006A2D10), whether its walk searches or walks, and `ApproachTimedOut` (0x007A2210) reads it out only once the
/// update's milliseconds have used its float 5 up, not by the clock.
#[test]
fn a_move_to_an_objects_countdown_runs_by_the_creatures_update() {
    /// Fixture: the command's float 5, one second.
    const TIMEOUT_S: f32 = 1.0;
    /// Fixture: the update given, 600 ms.
    const UPDATE: std::time::Duration = std::time::Duration::from_millis(600);
    let mut app = App::new();
    let mut time = Time::<()>::default();
    time.advance_by(UPDATE);
    let mut made = World::default();
    let area = made.module();
    // The walking creature, and a creature whose turn it is not.
    let walking_id = made.add(ObjectType::Creature, "walking", "", area, CoreVec3::ZERO);
    let off_turn_id = made.add(ObjectType::Creature, "off_turn", "", area, CoreVec3::ZERO);
    crate::scripting::rules::rules_into(app.world_mut(), made);
    app.insert_resource(time).add_systems(Update, tick_approach);
    let timer = Some(Approach::new(0.0, Some(TIMEOUT_S)));
    let mut walking = Performer::new(AnimationNodeIndex::new(0), Default::default());
    walking.carrying.approach_timer = timer;
    let walker = crate::scripting::objects::spawn_drawing(app.world_mut(), walking_id, walking);
    let off_turn = crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        off_turn_id,
        Performer::new(AnimationNodeIndex::new(0), Default::default()),
    );
    app.world_mut()
        .get_mut::<Performer>(off_turn)
        .unwrap()
        .carrying
        .approach_timer = timer;
    app.insert_resource(super::super::world_pass::PassCreature {
        entity: Some(walker),
        ..Default::default()
    });
    let timer_of = |app: &mut App, e: Entity| {
        let p = app.world_mut().get_mut::<Performer>(e).unwrap();
        p.carrying.approach_timer.unwrap()
    };
    app.update();
    assert!(!timer_of(&mut app, walker).timed_out());
    app.update();
    assert!(timer_of(&mut app, walker).timed_out());
    // Not this creature's turn: its countdown waits.
    assert_eq!(
        timer_of(&mut app, off_turn).countdown_ms,
        (TIMEOUT_S * paragon_core::ai::ai_slice::MS_PER_SECOND) as i32
    );
}
