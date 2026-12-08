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
    /// 0x004D2D30).
    pub fn distance_squared(&self, p: Vec3) -> f32 {
        let centre = (self.min + self.max).divide_scalar(2.0);
        let half = (self.max - self.min).divide_scalar(2.0);
        let d = p - centre;
        let past = |d: f32, h: f32| {
            if d <= h {
                if d < -h { (h + d) * (h + d) } else { 0.0 }
            } else {
                (d - h) * (d - h)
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
    /// (a NaN distance is past it) and with a sized box, out; otherwise in, and a box whose corners differ has a size.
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
        let mut fade = fade_at(0.5, FADING_IN);
        bounds.update_emitters(&mut fade, 0.25, near, 10.0);
        assert_eq!(fade, fade_at(0.5 + MOST_FADE_STEP, FADING_IN));
        let mut fade = fade_at(0.5, FADING_IN);
        bounds.update_emitters(&mut fade, MOST_FADE_STEP, near, 10.0);
        assert_eq!(fade, fade_at(0.5 + MOST_FADE_STEP, FADING_IN));
        let mut fade = fade_at(0.5, FADING_IN);
        bounds.update_emitters(&mut fade, 0.0625, near, 10.0);
        assert_eq!(fade, fade_at(0.5625, FADING_IN));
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

    /// UpdateEmitters 0x00467380, 0x00467486 to 0x00467576: a boxed emitter with bit 7 clear past its reach is turned
    /// out and bit 7 stays clear (no `Umbra::Object::set` on that path).
    #[test]
    fn an_emitter_past_its_reach_is_turned_out_and_keeps_bit_7() {
        let mut bounds = boxed(box_of([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]), false);
        let mut fade = fade_at(0.5, FADING_IN);
        bounds.turn_fade(&mut fade, Vec3::new(50.0, 0.5, 0.5), 10.0);
        assert_eq!(fade, fade_at(0.5, FADING_OUT));
        assert!(!bounds.sizeless);
    }

    /// UpdateEmitters 0x00467380, `FCOMPP` at 0x0046747F and `JNZ` on C0|C3 at 0x00467486: an unordered compare (a NaN
    /// distance or reach) turns the emitter out.
    #[test]
    fn a_nan_distance_or_reach_turns_the_emitter_out() {
        let mut bounds = boxed(box_of([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]), false);
        let mut fade = fade_at(0.5, FADING_IN);
        bounds.turn_fade(&mut fade, Vec3::new(f32::NAN, 0.5, 0.5), 10.0);
        assert_eq!(fade, fade_at(0.5, FADING_OUT));
        let mut fade = fade_at(0.5, FADING_IN);
        bounds.turn_fade(&mut fade, Vec3::new(0.5, 0.5, 0.5), f32::NAN);
        assert_eq!(fade, fade_at(0.5, FADING_OUT));
    }

    /// UpdateEmitters 0x00467380, 0x00467466-0x00467473: the reach is squared before it is compared with the squared
    /// distance: 2.5 m past the box (6.25 squared) is within a reach of 3 m (9).
    #[test]
    fn the_reach_is_squared_against_the_squared_distance() {
        let mut bounds = boxed(box_of([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]), false);
        let mut fade = fade_at(0.5, FADING_OUT);
        bounds.turn_fade(&mut fade, Vec3::new(3.5, 0.5, 0.5), 3.0);
        assert_eq!(fade, fade_at(0.5, FADING_IN));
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

    /// `FadeOut` 0x0053DCB0 then `UpdateDistanceFade` 0x0053F070 over two frames: a fade turned out from full loses
    /// each frame's step in turn.
    #[test]
    fn an_emitter_past_its_reach_fades_out_by_the_frame_step() {
        let mut fade = fade_at(1.0, 0.0);
        fade.fade_out();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade, fade_at(0.9375, FADING_OUT));
        fade.update_distance_fade(0.03125);
        assert_eq!(fade, fade_at(0.90625, FADING_OUT));
    }

    /// `FadeIn` 0x0053DCD0 then `UpdateDistanceFade` 0x0053F070 over two frames: a fade turned in from 0 gains each
    /// frame's step in turn.
    #[test]
    fn an_emitter_within_its_reach_fades_in_by_the_frame_step() {
        let mut fade = fade_at(0.0, 0.0);
        fade.fade_in();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade, fade_at(0.0625, FADING_IN));
        fade.update_distance_fade(0.03125);
        assert_eq!(fade, fade_at(0.09375, FADING_IN));
    }

    /// `UpdateDistanceFade` 0x0053F070: a fade in past 1 ends at exactly 1, still, so a `FadeOut` (0x0053DCB0) after it
    /// starts from 1.
    #[test]
    fn a_fade_in_past_1_ends_at_exactly_1() {
        let mut fade = fade_at(0.984375, FADING_IN);
        fade.update_distance_fade(0.0625);
        assert_eq!(fade, fade_at(1.0, 0.0));
        // Then it is let back out from 1, not from above it.
        fade.fade_out();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade.amount, 0.9375);
    }

    /// `UpdateDistanceFade` 0x0053F070: a fade out past 0 ends at exactly 0, still, so a `FadeIn` (0x0053DCD0) after it
    /// starts from 0.
    #[test]
    fn a_fade_out_past_0_ends_at_exactly_0() {
        let mut fade = fade_at(0.015625, FADING_OUT);
        fade.update_distance_fade(0.0625);
        assert_eq!((fade.amount, fade.turn), (0.0, Turn::Still));
        // Then it is let back in from 0, not from below it.
        fade.fade_in();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade.amount, 0.0625);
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
        // UpdateEmitters steps, then turns (0x00467420 before 0x0046748E or 0x00467576).
        let mut fade = DistanceFade::default();
        assert_eq!(fade, fade_at(FULL_FADE, 0.0), "a new emitter is full, still and shown");
        // Frame 1, far: the step finds it still, then it is turned out.
        fade.update_distance_fade(0.25);
        fade.fade_out();
        assert_eq!(
            fade,
            fade_at(FULL_FADE, FADING_OUT),
            "not moved on the frame it is turned"
        );
        // Frame 2, near: the step follows frame 1's turn, then it is turned in.
        fade.update_distance_fade(0.25);
        fade.fade_in();
        assert_eq!(fade, fade_at(0.75, FADING_IN));
        // Frame 3, near: it gains, stops at full, and a fade in leaves it still.
        fade.update_distance_fade(0.25);
        fade.fade_in();
        assert_eq!(fade, fade_at(FULL_FADE, 0.0));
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
