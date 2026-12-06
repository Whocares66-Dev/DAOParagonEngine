//! `CCObject::Play` (0x0069B3D0): what a play call of a row does before the animation base is handed it, and what it
//! does after; the animation requests it queues for the rows whose Type has bit 2 (the look rows), which
//! `CCObject::UpdateMovement` (0x00697C90) starts and ends.
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The pause row, whose speed `Play` moves by `(rand() % 90) / 100 - 0.45` (0x0069B476).
const PAUSE: i32 = 1;

/// The draws a pause's speed move is taken from, `rand() % 90`: the 0x5A of `CCObject::Play` at 0x0069B47E.
const PAUSE_SPEED_DRAWS: u32 = 90;

/// What the pause's speed move is lowered by, so it spans -0.45 to 0.44: the double 0.45 at 0x00B0F120 (0x0069B493).
const PAUSE_SPEED_OFFSET: f64 = 0.45;

/// A row whose Type has bit 2 (`GdaTables::AnimTypeHasFlag(row, 2)`, the look rows lookcenter, lookup and the like).
pub fn is_request_row(data: &dyn Data, row: i32) -> bool {
    // `AnimTypeHasFlag(row, 2)`: the mask is pushed in `CCObject::Play` 0x0069B3D0.
    data.m2da_int(crate::tables::anim_base::ID, "Type", row, "")
        .unwrap_or(0)
        & 2
        != 0
}

/// `CCObject::GetPlayingAnimation` (0x006956B0): the current animation (+0x13C) of the object's animation base,
/// `current` where it has one (+0x154, 0x006956BA), else 0 (0x006956C1). A base's current animation is 0, the movement
/// tree, until its first play (`AnimBase::AnimBase` 0x00A60B50 at 0x00A60C66).
pub fn get_playing_animation(current: Option<i32>) -> i32 {
    current.unwrap_or(0)
}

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
        ecs.try_query_filtered::<(), bevy_ecs::query::With<Requests>>()
            .is_some_and(|mut holders| holders.iter(ecs).next().is_some())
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

/// What a play call hands the animation base (`PlayOnAnimBase`): the row shown, its speed, and the blend (the rate 1000
/// over the fade's milliseconds where the call gave a code, else as given).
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

/// `CCObject::Play` (0x0069B3D0) of `row` on `object` at `speed` and `blend` (a blend at or under -2.0 is a code: the
/// fade of a share of the row's step, `Animation::BlendLength` 0x00694FE0, as the rate 1000 over its milliseconds). A
/// row whose Type has bit 2 is queued as an animation request and nothing is played. Otherwise the row, or for a
/// creature its replacement (`play_target`), is handed to the base, the pause row's speed first moved by one draw of
/// the C runtime's `rand()` (not on a replacement). A creature's look-at is resumed after it (slot 0x114, 0x006A53D0,
/// which also runs where there is no base to play on); nothing is done where neither the row nor its replacement
/// exists. Returns what the base is handed, if anything.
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
        let fade = crate::game::performing::blend_length((animation.step_ms)(row), blend);
        // The rate is the double 0x00AEBC00 (1000.0) over the fade's milliseconds.
        blend = 1000.0 / fade as f32;
    }
    if is_request_row(data, row) {
        // `CCObject::IsAnimationLooping` (0x00695390), which `Play` asks of a request row: the model's tree before the
        // table's Type bit.
        let looping = crate::game::effects::animation::object_animation_loops(world, data, object, row);
        if let Some(requests) = world.made_part(object, Requests::default) {
            requests.queue_play_request(row, looping, speed);
        }
        return None;
    }
    let creature = world.get(object).is_some_and(|o| o.kind == ObjectType::Creature);
    let mut played = None;
    if (animation.has)(row) {
        if animation.base {
            let mut speed = speed;
            if row == PAUSE {
                // The draw at 0x0069B478, over 100.0 (the double 0x00AED110) as a share: the move is made in doubles
                // and stored as a float (0x0069B499) before the speed is added to it.
                let share = f64::from(world.random_mut().crt_rand() % PAUSE_SPEED_DRAWS) / 100.0;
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
    // Slot 0x114 called at 0x0069B5F3 is `CCCreature::ClearByte_0x250` (0x006A53D0, its jump to the resume at
    // 0x006A53DB).
    if creature && let Some(look) = world.look_at(object) {
        look.resume();
    }
    played
}

/// A creature made active with an appear animation (`SetObjectActive` with nAnimation, 0x006618B0): the row it plays at
/// once (slot 0xB0), told to the host ([`crate::world::World::tell`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct AppearClip {
    /// The creature made active.
    pub creature: u32,
    /// The animation table's row.
    pub row: i32,
}

/// The idle row a pooled creature's reset plays at once (`ResetPooledCreature`'s slot 0xB0 call `Play(1, 1.0, -1.0,
/// 1)`, 0x006ABA30): the host plays row 1 on the creature at the blend code -1.0. Told to the host
/// ([`crate::world::World::tell`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct IdlePlay {
    /// The creature reset.
    pub creature: u32,
}

