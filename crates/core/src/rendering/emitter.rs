//! An emitter's births a step (`GraphicsStructures::ObjectNodeEmitter::ComputeSpawnCount`, 0x0053EC80), as a pure rule:
//! how many particles it spawns, from its kind, its birth rate and range, its carry and its burst's arming.

pub mod birth;
pub mod blueprint;
pub mod fill;
pub mod sim;
pub mod splats;
pub mod step;
#[cfg(test)]
mod test_frames;

use crate::math::Vec3;
/// The draws the spawn count makes, on the emitter's stream (0x00C31994).
pub trait SpawnDraws {
    /// `RandomSignedUnitFloat` (0x0053DF30): -1 to 1, [`random_signed_unit_float`] of the stream's next bits.
    fn signed_unit(&mut self) -> f32;
    /// `RandomUnitFloat` (0x0053DEF0): 0 to 1, [`random_unit_float`] of the stream's next bits.
    fn unit(&mut self) -> f32;
}

/// What the spawn count reads of its emitter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnRates {
    /// The emitter's kind (+0x414): 0 at its birth rate, 1 a burst; any other spawns nothing.
    pub kind: u32,
    /// Births by the metre moved, not by the second (the blueprint's +0x130 bit 4).
    pub per_metre: bool,
    /// The birth rate (+0x33C).
    pub birth_rate: f32,
    /// The birth rate's range (+0x340).
    pub birth_rate_range: f32,
}

/// `RandomSignedUnitFloat`'s offset (the double at 0x00ADE218, taken off at 0x0053DF5A).
const SIGNED_UNIT_OFFSET: f64 = 1.0;

/// `RandomSignedUnitFloat` (0x0053DF30) of the stream's next 15 bits (0 to 32767): the bits times 2 / 32767 less 1 as
/// the x87 carries them, rounded to a float once, at the store (0x0053DF60). -1 to 1.
pub fn random_signed_unit_float(bits: u32) -> f32 {
    (f64::from(bits) * crate::random::SIGNED_UNIT_SCALE - SIGNED_UNIT_OFFSET) as f32
}

/// `RandomUnitFloat` (0x0053DEF0) of the stream's next 15 bits (0 to 32767): the bits times 1 / 32767 as the x87
/// carries them, rounded to a float at the store (0x0053DF1A). 0 to 1.
pub fn random_unit_float(bits: u32) -> f32 {
    (f64::from(bits) * crate::random::UNIT_SCALE) as f32
}

/// 2^32, added to a negative count read as unsigned (the float at 0x00AE095C).
const UNSIGNED_SPAN: f64 = 4_294_967_296.0;

/// `CVTTSS2SI`: truncated toward zero, and a NaN or a value out of the `i32` range the indefinite integer, `i32::MIN`.
fn cvttss2si(x: f32) -> i32 {
    if x.is_nan() || !(-2_147_483_648.0..2_147_483_648.0).contains(&x) {
        i32::MIN
    } else {
        x as i32
    }
}

/// `GraphicsStructures::ObjectNodeEmitter::ComputeSpawnCount` (0x0053EC80): the particles an emitter spawns this step,
/// `movement` being its move over the step and `dt` the step (a negative one taken as 0).
///
/// - A burst (kind 1) armed by an event spawns `rate + signed * range`, truncated, and is disarmed; unarmed, or of a
///   kind other than 0 or 1, nothing, the carry untouched.
/// - Kind 0 with a birth rate of 0 or less (or NaN) spawns nothing and clears the carry (0x0053EE0D).
/// - By the metre: the carry gains the move's length, a rate `rate + signed * range` is drawn and, above 0, the carry
///   times it is spawned, truncated, and the carry loses what was spawned over the rate; at 0 or less nothing.
/// - By the second with a range: `(rate + signed * range) * dt` spawns that many, truncated, at 1 or more; below 1,
///   one with that chance (`unit` at or under it).
/// - By the second with no range: the carry gains `dt` and the carry times the rate is spawned, truncated; once any
///   is, the carry is cleared, remainder and all.
///
/// The count is the exe's `int`: a NaN or overflowing product gives `i32::MIN`. `Math::FastSqrt` (0x0052CFF0) is
/// `RSQRTSS` with one Newton step, the processor's estimate and so a few ulps from the exact root, which is used here;
/// the x87's chains are kept in `f64`, rounded where the exe stores a float.
pub fn compute_spawn_count(
    rates: &SpawnRates,
    carry: &mut f32,
    armed: &mut bool,
    movement: Vec3,
    dt: f32,
    draws: &mut impl SpawnDraws,
) -> i32 {
    let dt = if dt < 0.0 { 0.0 } else { dt };
    let rate = rates.birth_rate;
    let range = rates.birth_rate_range;
    let drawn = |s: f32| f64::from(s) * f64::from(range) + f64::from(rate);
    match rates.kind {
        0 => {}
        1 if *armed => {
            let s = draws.signed_unit();
            *armed = false;
            return cvttss2si(drawn(s) as f32);
        }
        _ => return 0,
    }
    // 0x0053ECAB: a NaN rate falls with one of 0 or less.
    if rate <= 0.0 || rate.is_nan() {
        *carry = 0.0;
        return 0;
    }
    if rates.per_metre {
        let [x, y, z] = movement.to_array().map(f64::from);
        // 0x0053ECDE-0x0053ECEE: x's and y's squares summed, then z's added, stored as a float.
        let squared = (x * x + y * y + z * z) as f32;
        // FastSqrt answers 0 at 0 or less; a sum of squares is never below 0.
        let length = if squared > 0.0 || squared.is_nan() {
            squared.sqrt()
        } else {
            0.0
        };
        *carry += length;
        let r = drawn(draws.signed_unit()) as f32;
        // 0x0053ED2E: 0 or less, or NaN, spawns nothing and keeps the carry.
        if r <= 0.0 || r.is_nan() {
            return 0;
        }
        let n = cvttss2si((f64::from(*carry) * f64::from(r)) as f32);
        let spawned = if n < 0 {
            f64::from(n) + UNSIGNED_SPAN
        } else {
            f64::from(n)
        };
        *carry = (f64::from(*carry) - spawned / f64::from(r)) as f32;
        return n;
    }
    // 0x0053ED81: a range of exactly 0 takes the carry; any other, NaN too, draws.
    if range != 0.0 || range.is_nan() {
        let x = (drawn(draws.signed_unit()) * f64::from(dt)) as f32;
        // 0x0053EDA9: 1 or more, or NaN, is truncated.
        if x >= 1.0 || x.is_nan() {
            return cvttss2si(x);
        }
        return if x < draws.unit() { 0 } else { 1 };
    }
    *carry = (f64::from(*carry) + f64::from(dt)) as f32;
    let n = cvttss2si((f64::from(*carry) * f64::from(rate)) as f32);
    if n != 0 {
        *carry = 0.0;
    }
    n
}

/// The static friction every physics emitter's material is given (the float at 0x00AE7104, stored at 0x00550440).
pub const PARTICLE_STATIC_FRICTION: f32 = 0.5;

/// The contact material a physics emitter's particles are made of (`Physics::MaterialPrototype`, 0x0081CCF0, its first
/// three floats).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleMaterial {
    /// The emitter's friction (+0x3E4, the blueprint's +0x2A8; the prototype's +0x0).
    pub dynamic_friction: f32,
    /// [`PARTICLE_STATIC_FRICTION`], whatever the emitter (the prototype's +0x4).
    pub static_friction: f32,
    /// The emitter's bounciness (+0x3E0, the blueprint's +0x2A4; the prototype's +0x8).
    pub restitution: f32,
}

/// `GraphicsStructures::ObjectNodeEmitterSprite<SpriteParticle>::RegisterPhysics` (0x00550370), which a linked sprite
/// emitter shares: a physics emitter (the blueprint's +0x130 bit 0) registers a material of its friction, a static
/// friction of 0.5 and its bounciness with the physics world (slot +0x44); any other registers none. The material's
/// name, the emitter's own or "ObjectNodeEmitterSprite_%d" of its address where it has none, is plumbing.
pub fn register_physics(is_physics_emitter: bool, bounciness: f32, friction: f32) -> Option<ParticleMaterial> {
    is_physics_emitter.then_some(ParticleMaterial {
        dynamic_friction: friction,
        static_friction: PARTICLE_STATIC_FRICTION,
        restitution: bounciness,
    })
}

/// `GraphicsStructures::SpriteParticle::ApplyMovementSpread` (0x0057C340): a particle's velocity turned now and then.
/// Each update draws `unit` (0 to 1); only with the delay times the step (a float) at or above it (a NaN is neither,
/// and leaves the velocity: the `FCOMPP`'s C0 at 0x0057C397-0x0057C39E) is the velocity turned
/// about the particle's `first` axis by `signed * spread[0]`, then about its `second` by `signed * spread[1]`
/// ([`Vec3::rotate_about_axis`], the axes as they are), each turn and its draw made only for
/// a spread other than 0 (NaN included, 0x0057C3E5-0x0057C3ED, 0x0057C45B-0x0057C463). Each angle is the draw times the
/// spread, rounded to a float (0x0057C42C-0x0057C437).
pub fn apply_movement_spread(
    velocity: Vec3,
    first: Vec3,
    second: Vec3,
    delay: f32,
    spread: [f32; 2],
    dt: f32,
    draws: &mut impl SpawnDraws,
) -> Vec3 {
    let chance = draws.unit();
    // 0x0057C389-0x0057C39E: the delay's share of the step below the draw, or unordered with it, leaves the velocity
    // alone.
    let share = (f64::from(delay) * f64::from(dt)) as f32;
    if share.partial_cmp(&chance).is_none_or(std::cmp::Ordering::is_lt) {
        return velocity;
    }
    let mut v = velocity;
    for (axis, spread) in [(first, spread[0]), (second, spread[1])] {
        if spread != 0.0 {
            let angle = (f64::from(draws.signed_unit()) * f64::from(spread)) as f32;
            v = v.rotate_about_axis(axis, angle);
        }
    }
    v
}

