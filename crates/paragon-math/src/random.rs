//! The engine's two random streams, as the exe keeps them (DAOLib `dev/script_commands/math.md`, read 2026-10-18 by
//! lib-agent-2 and checked here against 0x004E7050 and 0x004E70F0).
//!
//! Both are process-wide in the exe: nothing reseeds either at a load, a new game or an area change, so a load goes on
//! from wherever the stream stood. A host therefore keeps one [`Randoms`] for the whole run and hands it from each
//! world to the next (the world's [`Randoms`] resource), and seeds it from entropy once, at launch
//! ([`Randoms::from_entropy`]).
//!
//! A test that needs a fixed stream takes [`Randoms::default`], the exe's state at its first instant: `RandomFloat`'s
//! launch state (the exe's too, every launch) and `Random`'s fixed initial words, which the exe overwrites with
//! entropy.

mod lcg;
pub use lcg::lcg_draw;
mod tausworthe;

#[cfg(test)]
mod tests;

/// A 15-bit draw's scale to [0, 1]: the double at 0x00AF7EB0, which holds 1/32767 as a float, widened.
/// `RandomUnitFloat` (`FMUL` at 0x0053DF14), `RandomFloat` (0x0064EB4C), the look-at's own stream (0x006CB21B) and the
/// emitters' and physics actors' draws multiply by it.
pub const UNIT_SCALE: f32 = 1.0 / 32767.0;

/// A 15-bit draw's scale to [0, 2]: the double at 0x00AF7EB8, which holds 2/32767 as a float, widened.
/// `RandomSignedUnitFloat` (`FMUL` at 0x0053DF54) and the emitters', the cloth wind's and the random wave's signed draws
/// multiply by it, then take 1 off.
pub const SIGNED_UNIT_SCALE: f32 = 2.0 / 32767.0;

/// The unit draw of 15 random bits, 0 to 1: the bits times [`UNIT_SCALE`], as every unit draw scales them.
pub fn random_unit_float(bits: u32) -> f32 {
    bits as f32 * UNIT_SCALE
}

/// The signed draw of 15 random bits, -1 to 1: the bits times [`SIGNED_UNIT_SCALE`], less 1
/// (`RandomSignedUnitFloat` 0x0053DF30).
pub fn random_signed_unit_float(bits: u32) -> f32 {
    bits as f32 * SIGNED_UNIT_SCALE - 1.0
}

/// `RandomFloat`'s state at launch (`0x00C349AC`, written by nothing but `RandomFloat` itself): 0. The address is past
/// the end of `.data`'s bytes in the file (the section's file size is 0x2E000 from 0x00BF0000, so 0x00C1E000 and up is
/// zero-filled by the loader), as the other function-local seeds here are.
const FLOAT_LAUNCH: u32 = 0;

/// The generator behind `Random` (`RandomGenerator`, 0x004E7510 sets these before it seeds): the four words' fixed
/// initial states.
const WORDS_LAUNCH: [u32; 4] = [0x1745_D12D, 0x2492_48ED, 0x3333_32F9, 0x383E_F9FA];