/// The pause a jump to a location plays at once (`CSSubActionHandler::JumpToLocation` 0x007A4100's slot 0xB0 call
/// `Play(1, 1.0, -2.0, 1)` at 0x007A41F5): the host plays row 1 on the creature at the blend code -2.0, a fade over a
/// fifth of its length. Told to the host ([`crate::world::World::tell`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct PausePlay {
    /// The creature that jumped.
    pub creature: u32,
}

/// An animation a script asked a creature to play over what it does (`PlayAdditiveAnimation`, `PLAYOVERLAYANIMATION`
/// 0x00659300, which finds the object at 0x00659375): the host plays it on the object's body, where the playing
/// animation and the clip allow (`CCObject::PlayOverlayAnimation` 0x00696B50). Told to the host
/// ([`crate::world::World::tell`]) in the order of the calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct AdditivePlay {
    /// The object asked.
    pub creature: u32,
    /// The animation table's row.
    pub row: i32,
    /// bForceRestart: played over a clip of the row that has weight (0x0065938C, any int not 0).
    pub force: bool,
}

/// What the host was told to play over what a creature does ([`AdditivePlay`]), kept, not taken, in order: (object,
/// row, forced).
#[cfg(test)]
pub(crate) fn additive_plays_told(world: &crate::world::World) -> Vec<(u32, i32, bool)> {
    world
        .told::<AdditivePlay>()
        .into_iter()
        .map(|a| (a.creature, a.row, a.force))
        .collect()
}

