//! Queues and timers for animation request rows.

use crate::world::World;
use bevy_ecs::entity_disabling::DefaultQueryFilters;

/// An `AnimationRequest` (the 0x18-byte record the exe queues): the row, the milliseconds a held one lasts (-1 for
/// ever), the speed, whether the animation base has been handed it, and its timer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Request {
    pub row: i32,
    pub mode: i32,
    pub speed: f32,
    pub started: bool,
    pub timer: i32,
}

/// A request's turn: what `UpdateMovement` hands the animation base (its slot 0x58: the row at the speed, weight 1.0)
/// or takes off it (slot 0x60).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RequestStep {
    Start { row: i32, speed: f32 },
    Stop { row: i32 },
}

/// An object's queued requests: the once-queue (`CCObject` +0x168, `QueueAnimationRequest` 0x0069A740) and the held
/// queue (+0x178, 0x0069A6E0). Each is walked from its last to its first (0x00697CFA, 0x00697DE2), so the last queued
/// is handed to the base first. A component of the object's entity from its first request.
#[derive(Clone, Debug, Default, PartialEq, bevy_ecs::component::Component)]
pub struct Requests {
    pub once: Vec<Request>,
    pub held: Vec<Request>,
}

impl World {
    /// The animation requests queued on the object of id `id`; none before its first and for an id naming no object.
    pub fn animation_requests(&self, id: u32) -> Option<&Requests> {
        self.part(id)
    }

    /// [`World::animation_requests`], to change them.
    pub fn animation_requests_mut(&mut self, id: u32) -> Option<&mut Requests> {
        self.part_mut(id)
    }

    /// Whether any object has animation requests made ([`Requests`]): a host that runs them has nothing to do
    /// otherwise.
    pub fn any_animation_requests(&self) -> bool {
        let ecs = self.ecs();
        let Some(component) = ecs.component_id::<Requests>() else {
            return false;
        };
        let archetypes = ecs.archetypes();
        let Some(holders) = archetypes.component_index().get(&component) else {
            return false;
        };
        let filters = ecs.get_resource::<DefaultQueryFilters>();
        holders.keys().any(|&id| {
            let archetype = &archetypes[id];
            // Match the visibility of With<Requests>, which explicitly includes Requests.
            !archetype.is_empty()
                && filters.is_none_or(|filters| {
                    filters
                        .disabling_ids()
                        .all(|disabled| disabled == component || !archetype.contains(disabled))
                })
        })
    }
}

impl Requests {
    /// Part of `CCObject::Play`: `CCObject::Play`'s queueing (0x0069B3D0 at 0x0069B453): a looping row to the held
    /// queue with mode -1, any other to the once-queue with mode 0.
    pub fn queue_play_request(&mut self, row: i32, looping: bool, speed: f32) {
        let request = |mode| Request {
            row,
            mode,
            speed,
            started: false,
            timer: 0,
        };
        if looping {
            self.held.push(request(-1));
        } else {
            self.once.push(request(0));
        }
    }

    /// `CCObject::UpdateMovement` (0x00697C90): the queues are passed ([`update`](Self::update)) only for an `active`
    /// object (+0x2C5, 0x00697CA1) whose playing animation (`GetPlayingAnimation` 0x006956B0, `playing`: none with no
    /// animation base, else the base's +0x13C) is not 0 (0x00697CC2), so not before the first play nor over the
    /// movement tree's row 0; the requests wait as they are. An animation to read means a base to hand the requests to,
    /// so the pass's own base tests (0x00697D35, 0x00697E24, 0x00697E93) hold.
    ///
    /// Left to its own port: the call before the test (0x00697CB7, slot +0x118) is `ApplyRootMotion` (`CCObject`'s
    /// 0x00695980, `CCCreature`'s 0x006A3150), the frame's root motion, which touches no request.
    pub fn update_movement(&mut self, active: bool, playing: Option<i32>, dt: f32) -> Vec<RequestStep> {
        match playing {
            Some(row) if active && row != 0 => self.update(true, dt),
            _ => Vec::new(),
        }
    }

    /// The queues' pass in `CCObject::UpdateMovement` (0x00697C90), for an object that is active and has a playing
    /// animation (`GetPlayingAnimation` not 0), `base` whether it has an animation base (+0x154), `dt` the frame's
    /// seconds. A request not yet started, with a base to start it on, is started (0x00697D3D, 0x00697E2C; a held one's
    /// timer takes its mode). A started once-request's timer takes `ftol(dt * -1000.0)` (the double at 0x00B0ECF8) and
    /// it leaves the queue, its animation left playing, when that is below 0 (0x00697D8A). A started held request's
    /// timer, unless -1, falls by `ftol(dt * 1000.0)` (0x00AEBC00), and below 0 it is taken off the base and leaves
    /// (0x00697E89).
    pub fn update(&mut self, base: bool, dt: f32) -> Vec<RequestStep> {
        let mut steps = Vec::new();
        let ms = |sign: f64| (f64::from(dt) * sign) as i32;
        let mut at = self.once.len();
        while at > 0 {
            at -= 1;
            let r = &mut self.once[at];
            if !r.started && base {
                steps.push(RequestStep::Start {
                    row: r.row,
                    speed: r.speed,
                });
                r.started = true;
            } else if r.started {
                // The double 0x00B0ECF8 is -1000.0 (0x00697D7C).
                r.timer += ms(-1000.0);
                if r.timer < 0 {
                    self.once.remove(at);
                }
            }
        }
        let mut at = self.held.len();
        while at > 0 {
            at -= 1;
            let r = &mut self.held[at];
            if !r.started && base {
                steps.push(RequestStep::Start {
                    row: r.row,
                    speed: r.speed,
                });
                r.started = true;
                r.timer = r.mode;
            } else if r.started {
                if r.timer != -1 {
                    // The double 0x00AEBC00 is 1000.0 (0x00697E79).
                    r.timer -= ms(1000.0);
                }
                if r.timer < 0 && base {
                    steps.push(RequestStep::Stop { row: r.row });
                    self.held.remove(at);
                }
            }
        }
        steps
    }
}