/// The streams, one resource of the Bevy world under [`World`](crate::world::World) (#532): the rules reach it through
/// [`World::random`](crate::world::World::random) and [`World::random_mut`](crate::world::World::random_mut), a host's
/// system that draws through `ResMut<Randoms>`. A module unloaded keeps it; a world moved in brings its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::resource::Resource)]
pub struct Randoms {
    /// `RandomFloat`'s MSVC `rand` state.
    float: u32,
    /// `Random`'s generator: the four words.
    words: [u32; 4],
    /// The C runtime's `rand` (0x008E6A8E: the thread's `_holdrand`, 1 until seeded), a state of its own that neither
    /// `RandomFloat`'s inlined copy of the same generator (0x00C349AC) nor `Random` shares. Every reseed of it, the six
    /// callers of `srand` (0x008E6A81), which writes the seed over the state ([`Randoms::crt_srand`]):
    /// - `CClientExoApp::Initialize` (0x005DB7F0): the clock, once at start-up ([`Randoms::from_entropy`]);
    /// - `GUI::GUIMap::StampBrush` (0x0072F040): the bits of the stamp's `x * 10 + y`, before its one draw, for every
    ///   explored cell the map's mask is stamped with (`crate::gui::panels::fog::stamp_angle`);
    /// - `CutsceneShake_MakeNoise` (0x00A3C530, a type 0 noise) and `CutsceneShake_MakeOctaveNoise` (0x00A3C1E0, types
    ///   1 and 2: the shake's seed, then each octave's own drawn seed), as a shake action is made
    ///   (`crate::conversation::cutscene::shake::noise`);
    /// - `GraphicsStructures::SpeedTreeInstance::SpeedTreeInstance` (0x00531D00) and
    ///   `EC::CExteriorChunk::BuildTreeForests` (0x005CBDE0), as the trees are made: not here, the trees being the
    ///   host's baked drawing with no rule of theirs.
    crt: u32,
    /// The stream at 0x00C31994 that `RandomBelow` (0x0053DF70) and `RandomUnitFloat` (0x0053DEF0) draw: the same MSVC
    /// generator, never seeded (0 at launch), and shared with the particle's birth (0x0053F980). The look-at's glance
    /// roll and its look-away speed draw it (0x006CAD80).
    shared: u32,
    /// The look-at's own: the function-local `s_randomSeed` of `LookAt::Update` (0x00C35780, read and written only at
    /// 0x006CB1C3 and 0x006CB1D6), 0 at launch, drawn for the turn-speed multiplier on gaining a target.
    look_at: u32,
    /// `g_randomSymmetricSeed` (0x00C36C10, 0 at launch): the same generator, drawn by `RandomSymmetric` (0x0073D540:
    /// the jump's landing angle, `JumpToObject` 0x007A3C80) and by the walk grid's fan search (0x0073DF70).
    symmetric: u32,
    /// `RandomWaitMs::s_seed` (0x00C4C364, 0 at launch; nothing else writes it): the same generator, drawn by the
    /// in-the-way wait.
    wait: u32,
    /// `ChooseAwayGoal::s_randomSeed` (0x00C389D8, read and written only by `CSSubActionHandler::ChooseAwayGoal`
    /// 0x007A5450 at 0x007A54CE..0x007A54DE and 0x007A5623..0x007A5633): the same generator, drawn for the away goal's
    /// spin and jitter. Taken as 0 at launch, as the other function-local seeds are.
    away_goal: u32,
}

impl Default for Randoms {
    fn default() -> Self {
        Self {
            float: FLOAT_LAUNCH,
            words: WORDS_LAUNCH,
            crt: 1,
            shared: 0,
            look_at: 0,
            symmetric: 0,
            wait: 0,
            away_goal: 0,
        }
    }
}

impl Randoms {
    /// The state a launch begins with: `RandomFloat` as ever, `Random`'s words seeded from entropy. The exe folds
    /// uninitialised stack, the performance counter and the system record into four words (0x004E7510); here the
    /// operating system's, and a word too small for its component (`Seed`'s test, `1 << (k - s)`) keeps the fixed one.
    ///
    /// `RandomGenerator::RandomGenerator` (0x004E7510): the fixed words and the components ([`WORDS_LAUNCH`],
    /// [`COMPONENTS`](tausworthe::COMPONENTS)), then four seeds to `Seed` in order (0x004E76BD-0x004E76C3), which steps
    /// once. Left as they are, none of them something a caller can tell from this:
    /// - where the seeds come from (`AddSystemEntropy` 0x004E7490 at 0x004E75DB, `GenerateEntropyString` 0x004E7250 at
    ///   0x004E75E9, the first dword of each 4-character piece of its 16-character string, 0x004E7616-0x004E76AE):
    ///   they differ every launch, so only their freshness is the rule. The code of neither is at hand, and
    ///   `GenerateEntropyString` calls `Next`, so the word a refused seed leaves in the exe may be a stepped one
    ///   rather than the fixed one kept here: one launch's word of an unpredictable stream either way;
    /// - the pool at +0x64 and its count at +0x68 (0x004E75CA-0x004E75D8), the performance counter at +0x70..+0x8C
    ///   and the tick count at +0x90 (0x004E76DB-0x004E7709): the entropy functions' own, which `Next` and `Seed`
    ///   never read;
    /// - the seeded flag at +0x60 (cleared at 0x004E7558), which nothing here reads.
    pub fn from_entropy() -> Self {
        use std::hash::{BuildHasher, Hasher};
        let mut randoms = Self::default();
        let seeds = std::array::from_fn(|i| {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_usize(i);
            hasher.finish() as u32
        });
        randoms.seed(seeds);
        let clock = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_secs() as u32);
        randoms.crt = clock;
        randoms
    }
}
