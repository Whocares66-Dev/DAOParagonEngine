use super::Cursor;
use crate::bytes::ReadError;

/// A set of sound-definition properties, which definitions name by index (xoreos' layout, which the bytes agree with).
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    /// 0 sequential, 1 random, 2 random no repeat, 3 sequential no repeat, 4 shuffle, 5 programmer.
    pub play_mode: u32,
    /// Milliseconds: a one-shot definition repeats at random between the two.
    pub spawn_min: u32,
    pub spawn_max: u32,
    pub max_spawned: u32,
    pub volume: f32,
    pub unknown1: [u32; 3],
    pub volume_randomization: f32,
    pub pitch: f32,
    pub unknown2: [u32; 3],
    pub pitch_randomization: f32,
    /// 3-D.
    pub position_randomization: f32,
}

/// What a sound definition's entry plays (entry type 0, 1 and 2).
#[derive(Clone, Debug, PartialEq)]
pub enum Sound {
    /// A wave of a bank.
    Wave {
        /// `"ingame_music/DA_m_fade_a1.wav"`.
        file: String,
        /// The bank's name, one of [`Project::banks`].
        bank: String,
        /// The sample's index in the bank's `.fsb`.
        sample_index: u32,
        length_ms: u32,
    },
    Oscillator {
        /// The shape.
        oscillator: u32,
        frequency: f32,
    },
    Silence,
}

/// A sound definition's entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub weight: u32,
    pub sound: Sound,
}

/// A sound definition: the sounds an instance picks from, by its template's play mode.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundDefinition {
    /// `"/music_ingame/DA_music_fade_a"`.
    pub name: String,
    /// An index into [`Project::templates`].
    pub template: u32,
    pub entries: Vec<Entry>,
}

/// A reverb preset of `master_reverb.fev`, in xoreos' layout, which the bytes agree with: levels in millibels, times in
/// seconds, diffusion and density in percent, references in Hz.
#[derive(Clone, Debug, PartialEq)]
pub struct Reverb {
    pub name: String,
    pub room: i32,
    pub room_hf: i32,
    pub room_rolloff: f32,
    pub decay_time: f32,
    pub decay_hf_ratio: f32,
    pub reflections: i32,
    pub reflect_delay: f32,
    pub reverb: i32,
    pub reverb_delay: f32,
    pub diffusion: f32,
    pub density: f32,
    pub hf_reference: f32,
    pub room_lf: i32,
    pub lf_reference: f32,
    /// The 76 bytes after the fourteen values.
    pub unknown: [u32; 19],
}

pub(super) fn read_template(input: &mut Cursor<'_>) -> Result<Template, ReadError> {
    let what = "a sound definition template";
    Ok(Template {
        play_mode: input.u32(what)?,
        spawn_min: input.u32(what)?,
        spawn_max: input.u32(what)?,
        max_spawned: input.u32(what)?,
        volume: input.f32(what)?,
        unknown1: input.u32s(what)?,
        volume_randomization: input.f32(what)?,
        pitch: input.f32(what)?,
        unknown2: input.u32s(what)?,
        pitch_randomization: input.f32(what)?,
        position_randomization: input.f32(what)?,
    })
}

pub(super) fn read_definition(input: &mut Cursor<'_>) -> Result<SoundDefinition, ReadError> {
    Ok(SoundDefinition {
        name: input.string("a sound definition's name")?,
        template: input.u32("a sound definition's template")?,
        entries: input.list(8, "a sound definition's entry count", |input| {
            let at = input.position();
            let kind = input.u32("an entry's type")?;
            let weight = input.u32("an entry's weight")?;
            let sound = match kind {
                0 => Sound::Wave {
                    file: input.string("a wave's file")?,
                    bank: input.string("a wave's bank")?,
                    sample_index: input.u32("a wave's sample index")?,
                    length_ms: input.u32("a wave's length")?,
                },
                1 => Sound::Oscillator {
                    oscillator: input.u32("an oscillator's shape")?,
                    frequency: input.f32("an oscillator's frequency")?,
                },
                2 => Sound::Silence,
                _ => {
                    return Err(ReadError {
                        at,
                        what: "an entry's type (0, 1 or 2)",
                    });
                }
            };
            Ok(Entry { weight, sound })
        })?,
    })
}

pub(super) fn read_reverb(input: &mut Cursor<'_>) -> Result<Reverb, ReadError> {
    let what = "a reverb preset";
    Ok(Reverb {
        name: input.string("a reverb preset's name")?,
        room: input.i32(what)?,
        room_hf: input.i32(what)?,
        room_rolloff: input.f32(what)?,
        decay_time: input.f32(what)?,
        decay_hf_ratio: input.f32(what)?,
        reflections: input.i32(what)?,
        reflect_delay: input.f32(what)?,
        reverb: input.i32(what)?,
        reverb_delay: input.f32(what)?,
        diffusion: input.f32(what)?,
        density: input.f32(what)?,
        hf_reference: input.f32(what)?,
        room_lf: input.i32(what)?,
        lf_reference: input.f32(what)?,
        unknown: input.u32s(what)?,
    })
}
