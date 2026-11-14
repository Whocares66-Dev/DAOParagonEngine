//! `CCObject::Play` (0x0069B3D0): what a play call of a row does before the animation base is handed it, and what it does
//! after; the animation requests it queues for the rows whose Type has bit 2 (the look rows), which `CCObject::UpdateMovement`
//! (0x00697C90) starts and ends.

use crate::commands::animation::TABLE_ANIMATIONS;
use crate::world::game::Data;
use crate::world::{ObjectType, World};

/// The pause row, whose speed `Play` moves by `(rand() % 90) / 100 - 0.45` (0x0069B476).
const PAUSE: i32 = 1;

/// The draws a pause's speed move is taken from, `rand() % 90`: the 0x5A of `CCObject::Play` at 0x0069B47E.
const PAUSE_SPEED_DRAWS: u32 = 90;

/// What the pause's speed move is lowered by, so it spans -0.45 to 0.44: the double 0.45 at 0x00B0F120 (0x0069B493).
const PAUSE_SPEED_OFFSET: f64 = 0.45;

/// A row whose Type has bit 2 (`GdaTables::AnimTypeHasFlag(row, 2)`, the look rows lookcenter, lookup and the like).
pub fn is_request_row(data: &dyn Data, row: i32) -> bool {
    // `AnimTypeHasFlag(row, 2)`: the mask is pushed in `CCObject::Play` 0x0069B3D0.
    data.m2da_int(TABLE_ANIMATIONS, "Type", row, "").unwrap_or(0) & 2 != 0
}

/// An `AnimationRequest` (the 0x18-byte record the exe queues): the row, the milliseconds a held one lasts (-1 for ever), the
/// speed, whether the animation base has been handed it, and its timer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Request {
    pub row: i32,
    pub mode: i32,
    pub speed: f32,
    pub started: bool,
    pub timer: i32,
}

/// A request's turn: what `UpdateMovement` hands the animation base (its slot 0x58: the row at the speed, weight 1.0) or takes
/// off it (slot 0x60).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RequestStep {
    Start { row: i32, speed: f32 },
    Stop { row: i32 },
}

/// An object's queued requests: the once-queue (`CCObject` +0x168, `QueueAnimationRequest` 0x0069A740) and the held queue
/// (+0x178, 0x0069A6E0). Each is walked from its last to its first (0x00697CFA, 0x00697DE2), so the last queued is handed to
/// the base first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Requests {
    pub once: Vec<Request>,
    pub held: Vec<Request>,
}

impl Requests {
    /// Part of `CCObject::Play`: `CCObject::Play`'s queueing (0x0069B3D0 at 0x0069B453): a looping row to the held queue with mode -1, any other to the
    /// once-queue with mode 0.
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

    /// The queues' pass in `CCObject::UpdateMovement` (0x00697C90), for an object that is active and has a playing animation
    /// (`GetPlayingAnimation` not 0), `base` whether it has an animation base (+0x154), `dt` the frame's seconds. A request
    /// not yet started, with a base to start it on, is started (0x00697D3D, 0x00697E2C; a held one's timer takes its mode). A
    /// started once-request's timer takes `ftol(dt * -1000.0)` (the double at 0x00B0ECF8) and it leaves the queue, its
    /// animation left playing, when that is below 0 (0x00697D8A). A started held request's timer, unless -1, falls by
    /// `ftol(dt * 1000.0)` (0x00AEBC00), and below 0 it is taken off the base and leaves (0x00697E89).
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

/// What a play call hands the animation base (`PlayOnAnimBase`): the row shown, its speed, and the blend (the rate 1000 over
/// the fade's milliseconds where the call gave a code, else as given).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Played {
    pub row: i32,
    pub speed: f32,
    pub blend: f32,
}

/// What a creature's animation set answers a play call.
pub struct Animation<'a> {
    /// The object has an animation base (+0x154).
    pub base: bool,
    /// `CCCreature::HasAnimation` (0x00694E70) of a row.
    pub has: &'a dyn Fn(i32) -> bool,
    /// `CCCreature::AnimationStepLength` (0x006957A0) of a row, in ms, asked where the blend is a code.
    pub step_ms: &'a dyn Fn(i32) -> i32,
}