/// How far off the contact a landed physics particle is put, along the reversed contact normal (the double at 0x00AE7FF0,
/// 0x005543E6).
const CONTACT_OFFSET: f64 = 0.01;

/// `GraphicsStructures::PhysicsSpriteParticle::OnContact` (0x00554280): where a physics particle that touched something
/// lands, which its splat is spawned at (SpawnSplat 0x005405E0 reads the particle's place alone). It is the contact
/// point plus the reversed contact `normal` times 0.01, each product rounded to a float (0x005543DB-0x00554413). The
/// point and the normal are the caller's (BeginUpdate 0x0046E040, a contact record's +0x08 and +0x14).
///
/// Left: the mark to splat (+0x75, 0x0055428D) is the caller's here (the app ages the particle out and keeps the
/// landing). The turn of the particle's axes (+0x40, +0x50) and facing (+0x60) to the reversed normal
/// (0x00554291-0x005543D3) is never seen: the next UpdateParticles splats and removes the marked particle
/// (0x00552486-0x0055249A) before any fill. The w lane the `ADDPS` at 0x00554410 also sums has no reader. The actor's
/// release (ReleasePhysicsActor 0x00553F60, 0x0055441A) has no actor to free: a physics particle here is a sweep.
pub fn on_contact(point: Vec3, normal: Vec3) -> Vec3 {
    let offset = |n: f32| (f64::from(-n) * CONTACT_OFFSET) as f32;
    point + Vec3::new(offset(normal.x), offset(normal.y), offset(normal.z))
}

/// The engine's export tags (core's effect::Parameter) the clips drive.
pub mod tag {
    pub const ROTATION: u32 = 0;
    pub const TRANSLATION: u32 = 1;
    pub const GOB_ROTATION: u32 = 4;
    pub const GOB_TRANSLATION: u32 = 5;
    pub const LIFE: u32 = 6;
    pub const LIFE_RANGE: u32 = 7;
    pub const BIRTH_RATE: u32 = 8;
    pub const BIRTH_RATE_RANGE: u32 = 9;
    pub const INITIAL_SPEED: u32 = 10;
    pub const INITIAL_SPEED_RANGE: u32 = 11;
    pub const ACCELERATION: u32 = 12;
    pub const GRAVITY: u32 = 13;
    pub const ROTATION_SPEED: u32 = 14;
    pub const ROTATION_SPEED_RANGE: u32 = 15;
    pub const SPAWN_SPREAD_X: u32 = 16;
    pub const SPAWN_SPREAD_Y: u32 = 17;
    pub const MOVEMENT_SPREAD_X: u32 = 18;
    pub const MOVEMENT_SPREAD_Y: u32 = 19;
    pub const MOVEMENT_DELAY: u32 = 20;
    pub const SCALE_RANGE: u32 = 21;
    pub const TARGET_ATTRACTION: u32 = 22;
    pub const TARGET_RADIUS: u32 = 23;
    pub const COLOUR_MULTIPLIER: u32 = 28;
    pub const SCALE_X_MULTIPLIER: u32 = 29;
    pub const SCALE_Y_MULTIPLIER: u32 = 30;
    pub const LIGHT_COLOUR: u32 = 24;
    pub const LIGHT_RADIUS: u32 = 25;
    /// The node's own scale (node +0x110; GetExportValue 0x0055DBE0, DAOLib SCENE.md section 9).
    pub const SCALE: u32 = 27;
    pub const ROTATIONAL_ACCELERATION: u32 = 31;
    pub const WORLD_AXIS_ACCELERATION: u32 = 32;
    pub const REMOTE_TINT: u32 = crate::rendering::remote_material::REMOTE_TINT_CHANNEL;
    pub const REMOTE_FALLOFF: u32 = crate::rendering::remote_material::REMOTE_FALLOFF_CHANNEL;
    pub const REMOTE_ALPHA: u32 = crate::rendering::remote_material::REMOTE_ALPHA_CHANNEL;
    pub const SPLAT_COLOUR_MULTIPLIER: u32 = 37;
    /// The bounding box's lower corner (`MinBBox`: 0x0055D80C).
    pub const MIN_BBOX: u32 = 2;
    /// The bounding box's upper corner (`MaxBBox`: 0x0055D823).
    pub const MAX_BBOX: u32 = 3;
    /// The GOB's scale (`GOBScale`: 0x0055D7F5).
    pub const GOB_SCALE: u32 = 26;
    /// A material's colour (`MaterialColor`: 0x0055DABE).
    pub const MATERIAL_COLOUR: u32 = 36;

    /// GraphicsStructures::GetExportValueId (0x0055D770): the tag an export's value name stands for, in any case; none
    /// (the exe's -1, 0x0055DAD9) for a name it does not know. Each name is tried in the exe's order, its tag the
    /// `MOV EAX` of its branch.
    pub fn get_export_value_id(name: &str) -> Option<u32> {
        const NAMES: [(&str, u32); 38] = [
            ("Rotation", ROTATION),                              // 0x0055D785
            ("Translation", TRANSLATION),                        // 0x0055D799
            ("Scale", SCALE),                                    // 0x0055D7B0
            ("GOBRotation", GOB_ROTATION),                       // 0x0055D7C7
            ("GOBTranslation", GOB_TRANSLATION),                 // 0x0055D7DE
            ("GOBScale", GOB_SCALE),                             // 0x0055D7F5
            ("MinBBox", MIN_BBOX),                               // 0x0055D80C
            ("MaxBBox", MAX_BBOX),                               // 0x0055D823
            ("Life", LIFE),                                      // 0x0055D83A
            ("LifeRange", LIFE_RANGE),                           // 0x0055D851
            ("Birthrate", BIRTH_RATE),                           // 0x0055D868
            ("BirthrateRange", BIRTH_RATE_RANGE),                // 0x0055D87F
            ("InitialSpeed", INITIAL_SPEED),                     // 0x0055D896
            ("InitialSpeedRange", INITIAL_SPEED_RANGE),          // 0x0055D8AD
            ("Acceleration", ACCELERATION),                      // 0x0055D8C4
            ("GravityMultiplier", GRAVITY),                      // 0x0055D8DB
            ("InitialRotationSpeed", ROTATION_SPEED),            // 0x0055D8F2
            ("InitialRotationSpeedRange", ROTATION_SPEED_RANGE), // 0x0055D909
            ("RotationalAcceleration", ROTATIONAL_ACCELERATION), // 0x0055D920
            ("SpawnSpreadX", SPAWN_SPREAD_X),                    // 0x0055D937
            ("SpawnSpreadY", SPAWN_SPREAD_Y),                    // 0x0055D94E
            ("MovementSpreadX", MOVEMENT_SPREAD_X),              // 0x0055D965
            ("MovementSpreadY", MOVEMENT_SPREAD_Y),              // 0x0055D97C
            ("InvMovementSpreadUpdateDelay", MOVEMENT_DELAY),    // 0x0055D993
            ("ScaleRange", SCALE_RANGE),                         // 0x0055D9AA
            ("TargetAttraction", TARGET_ATTRACTION),             // 0x0055D9C1
            ("TargetRadius", TARGET_RADIUS),                     // 0x0055D9D8
            ("AgeMapColorMultiplier", COLOUR_MULTIPLIER),        // 0x0055D9EF
            ("AgeMapScaleXMultiplier", SCALE_X_MULTIPLIER),      // 0x0055DA06
            ("AgeMapScaleYMultiplier", SCALE_Y_MULTIPLIER),      // 0x0055DA1D
            ("WorldAxisAcceleration", WORLD_AXIS_ACCELERATION),  // 0x0055DA34
            ("Color", LIGHT_COLOUR),                             // 0x0055DA4B
            ("Radius", LIGHT_RADIUS),                            // 0x0055DA62
            ("RemoteMaterialTintColor", REMOTE_TINT),            // 0x0055DA79
            ("RemoteMaterialFresnelFalloff", REMOTE_FALLOFF),    // 0x0055DA90
            ("RemoteMaterialAlpha", REMOTE_ALPHA),               // 0x0055DAA7
            ("MaterialColor", MATERIAL_COLOUR),                  // 0x0055DABE
            ("SplatColorMultiplier", SPLAT_COLOUR_MULTIPLIER),   // 0x0055DAD6: 0x26 - 1
        ];
        NAMES
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|&(_, id)| id)
    }
}

/// m2da_base's Visual Effects, vfx_base (the table `GetRowPriority` asks `GdaStore::FindTable` for, 0x007E9CB0).
pub const VISUAL_EFFECTS: i32 = 8;

/// The hash of the name of vfx_base's Priority, the immediate the exe hands the table's getter (0x007E9CC8).
pub const PRIORITY_HASH: u32 = 0x76E5_BBCB;

/// `CCVisualEffect::GetRowPriority` (0x007E9CA0): vfx_base's Priority of the row with this ID, read by the table's int
/// getter by row ID and column hash (its slot +0x28, `CALL EDX` at 0x007E9CD0, the one `GETHASHEDM2DAINT` 0x00654700
/// calls); 0, the value the answer starts at (0x007E9CA6), where the install has no such table (`JZ` at 0x007E9CB9) or
/// the getter writes none (no such row or column).
///
/// Left: the exe reaches its table store through the global at 0x00C1D090 (0x007E9CA1), and `FindTable` (0x004DF580)
/// loads a table's worksheet on its first use (0x004DF5FC); here the tables are the host's `Data`. The getter's own
/// answer is dropped (nothing reads EAX after 0x007E9CD0), as `unwrap_or` drops it here.
pub fn get_row_priority(data: &dyn crate::world::game::Data, row: u32) -> i32 {
    data.m2da_int_hashed(VISUAL_EFFECTS, PRIORITY_HASH as i32, row as i32)
        .unwrap_or(0)
}