/// The creatures the host was told to play the pause on as a jump's ([`PausePlay`]), kept, not taken, in order.
#[cfg(test)]
pub(crate) fn pause_plays_told(world: &crate::world::World) -> Vec<u32> {
    world.told::<PausePlay>().into_iter().map(|p| p.creature).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::test_support::{creature, world};

    /// anim_base's columns a play reads, by row: Type and Replacement.
    fn anim_base(rows: Vec<(i32, i32, i32)>) -> crate::test_support::TableRows {
        rows.into_iter().fold(
            crate::test_support::TableRows::default(),
            |t, (row, kind, replacement)| {
                t.int(crate::test_support::ANY, "Type", row, kind).int(
                    crate::test_support::ANY,
                    "Replacement",
                    row,
                    replacement,
                )
            },
        )
    }

    /// A play of `row` at speed 1.0 on an object with a base that has the rows `has` answers, its step a second.
    fn play_on(
        w: &mut World,
        rows: &crate::test_support::TableRows,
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

    /// 0x0069B478-0x0069B4A8: the pause row's speed is moved by `(rand() % 90) / 100.0 - 0.45` worked in doubles and
    /// stored as a float (0x0069B499) before the speed is added, one draw of the C runtime's stream a play; another row
    /// draws none.
    #[test]
    fn ccobject_play_moves_the_pauses_speed_by_one_draw_in_doubles() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let (mut other, _) = world();
        let rows = anim_base(vec![(PAUSE, 1, 0), (5, 0, 0)]);
        for _ in 0..200 {
            let draw = other.random_mut().crt_rand();
            let moved = (f64::from(draw % PAUSE_SPEED_DRAWS) / 100.0 - PAUSE_SPEED_OFFSET) as f32;
            let played = play_on(&mut w, &rows, c, PAUSE, -1.0, &|r| r < 100).unwrap();
            assert_eq!(played.speed, 1.0 + moved);
        }
        assert_eq!(w.random_mut().crt_rand(), other.random_mut().crt_rand());
        let played = play_on(&mut w, &rows, c, 5, -1.0, &|r| r < 100).unwrap();
        assert_eq!(played.speed, 1.0);
        assert_eq!(w.random_mut().crt_rand(), other.random_mut().crt_rand());
    }

    /// 0x0069B53B-0x0069B5B5: a creature lacking the row plays the Replacement of the row masked to 16 bits, at the
    /// speed given and with no pause draw even where the replacement is the pause row; the look-at is resumed after it
    /// (0x0069B5F3).
    #[test]
    fn ccobject_play_plays_the_replacement_of_the_masked_row() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let (mut other, _) = world();
        let rows = anim_base(vec![(150, 0, 60), (151, 0, PAUSE), (0x1_0000 + 150, 0, 70)]);
        let has = |r: i32| r < 100;
        let played = play_on(&mut w, &rows, c, 0x1_0000 + 150, -1.0, &has).unwrap();
        assert_eq!((played.row, played.speed), (60, 1.0));
        assert_eq!(crate::test_support::look_at_resumes(&w, c), 1);
        let played = play_on(&mut w, &rows, c, 151, -1.0, &has).unwrap();
        assert_eq!((played.row, played.speed), (PAUSE, 1.0));
        assert_eq!(w.random_mut().crt_rand(), other.random_mut().crt_rand());
    }

    /// 0x0069B553: the replacement is taken once; where the creature lacks it too, nothing is played and the look-at is
    /// not resumed, though the replacement has a replacement the creature has.
    #[test]
    fn ccobject_play_takes_the_replacement_once() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let rows = anim_base(vec![(150, 0, 160), (160, 0, 60)]);
        assert_eq!(play_on(&mut w, &rows, c, 150, -1.0, &|r| r < 100), None);
        assert_eq!(crate::test_support::look_at_resumes(&w, c), 0);
    }

    /// `CCObject::Play` (0x0069B3D0) queues a request row (Type bit 2) held where `CCObject::IsAnimationLooping`
    /// (0x00695390) says it loops, else once; that asks the creature's tree before the Type bit
    /// (`AnimBase::IsAnimationLooping` 0x00A5E940). humanoid_overlay.anb's lookcenter (row 4, Type 2) loops by its node
    /// though its Type bit 0 is clear, so it is held; a node that plays once, or no tree with the clip and the bit
    /// clear, is queued once.
    #[test]
    fn ccobject_play_queues_a_request_by_the_trees_loop_flag() {
        struct Tree(crate::test_support::TableRows, Option<bool>);
        impl Data for Tree {
            fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
                self.0.m2da_int(table, column, row, file)
            }
            fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
                self.0.m2da_float(table, column, row, file)
            }
            fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
                self.0.m2da_string(table, column, row, file)
            }
            fn clip_loops(&self, _: &crate::animation::trees::TreeSet, _: i32) -> crate::animation::ClipNodeLoops {
                Some(self.1)
            }
        }
        /// Fixture: the Animations row of lookcenter, and its Type (bit 2 alone: a request row that does not loop by
        /// the table).
        const LOOK_CENTER: i32 = 4;
        const REQUEST_TYPE: i32 = 2;
        let rows = anim_base(vec![(LOOK_CENTER, REQUEST_TYPE, 0)]).text(
            crate::test_support::ANY,
            "AnimName",
            LOOK_CENTER,
            "lookcenter",
        );
        for (node, held) in [(Some(true), true), (Some(false), false), (None, false)] {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let data = Tree(rows.clone(), node);
            let animation = Animation {
                base: true,
                has: &|_| true,
                step_ms: &|_| 1000,
            };
            assert_eq!(play(&mut w, &data, c, LOOK_CENTER, 1.0, -1.0, &animation), None);
            let r = w.animation_requests(c).unwrap();
            assert_eq!(
                (r.held.len(), r.once.len()),
                (usize::from(held), usize::from(!held)),
                "{node:?}"
            );
        }
    }

    /// `QueueAnimationRequest`, held (0x0069A6E0) and once (0x0069A740): each pushes onto the end of its own queue
    /// (+0x178 at 0x0069A734, +0x168 at 0x0069A794), the other left as it was; the request holds the row and the speed
    /// given (0x0069A713 and 0x0069A718, 0x0069A773 and 0x0069A778), queued not started (+0x10 = 0, 0x0069A722,
    /// 0x0069A782) with its timer 0 (0x00694CC4): a pass without a base leaves it waiting, the next with one starts it
    /// (0x00697D3D). Each call allocates its own request (0x0069A6F0, 0x0069A750): the same row queued twice is two
    /// requests, the last queued started first (the walk from the end, 0x00697DE2, 0x00697CFA).
    #[test]
    fn queue_animation_request_appends_an_unstarted_request_to_its_queue() {
        for held in [true, false] {
            let queue = |r: &Requests| if held { r.held.clone() } else { r.once.clone() };
            let mut r = Requests::default();
            r.queue_play_request(1, !held, 1.0);
            r.queue_play_request(42, held, 0.25);
            r.queue_play_request(43, held, 1.0);
            assert_eq!(
                queue(&r).iter().map(|q| (q.row, q.speed)).collect::<Vec<_>>(),
                [(42, 0.25), (43, 1.0)]
            );
            let other = if held { &r.once } else { &r.held };
            assert_eq!(other.iter().map(|q| q.row).collect::<Vec<_>>(), [1]);
            let mut r = Requests::default();
            r.queue_play_request(9, held, 2.0);
            r.queue_play_request(9, held, 0.5);
            assert!(queue(&r).iter().all(|q| !q.started && q.timer == 0));
            assert!(r.update(false, 0.1).is_empty());
            assert!(queue(&r).iter().all(|q| !q.started));
            assert_eq!(
                r.update(true, 0.0),
                [
                    RequestStep::Start { row: 9, speed: 0.5 },
                    RequestStep::Start { row: 9, speed: 2.0 }
                ]
            );
            assert!(queue(&r).iter().all(|q| q.started));
            // A request started in a pass with a nonzero dt survives that pass, still queued and started.
            let (row, speed) = if held { (9, 2.0) } else { (11, 1.5) };
            let mut r = Requests::default();
            r.queue_play_request(row, held, speed);
            assert!(r.update(false, 0.1).is_empty());
            assert_eq!(r.update(true, 0.1), [RequestStep::Start { row, speed }]);
            assert_eq!(queue(&r).len(), 1, "held {held}");
            assert!(queue(&r)[0].started, "held {held}");
        }
    }

    /// `CCObject::Play` passes mode -1 (0x0069B60F), which the start copies into the timer (0x00697E63): the countdown
    /// is skipped (0x00697E70) but -1 is below 0 (0x00697E89), so the request is taken off the base on the next pass.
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

    /// From its timer of 0, a started once-request takes `ftol(dt * -1000.0)` (0x00697D7C): a pass of under a
    /// millisecond adds 0 and keeps it, one of a whole millisecond takes it below 0 and it leaves (0x00697D8A), no stop
    /// handed to the base.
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

    /// A playing row other than the movement tree's 0: the pause row.
    const PLAYING: Option<i32> = Some(PAUSE);

    /// One request waiting in each queue.
    fn queued() -> Requests {
        let mut r = Requests::default();
        r.queue_play_request(20, false, 1.0);
        r.queue_play_request(21, true, 0.5);
        r
    }

    /// `GetPlayingAnimation` (0x006956B0): an object with no animation base answers 0 (0x006956C1); with a base, its
    /// current animation (+0x13C) as it stands, 0 included (0x006956BA).
    #[test]
    fn get_playing_animation_0x006956b0_is_the_base_current_or_0() {
        for (base, playing) in [(None, 0), (Some(20), 20), (Some(1), 1), (Some(0), 0)] {
            assert_eq!(get_playing_animation(base), playing);
        }
    }

    /// `UpdateMovement` (0x00697CC2) tests the answer against 0: no base and a base over the movement tree pass no
    /// queue alike.
    #[test]
    fn get_playing_animation_0x006956b0_no_base_holds_the_requests() {
        let mut r = queued();
        let before = r.clone();
        assert!(
            r.update_movement(true, Some(get_playing_animation(None)), 0.1)
                .is_empty()
        );
        assert_eq!(r, before);
        assert!(
            !r.update_movement(true, Some(get_playing_animation(Some(20))), 0.1)
                .is_empty()
        );
    }

    /// 0x00697CA1: an inactive object's queues are left as they are.
    #[test]
    fn update_movement_does_nothing_for_an_inactive_object() {
        let mut r = queued();
        let before = r.clone();
        assert!(r.update_movement(false, PLAYING, 0.1).is_empty());
        assert_eq!(r, before);
    }

    /// 0x00697CC2: with no playing animation (no base) nothing is started, counted down or removed.
    #[test]
    fn update_movement_does_nothing_without_a_playing_animation() {
        let mut r = queued();
        let before = r.clone();
        assert!(r.update_movement(true, None, 0.1).is_empty());
        assert_eq!(r, before);
        r.update_movement(true, PLAYING, 0.1);
        let started = r.clone();
        assert!(r.update_movement(true, None, 0.1).is_empty());
        assert_eq!(r, started);
    }

    /// 0x00697CC2 tests the playing animation against 0: over the movement tree's row 0 no queue is passed, started
    /// requests included.
    #[test]
    fn update_movement_does_nothing_over_the_movement_tree() {
        let mut r = queued();
        let before = r.clone();
        assert!(r.update_movement(true, Some(0), 0.1).is_empty());
        assert_eq!(r, before);
        r.update_movement(true, PLAYING, 0.1);
        let started = r.clone();
        assert!(r.update_movement(true, Some(0), 0.1).is_empty());
        assert_eq!(r, started);
    }

    /// 0x00697D3D, 0x00697E2C: a request not yet started is handed to the base at its row and speed, and is not counted
    /// down on that pass (the jumps at 0x00697D71, 0x00697E66).
    #[test]
    fn update_movement_starts_a_request_without_counting_it_down() {
        let mut r = Requests::default();
        r.queue_play_request(20, false, 0.5);
        assert_eq!(
            r.update_movement(true, PLAYING, 0.1),
            [RequestStep::Start { row: 20, speed: 0.5 }]
        );
        assert!(r.once[0].started);
        assert_eq!(r.once[0].timer, 0);
    }

    /// 0x00697CFA, 0x00697DE2: each queue is walked last to first, the once-queue before the held one.
    #[test]
    fn update_movement_walks_each_queue_from_its_end_once_queue_first() {
        let mut r = Requests::default();
        r.queue_play_request(1, true, 1.0);
        r.queue_play_request(2, false, 1.0);
        r.queue_play_request(3, true, 1.0);
        r.queue_play_request(4, false, 1.0);
        let started: Vec<i32> = r
            .update_movement(true, PLAYING, 0.1)
            .into_iter()
            .filter_map(|s| match s {
                RequestStep::Start { row, .. } => Some(row),
                RequestStep::Stop { .. } => None,
            })
            .collect();
        assert_eq!(started, [4, 2, 3, 1]);
    }

    /// 0x00697D7C: a started once-request's timer gains `ftol(dt * -1000.0)`, truncated toward zero; at 0 it is kept,
    /// below 0 it leaves the queue with no stop (0x00697D8A).
    #[test]
    fn update_movement_counts_down_a_once_request_and_drops_it_unstopped() {
        let mut r = Requests::default();
        r.queue_play_request(20, false, 1.0);
        r.update_movement(true, PLAYING, 0.1);
        r.once[0].timer = 150;
        assert!(r.update_movement(true, PLAYING, 0.0625).is_empty());
        // 62.5 ms is truncated to 62.
        assert_eq!(r.once[0].timer, 88);
        r.once[0].timer = 62;
        assert!(r.update_movement(true, PLAYING, 0.0625).is_empty());
        assert_eq!(r.once[0].timer, 0);
        assert!(r.update_movement(true, PLAYING, 0.0625).is_empty());
        assert!(r.once.is_empty());
    }

    /// 0x00697E63: a held request's timer takes its mode when it is started.
    #[test]
    fn update_movement_starts_a_held_timer_at_its_mode() {
        let mut r = Requests::default();
        r.queue_play_request(21, true, 1.0);
        r.held[0].mode = 150;
        assert_eq!(
            r.update_movement(true, PLAYING, 0.1),
            [RequestStep::Start { row: 21, speed: 1.0 }]
        );
        assert_eq!(r.held[0].timer, 150);
    }

    /// 0x00697E79: a started held request's timer falls by `ftol(dt * 1000.0)`, truncated toward zero.
    #[test]
    fn update_movement_counts_down_a_held_request_by_whole_milliseconds() {
        let mut r = Requests::default();
        r.queue_play_request(21, true, 1.0);
        r.held[0].mode = 150;
        r.update_movement(true, PLAYING, 0.1);
        assert!(r.update_movement(true, PLAYING, 0.0625).is_empty());
        assert_eq!(r.held[0].timer, 88);
    }

    /// 0x00697E89: a held request below 0 after the countdown is taken off the base and leaves on that pass; at 0 it
    /// stays.
    #[test]
    fn update_movement_stops_a_held_request_below_zero() {
        let mut r = Requests::default();
        r.queue_play_request(21, true, 1.0);
        r.held[0].mode = 62;
        r.update_movement(true, PLAYING, 0.1);
        assert!(r.update_movement(true, PLAYING, 0.0625).is_empty());
        assert_eq!(r.held[0].timer, 0);
        assert_eq!(
            r.update_movement(true, PLAYING, 0.0625),
            [RequestStep::Stop { row: 21 }]
        );
        assert!(r.held.is_empty());
    }

    /// 0x00697E73, 0x00697E89: mode -1 skips only the countdown; its -1 is below 0, so it is stopped on the pass after
    /// its start, even a pass of no time, and not while no animation plays.
    #[test]
    fn update_movement_stops_a_mode_minus_one_request_on_the_next_pass() {
        let mut r = Requests::default();
        r.queue_play_request(21, true, 1.0);
        assert_eq!(r.held[0].mode, -1);
        r.update_movement(true, PLAYING, 0.1);
        assert_eq!(r.held[0].timer, -1);
        assert!(r.update_movement(true, Some(0), 0.0).is_empty());
        assert_eq!(r.held.len(), 1);
        assert_eq!(r.update_movement(true, PLAYING, 0.0), [RequestStep::Stop { row: 21 }]);
        assert!(r.held.is_empty());
    }

    /// A play call on `object`: the creature has every row below 100, plays on a base, and its step is a second.
    fn play_row(
        w: &mut World,
        data: &crate::test_support::TableRows,
        object: u32,
        row: i32,
        blend: f32,
    ) -> Option<Played> {
        play(
            w,
            data,
            object,
            row,
            1.0,
            blend,
            &Animation {
                base: true,
                has: &|r| r < 100,
                step_ms: &|_| 1000,
            },
        )
    }

    /// 0x0069B453 and 0x0069B60D: a row whose Type has bit 2 is queued as an animation request and nothing is played: a
    /// looping one held with mode -1, any other in the once-queue with mode 0; 0x0069B413: a blend over -2.0 is as
    /// given.
    #[test]
    fn ccobject_play_queues_the_rows_with_type_bit_2() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let rows = anim_base(vec![(20, 2, 0), (21, 3, 0), (22, 0, 0)]);
        assert_eq!(play_row(&mut w, &rows, c, 20, -1.0), None);
        assert_eq!(play_row(&mut w, &rows, c, 21, -1.0), None);
        let queued = w.animation_requests(c).unwrap();
        assert_eq!(queued.once.len(), 1);
        assert_eq!(queued.held.len(), 1);
        assert_eq!((queued.once[0].row, queued.once[0].mode), (20, 0));
        assert_eq!((queued.held[0].row, queued.held[0].mode), (21, -1));
        // A request queued does not resume the look-at (0x006A53D0 is not reached).
        assert_eq!(crate::test_support::look_at_resumes(&w, c), 0);
        // An ordinary row is played with the blend given.
        let played = play_row(&mut w, &rows, c, 22, -1.0).unwrap();
        assert_eq!((played.row, played.speed, played.blend), (22, 1.0, -1.0));
    }

    /// 0x0069B416: the blend code -2.0 fades over a fifth of the row's step (`BlendLength` of `AnimationStepLength`),
    /// the rate being 1000 over the fade's milliseconds; -3.0 over a twentieth.
    #[test]
    fn ccobject_play_fades_a_blend_code_over_the_step_length() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let rows = anim_base(vec![(30, 0, 0)]);
        let fifth = play_row(&mut w, &rows, c, 30, -2.0).unwrap();
        assert_eq!(fifth.blend, 1000.0 / 200.0);
        let twentieth = play_row(&mut w, &rows, c, 30, -3.0).unwrap();
        assert_eq!(twentieth.blend, 1000.0 / 50.0);
        // A blend just above -2.0 is no code (0x0069B413) and is handed on as given.
        let given = play_row(&mut w, &rows, c, 30, -1.999).unwrap();
        assert_eq!(given.blend, -1.999);
    }

    /// 0x0069B460, 0x0069B535 and 0x0069B553: a creature without the row plays its Replacement; an object that is no
    /// creature, or a creature whose replacement is missing too, plays nothing and does not resume the look-at.
    #[test]
    fn ccobject_play_falls_back_to_a_creatures_replacement() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
        let rows = anim_base(vec![(150, 0, 60), (151, 0, 170)]);
        let ask = |w: &mut World, object: u32, row: i32, base: bool| {
            play(
                w,
                &rows,
                object,
                row,
                1.0,
                -1.0,
                &Animation {
                    base,
                    has: &|r| r < 100,
                    step_ms: &|_| 0,
                },
            )
        };
        assert_eq!(ask(&mut w, c, 150, true).map(|p| p.row), Some(60));
        assert_eq!(crate::test_support::look_at_resumes(&w, c), 1);
        w.clear_look_at_writes();
        assert_eq!(ask(&mut w, c, 151, true), None);
        assert_eq!(ask(&mut w, door, 150, true), None);
        assert_eq!(
            (
                crate::test_support::look_at_resumes(&w, c),
                crate::test_support::look_at_resumes(&w, door)
            ),
            (0, 0)
        );
    }

    /// 0x006A53D0 and its jump at 0x006A53DB (`ClearByte_0x250`, slot 0x114 of `CCObject::Play` at 0x0069B5F3): a
    /// creature's look-at is resumed after every play that is not queued, once for each play.
    #[test]
    fn ccreature_clear_byte_0x250_resumes_the_look_at_at_every_play() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let rows = anim_base(vec![(7, 0, 0), (8, 0, 0)]);
        play_row(&mut w, &rows, c, 7, -1.0);
        assert_eq!(crate::test_support::look_at_resumes(&w, c), 1);
        play_row(&mut w, &rows, c, 8, -1.0);
        assert_eq!(crate::test_support::look_at_resumes(&w, c), 2);
    }

    /// 0x00695970 (`CCObject::ClearByte_0x250`, the slot 0x114 of an object that is no creature): only the byte is
    /// cleared, so a play on such an object resumes no look-at.
    #[test]
    fn ccobject_clear_byte_0x250_resumes_no_look_at() {
        let (mut w, area) = world();
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
        let rows = anim_base(vec![(7, 0, 0)]);
        assert!(play_row(&mut w, &rows, door, 7, -1.0).is_some());
        assert_eq!(crate::test_support::look_at_resumes(&w, door), 0);
    }

    /// 0x00697C90 (`UpdateMovement`'s request queues, which a play of a bit-2 row feeds): a request is started at the
    /// base once, a once-request leaves the frame after it began, its animation left playing; a held request is taken
    /// off the base when its time is over (mode -1, which skips the countdown only, on the next turn).
    #[test]
    fn animation_requests_start_once_and_end_by_their_timers() {
        let mut r = Requests::default();
        r.queue_play_request(20, false, 1.0);
        r.queue_play_request(21, true, 0.5);
        let steps = r.update(true, 0.1);
        assert_eq!(
            steps,
            [
                RequestStep::Start { row: 20, speed: 1.0 },
                RequestStep::Start { row: 21, speed: 0.5 }
            ]
        );
        // The once-request leaves on its next turn. The held one's mode -1 skips its countdown but not the test below 0
        // (0x00697E89), so it is taken off the base on that turn too.
        assert_eq!(r.update(true, 0.1), [RequestStep::Stop { row: 21 }]);
        assert!(r.once.is_empty() && r.held.is_empty());
        // A held request of 150 ms: started, then counted down by the whole milliseconds of each turn, taken off
        // below 0.
        r.queue_play_request(23, true, 1.0);
        r.held[0].mode = 150;
        assert_eq!(r.update(true, 0.1), [RequestStep::Start { row: 23, speed: 1.0 }]);
        assert!(r.update(true, 0.1).is_empty());
        assert_eq!(r.update(true, 0.1), [RequestStep::Stop { row: 23 }]);
        assert!(r.held.is_empty());
    }
}
