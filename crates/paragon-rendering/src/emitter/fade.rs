//! An emitter's distance fade (`Renderer::EclipseUmbraScene::UpdateEmitters` 0x00467380, `ObjectNodeEmitter::
//! UpdateDistanceFade` 0x0053F070): the renderer's own, which no rule of the game reads.
//!
//! Each frame, in order: the fade moves by the frame's seconds (at most 0.1) the way the frame before turned it; then,
//! once a fill or a splat has given the emitter a box, it is turned toward full within its LOD's distance of the eye
//! (measured to that box) and toward nothing past it. An emitter faded to nothing is hidden until it is turned back in.
//! An emitter whose box has no size yet fades in however far it is.

use paragon_math::math::Vec3;

/// The longest step, in seconds, a fade moves by in one frame (the double at 0x00AE7D70).
pub const MOST_FADE_STEP: f32 = 0.1;

/// The fade at its full, which is also its start (0x00542010).
pub const FULL_FADE: f32 = 1.0;

/// Which way a fade is moving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    Still,
    In,
    Out,
}

/// An emitter's distance fade: its amount (+0x4F4), the way it moves (+0x4F8), and whether the emitter is hidden for it
/// (the node's flag 0x400). It starts full, still and shown (0x00541E00).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DistanceFade {
    pub amount: f32,
    turn: Turn,
    pub hidden: bool,
}

impl Default for DistanceFade {
    fn default() -> Self {
        Self {
            amount: FULL_FADE,
            turn: Turn::Still,
            hidden: false,
        }
    }
}

impl DistanceFade {
    /// `FadeIn` (0x0053DCD0): turned toward full while below it.
    pub fn fade_in(&mut self) {
        if self.amount < FULL_FADE {
            self.turn = Turn::In;
        }
    }

    /// `FadeOut` (0x0053DCB0): turned toward 0 while above it.
    pub fn fade_out(&mut self) {
        if self.amount > 0.0 {
            self.turn = Turn::Out;
        }
    }

    /// `UpdateDistanceFade` (0x0053F070): `dt` seconds of the fade the way it is turned. Fading in, the emitter is
    /// shown and the fade gains `dt` up to full, where it stops. Fading out, it loses `dt` down to 0, where it stops
    /// and the emitter is hidden.
    pub fn update_distance_fade(&mut self, dt: f32) {
        match self.turn {
            Turn::In => {
                self.hidden = false;
                if self.amount < FULL_FADE {
                    self.amount += dt;
                }
                if self.amount >= FULL_FADE {
                    self.turn = Turn::Still;
                    self.amount = FULL_FADE;
                }
            }
            Turn::Out => {
                if self.amount > 0.0 {
                    self.amount -= dt;
                }
                if self.amount <= 0.0 {
                    self.turn = Turn::Still;
                    self.amount = 0.0;
                    self.hidden = true;
                }
            }
            Turn::Still => {}
        }
    }
}

/// A box in the level's space by its least and greatest corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmitterBox {
    pub min: Vec3,
    pub max: Vec3,
}

impl EmitterBox {
    /// The box nothing has grown yet: the first point grown into it is the whole box (seeded with infinities,
    /// 0x0054203D-0x00542090).
    pub const EMPTY: Self = Self {
        min: Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY),
        max: Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY),
    };

    /// The box grown to hold `p`.
    pub fn grown(self, p: Vec3) -> Self {
        let most = |a: f32, b: f32| if a > b { a } else { b };
        let least = |a: f32, b: f32| if a < b { a } else { b };
        Self {
            min: Vec3::new(least(self.min.x, p.x), least(self.min.y, p.y), least(self.min.z, p.z)),
            max: Vec3::new(most(self.max.x, p.x), most(self.max.y, p.y), most(self.max.z, p.z)),
        }
    }

    /// The box widened by `pad` on every side.
    pub fn padded(self, pad: f32) -> Self {
        let pad = Vec3::new(pad, pad, pad);
        Self {
            min: self.min - pad,
            max: self.max + pad,
        }
    }

    /// The squared distance from `p` to the box's nearest point, 0 inside it (`Math::AABB::DistanceSquared`
    /// 0x004D2D30). Each axis adds a square only when it is past the far face (0x004D2DC1) or, failing that, past the
    /// near one (0x004D2DE6); both compares are ordered, so an axis that is NaN adds nothing.
    pub fn distance_squared(&self, p: Vec3) -> f32 {
        let centre = (self.min + self.max).divide_scalar(2.0);
        let half = (self.max - self.min).divide_scalar(2.0);
        let d = p - centre;
        let past = |d: f32, h: f32| {
            if d > h {
                (d - h) * (d - h)
            } else if d < -h {
                (h + d) * (h + d)
            } else {
                0.0
            }
        };
        past(d.x, half.x) + past(d.y, half.y) + past(d.z, half.z)
    }
}

