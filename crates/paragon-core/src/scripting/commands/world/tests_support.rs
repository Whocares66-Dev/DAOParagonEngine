//! Test helpers the object command tests of several files share.

pub(crate) mod tests {
    use crate::math::Vec3;
    use crate::world::game::Data;

    /// A host whose `CCArea::LineOfSight` (0x0067C3F0) answers `clear` and keeps the rays it was asked.
    pub(crate) struct Sight {
        pub(crate) clear: bool,
        pub(crate) rays: std::cell::RefCell<Vec<(Vec3, Vec3)>>,
    }

    impl Sight {
        pub(crate) fn new(clear: bool) -> Self {
            Self {
                clear,
                rays: Default::default(),
            }
        }
    }

    impl Data for Sight {
        fn line_of_sight(&self, _: &crate::world::World, from: Vec3, to: Vec3) -> Option<bool> {
            self.rays.borrow_mut().push((from, to));
            Some(self.clear)
        }
    }

    /// Fixture: the animation SetObjectActive is given.
    pub(crate) const DEACTIVATE_ANIMATION: i32 = 600;
}