/// `CCObject::Play` (0x0069B3D0) of `row` on `object` at `speed` and `blend` (a blend at or under -2.0 is a code: the fade of a
/// share of the row's step, `Animation::BlendLength` 0x00694FE0, as the rate 1000 over its milliseconds). A row whose Type has
/// bit 2 is queued as an animation request and nothing is played. Otherwise the row, or for a creature its replacement
/// (`play_target`), is handed to the base, the pause row's speed first moved by one draw of the C runtime's `rand()` (not on a
/// replacement). A creature's look-at is resumed after it (slot 0x114, 0x006A53D0, which also runs where there is no base to
/// play on); nothing is done where neither the row nor its replacement exists. Returns what the base is handed, if anything.
pub fn play(
    world: &mut World,
    data: &dyn Data,
    object: u32,
    row: i32,
    speed: f32,
    blend: f32,
    animation: &Animation,
) -> Option<Played> {
    let mut blend = blend;
    // The float 0x00AFF63C is -2.0 (0x0069B413); the fade is made from the step length at 0x0069B416.
    if blend <= -2.0 {
        let fade = crate::performing::blend_length((animation.step_ms)(row), blend);
        // The rate is the double 0x00AEBC00 (1000.0) over the fade's milliseconds.
        blend = 1000.0 / fade as f32;
    }
    if is_request_row(data, row) {
        let looping = crate::performing::row_loops(data, row);
        world
            .animation_requests
            .entry(object)
            .or_default()
            .queue_play_request(row, looping, speed);
        return None;
    }
    let creature = world.get(object).is_some_and(|o| o.kind == ObjectType::Creature);
    let mut played = None;
    if (animation.has)(row) {
        if animation.base {
            let mut speed = speed;
            if row == PAUSE {
                // The draw at 0x0069B478, over 100.0 (the double 0x00AED110) as a share: the move is made in doubles and
                // stored as a float (0x0069B499) before the speed is added to it.
                let share = f64::from(world.random.crt_rand() % PAUSE_SPEED_DRAWS) / 100.0;
                speed += (share - PAUSE_SPEED_OFFSET) as f32;
            }
            played = Some(Played { row, speed, blend });
        }
    } else {
        let shown = super::rows::play_target(data, row, creature, animation.has)?;
        played = Some(Played {
            row: shown,
            speed,
            blend,
        });
    }
    if creature {
        // Slot 0x114 called at 0x0069B5F3 is `CCCreature::ClearByte_0x250` (0x006A53D0, its jump to the resume at 0x006A53DB).
        world.look_resumes.push(object);
    }
    played
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::test_support::{creature, world};

    /// anim_base's columns a play reads, by row: Type and Replacement.
    struct Rows(Vec<(i32, i32, i32)>);

    impl Data for Rows {
        fn m2da_int(&self, _: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            let r = self.0.iter().find(|r| r.0 == row)?;
            match column {
                "Type" => Some(r.1),
                "Replacement" => Some(r.2),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// A play of `row` at speed 1.0 on an object with a base that has the rows `has` answers, its step a second.
    fn play_on(
        w: &mut World,
        rows: &Rows,
        object: u32,
        row: i32,
        blend: f32,
        has: &dyn Fn(i32) -> bool,
    ) -> Option<Played> {
        play(
            w,
            rows,
            object,
            row,
            1.0,
            blend,
            &Animation {
                base: true,
                has,
                step_ms: &|_| 1000,
            },
        )
    }

    /// 0x0069B478-0x0069B4A8: the pause row's speed is moved by `(rand() % 90) / 100.0 - 0.45` worked in doubles and stored
    /// as a float (0x0069B499) before the speed is added, one draw of the C runtime's stream a play; another row draws none.
    #[test]
    fn ccobject_play_moves_the_pauses_speed_by_one_draw_in_doubles() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let (mut other, _) = world();
        let rows = Rows(vec![(PAUSE, 1, 0), (5, 0, 0)]);
        for _ in 0..200 {
            let draw = other.random.crt_rand();
            let moved = (f64::from(draw % PAUSE_SPEED_DRAWS) / 100.0 - PAUSE_SPEED_OFFSET) as f32;
            let played = play_on(&mut w, &rows, c, PAUSE, -1.0, &|r| r < 100).unwrap();
            assert_eq!(played.speed, 1.0 + moved);
        }
        assert_eq!(w.random.crt_rand(), other.random.crt_rand());
        let played = play_on(&mut w, &rows, c, 5, -1.0, &|r| r < 100).unwrap();
        assert_eq!(played.speed, 1.0);
        assert_eq!(w.random.crt_rand(), other.random.crt_rand());
    }

    /// 0x0069B53B-0x0069B5B5: a creature lacking the row plays the Replacement of the row masked to 16 bits, at the speed given
    /// and with no pause draw even where the replacement is the pause row; the look-at is resumed after it (0x0069B5F3).
    #[test]
    fn ccobject_play_plays_the_replacement_of_the_masked_row() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let (mut other, _) = world();
        let rows = Rows(vec![(150, 0, 60), (151, 0, PAUSE), (0x1_0000 + 150, 0, 70)]);
        let has = |r: i32| r < 100;
        let played = play_on(&mut w, &rows, c, 0x1_0000 + 150, -1.0, &has).unwrap();
        assert_eq!((played.row, played.speed), (60, 1.0));
        assert_eq!(w.look_resumes, [c]);
        let played = play_on(&mut w, &rows, c, 151, -1.0, &has).unwrap();
        assert_eq!((played.row, played.speed), (PAUSE, 1.0));
        assert_eq!(w.random.crt_rand(), other.random.crt_rand());
    }

    /// 0x0069B553: the replacement is taken once; where the creature lacks it too, nothing is played and the look-at is not
    /// resumed, though the replacement has a replacement the creature has.
    #[test]
    fn ccobject_play_takes_the_replacement_once() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let rows = Rows(vec![(150, 0, 160), (160, 0, 60)]);
        assert_eq!(play_on(&mut w, &rows, c, 150, -1.0, &|r| r < 100), None);
        assert!(w.look_resumes.is_empty());
    }

    /// `QueueAnimationRequest` (0x0069A6E0) pushes onto the end of the held queue (+0x178, 0x0069A734); the once-queue
    /// (+0x168) is left as it was.
    #[test]
    fn queue_animation_request_appends_to_the_held_queue_end() {
        let mut r = Requests::default();
        r.queue_play_request(5, false, 1.0);
        r.queue_play_request(7, true, 1.0);
        r.queue_play_request(8, true, 1.0);
        assert_eq!(r.held.iter().map(|q| q.row).collect::<Vec<_>>(), [7, 8]);
        assert_eq!(r.once.len(), 1);
        assert_eq!(r.once[0].row, 5);
    }

    /// The request holds the row (0x0069A713) and the speed (0x0069A718) it was given.
    #[test]
    fn queue_animation_request_keeps_row_and_speed() {
        let mut r = Requests::default();
        r.queue_play_request(42, true, 0.25);
        assert_eq!(r.held[0].row, 42);
        assert_eq!(r.held[0].speed, 0.25);
    }

    /// `CCObject::Play` passes mode -1 (0x0069B60F), which the start copies into the timer (0x00697E63): the countdown is
    /// skipped (0x00697E70) but -1 is below 0 (0x00697E89), so the request is taken off the base on the next pass.
    #[test]
    fn queue_animation_request_from_play_has_mode_minus_one() {
        let mut r = Requests::default();
        r.queue_play_request(3, true, 1.0);
        assert_eq!(r.held[0].mode, -1);
        assert_eq!(r.update(true, 0.0), [RequestStep::Start { row: 3, speed: 1.0 }]);
        assert_eq!(r.held[0].timer, -1);
        assert_eq!(r.update(true, 0.0), [RequestStep::Stop { row: 3 }]);
        assert!(r.held.is_empty());
    }

    /// The request is queued not started (+0x10 = 0, 0x0069A722) with its timer 0 (0x00694CC4): the next pass with a base
    /// starts it, a pass without one leaves it waiting.
    #[test]
    fn queue_animation_request_waits_unstarted_for_a_base() {
        let mut r = Requests::default();
        r.queue_play_request(9, true, 2.0);
        assert!(!r.held[0].started);
        assert_eq!(r.held[0].timer, 0);
        assert!(r.update(false, 0.1).is_empty());
        assert!(!r.held[0].started);
        assert_eq!(r.update(true, 0.1), [RequestStep::Start { row: 9, speed: 2.0 }]);
        assert!(r.held[0].started);
    }

    /// Each call allocates its own request (0x0069A6F0): the same row queued twice is two requests, both started, the last
    /// queued first (the walk from the end, 0x00697DE2).
    #[test]
    fn queue_animation_request_twice_queues_two() {
        let mut r = Requests::default();
        r.queue_play_request(4, true, 1.0);
        r.queue_play_request(4, true, 0.5);
        assert_eq!(r.held.len(), 2);
        assert_eq!(
            r.update(true, 0.0),
            [
                RequestStep::Start { row: 4, speed: 0.5 },
                RequestStep::Start { row: 4, speed: 1.0 }
            ]
        );
    }

    /// The once-queue's `QueueAnimationRequest` (0x0069A740) pushes onto the end of the once-queue (+0x168, 0x0069A794); the
    /// held queue (+0x178) is left as it was.
    #[test]
    fn queue_once_request_appends_to_the_once_queue_end() {
        let mut r = Requests::default();
        r.queue_play_request(7, true, 1.0);
        r.queue_play_request(5, false, 1.0);
        r.queue_play_request(6, false, 1.0);
        assert_eq!(r.once.iter().map(|q| q.row).collect::<Vec<_>>(), [5, 6]);
        assert_eq!(r.held.len(), 1);
        assert_eq!(r.held[0].row, 7);
    }

    /// The request holds the row (0x0069A773) and the speed (0x0069A778) it was given.
    #[test]
    fn queue_once_request_keeps_row_and_speed() {
        let mut r = Requests::default();
        r.queue_play_request(31, false, 0.75);
        assert_eq!(r.once[0].row, 31);
        assert_eq!(r.once[0].speed, 0.75);
    }

    /// The request is queued not started (+0x10 = 0, 0x0069A782) with its timer 0 (0x00694CC4): a pass without a base leaves
    /// it waiting, the next with one starts it (0x00697D3D).
    #[test]
    fn queue_once_request_waits_unstarted_for_a_base() {
        let mut r = Requests::default();
        r.queue_play_request(11, false, 1.5);
        assert!(!r.once[0].started);
        assert_eq!(r.once[0].timer, 0);
        assert!(r.update(false, 0.1).is_empty());
        assert!(!r.once[0].started);
        assert_eq!(r.update(true, 0.1), [RequestStep::Start { row: 11, speed: 1.5 }]);
        assert!(r.once[0].started);
    }

    /// From its timer of 0, a started once-request takes `ftol(dt * -1000.0)` (0x00697D7C): a pass of under a millisecond
    /// adds 0 and keeps it, one of a whole millisecond takes it below 0 and it leaves (0x00697D8A), no stop handed to the base.
    #[test]
    fn queue_once_request_leaves_after_a_whole_millisecond() {
        let mut r = Requests::default();
        r.queue_play_request(12, false, 1.0);
        assert_eq!(r.update(true, 0.0), [RequestStep::Start { row: 12, speed: 1.0 }]);
        assert!(r.update(true, 0.0005).is_empty());
        assert_eq!(r.once.len(), 1);
        assert_eq!(r.once[0].timer, 0);
        assert!(r.update(true, 0.001).is_empty());
        assert!(r.once.is_empty());
    }

    /// Each call allocates its own request (0x0069A750): the same row queued twice is two requests, the last queued started
    /// first (the walk from the end, 0x00697CFA).
    #[test]
    fn queue_once_request_twice_queues_two() {
        let mut r = Requests::default();
        r.queue_play_request(4, false, 1.0);
        r.queue_play_request(4, false, 0.5);
        assert_eq!(r.once.len(), 2);
        assert_eq!(
            r.update(true, 0.0),
            [
                RequestStep::Start { row: 4, speed: 0.5 },
                RequestStep::Start { row: 4, speed: 1.0 }
            ]
        );
    }
}
