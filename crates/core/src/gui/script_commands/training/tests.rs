/// The x86 shift masks its count to five bits even for the smallest signed session id
/// (LEA at 0x00692EDF and SHL at 0x00692EE7; completion repeats it at 0x00692F36).
#[test]
fn training_session_bit_wraps_for_the_smallest_signed_id() {
    let mut world = crate::world::World::default();
    let mut game = crate::game::Game::new(&mut world, None, None);
    super::set_training_mode(&mut game, i32::MIN);
    assert_eq!(game.world.interface().training_mode, i32::MIN);
    super::set_training_mode(&mut game, 0);
    assert_eq!(game.world.interface().completed_training, 1 << 31);
    assert!(!game.world.paused());
    super::set_training_mode(&mut game, i32::MIN);
    assert_eq!(game.world.interface().training_mode, 0);
}