/// The model of ModelName1 to 3 an owner of a size takes, and its scale (0x007EA550): the first
/// unless size and Size1 are both above 0; then the one whose Size is nearest (a tie the smaller,
/// one larger than all the last), scaled by size over its Size. ModelName2 and 3 count only with
/// Size1 above 0 (the row loader, 0x007E9E00). The name is cut of spaces and tabs at its ends, nothing else; a name of
/// only those is none (`ECString::Trim` 0x004C3310 throws there, [`crate::trim`]). Only the names before the
/// first empty one count (the length test at 0x007EA73B ends the count), and with none there is no model.
pub fn model_for_size(sizes: &[(String, f32)], size: f32) -> Option<(String, f32)> {
    let named = sizes.iter().take_while(|(name, _)| !name.is_empty()).count();
    let sizes = &sizes[..named];
    let (first, s0) = sizes.first()?;
    let mut chosen = (first.clone(), *s0);
    if size > 0.0 && *s0 > 0.0 && sizes.len() > 1 && size > *s0 {
        for i in 1..sizes.len() {
            let (name, s) = &sizes[i];
            if size <= *s {
                let (below, sb) = &sizes[i - 1];
                chosen = if s - size < size - sb {
                    (name.clone(), *s)
                } else {
                    (below.clone(), *sb)
                };
                break;
            }
            if i == sizes.len() - 1 {
                chosen = (name.clone(), *s);
            }
        }
    }
    let ratio = if size > 0.0 && chosen.1 > 0.0 {
        size / chosen.1
    } else {
        1.0
    };
    // The name cut of spaces and tabs at its ends only (`ECString::Trim` 0x004C3310 with 0x00ADEE0C, at 0x007EA817).
    let name = crate::trim(&chosen.0, &crate::SPACE_AND_TAB)?;
    Some((name.to_owned(), ratio))
}

/// The cutoff opacity (+0x4E0) of an effect's emitters, the emitters of its emitter groups among them
/// (`ObjectNodeEmitterGroup::SetEmitterCutoffOpacity` 0x0053D790 writes the opacity it is given into each emitter of
/// the group's list, +0x240, as the visitor 0x00466F40 writes it into a lone emitter's): for an effect whose owner has
/// Object flag bit 8 (`cut_away`) the scene's cutoff (`scene`, EclipseUmbraScene +0x48, which 0x004670C0 holds at 1
/// while the level's cutoff system is off), whatever it is; for any other the opacity is never written, 1. An effect's
/// emitters are one list here, a group's with the rest, so every emitter of the effect takes the one value.
pub fn emitter_cutoff_opacity(cut_away: bool, scene: f32) -> f32 {
    if cut_away { scene } else { 1.0 }
}

/// The fade's direction while it fades in (the `FLD1` FadeIn stores, 0x0053DCD0).
pub const FADING_IN: f32 = 1.0;

/// The fade's direction while it fades out (the float at 0x00AE2E00, stored by FadeOut at 0x0053DCC5).
pub const FADING_OUT: f32 = -1.0;

/// The longest step, in seconds, an emitter's distance fade moves by in one frame (the double at 0x00AE7D70, compared at
/// 0x004673BA in `Renderer::EclipseUmbraScene::UpdateEmitters`).
pub const MOST_FADE_STEP: f32 = 0.1;

/// The fade at its full (the `FLD1` at 0x0053F0A6), which is also its start (0x00542010).
pub const FULL_FADE: f32 = 1.0;

/// An emitter's distance fade: its amount (+0x4F4), its direction (+0x4F8) and whether the emitter is hidden for it (the
/// node's flag 0x400). The constructor (0x00541E00) starts it full and still (0x00542024, 0x00542037), and shown
/// (0x00541E77).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DistanceFade {
    pub amount: f32,
    direction: f32,
    pub hidden: bool,
}

impl Default for DistanceFade {
    fn default() -> Self {
        Self {
            amount: FULL_FADE,
            direction: 0.0,
            hidden: false,
        }
    }
}

impl DistanceFade {
    /// `GraphicsStructures::ObjectNodeEmitter::FadeIn` (0x0053DCD0): turned toward full while below it.
    pub fn fade_in(&mut self) {
        if self.amount < FULL_FADE {
            self.direction = FADING_IN;
        }
    }

    /// `GraphicsStructures::ObjectNodeEmitter::FadeOut` (0x0053DCB0): turned toward 0 while above it.
    pub fn fade_out(&mut self) {
        if self.amount > 0.0 {
            self.direction = FADING_OUT;
        }
    }

    /// `GraphicsStructures::ObjectNodeEmitter::UpdateDistanceFade` (0x0053F070): `dt` seconds of the fade the way it is
    /// turned. Fading in, the emitter is shown, the fade gains `dt` while below full, and at full or past it it is set to
    /// full and is still. Fading out, it loses `dt` while above 0, and at 0 or below it is set to 0, is still and the
    /// emitter is hidden. Still, nothing changes.
    ///
    /// Left: the exe passes a changed flag word on to Umbra's culler (SyncUmbraProperties 0x0053AD40, at 0x0053F09F and
    /// 0x0053F143). Paragon has no Umbra: `simulate_emitters` reads `hidden` each frame to fill and show the mesh.
    pub fn update_distance_fade(&mut self, dt: f32) {
        if self.direction > 0.0 {
            self.hidden = false;
            if self.amount < FULL_FADE {
                self.amount += dt;
            }
            if self.amount >= FULL_FADE {
                self.direction = 0.0;
                self.amount = FULL_FADE;
            }
        } else if self.direction < 0.0 {
            if self.amount > 0.0 {
                self.amount -= dt;
            }
            if self.amount <= 0.0 {
                self.direction = 0.0;
                self.amount = 0.0;
                self.hidden = true;
            }
        }
    }
}

/// `GraphicsStructures::ObjectNodeEmitter::s_infinity` (0x00C31998): +infinity, copied in by the start-up initializer
/// 0x00ACF710; the seed of an emitter's splat box.
const S_INFINITY: f32 = f32::INFINITY;

/// A box in the level's space by its least and greatest corners, as an emitter keeps its own (+0x2C0, +0x2D0) and its
/// splats' (+0x300, +0x2F0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmitterBox {
    pub min: Vec3,
    pub max: Vec3,
}

impl EmitterBox {
    /// The splat box the constructor seeds (0x0054203D-0x00542090): its greatest corner -`S_INFINITY` and its least
    /// +`S_INFINITY`, so the first point grown into it is the whole box.
    pub const EMPTY: Self = Self {
        min: Vec3::new(S_INFINITY, S_INFINITY, S_INFINITY),
        max: Vec3::new(-S_INFINITY, -S_INFINITY, -S_INFINITY),
    };

    /// The box grown to hold `p`, as the fills and `SpawnSplat` grow theirs (`MAXPS` and `MINPS` at 0x00550CDD and
    /// 0x00550CFD): each component the box's own where it is past `p`'s, else `p`'s.
    pub fn grown(self, p: Vec3) -> Self {
        let most = |a: f32, b: f32| if a > b { a } else { b };
        let least = |a: f32, b: f32| if a < b { a } else { b };
        Self {
            min: Vec3::new(least(self.min.x, p.x), least(self.min.y, p.y), least(self.min.z, p.z)),
            max: Vec3::new(most(self.max.x, p.x), most(self.max.y, p.y), most(self.max.z, p.z)),
        }
    }

    /// The box widened by `pad` on every side, as a fill writes it (0x00550D34-0x00550D5E in the 32-byte fill).
    pub fn padded(self, pad: f32) -> Self {
        Self {
            min: Vec3::new(self.min.x - pad, self.min.y - pad, self.min.z - pad),
            max: Vec3::new(self.max.x + pad, self.max.y + pad, self.max.z + pad),
        }
    }

    /// `Math::AABB::DistanceSquared` (0x004D2D30): the squared distance from `p` to the box, by its centre and half-sizes
    /// (each the corners' sum or difference halved, `Vector3::DivideScalar` by 2): on each axis the part of `p`'s offset
    /// from the centre past the half-size, squared, summed over x, y and z; 0 inside the box.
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

/// An emitter's box as its distance fade reads it (`Renderer::EclipseUmbraScene::UpdateEmitters` 0x00467380): the box
/// itself, the splats' box its fills grow from, whether it has a box yet, and the bit of its Umbra object the fade
/// tests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmitterBounds {
    /// The box of every splat it has spawned (+0x300 least, +0x2F0 greatest), never cleared after the constructor's seed.
    pub splats: EmitterBox,
    /// Its box (+0x2C0, +0x2D0; the node's AABB at +0x1B0 reads them at its +0x110 and +0x120), as its last fill or splat
    /// left it.
    pub bounds: EmitterBox,
    /// Whether a fill or a splat has given it a box (+0x4EC, cleared by the constructor at 0x00542097; set by the sprite
    /// fills and `SpawnSplat`, never by a ribbon's fill).
    pub boxed: bool,
    /// Bit 7 of its Umbra object (`Umbra::Object::set` at 0x00467583 and 0x004674BB, tested at 0x00467444): set while it
    /// has no box, cleared once it has one of some size; while set the emitter fades in however far it is. The first
    /// update sets it (no emitter is boxed before its first fill), so it starts set. Umbra's own use of the bit is left
    /// out: Paragon has no Umbra.
    pub umbra_bit_7: bool,
}

impl Default for EmitterBounds {
    fn default() -> Self {
        Self {
            splats: EmitterBox::EMPTY,
            bounds: EmitterBox::EMPTY,
            boxed: false,
            umbra_bit_7: true,
        }
    }
}

impl EmitterBounds {
    /// `SpawnSplat` (0x005405E0, 0x0054105A-0x005410F1): every vertex of a splat spawned grows the splat box, which is then
    /// the emitter's box as it is, unpadded, and the emitter is boxed.
    pub fn splat_spawned(&mut self, vertices: impl IntoIterator<Item = Vec3>) {
        self.splats = vertices.into_iter().fold(self.splats, EmitterBox::grown);
        self.bounds = self.splats;
        self.boxed = true;
    }