/// An emitter's box as its fade measures it: the box of the splats it has left (never cleared), its own box as its last
/// fill or splat left it, whether it has one yet, and whether that box has had a size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmitterBounds {
    pub splats: EmitterBox,
    pub bounds: EmitterBox,
    /// Set by the sprite fills and a splat; a ribbon's fill gives no box.
    pub boxed: bool,
    /// Set while its box has had no size (bit 7 of its Umbra object, 0x00467444): while set, the emitter fades in
    /// however far it is. Cleared once a box whose corners differ is measured.
    pub sizeless: bool,
}

impl Default for EmitterBounds {
    fn default() -> Self {
        Self {
            splats: EmitterBox::EMPTY,
            bounds: EmitterBox::EMPTY,
            boxed: false,
            sizeless: true,
        }
    }
}

impl EmitterBounds {
    /// A splat laid (`SpawnSplat` 0x005405E0): every vertex grows the splat box, which is then the emitter's box,
    /// unpadded.
    pub fn splat_spawned(&mut self, vertices: impl IntoIterator<Item = Vec3>) {
        self.splats = vertices.into_iter().fold(self.splats, EmitterBox::grown);
        self.bounds = self.splats;
        self.boxed = true;
    }

    /// One frame of the fade (0x00467380): moved by `step` seconds, at most [`MOST_FADE_STEP`], then turned.
    pub fn update_emitters(&mut self, fade: &mut DistanceFade, step: f32, eye: Vec3, reach: f32) {
        let step = if step > MOST_FADE_STEP { MOST_FADE_STEP } else { step };
        fade.update_distance_fade(step);
        self.turn_fade(fade, eye, reach);
    }

