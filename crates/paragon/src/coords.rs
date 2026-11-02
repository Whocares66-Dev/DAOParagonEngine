//! The game's space and Bevy's: the game is Z up, Bevy Y up, and everything read is spawned under one root turned -90
//! degrees about X, so a point of the game's (x, y, z) is Bevy's (x, z, -y).

use bevy::prelude::*;

/// Bevy's place for a point of the game's space.
pub fn to_bevy(p: Vec3) -> Vec3 {
    Vec3::new(p.x, p.z, -p.y)
}

/// The game's place for a point of Bevy's space.
pub fn to_game(p: Vec3) -> Vec3 {
    Vec3::new(p.x, -p.z, p.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_spaces_are_each_others_inverse() {
        let p = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(to_bevy(p), Vec3::new(1.0, 3.0, -2.0));
        assert_eq!(to_game(to_bevy(p)), p);
    }
}