    /// `Renderer::EclipseUmbraScene::UpdateEmitters` (0x00467380) for one emitter: the frame's `step` in seconds, cut to
    /// [`MOST_FADE_STEP`] when greater (0x004673BA-0x004673C9), moves the fade the way it was turned (`UpdateDistanceFade`
    /// at 0x00467420); then it is turned (`turn_fade`).
    pub fn update_emitters(&mut self, fade: &mut DistanceFade, step: f32, eye: Vec3, reach: f32) {
        let step = if step > MOST_FADE_STEP { MOST_FADE_STEP } else { step };
        fade.update_distance_fade(step);
        self.turn_fade(fade, eye, reach);
    }

    /// `Renderer::EclipseUmbraScene::UpdateEmitters` (0x00467380) for one emitter, after its fade has moved by the frame
    /// (`UpdateDistanceFade` at 0x00467420): with no box yet (+0x4EC clear, 0x00467425) bit 7 is set and the fade is
    /// left as it was turned. Else, with bit 7 clear, the fade is turned out when the squared distance from `eye` to the
    /// box (0x00467457) is not under `reach` squared (`FCOMPP` at 0x0046747F, `JNZ` on C0 or C3 at 0x00467486, so a NaN
    /// turns it out too; `FadeOut` at 0x00467576); otherwise, or with bit 7 set, it is turned in (0x0046748E), and a box
    /// whose corners differ (`Vector3::NotEquals` 0x004D4EF0 at 0x004674A1) clears bit 7.
    ///
    /// Left: the node flag 0x200 and the missing Umbra object that skip an emitter (0x004673F2, 0x0046740A), and the
    /// object-to-cell matrix Umbra is given from the box (0x004674C0-0x0046756D); Paragon has no Umbra.
    pub fn turn_fade(&mut self, fade: &mut DistanceFade, eye: Vec3, reach: f32) {
        if !self.boxed {
            self.umbra_bit_7 = true;
            return;
        }
        let near = self.bounds.distance_squared(eye) < reach * reach;
        if !self.umbra_bit_7 && !near {
            fade.fade_out();
            return;
        }
        fade.fade_in();
        if self.bounds.max != self.bounds.min {
            self.umbra_bit_7 = false;
        }
    }
}

/// The reciprocal the box divides its draws by a third with (`MOV EAX, 0xaaaaaaab` at 0x0053E871 and 0x0053E9E5): the high
/// word of a draw times it is two thirds of the draw.
pub const BOX_THIRDS: u64 = 0xAAAA_AAAB;

/// The face a draw picks, the draw's remainder by six as 0x0053E871-0x0053E880 takes it: the high word of the product
/// shifted right by 2 is the sixth, which tripled and doubled (`LEA EDX, [EDX + EDX*0x2]`, `ADD EDX, EDX`) is taken off.
pub fn box_face_of(draw: u32) -> u32 {
    let sixth = ((u64::from(draw) * BOX_THIRDS) >> u32::BITS) as u32 >> 2; // `SHR EDX, 0x2` at 0x0053E878
    let half = sixth + sixth + sixth;
    draw - (half + half)
}

/// The axis a draw picks, the draw's remainder by three as 0x0053E9E5-0x0053E9F1 takes it: the high word shifted right by 1
/// is the third, which tripled (`LEA EAX, [EDX + EDX*0x2]`) is taken off.
pub fn box_axis_of(draw: u32) -> u32 {
    let third = ((u64::from(draw) * BOX_THIRDS) >> u32::BITS) as u32 >> 1;
    draw - (third + third + third)
}