    /// The fade turned for the frame (0x00467425-0x004674A1): with no box yet, left as it is; past `reach` of `eye`
    /// (a NaN reach is past it) and with a sized box, out; otherwise in, and a box whose corners differ has a size.
    pub fn turn_fade(&mut self, fade: &mut DistanceFade, eye: Vec3, reach: f32) {
        if !self.boxed {
            self.sizeless = true;
            return;
        }
        let near = self.bounds.distance_squared(eye) < reach * reach;
        if !self.sizeless && !near {
            fade.fade_out();
            return;
        }
        fade.fade_in();
        if self.bounds.max != self.bounds.min {
            self.sizeless = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fade of `amount`, turned `direction`, shown.
    fn fade_at(amount: f32, direction: f32) -> DistanceFade {
        let turn = if direction > 0.0 {
            Turn::In
        } else if direction < 0.0 {
            Turn::Out
        } else {
            Turn::Still
        };
        DistanceFade {
            amount,
            turn,
            hidden: false,
        }
    }

    /// The ways a fade is turned, as the tests write them.
    const FADING_IN: f32 = 1.0;
    const FADING_OUT: f32 = -1.0;

    /// A box from its least corner to its greatest.
    fn box_of(min: [f32; 3], max: [f32; 3]) -> EmitterBox {
        EmitterBox {
            min: Vec3::from_array(min),
            max: Vec3::from_array(max),
        }
    }

    /// Bounds with `bounds` as its box, boxed, and bit 7 as given.
    fn boxed(bounds: EmitterBox, sizeless: bool) -> EmitterBounds {
        EmitterBounds {
            bounds,
            boxed: true,
            sizeless,
            ..EmitterBounds::default()
        }
    }

    /// `Math::AABB::DistanceSquared` 0x004D2D30: 0 inside the box or on it, else the squares of each axis's part past
    /// the box summed: past one face, one square; past a corner, three.
    #[test]
    fn the_distance_to_a_box_is_from_its_nearest_point() {
        let b = box_of([0.0, 0.0, 0.0], [2.0, 2.0, 2.0]);
        assert_eq!(b.distance_squared(Vec3::new(1.0, 1.0, 1.0)), 0.0);
        assert_eq!(b.distance_squared(Vec3::new(2.0, 0.0, 1.0)), 0.0);
        assert_eq!(b.distance_squared(Vec3::new(5.0, 1.0, 1.0)), 9.0);
        assert_eq!(b.distance_squared(Vec3::new(1.0, -4.0, 1.0)), 16.0);
        assert_eq!(b.distance_squared(Vec3::new(-1.0, -1.0, 3.0)), 3.0);
    }

    /// `Math::AABB::DistanceSquared` 0x004D2D30, 0x004D2DC5-0x004D2DC8 and 0x004D2DEA-0x004D2DED: an unordered compare
    /// takes neither the far-face nor the near-face branch, so a NaN axis of the point adds 0 and the other axes still
    /// count; a box with a NaN corner on an axis adds 0 for that axis too.
    #[test]
    fn a_nan_axis_adds_nothing_to_the_distance_to_a_box() {
        let b = box_of([0.0, 0.0, 0.0], [2.0, 2.0, 2.0]);
        assert_eq!(b.distance_squared(Vec3::new(f32::NAN, 1.0, 1.0)), 0.0);
        assert_eq!(b.distance_squared(Vec3::new(f32::NAN, 5.0, 1.0)), 9.0);
        assert_eq!(b.distance_squared(Vec3::new(1.0, f32::NAN, -4.0)), 16.0);
        let open = box_of([0.0, 0.0, 0.0], [f32::NAN, 2.0, 2.0]);
        assert_eq!(open.distance_squared(Vec3::new(50.0, 1.0, 5.0)), 9.0);
    }

    /// The constructor's seed (0x0054203D-0x00542090, +/- `s_infinity`): the first point grown in is the whole box, and
    /// each later one only widens it.
    #[test]
    fn the_empty_box_grown_by_a_point_is_that_point() {
        let p = Vec3::new(1.0, -2.0, 3.0);
        assert_eq!(EmitterBox::EMPTY.grown(p), box_of([1.0, -2.0, 3.0], [1.0, -2.0, 3.0]));
        let b = EmitterBox::EMPTY.grown(p).grown(Vec3::new(0.0, 4.0, 3.0));
        assert_eq!(b, box_of([0.0, -2.0, 3.0], [1.0, 4.0, 3.0]));
        assert_eq!(b.padded(0.5), box_of([-0.5, -2.5, 2.5], [1.5, 4.5, 3.5]));
    }

    /// `SpawnSplat` 0x005405E0 (0x0054105A-0x005410F1): a splat's vertices grow the splat box, never shrunk, and the
    /// emitter's box is that box unpadded, boxed.
    #[test]
    fn a_splat_spawned_makes_the_splats_box_the_emitters() {
        let mut bounds = EmitterBounds::default();
        bounds.splat_spawned([Vec3::new(0.0, 0.0, 1.0), Vec3::new(2.0, 1.0, 1.0)]);
        assert!(bounds.boxed);
        assert_eq!(bounds.bounds, box_of([0.0, 0.0, 1.0], [2.0, 1.0, 1.0]));
        bounds.splat_spawned([Vec3::new(-1.0, 0.5, 1.0)]);
        assert_eq!(bounds.splats, box_of([-1.0, 0.0, 1.0], [2.0, 1.0, 1.0]));
        assert_eq!(bounds.bounds, bounds.splats);
    }

    /// UpdateEmitters 0x00467380, 0x00467425-0x0046742C and 0x0046757D: an emitter with no box yet is neither turned in
    /// nor out however far it is, so it keeps the fade it has; bit 7 is set.
    #[test]
    fn an_emitter_with_no_box_keeps_its_fade_however_far() {
        let mut bounds = EmitterBounds {
            sizeless: false,
            ..EmitterBounds::default()
        };
        let mut fade = fade_at(1.0, 0.0);
        bounds.turn_fade(&mut fade, Vec3::new(1000.0, 0.0, 0.0), 10.0);
        fade.update_distance_fade(0.0625);
        assert_eq!(fade, fade_at(1.0, 0.0));
        assert!(bounds.sizeless);
    }

    /// UpdateEmitters 0x00467380, 0x00467444-0x0046744B: with bit 7 set, a boxed emitter is turned in with no distance
    /// measured, and a box of some size clears the bit (0x004674A1-0x004674BB), so the next frame measures it.
    #[test]
    fn a_newly_boxed_emitter_fades_in_once_and_is_measured_after() {
        let far = Vec3::new(100.0, 0.0, 0.0);
        let mut bounds = boxed(box_of([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]), true);
        let mut fade = fade_at(0.5, FADING_OUT);
        bounds.turn_fade(&mut fade, far, 10.0);
        assert_eq!(fade, fade_at(0.5, FADING_IN));
        assert!(!bounds.sizeless);
        bounds.turn_fade(&mut fade, far, 10.0);
        assert_eq!(fade, fade_at(0.5, FADING_OUT));
    }

    /// UpdateEmitters 0x00467380, 0x00467457: the distance is to the emitter's box, not its place: an eye nearer than
    /// the reach to the box's near face fades it in though the box's centre is past the reach; at the reach exactly it
    /// fades out (`FCOMPP`, C3, 0x00467486).
    #[test]
    fn the_fade_measures_from_the_eye_to_the_emitters_box() {
        let b = box_of([10.0, 0.0, 0.0], [20.0, 1.0, 1.0]);
        let mut bounds = boxed(b, false);
        let mut fade = fade_at(0.5, 0.0);
        bounds.turn_fade(&mut fade, Vec3::ZERO, 12.0);
        assert_eq!(fade, fade_at(0.5, FADING_IN));
        let mut fade = fade_at(0.5, 0.0);
        bounds.turn_fade(&mut fade, Vec3::new(0.0, 0.5, 0.5), 10.0);
        assert_eq!(fade, fade_at(0.5, FADING_OUT));
    }

    /// UpdateEmitters 0x00467380, 0x004674A1-0x004674AB: a box with its corners equal leaves bit 7 set, so such an
    /// emitter is turned in however far it is, every frame.
    #[test]
    fn an_emitter_whose_box_is_a_point_always_fades_in() {
        let mut bounds = boxed(box_of([5.0, 5.0, 5.0], [5.0, 5.0, 5.0]), true);
        for _ in 0..2 {
            let mut fade = fade_at(0.5, FADING_OUT);
            bounds.turn_fade(&mut fade, Vec3::new(1000.0, 0.0, 0.0), 10.0);
            assert_eq!(fade, fade_at(0.5, FADING_IN));
            assert!(bounds.sizeless);
        }
    }

    /// UpdateEmitters 0x00467380, 0x004673B4-0x004673C9: a frame's step over [`MOST_FADE_STEP`] moves the fade by
    /// `MOST_FADE_STEP`; one at or under it moves the fade by itself.
    #[test]
    fn the_fade_step_is_cut_to_the_most_only_past_it() {
        let near = Vec3::new(0.5, 0.5, 0.5);
        let mut bounds = boxed(box_of([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]), false);
        for (dt, amount) in [(0.25, 0.6), (0.1, 0.6), (0.0625, 0.5625)] {
            let mut fade = fade_at(0.5, FADING_IN);
            bounds.update_emitters(&mut fade, dt, near, 10.0);
            assert_eq!(fade, fade_at(amount, FADING_IN), "{dt}");
        }
    }

    /// UpdateEmitters 0x00467380, 0x00467420 before 0x00467576: the fade moves the way the frame before turned it, and
    /// only then is it turned for the next frame; an emitter that has just gone past its reach still gains this frame.
    #[test]
    fn the_fade_moves_before_it_is_turned() {
        let mut bounds = boxed(box_of([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]), false);
        let mut fade = fade_at(0.5, FADING_IN);
        bounds.update_emitters(&mut fade, 0.0625, Vec3::new(100.0, 0.0, 0.0), 10.0);
        assert_eq!(fade, fade_at(0.5625, FADING_OUT));
    }

    /// UpdateEmitters 0x00467380 compares squared distances strictly (0x00467466-0x00467486).
    /// A NaN reach turns a sized emitter out; a NaN axis of the eye adds nothing to the distance (0x004D2D30), so an
    /// eye inside the box on its other axes is within reach.
    #[test]
    fn only_an_eye_within_reach_turns_a_sized_emitter_in() {
        for (eye_x, reach, before, after) in [
            (50.0, 10.0, FADING_IN, FADING_OUT),
            (f32::NAN, 10.0, FADING_OUT, FADING_IN),
            (0.5, f32::NAN, FADING_IN, FADING_OUT),
            (3.5, 3.0, FADING_OUT, FADING_IN),
        ] {
            let mut bounds = boxed(box_of([0.0; 3], [1.0; 3]), false);
            let mut fade = fade_at(0.5, before);
            bounds.turn_fade(&mut fade, Vec3::new(eye_x, 0.5, 0.5), reach);
            assert_eq!(fade, fade_at(0.5, after), "eye {eye_x}, reach {reach}");
            assert!(!bounds.sizeless);
        }
    }

    /// UpdateEmitters 0x00467380, `Vector3::NotEquals` 0x004D4EF0 at 0x004674A1: corners that differ in one component
    /// only are unequal, so bit 7 is cleared.
    #[test]
    fn a_box_flat_on_two_axes_clears_bit_7() {
        let mut bounds = boxed(box_of([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]), true);
        let mut fade = fade_at(0.5, FADING_OUT);
        bounds.turn_fade(&mut fade, Vec3::new(100.0, 0.0, 0.0), 10.0);
        assert_eq!(fade, fade_at(0.5, FADING_IN));
        assert!(!bounds.sizeless);
    }

    /// A fade of `amount`, turned `direction`, hidden.
    fn hidden_at(amount: f32, direction: f32) -> DistanceFade {
        DistanceFade {
            hidden: true,
            ..fade_at(amount, direction)
        }
    }

    /// FadeOut 0x0053DCB0 and FadeIn 0x0053DCD0 continue in the same direction over successive steps.
    #[test]
    fn the_fade_keeps_moving_by_each_frame_step() {
        for (amount, start, direction, first, second) in [
            (
                1.0,
                DistanceFade::fade_out as fn(&mut DistanceFade),
                FADING_OUT,
                0.9375,
                0.90625,
            ),
            (0.0, DistanceFade::fade_in, FADING_IN, 0.0625, 0.09375),
        ] {
            let mut fade = fade_at(amount, 0.0);
            start(&mut fade);
            fade.update_distance_fade(0.0625);
            assert_eq!(fade, fade_at(first, direction));
            fade.update_distance_fade(0.03125);
            assert_eq!(fade, fade_at(second, direction));
        }
    }

    /// UpdateDistanceFade 0x0053F070 clamps an overshoot before the next reversal.
    #[test]
    fn a_fade_reverses_from_the_endpoint_after_overshooting() {
        for (mut fade, endpoint, reverse, next) in [
            (
                fade_at(0.984375, FADING_IN),
                fade_at(1.0, 0.0),
                DistanceFade::fade_out as fn(&mut DistanceFade),
                0.9375,
            ),
            (
                fade_at(0.015625, FADING_OUT),
                hidden_at(0.0, 0.0),
                DistanceFade::fade_in,
                0.0625,
            ),
        ] {
            fade.update_distance_fade(0.0625);
            assert_eq!(fade, endpoint);
            reverse(&mut fade);
            fade.update_distance_fade(0.0625);
            assert_eq!(fade.amount, next);
        }
    }

    /// `UpdateDistanceFade` 0x0053F070: (the fade before, the step, the fade after), each case named beside it.
    #[test]
    fn update_distance_fade_moves_the_fade_the_way_it_is_turned() {
        let still = |amount| fade_at(amount, 0.0);
        let cases = [
            (fade_at(0.25, FADING_IN), 0.5, fade_at(0.75, FADING_IN)), // turned in, it gains the step below full
            (fade_at(0.75, FADING_IN), 0.5, still(FULL_FADE)),         // past full it is full and still
            (fade_at(0.984375, FADING_IN), 0.0625, still(FULL_FADE)),  // past full by less than a step
            (fade_at(0.5, FADING_IN), 0.5, still(FULL_FADE)),          // at full exactly
            (fade_at(FULL_FADE, FADING_IN), 0.25, still(FULL_FADE)),   // already full, it gains nothing
            (hidden_at(0.0, FADING_IN), 0.25, fade_at(0.25, FADING_IN)), // turned in, it is shown
            (hidden_at(FULL_FADE, FADING_IN), 0.25, still(FULL_FADE)), // shown even when already full
            (hidden_at(0.0, FADING_IN), 0.0, fade_at(0.0, FADING_IN)), // shown with no time gone
            (fade_at(0.75, FADING_OUT), 0.5, fade_at(0.25, FADING_OUT)), // turned out, it loses the step above 0
            (fade_at(0.25, FADING_OUT), 0.5, hidden_at(0.0, 0.0)),     // past 0 it is 0, still and hidden
            (fade_at(0.015625, FADING_OUT), 0.0625, hidden_at(0.0, 0.0)), // past 0 by less than a step
            (fade_at(0.5, FADING_OUT), 0.5, hidden_at(0.0, 0.0)),      // at 0 exactly
            (fade_at(0.0, FADING_OUT), 0.25, hidden_at(0.0, 0.0)),     // already at 0, it loses nothing and is hidden
            (still(0.5), 0.25, still(0.5)),                            // still between
            (still(0.0), 0.25, still(0.0)),                            // still at 0
            (still(FULL_FADE), 0.25, still(FULL_FADE)),                // still at full
            (hidden_at(0.0, 0.0), 0.25, hidden_at(0.0, 0.0)),          // still and hidden at 0
            (hidden_at(0.5, 0.0), 0.25, hidden_at(0.5, 0.0)),          // still and hidden between
        ];
        for (case, (before, dt, after)) in cases.into_iter().enumerate() {
            let mut fade = before;
            fade.update_distance_fade(dt);
            assert_eq!(fade, after, "case {case}");
        }
    }

    /// `FadeIn` 0x0053DCD0 turns a fade in only below full, `FadeOut` 0x0053DCB0 out only above 0; one at the end it
    /// would move toward stays still.
    #[test]
    fn fade_in_and_fade_out_turn_only_a_fade_with_room() {
        for amount in [0.0, 0.5] {
            let mut fade = fade_at(amount, 0.0);
            fade.fade_in();
            assert_eq!(fade, fade_at(amount, FADING_IN));
        }
        for amount in [0.5, FULL_FADE] {
            let mut fade = fade_at(amount, 0.0);
            fade.fade_out();
            assert_eq!(fade, fade_at(amount, FADING_OUT));
        }
        let mut full = fade_at(FULL_FADE, 0.0);
        full.fade_in();
        assert_eq!(full, fade_at(FULL_FADE, 0.0));
        let mut empty = fade_at(0.0, 0.0);
        empty.fade_out();
        assert_eq!(empty, fade_at(0.0, 0.0));
    }

    #[test]
    fn each_frame_steps_the_way_the_frame_before_turned_the_fade() {
        // UpdateEmitters 0x00467380 steps before it turns. Cross the threshold both ways.
        let mut fade = DistanceFade::default();
        let mut bounds = boxed(box_of([0.0; 3], [1.0; 3]), false);
        assert_eq!(fade, fade_at(1.0, 0.0));
        for (eye, expected) in [
            (Vec3::new(20.0, 0.0, 0.0), fade_at(1.0, FADING_OUT)),
            (Vec3::ZERO, fade_at(0.9375, FADING_IN)),
            (Vec3::ZERO, fade_at(1.0, 0.0)),
        ] {
            bounds.update_emitters(&mut fade, 0.0625, eye, 10.0);
            assert_eq!(fade, expected, "{eye:?}");
        }
    }

    #[test]
    fn a_hidden_emitter_stays_hidden_until_the_step_after_it_is_turned_in() {
        // Faded out: hidden and still, so a fade out no longer turns it (FadeOut 0x0053DCB0 needs a fade above 0).
        let mut fade = fade_at(0.25, FADING_OUT);
        fade.update_distance_fade(0.25);
        fade.fade_out();
        assert_eq!(fade, hidden_at(0.0, 0.0));
        // The frame it comes near: the step finds it still, so it is hidden yet; then it is turned in.
        fade.update_distance_fade(0.25);
        fade.fade_in();
        assert_eq!(fade, hidden_at(0.0, FADING_IN));
        // The next frame's step shows it.
        fade.update_distance_fade(0.25);
        assert_eq!(fade, fade_at(0.25, FADING_IN));
    }
}