/// The file of a remote material's decal: the model's `MMHRemoteMaterialDecalName`, which `ApplyRemoteMaterial`
/// (0x00546350) sets as the figure's materials' `mml_tRMPDecal` (`SetTextureParameter`): White.dds for most models,
/// rock_body for Rock Armor's fxa_crt_pet_c, whose figure Paragon drew white for a decal taken as white. A model that
/// names none gives an empty name, taken as default_missing.dds. INFERRED (#169): that an empty name is looked up like
/// any other; no model of the install is known to have the Tint field and no name.
pub fn decal_file(name: &str) -> String {
    let name = name.trim().to_ascii_lowercase();
    match name.as_str() {
        "" => "default_missing.dds".to_owned(),
        n if n.ends_with(".dds") => name,
        _ => format!("{name}.dds"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `OnContact` 0x00554280 (0x005543DB-0x00554413): the particle goes at the contact point plus the reversed normal
    /// times 0.01.
    #[test]
    fn on_contact_puts_the_particle_off_the_point_against_the_normal() {
        assert_eq!(
            on_contact(Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 0.0, -1.0)),
            Vec3::new(1.0, 2.0, 3.0 + 0.01_f32)
        );
        assert_eq!(
            on_contact(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
            Vec3::new(-0.01, 0.0, 0.0)
        );
    }

    /// `OnContact` 0x00554280 (0x005543E6-0x00554407): each component of the offset is the reversed normal's times the
    /// double 0.01, rounded to a float, then added to the point.
    #[test]
    fn on_contact_rounds_each_offset_part_to_a_float_before_adding() {
        let normal = [-0.3_f32, -0.7, -0.9];
        let point = [10.0_f32, -20.0, 0.5];
        let expected: [f32; 3] = std::array::from_fn(|i| point[i] + (f64::from(-normal[i]) * CONTACT_OFFSET) as f32);
        assert_eq!(
            on_contact(Vec3::from_array(point), Vec3::from_array(normal)).to_array(),
            expected
        );
        // The double's product, not the float 0.01's.
        assert_eq!(
            on_contact(Vec3::ZERO, Vec3::new(-0.3, 0.0, 0.0)).x,
            (0.3_f32 as f64 * CONTACT_OFFSET) as f32
        );
    }

    /// `OnContact` 0x00554280: a zero normal leaves the particle on the contact point.
    #[test]
    fn on_contact_with_no_normal_stays_on_the_point() {
        assert_eq!(
            on_contact(Vec3::new(4.0, 5.0, 6.0), Vec3::ZERO),
            Vec3::new(4.0, 5.0, 6.0)
        );
    }

    /// The draws given in order, and how many of each were made.
    #[derive(Default)]
    struct Draws {
        signed: Vec<f32>,
        unit: Vec<f32>,
        signed_made: usize,
        unit_made: usize,
    }

    impl SpawnDraws for Draws {
        fn signed_unit(&mut self) -> f32 {
            self.signed_made += 1;
            self.signed[self.signed_made - 1]
        }

        fn unit(&mut self) -> f32 {
            self.unit_made += 1;
            self.unit[self.unit_made - 1]
        }
    }

    #[test]
    fn an_emitter_that_is_not_physics_registers_no_material() {
        assert_eq!(register_physics(false, 0.5, 0.25), None);
    }

    #[test]
    fn a_physics_emitters_dynamic_friction_is_its_friction() {
        let m = register_physics(true, 0.75, 0.25).unwrap();
        assert_eq!(m.dynamic_friction, 0.25);
    }

    #[test]
    fn a_physics_emitters_static_friction_is_half_whatever_its_numbers() {
        for (bounciness, friction) in [(0.75, 0.25), (0.0, 0.0), (2.0, 3.0)] {
            let m = register_physics(true, bounciness, friction).unwrap();
            assert_eq!(m.static_friction, PARTICLE_STATIC_FRICTION);
        }
    }

    #[test]
    fn a_physics_emitters_restitution_is_its_bounciness() {
        let m = register_physics(true, 0.75, 0.25).unwrap();
        assert_eq!(m.restitution, 0.75);
    }

    #[test]
    fn a_physics_emitters_numbers_pass_unclamped() {
        let m = register_physics(true, -0.5, 1.5).unwrap();
        assert_eq!(
            m,
            ParticleMaterial {
                dynamic_friction: 1.5,
                static_friction: PARTICLE_STATIC_FRICTION,
                restitution: -0.5,
            }
        );
    }

    fn rates(kind: u32, per_metre: bool, birth_rate: f32, birth_rate_range: f32) -> SpawnRates {
        SpawnRates {
            kind,
            per_metre,
            birth_rate,
            birth_rate_range,
        }
    }

    #[test]
    fn an_armed_burst_spawns_its_drawn_rate_truncated_and_is_disarmed() {
        let mut draws = Draws {
            signed: vec![0.75],
            ..Default::default()
        };
        let (mut carry, mut armed) = (0.3, true);
        let n = compute_spawn_count(
            &rates(1, false, 5.0, 2.0),
            &mut carry,
            &mut armed,
            Vec3::ZERO,
            0.5,
            &mut draws,
        );
        assert_eq!(n, 6);
        assert!(!armed);
        assert_eq!(carry, 0.3);
        assert_eq!((draws.signed_made, draws.unit_made), (1, 0));
    }

    #[test]
    fn an_unarmed_burst_or_another_kind_spawns_nothing_and_changes_nothing() {
        for (kind, was_armed) in [(1, false), (2, true), (7, false)] {
            let mut draws = Draws::default();
            let (mut carry, mut armed) = (0.3, was_armed);
            let n = compute_spawn_count(
                &rates(kind, false, 5.0, 2.0),
                &mut carry,
                &mut armed,
                Vec3::new(1.0, 1.0, 1.0),
                0.5,
                &mut draws,
            );
            assert_eq!(n, 0);
            assert_eq!(carry, 0.3);
            assert_eq!(armed, was_armed);
            assert_eq!((draws.signed_made, draws.unit_made), (0, 0));
        }
    }

    #[test]
    fn a_rate_of_zero_or_less_or_nan_spawns_nothing_and_clears_the_carry() {
        for rate in [0.0, -1.0, f32::NAN] {
            for per_metre in [false, true] {
                let mut draws = Draws::default();
                let (mut carry, mut armed) = (0.3, false);
                let n = compute_spawn_count(
                    &rates(0, per_metre, rate, 1.0),
                    &mut carry,
                    &mut armed,
                    Vec3::new(3.0, 4.0, 0.0),
                    0.5,
                    &mut draws,
                );
                assert_eq!(n, 0);
                assert_eq!(carry, 0.0);
                assert_eq!((draws.signed_made, draws.unit_made), (0, 0));
            }
        }
    }

    #[test]
    fn a_negative_step_is_taken_as_zero() {
        let mut draws = Draws::default();
        let (mut carry, mut armed) = (0.5, false);
        let n = compute_spawn_count(
            &rates(0, false, 1.0, 0.0),
            &mut carry,
            &mut armed,
            Vec3::ZERO,
            -1.0,
            &mut draws,
        );
        assert_eq!(n, 0);
        assert_eq!(carry, 0.5);
    }

    #[test]
    fn by_the_metre_the_carry_gains_the_move_and_loses_what_is_spawned_over_the_rate() {
        let mut draws = Draws {
            signed: vec![0.0],
            ..Default::default()
        };
        let (mut carry, mut armed) = (0.25, false);
        // 0.25 + 5 metres at 2 a metre: 10.5, so 10, and 5.25 - 10 / 2 = 0.25 kept.
        let n = compute_spawn_count(
            &rates(0, true, 2.0, 1.0),
            &mut carry,
            &mut armed,
            Vec3::new(3.0, 4.0, 0.0),
            0.5,
            &mut draws,
        );
        assert_eq!(n, 10);
        assert_eq!(carry, 0.25);
        assert_eq!((draws.signed_made, draws.unit_made), (1, 0));
    }

    #[test]
    fn by_the_metre_a_drawn_rate_of_zero_or_less_spawns_nothing_and_keeps_the_gained_carry() {
        for s in [-0.5, -1.0] {
            let mut draws = Draws {
                signed: vec![s],
                ..Default::default()
            };
            let (mut carry, mut armed) = (0.25, false);
            let n = compute_spawn_count(
                &rates(0, true, 1.0, 2.0),
                &mut carry,
                &mut armed,
                Vec3::new(3.0, 4.0, 0.0),
                0.5,
                &mut draws,
            );
            assert_eq!(n, 0);
            assert_eq!(carry, 5.25);
        }
    }

    #[test]
    fn by_the_second_with_a_range_one_or_more_is_truncated_with_no_second_draw() {
        let mut draws = Draws {
            signed: vec![0.5, 0.5],
            ..Default::default()
        };
        let (mut carry, mut armed) = (0.0, false);
        // (10 + 0.5 * 4) * 0.25 = 3; (10 + 0.5 * 4) * 0.375 = 4.5.
        let n = compute_spawn_count(
            &rates(0, false, 10.0, 4.0),
            &mut carry,
            &mut armed,
            Vec3::ZERO,
            0.25,
            &mut draws,
        );
        assert_eq!(n, 3);
        let n = compute_spawn_count(
            &rates(0, false, 10.0, 4.0),
            &mut carry,
            &mut armed,
            Vec3::ZERO,
            0.375,
            &mut draws,
        );
        assert_eq!(n, 4);
        assert_eq!((draws.signed_made, draws.unit_made), (2, 0));
    }

    #[test]
    fn by_the_second_with_a_range_below_one_spawns_one_when_at_or_over_the_unit_draw() {
        // (2 + 0 * 1) * 0.25 = 0.5 against draws of 0.5, 0.25 and 0.75.
        for (u, expected) in [(0.5, 1), (0.25, 1), (0.75, 0)] {
            let mut draws = Draws {
                signed: vec![0.0],
                unit: vec![u],
                ..Default::default()
            };
            let (mut carry, mut armed) = (0.0, false);
            let n = compute_spawn_count(
                &rates(0, false, 2.0, 1.0),
                &mut carry,
                &mut armed,
                Vec3::ZERO,
                0.25,
                &mut draws,
            );
            assert_eq!(n, expected);
            assert_eq!((draws.signed_made, draws.unit_made), (1, 1));
        }
    }

    #[test]
    fn by_the_second_with_a_range_the_carry_is_untouched() {
        for (s, u) in [(0.5, 0.0), (0.0, 0.75), (0.0, 0.25)] {
            let mut draws = Draws {
                signed: vec![s],
                unit: vec![u],
                ..Default::default()
            };
            let (mut carry, mut armed) = (0.3, false);
            compute_spawn_count(
                &rates(0, false, 2.0, 1.0),
                &mut carry,
                &mut armed,
                Vec3::new(3.0, 4.0, 0.0),
                0.25,
                &mut draws,
            );
            assert_eq!(carry, 0.3);
        }
    }

    #[test]
    fn by_the_second_with_no_range_the_carry_spawns_and_is_cleared_once_any_is() {
        let mut draws = Draws::default();
        let (mut carry, mut armed) = (0.0, false);
        // 0.125 * 4 = 0.5: none, the carry kept.
        let n = compute_spawn_count(
            &rates(0, false, 4.0, 0.0),
            &mut carry,
            &mut armed,
            Vec3::ZERO,
            0.125,
            &mut draws,
        );
        assert_eq!(n, 0);
        assert_eq!(carry, 0.125);
        // 0.375 * 4 = 1.5: one, and the half's remainder dropped with the carry.
        let n = compute_spawn_count(
            &rates(0, false, 4.0, 0.0),
            &mut carry,
            &mut armed,
            Vec3::ZERO,
            0.25,
            &mut draws,
        );
        assert_eq!(n, 1);
        assert_eq!(carry, 0.0);
        assert_eq!((draws.signed_made, draws.unit_made), (0, 0));
    }

    /// One step with the draws given: (count, carry after, armed after, signed draws made, unit draws made).
    fn step(
        rates: SpawnRates,
        carry: f32,
        armed: bool,
        movement: Vec3,
        dt: f32,
        signed: &[f32],
        unit: &[f32],
    ) -> (i32, f32, bool, usize, usize) {
        let mut draws = Draws {
            signed: signed.to_vec(),
            unit: unit.to_vec(),
            ..Default::default()
        };
        let (mut carry, mut armed) = (carry, armed);
        let n = compute_spawn_count(&rates, &mut carry, &mut armed, movement, dt, &mut draws);
        (n, carry, armed, draws.signed_made, draws.unit_made)
    }

    #[test]
    fn an_armed_burst_whose_range_takes_it_below_zero_spawns_a_negative_count() {
        // 1 - 1 * 4.5 = -3.5, truncated toward zero.
        assert_eq!(
            step(rates(1, false, 1.0, 4.5), 0.0, true, Vec3::ZERO, 0.5, &[-1.0], &[]),
            (-3, 0.0, false, 1, 0)
        );
    }

    #[test]
    fn by_the_metre_no_move_adds_nothing_and_short_moves_gather_into_a_long_ones_births() {
        // No move: the carry stays, and the signed draw is made even with no range.
        assert_eq!(
            step(rates(0, true, 1.0, 0.0), 0.5, false, Vec3::ZERO, 0.5, &[0.0], &[]),
            (0, 0.5, false, 1, 0)
        );
        // Four quarter metres at one a metre: none, none, none, then one, nothing kept.
        let mut draws = Draws {
            signed: vec![0.0; 4],
            ..Default::default()
        };
        let (mut carry, mut armed) = (0.0, false);
        let counts: Vec<i32> = (0..4)
            .map(|_| {
                compute_spawn_count(
                    &rates(0, true, 1.0, 0.0),
                    &mut carry,
                    &mut armed,
                    Vec3::new(0.25, 0.0, 0.0),
                    0.5,
                    &mut draws,
                )
            })
            .collect();
        assert_eq!(counts, [0, 0, 0, 1]);
        assert_eq!(carry, 0.0);
        assert_eq!(
            step(
                rates(0, true, 1.0, 0.0),
                0.0,
                false,
                Vec3::new(1.0, 0.0, 0.0),
                0.5,
                &[0.0],
                &[]
            ),
            (1, 0.0, false, 1, 0)
        );
    }

    #[test]
    fn by_the_second_with_a_range_exactly_one_is_a_count_and_zero_spawns_on_a_unit_draw_of_zero() {
        // (3 - 1) * 0.5 = 1: a count, with no unit draw.
        assert_eq!(
            step(rates(0, false, 3.0, 1.0), 0.0, false, Vec3::ZERO, 0.5, &[-1.0], &[]),
            (1, 0.0, false, 1, 0)
        );
        // (1 - 1) * 0.5 = 0: one against a unit draw of 0, none against any above.
        assert_eq!(
            step(rates(0, false, 1.0, 1.0), 0.0, false, Vec3::ZERO, 0.5, &[-1.0], &[0.0]),
            (1, 0.0, false, 1, 1)
        );
        assert_eq!(
            step(rates(0, false, 1.0, 1.0), 0.0, false, Vec3::ZERO, 0.5, &[-1.0], &[0.5]),
            (0, 0.0, false, 1, 1)
        );
    }

    #[test]
    fn by_the_second_with_a_range_a_count_of_one_or_more_leaves_the_carry() {
        // (10 + 0.5 * 4) * 0.25 = 3.
        assert_eq!(
            step(
                rates(0, false, 10.0, 4.0),
                0.3,
                false,
                Vec3::new(3.0, 4.0, 0.0),
                0.25,
                &[0.5],
                &[]
            ),
            (3, 0.3, false, 1, 0)
        );
    }

    #[test]
    fn a_negative_step_with_a_range_spawns_only_on_a_unit_draw_of_zero() {
        // The step taken as 0, x is 0 whatever the drawn rate.
        assert_eq!(
            step(rates(0, false, 2.0, 1.0), 0.5, false, Vec3::ZERO, -1.0, &[1.0], &[0.25]),
            (0, 0.5, false, 1, 1)
        );
    }

    #[test]
    fn the_signed_draw_is_the_bits_times_two_over_32767_less_one_rounded_once() {
        assert_eq!(random_signed_unit_float(0), -1.0);
        assert_eq!(random_signed_unit_float(32767), 1.0);
        // The bits times the double at 0x00AF7EB8 (2/32767 as a float, widened), less 1, in double and rounded once: near
        // the middle that is a little off the true -1 / 32767 and 1 / 32767, by the float's rounding of 2/32767.
        let widened = f64::from((2.0_f64 / 32767.0) as f32);
        assert_eq!(random_signed_unit_float(16383), (16383.0 * widened - 1.0) as f32);
        assert_eq!(random_signed_unit_float(16384), (16384.0 * widened - 1.0) as f32);
        assert_ne!(random_signed_unit_float(16383), (-1.0_f64 / 32767.0) as f32);
    }

    #[test]
    fn the_unit_draw_is_the_bits_over_32767() {
        assert_eq!(random_unit_float(0), 0.0);
        assert_eq!(random_unit_float(32767), 1.0);
        assert_eq!(random_unit_float(16384), (16384.0_f64 / 32767.0) as f32);
    }

    const RIGHT_ANGLE: f32 = std::f32::consts::FRAC_PI_2;

    fn near(a: Vec3, b: Vec3) -> bool {
        let d = a - b;
        d.x.abs() < 1e-6 && d.y.abs() < 1e-6 && d.z.abs() < 1e-6
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C34C-0x0057C39E): one unit draw; the delay times dt below it leaves the
    /// velocity alone, with no other draw.
    #[test]
    fn apply_movement_spread_below_the_draw_leaves_the_velocity() {
        let mut draws = Draws {
            unit: vec![0.5],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            1.0,
            [1.0, 1.0],
            0.25,
            &mut draws,
        );
        assert_eq!(v, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!((draws.unit_made, draws.signed_made), (1, 0));
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C34C-0x0057C385): one unit draw a call, whether it turns or not, and
    /// with both spreads 0 no other.
    #[test]
    fn apply_movement_spread_makes_one_unit_draw_a_call() {
        for (delay, spread) in [(0.0, [1.0, 1.0]), (1.0, [1.0, 1.0]), (1.0, [0.0, 0.0])] {
            let mut draws = Draws {
                unit: vec![0.5],
                signed: vec![0.25, 0.25],
                ..Draws::default()
            };
            apply_movement_spread(
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(0.0, 0.0, 1.0),
                Vec3::new(1.0, 0.0, 0.0),
                delay,
                spread,
                1.0,
                &mut draws,
            );
            assert_eq!(draws.unit_made, 1, "{delay} {spread:?}");
        }
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C397-0x0057C39E): a NaN delay times dt is unordered with the draw, the
    /// `FCOMPP`'s C0 set: the velocity is left, with no other draw.
    #[test]
    fn apply_movement_spread_with_a_nan_delay_leaves_the_velocity() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0, 1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            f32::NAN,
            [1.0, 1.0],
            0.25,
            &mut draws,
        );
        assert_eq!(v, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!((draws.unit_made, draws.signed_made), (1, 0));
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C397-0x0057C39E): the delay times dt equal to the draw turns.
    #[test]
    fn apply_movement_spread_at_the_draw_turns() {
        let mut draws = Draws {
            unit: vec![0.5],
            signed: vec![1.0, 1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            1.0,
            [RIGHT_ANGLE, 0.0],
            0.5,
            &mut draws,
        );
        assert!(near(v, Vec3::new(0.0, 1.0, 0.0)), "{v:?}");
        assert_eq!((draws.unit_made, draws.signed_made), (1, 1));
    }

    /// `ApplyMovementSpread` 0x0057C340: a delay of 0 turns on a draw of exactly 0.
    #[test]
    fn apply_movement_spread_with_no_delay_turns_on_a_zero_draw() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            0.0,
            [RIGHT_ANGLE, 0.0],
            0.1,
            &mut draws,
        );
        assert!(near(v, Vec3::new(0.0, 1.0, 0.0)), "{v:?}");
    }

    /// `ApplyMovementSpread` 0x0057C340: the first axis's turn, then the second's on its result.
    #[test]
    fn apply_movement_spread_turns_about_the_first_axis_then_the_second() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0, 1.0],
            ..Draws::default()
        };
        // X about Z is Y; Y about X is Z. The other order would give Y.
        let v = apply_movement_spread(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            1.0,
            [RIGHT_ANGLE, RIGHT_ANGLE],
            1.0,
            &mut draws,
        );
        assert!(near(v, Vec3::new(0.0, 0.0, 1.0)), "{v:?}");
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C3E5-0x0057C3ED, 0x0057C45B-0x0057C463): a spread of 0 neither turns nor
    /// draws; a NaN spread is not 0 and turns.
    #[test]
    fn apply_movement_spread_skips_a_zero_spread_and_turns_a_nan_one() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 1.0, 0.0),
            1.0,
            [0.0, RIGHT_ANGLE],
            1.0,
            &mut draws,
        );
        // About Y alone: X goes to -Z.
        assert!(near(v, Vec3::new(0.0, 0.0, -1.0)), "{v:?}");
        assert_eq!(draws.signed_made, 1);
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![1.0],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 1.0, 0.0),
            1.0,
            [f32::NAN, 0.0],
            1.0,
            &mut draws,
        );
        assert!(v.to_array().iter().all(|x| x.is_nan()), "{v:?}");
        assert_eq!(draws.signed_made, 1);
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C415-0x0057C437): the angle is the signed draw times the spread, rounded
    /// to a float.
    #[test]
    fn apply_movement_spread_angle_is_the_draw_times_the_spread_as_a_float() {
        let mut draws = Draws {
            unit: vec![0.0],
            signed: vec![0.5],
            ..Draws::default()
        };
        let v = apply_movement_spread(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            1.0,
            [0.3, 0.0],
            1.0,
            &mut draws,
        );
        let angle = (0.5_f64 * f64::from(0.3_f32)) as f32;
        assert_eq!(
            v,
            Vec3::new(1.0, 0.0, 0.0).rotate_about_axis(Vec3::new(0.0, 0.0, 1.0), angle)
        );
    }

    #[test]
    fn a_model_by_its_owners_size() {
        let rings = [
            ("SR_PTY".to_owned(), 0.35),
            ("SR_PTY_M".to_owned(), 1.3),
            ("SR_PTY_L".to_owned(), 2.1),
        ];
        // lib-agent-2's worked cases: at 0.70 the small ring at twice; at 1.0 the medium at 0.77.
        let (m, r) = model_for_size(&rings, 0.7).unwrap();
        assert_eq!((m.as_str(), (r * 100.0).round()), ("SR_PTY", 200.0));
        let (m, r) = model_for_size(&rings, 1.0).unwrap();
        assert_eq!((m.as_str(), (r * 100.0).round()), ("SR_PTY_M", 77.0));
        assert_eq!(model_for_size(&rings, 9.0).unwrap().0, "SR_PTY_L");
        assert_eq!(model_for_size(&rings, 0.0).unwrap(), ("SR_PTY".to_owned(), 1.0));
        // One model, scaled all the same (the berserk crust on a giant spider).
        assert_eq!(
            model_for_size(&[("fxa_berserk_c".to_owned(), 0.35)], 0.7).unwrap().1,
            2.0
        );
        // Size1 0: the first alone, unscaled.
        assert_eq!(
            model_for_size(&[(" fxe_x".to_owned(), 0.0), ("b".to_owned(), 1.0)], 3.0).unwrap(),
            ("fxe_x".to_owned(), 1.0)
        );
    }

    /// Fixture: three models of Sizes 1, 2 and 4.
    fn three() -> [(String, f32); 3] {
        [("a".to_owned(), 1.0), ("b".to_owned(), 2.0), ("c".to_owned(), 4.0)]
    }

    /// 0x007EA6FF: an owner of no size (0 or below) takes the first model, unscaled (0x007EAA13).
    #[test]
    fn load_from_row_0x007ea550_no_size_takes_the_first_unscaled() {
        for size in [0.0, -3.0] {
            assert_eq!(
                model_for_size(&three(), size),
                Some(("a".to_owned(), 1.0)),
                "size {size}"
            );
        }
    }

    /// 0x007EA70E: Size1 not above 0 takes the first model whatever the owner's size, unscaled (0x007EAA38).
    #[test]
    fn load_from_row_0x007ea550_size1_not_above_zero_takes_the_first_unscaled() {
        for s0 in [0.0, -1.0] {
            let sizes = [("a".to_owned(), s0), ("b".to_owned(), 2.0)];
            assert_eq!(model_for_size(&sizes, 3.0), Some(("a".to_owned(), 1.0)), "Size1 {s0}");
        }
    }

    /// 0x007EA78D: an owner no larger than Size1 takes the first model, scaled by size over Size1.
    #[test]
    fn load_from_row_0x007ea550_an_owner_up_to_size1_takes_the_first_scaled() {
        assert_eq!(model_for_size(&three(), 0.5), Some(("a".to_owned(), 0.5)));
        assert_eq!(model_for_size(&three(), 1.0), Some(("a".to_owned(), 1.0)));
    }

    /// 0x007EA8BF: between two Sizes the nearer is taken; a tie takes the smaller (JNZ 0x007EA91B only where the larger
    /// is strictly nearer).
    #[test]
    fn load_from_row_0x007ea550_between_two_sizes_the_nearer_a_tie_the_smaller() {
        assert_eq!(model_for_size(&three(), 1.25).unwrap().0, "a");
        assert_eq!(model_for_size(&three(), 1.75).unwrap().0, "b");
        assert_eq!(model_for_size(&three(), 1.5).unwrap().0, "a", "a tie");
        assert_eq!(model_for_size(&three(), 3.0).unwrap().0, "b", "a tie");
        assert_eq!(model_for_size(&three(), 3.5).unwrap().0, "c");
        assert_eq!(model_for_size(&three(), 2.0), Some(("b".to_owned(), 1.0)), "on Size2");
    }

    /// 0x007EA7AF-0x007EA7E9: an owner larger than every Size takes the last model, scaled by size over its Size.
    #[test]
    fn load_from_row_0x007ea550_larger_than_all_takes_the_last() {
        assert_eq!(model_for_size(&three(), 8.0), Some(("c".to_owned(), 2.0)));
    }

    /// 0x007EA73B: the names are counted up to the first empty one; a model after it is never chosen, and one name alone is
    /// taken whatever the size (0x007EA75B).
    #[test]
    fn load_from_row_0x007ea550_names_count_up_to_the_first_empty() {
        let sizes = [("a".to_owned(), 1.0), (String::new(), 2.0), ("c".to_owned(), 4.0)];
        assert_eq!(model_for_size(&sizes, 4.0), Some(("a".to_owned(), 4.0)));
        assert_eq!(
            model_for_size(&[(String::new(), 1.0), ("b".to_owned(), 2.0)], 2.0),
            None
        );
        assert_eq!(model_for_size(&[], 2.0), None);
    }

    /// 0x007EAA3A: the scale is size over the chosen model's Size (not Size1's), where both are above 0.
    #[test]
    fn load_from_row_0x007ea550_the_scale_is_size_over_the_chosen_size() {
        assert_eq!(model_for_size(&three(), 1.75).unwrap().1, 1.75 / 2.0);
        assert_eq!(model_for_size(&three(), 3.5).unwrap().1, 3.5 / 4.0);
    }

    /// 0x007EA817: the name is cut of spaces and tabs at its ends only (the set at 0x00ADEE0C); inner spaces, newlines and
    /// carriage returns are kept, and a name of only spaces and tabs is none (Trim throws).
    #[test]
    fn load_from_row_0x007ea550_the_name_is_cut_of_spaces_and_tabs_only() {
        let one = |name: &str| model_for_size(&[(name.to_owned(), 0.0)], 1.0).map(|m| m.0);
        assert_eq!(one(" \tfx a\t "), Some("fx a".to_owned()));
        assert_eq!(one("fx\r\n"), Some("fx\r\n".to_owned()));
        assert_eq!(one("\nfx"), Some("\nfx".to_owned()));
        assert_eq!(one(" \t "), None);
    }

    /// Tables of the test's own: each cell (table, column hash, row ID, value), read by the int getter by row ID and
    /// column hash. Any other table, column or row reads none, as a missing one does.
    struct Cells(Vec<(i32, u32, i32, i32)>);

    impl crate::world::game::Data for Cells {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_int_hashed(&self, table: i32, column: i32, row: i32) -> Option<i32> {
            self.0
                .iter()
                .find(|c| (c.0, c.1, c.2) == (table, column as u32, row))
                .map(|c| c.3)
        }
    }

    /// A vfx_base of (row ID, Priority) rows.
    fn vfx_base(rows: &[(i32, i32)]) -> Cells {
        Cells(
            rows.iter()
                .map(|&(id, p)| (VISUAL_EFFECTS, PRIORITY_HASH, id, p))
                .collect(),
        )
    }

    /// 0x007E9CA0: a row's priority is its Priority cell in vfx_base (table 8, 0x007E9CB0) by the column hash 0x76E5BBCB
    /// (0x007E9CC8), as stored: a negative one and 0 too (0x007E9CD2).
    #[test]
    fn get_row_priority_0x007e9ca0_reads_the_rows_priority_cell() {
        assert_eq!(VISUAL_EFFECTS, 8);
        assert_eq!(PRIORITY_HASH, 0x76E5_BBCB);
        let table = vfx_base(&[(5, 30), (6, -4), (7, 0)]);
        assert_eq!(get_row_priority(&table, 5), 30);
        assert_eq!(get_row_priority(&table, 6), -4);
        assert_eq!(get_row_priority(&table, 7), 0);
    }

    /// 0x007E9CA0: the row is found by its ID (passed as it is, 0x007E9CC4), not its position: a table whose rows are
    /// 100 and 200 answers each its own and nothing at positions 0 and 1.
    #[test]
    fn get_row_priority_0x007e9ca0_finds_the_row_by_its_id_not_its_position() {
        let table = vfx_base(&[(100, 11), (200, 22)]);
        assert_eq!(get_row_priority(&table, 100), 11);
        assert_eq!(get_row_priority(&table, 200), 22);
        assert_eq!(get_row_priority(&table, 0), 0);
        assert_eq!(get_row_priority(&table, 1), 0);
    }

    /// 0x007E9CA0: a row ID the table has not gives 0, the value the answer starts at (0x007E9CA6).
    #[test]
    fn get_row_priority_0x007e9ca0_gives_0_for_a_row_the_table_has_not() {
        let table = vfx_base(&[(5, 30)]);
        assert_eq!(get_row_priority(&table, 9), 0);
        assert_eq!(get_row_priority(&table, u32::MAX), 0);
    }

    /// 0x007E9CA0: a vfx_base without the Priority column gives 0 (0x007E9CA6), whatever its row holds under another.
    #[test]
    fn get_row_priority_0x007e9ca0_gives_0_without_the_priority_column() {
        let table = Cells(vec![(VISUAL_EFFECTS, 0x1234, 5, 30)]);
        assert_eq!(get_row_priority(&table, 5), 0);
    }

    /// 0x007E9CA0: with no table 8 any row gives 0 (`JZ` at 0x007E9CB9); another table's cell under the same hash
    /// gives nothing.
    #[test]
    fn get_row_priority_0x007e9ca0_gives_0_without_the_table() {
        let other = Cells(vec![(9, PRIORITY_HASH, 5, 30)]);
        assert_eq!(get_row_priority(&other, 5), 0);
        assert_eq!(get_row_priority(&Cells(Vec::new()), 5), 0);
    }

    fn ids(names: &[&str]) -> Vec<Option<u32>> {
        names.iter().map(|n| tag::get_export_value_id(n)).collect()
    }

    #[test]
    fn export_ids_of_the_node_and_its_box() {
        assert_eq!(
            ids(&[
                "Rotation",
                "Translation",
                "Scale",
                "GOBRotation",
                "GOBTranslation",
                "GOBScale",
                "MinBBox",
                "MaxBBox"
            ]),
            [
                tag::ROTATION,
                tag::TRANSLATION,
                tag::SCALE,
                tag::GOB_ROTATION,
                tag::GOB_TRANSLATION,
                tag::GOB_SCALE,
                tag::MIN_BBOX,
                tag::MAX_BBOX
            ]
            .map(Some)
        );
        assert_eq!(
            ids(&["Rotation", "Scale", "GOBScale", "MaxBBox"]),
            [0, 27, 26, 3].map(Some)
        );
    }

    #[test]
    fn export_ids_of_life_birth_speed_and_rotation() {
        assert_eq!(
            ids(&[
                "Life",
                "LifeRange",
                "Birthrate",
                "BirthrateRange",
                "InitialSpeed",
                "InitialSpeedRange",
                "Acceleration",
                "GravityMultiplier",
                "InitialRotationSpeed",
                "InitialRotationSpeedRange",
                "RotationalAcceleration",
            ]),
            [
                tag::LIFE,
                tag::LIFE_RANGE,
                tag::BIRTH_RATE,
                tag::BIRTH_RATE_RANGE,
                tag::INITIAL_SPEED,
                tag::INITIAL_SPEED_RANGE,
                tag::ACCELERATION,
                tag::GRAVITY,
                tag::ROTATION_SPEED,
                tag::ROTATION_SPEED_RANGE,
                tag::ROTATIONAL_ACCELERATION,
            ]
            .map(Some)
        );
        assert_eq!(
            ids(&["Life", "InitialRotationSpeedRange", "RotationalAcceleration"]),
            [6, 15, 31].map(Some)
        );
    }

    #[test]
    fn export_ids_of_spread_scale_range_and_target() {
        assert_eq!(
            ids(&[
                "SpawnSpreadX",
                "SpawnSpreadY",
                "MovementSpreadX",
                "MovementSpreadY",
                "InvMovementSpreadUpdateDelay",
                "ScaleRange",
                "TargetAttraction",
                "TargetRadius",
            ]),
            [
                tag::SPAWN_SPREAD_X,
                tag::SPAWN_SPREAD_Y,
                tag::MOVEMENT_SPREAD_X,
                tag::MOVEMENT_SPREAD_Y,
                tag::MOVEMENT_DELAY,
                tag::SCALE_RANGE,
                tag::TARGET_ATTRACTION,
                tag::TARGET_RADIUS,
            ]
            .map(Some)
        );
        assert_eq!(ids(&["SpawnSpreadX", "TargetRadius"]), [16, 23].map(Some));
    }

    #[test]
    fn export_ids_of_age_map_world_axis_and_light() {
        assert_eq!(
            ids(&[
                "AgeMapColorMultiplier",
                "AgeMapScaleXMultiplier",
                "AgeMapScaleYMultiplier",
                "WorldAxisAcceleration",
                "Color",
                "Radius",
            ]),
            [
                tag::COLOUR_MULTIPLIER,
                tag::SCALE_X_MULTIPLIER,
                tag::SCALE_Y_MULTIPLIER,
                tag::WORLD_AXIS_ACCELERATION,
                tag::LIGHT_COLOUR,
                tag::LIGHT_RADIUS,
            ]
            .map(Some)
        );
        assert_eq!(
            ids(&["AgeMapColorMultiplier", "WorldAxisAcceleration", "Color", "Radius"]),
            [28, 32, 24, 25].map(Some)
        );
    }

    #[test]
    fn export_ids_of_materials_and_splats() {
        assert_eq!(
            ids(&[
                "RemoteMaterialTintColor",
                "RemoteMaterialFresnelFalloff",
                "RemoteMaterialAlpha",
                "MaterialColor",
                "SplatColorMultiplier",
            ]),
            [
                tag::REMOTE_TINT,
                tag::REMOTE_FALLOFF,
                tag::REMOTE_ALPHA,
                tag::MATERIAL_COLOUR,
                tag::SPLAT_COLOUR_MULTIPLIER,
            ]
            .map(Some)
        );
        assert_eq!(
            ids(&["RemoteMaterialTintColor", "MaterialColor", "SplatColorMultiplier"]),
            [33, 36, 37].map(Some)
        );
    }

    #[test]
    fn export_ids_ignore_case() {
        assert_eq!(
            tag::get_export_value_id("splatcolormultiplier"),
            Some(tag::SPLAT_COLOUR_MULTIPLIER)
        );
        assert_eq!(tag::get_export_value_id("ROTATION"), Some(tag::ROTATION));
        assert_eq!(tag::get_export_value_id("gobScale"), Some(tag::GOB_SCALE));
        assert_eq!(tag::get_export_value_id("minbbox"), Some(tag::MIN_BBOX));
    }

    #[test]
    fn export_ids_match_whole_names() {
        assert_eq!(
            ids(&["Rotations", "Rot", "ScaleRangeX", "Rotation ", " Scale"]),
            [None; 5]
        );
        // A longer name is its own, not the shorter one it begins with.
        assert_eq!(tag::get_export_value_id("ScaleRange"), Some(tag::SCALE_RANGE));
        assert_eq!(tag::get_export_value_id("GOBRotation"), Some(tag::GOB_ROTATION));
    }

    #[test]
    fn unknown_export_names_have_no_id() {
        assert_eq!(ids(&["", "Opacity", "Colour", "SplatColor"]), [None; 4]);
    }

    /// `SetEmitterCutoffOpacity` (0x0053D790) stores the opacity it is given into each emitter's +0x4E0 as it is
    /// (0x0053D7DC): no clamp and no scale, at 0, between, at 1 and past either end.
    #[test]
    fn a_cut_away_effects_emitters_take_the_scenes_cutoff_as_given() {
        for scene in [0.0, 0.12, 0.5, 1.0, 1.5, -0.25] {
            assert_eq!(emitter_cutoff_opacity(true, scene), scene);
        }
    }

    /// The loop (0x0053D7D7-0x0053D7E4) stores the one float loaded at 0x0053D7D3 into every emitter of the group's
    /// list: each emitter of the effect, however many, has the same value.
    #[test]
    fn every_emitter_of_a_cut_away_effect_takes_the_same_cutoff() {
        let scene = 0.3;
        let emitters: Vec<f32> = (0..5).map(|_| emitter_cutoff_opacity(true, scene)).collect();
        assert_eq!(emitters, vec![scene; 5]);
    }

    /// The visitor calls it only for an owner whose flags have bit 8 (TEST AL, 0x8 at 0x00466FBD): any other
    /// effect's emitters are never written and stay at 1 whatever the scene's cutoff.
    #[test]
    fn an_effect_not_cut_away_keeps_its_emitters_at_one() {
        for scene in [0.0, 0.5, 1.0] {
            assert_eq!(emitter_cutoff_opacity(false, scene), 1.0);
        }
    }

    /// The emitter branches return false (0x00466FD0, 0x00466FF4), so the cutoff never hides an emitter: at the cutoff
    /// that hides a mesh (0) a cut-away effect's emitters are given an opacity of 0 and nothing more, whatever their kind.
    #[test]
    fn a_cut_away_effects_emitters_at_zero_are_drawn_at_zero_not_hidden() {
        let scene = crate::rendering::material_instance::CUTOFF_HIDDEN;
        assert_eq!(emitter_cutoff_opacity(true, scene), 0.0);
        assert_eq!(emitter_cutoff_opacity(false, scene), 1.0);
    }

    /// A fade of `amount`, turned `direction`, shown.
    fn fade_at(amount: f32, direction: f32) -> DistanceFade {
        DistanceFade {
            amount,
            direction,
            hidden: false,
        }
    }

    /// A box from its least corner to its greatest.
    fn box_of(min: [f32; 3], max: [f32; 3]) -> EmitterBox {
        EmitterBox {
            min: Vec3::from_array(min),
            max: Vec3::from_array(max),
        }
    }

    /// Bounds with `bounds` as its box, boxed, and bit 7 as given.
    fn boxed(bounds: EmitterBox, umbra_bit_7: bool) -> EmitterBounds {
        EmitterBounds {
            bounds,
            boxed: true,
            umbra_bit_7,
            ..EmitterBounds::default()
        }
    }

    /// `Math::AABB::DistanceSquared` 0x004D2D30: 0 inside the box or on it, else the squares of each axis's part past the
    /// box summed: past one face, one square; past a corner, three.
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
            umbra_bit_7: false,
            ..EmitterBounds::default()
        };
        let mut fade = fade_at(1.0, 0.0);
        bounds.turn_fade(&mut fade, Vec3::new(1000.0, 0.0, 0.0), 10.0);
        fade.update_distance_fade(0.0625);
        assert_eq!(fade, fade_at(1.0, 0.0));
        assert!(bounds.umbra_bit_7);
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
        assert!(!bounds.umbra_bit_7);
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
            assert!(bounds.umbra_bit_7);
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
        assert!(!bounds.umbra_bit_7);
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
        assert!(!bounds.umbra_bit_7);
    }

    #[test]
    fn an_emitter_past_its_reach_fades_out_by_the_frame_step() {
        let mut fade = fade_at(1.0, 0.0);
        fade.fade_out();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade, fade_at(0.9375, FADING_OUT));
        fade.update_distance_fade(0.03125);
        assert_eq!(fade, fade_at(0.90625, FADING_OUT));
    }

    #[test]
    fn an_emitter_past_its_reach_already_faded_out_stays_at_0() {
        let mut fade = fade_at(0.0, 0.0);
        fade.fade_out();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade, fade_at(0.0, 0.0));
    }

    #[test]
    fn an_emitter_within_its_reach_fades_in_by_the_frame_step() {
        let mut fade = fade_at(0.0, 0.0);
        fade.fade_in();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade, fade_at(0.0625, FADING_IN));
        fade.update_distance_fade(0.03125);
        assert_eq!(fade, fade_at(0.09375, FADING_IN));
    }

    #[test]
    fn an_emitter_within_its_reach_already_faded_in_stays_at_1() {
        let mut fade = fade_at(1.0, 0.0);
        fade.fade_in();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade, fade_at(1.0, 0.0));
    }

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

    #[test]
    fn a_fade_out_past_0_ends_at_exactly_0() {
        let mut fade = fade_at(0.015625, FADING_OUT);
        fade.update_distance_fade(0.0625);
        assert_eq!((fade.amount, fade.direction), (0.0, 0.0));
        // Then it is let back in from 0, not from below it.
        fade.fade_in();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade.amount, 0.0625);
    }

    /// A fade of `amount`, turned `direction`, hidden.
    fn hidden_at(amount: f32, direction: f32) -> DistanceFade {
        DistanceFade {
            hidden: true,
            ..fade_at(amount, direction)
        }
    }

    #[test]
    fn a_fade_turned_in_gains_the_step_below_full() {
        let mut fade = fade_at(0.25, FADING_IN);
        fade.update_distance_fade(0.5);
        assert_eq!(fade, fade_at(0.75, FADING_IN));
    }

    #[test]
    fn a_fade_turned_in_stops_at_full_and_is_still() {
        let mut fade = fade_at(0.75, FADING_IN);
        fade.update_distance_fade(0.5);
        assert_eq!(fade, fade_at(FULL_FADE, 0.0), "past full it is full");
        let mut fade = fade_at(0.5, FADING_IN);
        fade.update_distance_fade(0.5);
        assert_eq!(fade, fade_at(FULL_FADE, 0.0), "at full exactly");
        let mut fade = fade_at(FULL_FADE, FADING_IN);
        fade.update_distance_fade(0.25);
        assert_eq!(fade, fade_at(FULL_FADE, 0.0), "already full, it gains nothing");
    }

    #[test]
    fn a_fade_turned_in_shows_the_emitter_on_every_step() {
        let mut fade = hidden_at(0.0, FADING_IN);
        fade.update_distance_fade(0.25);
        assert_eq!(fade, fade_at(0.25, FADING_IN));
        let mut fade = hidden_at(FULL_FADE, FADING_IN);
        fade.update_distance_fade(0.25);
        assert_eq!(fade, fade_at(FULL_FADE, 0.0), "shown even when already full");
        let mut fade = hidden_at(0.0, FADING_IN);
        fade.update_distance_fade(0.0);
        assert_eq!(fade, fade_at(0.0, FADING_IN), "shown with no time gone");
    }

    #[test]
    fn a_fade_turned_out_loses_the_step_above_zero() {
        let mut fade = fade_at(0.75, FADING_OUT);
        fade.update_distance_fade(0.5);
        assert_eq!(fade, fade_at(0.25, FADING_OUT), "still shown and still turned out");
    }

    #[test]
    fn a_fade_turned_out_stops_at_zero_still_and_hidden() {
        let mut fade = fade_at(0.25, FADING_OUT);
        fade.update_distance_fade(0.5);
        assert_eq!(fade, hidden_at(0.0, 0.0), "past 0 it is 0");
        let mut fade = fade_at(0.5, FADING_OUT);
        fade.update_distance_fade(0.5);
        assert_eq!(fade, hidden_at(0.0, 0.0), "at 0 exactly");
        let mut fade = fade_at(0.0, FADING_OUT);
        fade.update_distance_fade(0.25);
        assert_eq!(
            fade,
            hidden_at(0.0, 0.0),
            "already at 0, it loses nothing and is hidden"
        );
    }

    #[test]
    fn a_still_fade_changes_nothing() {
        for fade in [
            fade_at(0.5, 0.0),
            fade_at(0.0, 0.0),
            fade_at(FULL_FADE, 0.0),
            hidden_at(0.0, 0.0),
            hidden_at(0.5, 0.0),
        ] {
            let mut stepped = fade;
            stepped.update_distance_fade(0.25);
            assert_eq!(stepped, fade);
        }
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
