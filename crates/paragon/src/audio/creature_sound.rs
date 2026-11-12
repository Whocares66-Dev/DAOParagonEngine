//! The sounds creatures make as their clips play (#30): footsteps by the ground's surface, foley,
//! swishes, weapon hits, body falls, the sheathing and drawing of weapons, and the clips' own
//! `Playsound` events. All of it is the creature's animation-event sound player of the exe
//! (`0x006B6290`, DAOLib dev/AUDIO.md "Q8. Animation events", lib-agent-2's reading), which runs on
//! every event a clip raises and turns it into FMOD event paths through the `sound_*` tables.
//!
//! The clips' events ride the clips: [`add_events`] puts a clip's sound events (its `.evt`) into
//! the Bevy clip, which raises them as it plays at whatever rate, looped or not, and [`ClipSound`]
//! carries each to the one system here.
//!
//! The walk/run parameter is ramped by the creature's movement state (`UpdateMovementSoundState` 0x006AD8F0, read from the
//! creature's controller: [`crate::world::level::Walker::sound_state`]), not from its speed.
//!
//! Here the weapon emitter is the creature's body, where the engine's is the wield slot's place, and the hit of an ability
//! cast (`|PlayHit`) takes the creature's attack target.

use crate::audio::mixer::{Listener, Mixer, Spatial, VoiceId, VoiceSpec, to_game};
use crate::audio::soundbank::parts;
use crate::creature::clipset::ClipSet;
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::Install;
use bevy::animation::graph::AnimationNodeIndex;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::Index;

/// The animation event ids that make a sound (events.gda; AUDIO.md 8.2).
const SOUND_IDS: [u32; 14] = [1, 3, 4, 5, 6, 7, 9, 10, 14, 17, 18, 19, 20, 28];

/// A sound event of a clip, reached.
#[derive(Message, Clone, Debug)]
pub struct ClipSound {
    pub entity: Entity,
    pub id: u32,
    pub text: String,
    pub weight: f32,
}

/// A projectile's sounds, a ranged attack's arrow or an ability's bolt (CProjectile, DAOLib dev/EFFECTS.md "prj_base"):
/// its row's `SoundFlying` loops from the launch, following it, and stops at the arrival, where the target gives the
/// impact `sound_weapon_hits[SoundMatType][the target's armour]` (the target's slot 54, `0x006A0220`).
#[derive(Message, Clone, Debug)]
pub struct ProjectileSound {
    pub shooter: u32,
    pub target: u32,
    /// The prj_base row.
    pub row: i32,
    pub phase: ProjectilePhase,
}

#[derive(Clone, Debug)]
pub enum ProjectilePhase {
    /// Launched from `from` toward `to` (the game's space), arriving after `seconds`.
    Launched { from: Vec3, to: Vec3, seconds: f32 },
    /// Arrived at the target; `hit` when it struck it (a missed arrow flies past it and its impact is not the target's;
    /// a blocked one stops short).
    Arrived { hit: bool },
    /// Stopped by a wall at `at` (the arrow's sweep, 0x007E8C10, at its static hit 0x007E8CCE), whose surface is a row of
    /// `sound_geometry_mat_types`: the sweep plays the surface's impact there and then (0x007E67F0, see [`wall_impact`]).
    Wall { at: Vec3, surface: i32 },
}

/// The impact a projectile makes on a wall (0x007E67F0 → 0x005BCAB0): the row is the projectile's prj_base `SoundMatType`
/// (none when its cell cannot be read), the column the surface's `sound_geometry_mat_types` `Label` (none when the row
/// cannot be read; an empty label or "INVALID" is "Unknown"), trimmed of spaces and tabs (0x00ADEE0C), found in
/// `sound_weapon_hits` by name (the GDA's column hash ignores case: "Hollow_wood" is "Hollow_Wood"). The event is played
/// at the hit point (`ScriptBackend::ForScript_PlaySound` 0x005BC7F0 with the hit record, whose first vector is the point).
fn wall_impact(install: &Index, material: Option<i32>, surface: i32) -> Option<String> {
    let material = material.filter(|m| *m >= 0)?;
    let label = match install
        .table_cell("sound_geometry_mat_types.gda", surface, "Label")
        .ok()?
    {
        daolib_sys::Cell::Text(t) => t,
        _ => return None,
    };
    // The empty/INVALID test is on the untrimmed label (0x005BCB34); the trim follows, so a label of only spaces or tabs is
    // an empty column, which names no cell: nothing plays.
    let column = if label.is_empty() || label == "INVALID" {
        "Unknown"
    } else {
        label.trim_matches([' ', '\t'])
    };
    if column.is_empty() {
        return None;
    }
    cell_text(install, "sound_weapon_hits.gda", material, column)
}

/// A clip's sound events (`<stem>.evt`) put into the Bevy clip, and the movement controller's (event 25).
pub fn add_events(install: &Index, file: &str, clip: &mut AnimationClip) {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default();
    // The movement controller's own among them (25, MvmtSetTransition: movement/transition.rs).
    crate::movement::transition::add_events(install, file, &events, clip);
    crate::creature::node_events::add_events(&events, clip);
    for e in events.into_iter().filter(|e| SOUND_IDS.contains(&e.id)) {
        let (id, text) = (e.id, e.text);
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, weight| {
            commands.write_message(ClipSound {
                entity,
                id,
                text: text.clone(),
                weight,
            });
        });
    }
}

/// The ground's sound byte under the creatures (set by the level; the game's coordinates).
fn surface_byte(grid: Option<&crate::movement::walk::Grid>, at: Vec3) -> u8 {
    grid.map_or(0, |g| g.0.sound_byte(at.truncate()))
}

/// A table's cell as text, none when it is missing or empty.
fn cell_text(install: &Index, table: &str, row: i32, column: &str) -> Option<String> {
    match install.table_cell(table, row, column).ok()? {
        daolib_sys::Cell::Text(t) if !t.trim().is_empty() => Some(t.trim().to_owned()),
        _ => None,
    }
}

fn cell_int(install: &Index, table: &str, row: i32, column: &str) -> Option<i32> {
    install.table_number(table, row, column).ok().map(|v| v as i32)
}

/// The worksheet `CAppearance::EquipmentVariationTable` (0x00748550) answers for a slot with no variation or no base item.
const DEFAULT_VARIATION_SHEET: i32 = 0x50;

/// A slot's item's variation row's SoundMatType (CAppearance::GetSlotSoundMatType 0x007485D0 over
/// EquipmentVariationTable 0x00748550): the row of the worksheet bitm_base's Variation_Worksheet names for the base item;
/// no variation or no base item reads table 0x50's row; none for a base item without a worksheet.
fn chest_variation_sound(install: &Index, base_item: i32, variation: i32) -> Option<i32> {
    // 0x007485A9: no variation (a byte of 0xFF) or no base item (0xFFFF) is the default table 0x50, not none.
    let sheet = if variation as i8 == -1 || base_item as i16 == -1 {
        DEFAULT_VARIATION_SHEET
    } else {
        cell_int(install, "bitm_base.gda", base_item, "Variation_Worksheet")?
    };
    install
        .worksheet_cell(sheet, variation, "SoundMatType")
        .ok()
        .and_then(|c| c.number())
        .map(|v| v as i32)
}

/// What a creature's sounds are made of, from its appearance, its items and the ground.
#[derive(Clone, Debug)]
pub struct Materials {
    pub footstep: String,
    pub size: String,
    pub armour: i32,
    pub right: i32,
    pub left: i32,
}

/// The armour material values the sound tables have rows for (AUDIO.md 8.2); the rest is Flesh (16).
fn clamp_armour(v: i32) -> i32 {
    if matches!(v, 10..=13 | 16..=18 | 23..=25) {
        v
    } else {
        16
    }
}

/// script.ldf's `INVENTORY_SLOT_CHEST`.
const SLOT_CHEST: i32 = 4;

/// A hand's sound material when none is read (`SetSoundMaterials` 0x006A0910 sets +0x938 and +0x93C to -1 at 0x006A0ABE).
const NO_HAND_MATERIAL: i32 = -1;

/// A creature's sound materials (0x006A0910): apr_base's footstep type, size, unarmed material and
/// default armour; the chest's material over the default; the hands' weapons' `InvSoundType`.
pub fn materials(install: &Index, world: &paragon_core::World, id: u32) -> Option<Materials> {
    let o = world.get(id)?;
    // 0x006A095B: the apr_base row is the appearance's word (+0x58) as it is, row 0 included.
    let a = o.appearance;
    let apr = "apr_base.gda";
    let flag = |c: &str| cell_int(install, apr, a, c).unwrap_or(0) != 0;
    // 0x006A0ABE: both hands' materials start at -1 (NO_HAND_MATERIAL) and the unarmed read (0x7D86F95A) overwrites one only
    // where it succeeds, so an apr_base row without it leaves the hand at -1.
    let unarmed = cell_int(install, apr, a, "Sound_Unarmed");
    let mut armour = cell_int(install, apr, a, "Sound_Default_Armor").unwrap_or(16);
    if !flag("Disabled_Armor_Sounds")
        && let Some(item) = o
            .equipped
            .get(&SLOT_CHEST)
            .and_then(|i| world.get(*i))
            .and_then(|i| i.item.as_ref())
        && item.material > 0
    {
        if let Some(m) = cell_int(install, "materialtypes.gda", item.material, "Sound_MatType")
            && m > 0
        {
            armour = m;
        }
        // The chest item's variation row's SoundMatType, when above 0, replaces it
        // (CAppearance::GetSlotSoundMatType 0x007485D0, in SetSoundMaterials 0x006A0910 inside the same test: armour sounds
        // on and a material above 0). The row is in the table its base item's Variation_Worksheet names
        // (EquipmentVariationTable 0x00748550); an item with no variation (0xFF) has none.
        if let Some(m) = chest_variation_sound(install, item.base_item, item.variation)
            && m > 0
        {
            armour = m;
        }
    }
    let hand = |slot: i32| {
        // 0x006A0AFC and 0x006A0B03/0x006A0B3C: the flag set or the slot empty reads the unarmed material.
        let item = o
            .equipped
            .get(&slot)
            .and_then(|i| world.get(*i))
            .and_then(|i| i.item.as_ref());
        match item {
            Some(item) if !flag("Disabled_Weapon_Sounds") => {
                // 0x006A0BE0, 0x006A0BF3: a held item stores bitm_base's InvSoundType (0x7E0505A1), -1 where the cell is
                // missing (the local is set to -1 before the read).
                cell_int(install, "bitm_base.gda", item.base_item, "InvSoundType").unwrap_or(NO_HAND_MATERIAL)
            }
            _ => unarmed.unwrap_or(NO_HAND_MATERIAL),
        }
    };
    Some(Materials {
        footstep: cell_text(install, apr, a, "Sound_Footstep_Type").unwrap_or_else(|| "Humanoid_Large".into()),
        size: cell_text(install, apr, a, "Sound_Monster_Size").unwrap_or_else(|| "Medium".into()),
        armour: clamp_armour(armour),
        right: hand(0),
        left: hand(1),
    })
}

/// The label `CCreature::PlayImpactSound` (0x006A0220) looks the hit up by for a creature target: slot 0's material type
/// (`GetSlotMaterialType` 0x00747DB0, the chest's appearance slot) turned to its SoundMatType by materialtypes (table 0x59,
/// column 0xBB8AD13B; kept as it is where the row has none), then that row's Label in sound_item_materials (table 0x99).
/// The material is read at 0x006A0270, the label's test at 0x006A02E6 and 0x006A0343: an empty label or "INVALID" is "Unknown"
/// (0x006A0341 to 0x006A035E).
fn impact_armour_label(install: &Index, target: &paragon_core::Object) -> String {
    // A slot nothing has written holds the appearance constructor's -1; the template's equips write it
    // through `SetSlotFromItem` as they are made (0x006C1801).
    let mut material = target.creature.slot_looks.get_slot_material_type(CHEST_APPEARANCE_SLOT);
    if let Some(m) = cell_int(install, "materialtypes.gda", material, "Sound_MatType") {
        material = m;
    }
    match material_label(install, material) {
        Some(l) if l != "INVALID" => l,
        _ => UNKNOWN_LABEL.to_owned(),
    }
}

/// The appearance slot of the chest (`SlotOfInventorySlot` 0x007480D0: inventory slot 4 to 0).
const CHEST_APPEARANCE_SLOT: u8 = 0;

/// The label `PlayImpactSound` uses for an empty or "INVALID" one (the string at 0x006A0341).
const UNKNOWN_LABEL: &str = "Unknown";

/// The label of a `sound_item_materials` row, the column its materials name in the hit and body
/// fall tables (`Armor-Chain`).
fn material_label(install: &Index, row: i32) -> Option<String> {
    cell_text(install, "sound_item_materials.gda", row, "Label")
}

/// Plays an event once at a place, picking one wave of each of its parts. `at` is the game's
/// space; none plays it unattenuated (the controlled creature's own sounds). Nothing plays for an
/// event that does not exist (the data names some that don't) or is out of earshot.
pub fn play_event(
    mixer: &mut Mixer,
    listener: &Listener,
    path: &str,
    at: Vec3,
    attenuated: bool,
    values: &[(&str, f32)],
    what: &str,
) {
    start_event(mixer, listener, path, at, attenuated, false, false, values, what);
}

/// [`play_event`] for an event that is kept: its looping parts loop (an effect's duration sound)
/// until the caller stops the voices returned. `cutscene_scale` is `SoundEventInstance::Start`'s second argument (0x005BAC80):
/// asked, a sound started in a conversation or a cutscene has its custom rolloff widened and its `cutscene` parameter at 1
/// ([`paragon_core::audio::cutscene_start`]).
#[allow(clippy::too_many_arguments)]
pub fn start_event(
    mixer: &mut Mixer,
    listener: &Listener,
    path: &str,
    at: Vec3,
    attenuated: bool,
    keep: bool,
    cutscene_scale: bool,
    values: &[(&str, f32)],
    what: &str,
) -> Vec<VoiceId> {
    if mixer.off || path.is_empty() {
        return Vec::new();
    }
    let Some(event) = mixer.bank.event(path) else {
        debug!("sound: no event {path}");
        return Vec::new();
    };
    // Ambient VO beyond sound_settings row 1's limit is not started (the resolver, 0x005BA66C).
    if mixer.refuses_ambient_vo(path, &event.event().category, 0) {
        debug!(
            "sound: {what} {path} refused, {} ambient voices playing",
            mixer.ambient_vo
        );
        return Vec::new();
    }
    // FMOD_MODE: 0x10 is 3-D (else the event is heard as it is); 0x04000000 rolls it off along the
    // event's own curve out to its farthest distance, any other kind (log, linear) by the usual law
    // from the nearest, which fades but does not end (DAOLib dev/AUDIO.md, "VO is 3-D at its speaker").
    let attenuated = attenuated && event.event().mode & 0x10 != 0;
    let custom_rolloff = event.event().mode & 0x0400_0000 != 0;
    let max = if custom_rolloff {
        event.event().max_distance
    } else {
        f32::MAX
    };
    // The start's cutscene block (0x005BAD48..0x005BADF9), on the category as the event names it.
    let block = paragon_core::audio::cutscene_start(
        cutscene_scale,
        mixer.mode,
        &event.event().category,
        1.0,
        mixer.settings.conversation_scale,
    );
    let scale = block.and_then(|b| b.scale).unwrap_or(1.0);
    let reach = if custom_rolloff { max * scale } else { max };
    let distance = if listener.placed { at.distance(listener.at) } else { 0.0 };
    if attenuated && distance > reach.max(1.0) {
        debug!(
            "sound: {what} {path} out of earshot ({:.0} m, event reaches {max:.0} m)",
            at.distance(listener.at)
        );
        return Vec::new();
    }
    // The "(distance)" parameter is the emitter's distance from the listener, as FMOD sets it: the
    // layers of a weapon's swish fade in over it.
    let mut values = values.to_vec();
    values.push(("(distance)", distance));
    if block.is_some_and(|b| b.cutscene_parameter) {
        values.push(("cutscene", 1.0));
    }
    let mut started = Vec::new();
    for part in parts(&event, &values) {
        let Some(i) = part.pick(None) else { continue };
        let (wave, _, file) = &part.entries[i];
        let mut spec = VoiceSpec::new(format!("{what} {path} [{file}]"), wave.clone(), part.gain);
        spec.pitch = part.pitch;
        spec.category = event.event().category.to_ascii_lowercase();
        // The fade-out property is in ms (`Load` 0x005BAB36 raises it to at least 34).
        spec.fade_out = std::time::Duration::from_millis(u64::from(event.event().fade_out_ms))
            .as_secs_f32()
            .max(crate::audio::mixer::MIN_FADE_OUT);
        spec.looping = keep && part.repeat == crate::audio::soundbank::Repeat::Loop;
        spec.spatial = attenuated.then(|| Spatial {
            at,
            min: event.event().min_distance.max(1.0),
            max,
            envelope: part.distance_envelope().cloned(),
            occludable: crate::audio::occlusion::occludable_category(&spec.category),
            scale,
            custom_rolloff,
            relative: event.event().mode & HEAD_RELATIVE != 0,
        });
        started.push(mixer.play(spec));
    }
    mixer.start_pauses(&started, &event);
    started
}

/// The metres above a speaker's position that its voice's emitter sits (`PlayVO` 0x00A5DA60 places it at the object's position
/// plus (0, 0, 1.8), the double at 0x00AFEBA0, again whenever the position changes: 0x00A5CD50, 0x00A5CDF0).
pub const VOICE_EMITTER_HEIGHT: f32 = 1.8;

/// A line's voice as `PlayVO` plays it (0x00A5DA60): the voice event `path` (`<bank>/VO/<strref>_m`) through the mixer, at
/// `at` when the event is 3-D (VOconversation and VOambient: mode 0x04080010; VOnarration, 0x00180008, is 2-D), with the
/// event's own volume, category, fade-out and rolloff. The start passes no cutscene scale (0x00A5DCFB: 0), and nothing refuses
/// a voice for its distance: the line is timed by its clip. None where there is no such event, or the mixer is off.
pub fn start_voice(mixer: &mut Mixer, listener: &Listener, path: &str, at: Vec3) -> Option<Vec<VoiceId>> {
    if mixer.off {
        return None;
    }
    let event = mixer.bank.event(path)?;
    let mode = event.event().mode;
    let custom_rolloff = mode & 0x0400_0000 != 0;
    let spatial = mode & 0x10 != 0;
    let distance = if listener.placed { at.distance(listener.at) } else { 0.0 };
    let mut started = Vec::new();
    for part in parts(&event, &[("(distance)", distance)]) {
        let Some(i) = part.pick(None) else { continue };
        let (wave, _, file) = &part.entries[i];
        let mut spec = VoiceSpec::new(format!("voice {path} [{file}]"), wave.clone(), part.gain);
        spec.pitch = part.pitch;
        spec.category = event.event().category.to_ascii_lowercase();
        // The fade-out property is in ms (`Load` 0x005BAB36 raises it to at least 34).
        spec.fade_out = std::time::Duration::from_millis(u64::from(event.event().fade_out_ms))
            .as_secs_f32()
            .max(crate::audio::mixer::MIN_FADE_OUT);
        spec.spatial = spatial.then(|| Spatial {
            at,
            min: event.event().min_distance.max(1.0),
            max: if custom_rolloff {
                event.event().max_distance
            } else {
                f32::MAX
            },
            envelope: part.distance_envelope().cloned(),
            occludable: crate::audio::occlusion::occludable_category(&spec.category),
            scale: 1.0,
            custom_rolloff,
            relative: mode & HEAD_RELATIVE != 0,
        });
        started.push(mixer.play(spec));
    }
    mixer.start_pauses(&started, &event);
    (!started.is_empty()).then_some(started)
}

/// `FMOD_3D_HEADRELATIVE`, in an event's mode (`GetEventProperties` 0x005BE8E0 tests property 19 for 0x40000): its position
/// is an offset from the listener.
const HEAD_RELATIVE: u32 = 0x0004_0000;

/// Each creature's state for its sounds.
#[derive(Default)]
struct Voice {
    /// The last step of each foot (right, left) and the last foley that played, in the wall clock's milliseconds.
    last_foot: [u32; 2],
    last_foley: u32,
    /// The sound instances the footsteps and the foley keep, a slot each (CCCreature +0x948 and +0x94C the left and right
    /// foot, +0x95C and +0x960 the foley's two, 0x006B6290): a sound started in a slot stops the one that was in it
    /// (`PlayMovementSoundInstance` 0x006AA940, `SoundEventInstance::Stop`).
    feet: [Vec<VoiceId>; 2],
    foley: [Vec<VoiceId>; 2],
    /// Which foley slot the next sound takes (+0x968, flipped after each one that played).
    foley_flip: bool,
    /// The sounds kept by the clip that raised them, released with it (`AnimBase::KeepClipEventHandle` 0x00A60260): the
    /// clip is the creature's main node at the event [inferred: the exe keys by the clip's name, and the event does not
    /// carry the node].
    attached: Vec<(AnimationNodeIndex, VoiceId)>,
    /// The sounds the creature's two emitters hold (CCCreature +0x870 and +0x8D0), which `StopAllSounds` ends: every clip sound but the
    /// footsteps and the foley, which play in slots of their own (`PlayAnimationEventSound` 0x006B6290: ids 14 and 17 go to
    /// `PlayMovementSoundInstance` 0x006AA940, whose instance no emitter holds; every other id goes to `PlayOnEmitter`).
    emitter: Vec<VoiceId>,
    /// The walk/run parameter, 0 to 1.
    gait: f32,
    /// Where it last rustled in the vegetation and the distance for the next (`CCCreature` +0x9F0 and +0xA00).
    rustle: Option<paragon_core::Rustle>,
}

#[derive(Resource, Default)]
struct Voices(HashMap<Entity, Voice>);

/// `CCCreature::StopAllSounds` (0x0069E590): the creature's emitters stop every sound they hold (`SoundEmitter::StopAllInstances`
/// 0x005B95C0: `SoundEventInstance::Stop(instance, 0)` on each, the event's own fade-out).
#[derive(Message, Clone, Copy, Debug)]
pub struct StopAllSounds(pub Entity);

/// The messages of [`StopAllSounds`]: the two emitters' calls (0x0069E599, the tail jump 0x0069E5A5) are one list here.
fn stop_all_sounds(mut stops: MessageReader<StopAllSounds>, mut mixer: ResMut<Mixer>, mut voices: ResMut<Voices>) {
    for StopAllSounds(entity) in stops.read() {
        if let Some(voice) = voices.0.get_mut(entity) {
            for id in voice.emitter.drain(..) {
                mixer.stop_event(id);
            }
        }
    }
}

/// The fade of a sound stopped by its clip (`StopEvent` 0x005BE650: event property 0x25, the fade-out, set to 400 ms before
/// `Event::stop`; `sound_settings` row 6).
const CLIP_RELEASE_FADE: f32 = 0.4;

/// A foot's steps are more than this many milliseconds apart by `GetTickCount` (the creature's animation-event handler
/// 0x006B6290, event 0xD: `last < now - 0x230` for each of the two timestamps +0x940, +0x944, set only when the sound
/// played). It is a literal of the exe: `sound_settings` rows 3 (560) and 4 (260) say the same and are never read ("NOT
/// IMPLEMENTED YET", Settings::Load 0x005B5F20 reads rows 0, 1, 9, 14, 15, 17 and 20 only).
const STEP_GAP_MS: u32 = 0x230;
/// The foley's (event 0x10, timestamp +0x964: `last < now - 0x104`; the slot toggle +0x968 flips with the stamp).
const FOLEY_GAP_MS: u32 = 0x104;

/// The handler's gate (0x006B6290): a sound is let through when its last was before `now - gap`, in `GetTickCount`'s
/// wrapping milliseconds (the unsigned compare: a clock below the gap wraps and lets it through).
fn gap_passed(last: u32, now: u32, gap: u32) -> bool {
    last < now.wrapping_sub(gap)
}

pub struct CreatureSoundPlugin;

impl Plugin for CreatureSoundPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Voices>()
            .init_resource::<Flights>()
            .add_message::<ProjectileSound>()
            .add_message::<StopAllSounds>()
            .add_systems(
                Update,
                (gait_and_vegetation, release_clip_sounds, clip_sounds, stop_all_sounds).chain(),
            )
            // In the frame the scripts launch or land a projectile (use_abilities, then carry_out).
            .add_systems(
                Update,
                projectile_sounds.after(crate::scripting::world_pass::update_creatures),
            );
    }
}

/// `Audio::ShouldPlayMovementSound` (0x007C4A80) for a creature: its size, the level of detail its band draws and the game's mode.
fn movement_sound_allowed(w: &paragon_core::World, id: u32, m: &Materials) -> bool {
    let lod = crate::creature::model_lod::lod_of_band(paragon_core::band(w, id));
    paragon_core::should_play_movement_sound(&m.size, lod, w.interface.game_mode)
}

/// The game's position of an entity, metres.
fn game_at(g: &GlobalTransform) -> Vec3 {
    to_game(g.translation())
}

/// Each creature's gait from its speed (the walk/run parameter ramps over a second), and the vegetation's rustle as it goes
/// through it (`CCCreature::PlayVegetationSound` 0x006A5510, called from `OnPositionChanged` 0x006B5EF0 and
/// `UpdateSoundEmitters`, so for every creature at every update with no test of speed or distance to the listener):
/// a one-shot where the creature is past its threshold from its last rustle (`paragon_core::Rustle`) and the ground's high
/// nibble is above 0.
#[allow(clippy::too_many_arguments)]
fn gait_and_vegetation(
    time: Res<Time>,
    install: Res<Install>,
    mut world: ResMut<ScriptWorld>,
    grid: Option<Res<crate::movement::walk::Grid>>,
    listener: Res<Listener>,
    mut mixer: ResMut<Mixer>,
    mut voices: ResMut<Voices>,
    creatures: Query<(
        Entity,
        &GlobalTransform,
        &ScriptObject,
        Option<&crate::world::level::Walker>,
    )>,
) {
    let _phase = daolib_sys::profile::phase("sys creature_sound::gait_and_vegetation");
    let dt = time.delta_secs();
    if !listener.placed {
        return;
    }
    for (entity, g, so, walker) in &creatures {
        let at = game_at(g);
        let v = voices.0.entry(entity).or_default();
        // `UpdateMovementSoundState` (0x006AD8F0) by the mover's state byte (+0xB20): the controller's, 0 for a creature with none.
        let state = walker.map_or(0, crate::world::level::Walker::sound_state);
        v.gait = paragon_core::movement_sound_gait(state, v.gait, dt);
        let veg = i32::from(surface_byte(grid.as_deref(), at) >> 4); // the high nibble of +0xB6C, 0x006A5510
        let rustle = v.rustle.get_or_insert_with(paragon_core::Rustle::default);
        if !rustle.due(at.to_array(), veg) {
            continue;
        }
        let Some(m) = materials(&install.0, &world.0, so.0) else {
            continue;
        };
        if !movement_sound_allowed(&world.0, so.0, &m) {
            continue;
        }
        // 0x006A5655: the place and the threshold are renewed whether or not the table has a sound for the row.
        rustle.rustled(at.to_array(), world.0.random.crt_rand());
        if let Some(path) = cell_text(&install.0, "sound_vegetation_type.gda", veg, &m.size) {
            let controlled = so.0 == world.0.hero();
            play_event(&mut mixer, &listener, &path, at, !controlled, &[], "vegetation");
        }
    }
}

/// The clip event a placeable's own sound is (events.gda 27, PlaceableSound: a door's ClosedToOpened).
const PLACEABLE_SOUND: u32 = 27;

/// A placeable's clip's sound events put into the Bevy clip: its PlaceableSound, whose text names a column of
/// placeable_types that its row gives the event of (CCPlaceable's handler 0x0074C360: `ClosedToOpened` is
/// `glo_fly_plc/da_doors/door_open/small_open`; DAOLib dev/AUDIO.md 8.8). Played at the placeable, attenuated (inferred:
/// the play after the lookup is not followed).
pub fn add_placeable_events(install: &Index, file: &str, clip: &mut AnimationClip) {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default();
    for e in events.into_iter().filter(|e| e.id == PLACEABLE_SOUND) {
        let text = e.text;
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, weight| {
            commands.write_message(ClipSound {
                entity,
                id: PLACEABLE_SOUND,
                text: text.clone(),
                weight,
            });
        });
    }
}

/// A clip let go lets go the sounds its events kept: each fades out over 0.4 s (`AnimBase::ReleaseClipAttachments`
/// 0x00A603C0, called from `SetWeight` 0x00A605E0 with weight 0 and from `StopClipGroup` 0x00A60740).
fn release_clip_sounds(mut mixer: ResMut<Mixer>, mut voices: ResMut<Voices>, mut sets: Query<(Entity, &mut ClipSet)>) {
    for (entity, mut set) in &mut sets {
        let released = set.take_released();
        if released.is_empty() {
            continue;
        }
        let Some(voice) = voices.0.get_mut(&entity) else {
            continue;
        };
        voice.attached.retain(|&(node, id)| {
            let go = released.contains(&node);
            if go {
                mixer.fade_out(id, CLIP_RELEASE_FADE);
            }
            !go
        });
    }
}

/// The creature's sounds for each sound event its clips raised (0x006B6290).
#[allow(clippy::too_many_arguments)]
fn clip_sounds(
    mut events: MessageReader<ClipSound>,
    real: Res<Time<Real>>,
    install: Res<Install>,
    world: Res<ScriptWorld>,
    grid: Option<Res<crate::movement::walk::Grid>>,
    listener: Res<Listener>,
    mut mixer: ResMut<Mixer>,
    mut voices: ResMut<Voices>,
    creatures: Query<(&GlobalTransform, &ScriptObject, Option<&ClipSet>)>,
    names: Query<&Name>,
) {
    let _phase = daolib_sys::profile::phase("sys creature_sound::clip_sounds");
    let now = real.elapsed().as_millis() as u32;
    let install = &install.0;
    for ev in events.read() {
        if ev.weight < 0.01 || mixer.off {
            continue;
        }
        debug!(
            "sound: clip event {} {:?} of {:?} {:?} (weight {:.2})",
            ev.id,
            ev.text,
            ev.entity,
            names.get(ev.entity).ok(),
            ev.weight
        );
        let Ok((g, so, clip_set)) = creatures.get(ev.entity) else {
            continue;
        };
        let w = &world.0;
        if ev.id == PLACEABLE_SOUND {
            let path = w
                .get(so.0)
                .and_then(|o| cell_text(install, "placeable_types.gda", o.appearance, ev.text.trim()));
            match path {
                Some(path) => play_event(&mut mixer, &listener, &path, game_at(g), true, &[], "placeable"),
                None => debug!("sound: placeable {} has no {:?}", so.0, ev.text),
            }
            continue;
        }
        let Some(m) = materials(install, w, so.0) else { continue };
        // The footsteps and the foley, and the vegetation's rustle, are the movement sounds the gate refuses for a far model.
        if matches!(ev.id, 14 | 17) && !movement_sound_allowed(w, so.0, &m) {
            continue;
        }
        let ground = game_at(g);
        let controlled = so.0 == w.hero();
        let body = ground + Vec3::Z * 0.9;
        let at = body;
        let left = ev.text.contains("|Left");
        let surface = i32::from(surface_byte(grid.as_deref(), ground) & 0xF);
        let state = voices.0.entry(ev.entity).or_default();
        // The voices the last play started, for the sounds that are kept.
        let started = std::cell::RefCell::new(Vec::new());
        // Whether the last `play` had an event path to play: `PlayAnimationEventSound` (0x006B6290) calls
        // `PlayMovementSoundInstance` once per path `LookupSoundEventPaths` gives, so with none the slot is left alone.
        let tried = std::cell::Cell::new(false);
        // The sounds started through the emitters (every id but 14 and 17, see `Voice::emitter`).
        let emitted = std::cell::RefCell::new(Vec::new());
        let stealthed = w
            .get(so.0)
            .is_some_and(|o| o.state.get("stealth").copied().unwrap_or(0) != 0);
        // `sound_settings` row 0, through the manager's settings (audio/mixer.rs): none where the table lacks it.
        let stealth_db = mixer.settings.stealth_db.unwrap_or(0.0);
        let mut play = |path: Option<String>, values: &[(&str, f32)], what: &str| match path {
            Some(p) => {
                tried.set(true);
                // 0x006B6290 passes the cutscene scale on (DAOLib dev/AUDIO.md, row 14's callers).
                let voices = start_event(&mut mixer, &listener, &p, at, !controlled, false, true, values, what);
                // A stealthed creature's footsteps and foley are quieter (`SetStealthEnabled` 0x006A2400 sets the
                // four movement emitters' volume to `sound_settings` row 0). Its sounds are the ones those emitters play
                // (ids 14 and 17); that a sound started after the change keeps the volume is inferred.
                if stealthed && matches!(ev.id, 14 | 17) {
                    for &v in &voices {
                        mixer.add_decibels(v, stealth_db);
                    }
                }
                emitted.borrow_mut().extend(voices.iter().copied());
                *started.borrow_mut() = voices;
            }
            None => debug!("sound: {what} of {} has no event (surface {surface}, {:?})", so.0, m),
        };
        // A sound kept in a slot stops the one before it (always, as `PlayMovementSoundInstance` stops it first), and is attached to the clip that played it
        // (`PlayMovementSoundInstance` 0x006AA940, `KeepClipEventHandle` 0x00A60260; only ids 14 and 17 fill the handle).
        let mut to_stop = Vec::new();
        let mut keep = |slot: &mut Vec<VoiceId>, attached: &mut Vec<(AnimationNodeIndex, VoiceId)>| {
            let new = std::mem::take(&mut *started.borrow_mut());
            // The slot's old sound is stopped before the new one is resolved and started (`Stop` at 0x006AA9A7 comes before
            // `Resolve` and `Start`; the play is called at 0x006B6612, 0x006B664F and 0x006B66AF of 0x006B6290), so it is gone even where nothing new plays.
            if tried.replace(false) {
                to_stop.append(slot);
            }
            if new.is_empty() {
                return false;
            }
            if let Some(node) = clip_set.and_then(ClipSet::main) {
                attached.extend(new.iter().map(|&v| (node, v)));
            }
            *slot = new;
            true
        };
        let hand_material = |left: bool| if left { m.left } else { m.right };
        let weapon_action =
            |left: bool, column: &str| cell_text(install, "sound_weapon_actions.gda", hand_material(left), column);
        match ev.id {
            14 => {
                // `BuildFootDownSoundKey` (0x006AAAA0) builds no key for the controlled creature of appearance 12 while its
                // gait is up (0x006AAB15); the sound is not played.
                if !paragon_core::build_foot_down_sound_key(
                    controlled,
                    w.get(so.0).map_or(0, |o| o.appearance),
                    state.gait,
                ) {
                    continue;
                }
                let foot = usize::from(left);
                if !gap_passed(state.last_foot[foot], now, STEP_GAP_MS) {
                    continue;
                }
                let path = if ev.text.contains("|Scuff") {
                    cell_text(install, "sound_movement_scuffing.gda", surface, "ScuffingSound")
                } else {
                    cell_text(install, "sound_movement_footsteps.gda", surface, &m.footstep)
                };
                let walk_run = state.gait;
                started.borrow_mut().clear();
                play(path, &[("walk/run", walk_run)], "footstep");
                // The foot down's sound plays in a movement slot (`PlayMovementSoundInstance` 0x006AA940, from `PlayAnimationEventSound`
                // 0x006B6290), which no emitter holds.
                emitted.borrow_mut().clear();
                // The stamp is taken only when a sound started (`PlayMovementSoundInstance`'s answer, 0x006B6290).
                if keep(&mut state.feet[foot], &mut state.attached) {
                    state.last_foot[foot] = now;
                }
            }
            17 => {
                if !gap_passed(state.last_foley, now, FOLEY_GAP_MS) || ev.text.trim().is_empty() {
                    continue;
                }
                let walk_run = state.gait;
                started.borrow_mut().clear();
                play(
                    cell_text(install, "sound_movement_foley.gda", m.armour, ev.text.trim()),
                    &[("walk/run", walk_run)],
                    "foley",
                );
                // The foley takes a movement slot as well (0x006B6290 -> `PlayMovementSoundInstance`), not an emitter.
                emitted.borrow_mut().clear();
                // The two slots take it in turn, the turn passing when the sound played (0x006B6290).
                let slot = usize::from(state.foley_flip);
                if keep(&mut state.foley[slot], &mut state.attached) {
                    state.last_foley = now;
                    state.foley_flip = !state.foley_flip;
                }
            }
            18 => {
                play(
                    cell_text(install, "sound_bodyfall_creat_size.gda", surface, &m.size),
                    &[],
                    "bodyfall",
                );
                let label = material_label(install, m.armour);
                play(
                    label.and_then(|l| cell_text(install, "sound_bodyfall_foley.gda", surface, &l)),
                    &[],
                    "bodyfall foley",
                );
            }
            19 => play(weapon_action(left, "Swish"), &[], "swish"),
            9 => play(weapon_action(left, "LoadProjectile"), &[], "load"),
            10 => play(weapon_action(left, "Fire"), &[], "fire"),
            3 => play(weapon_action(false, "Sheath"), &[], "draw"),
            4 => play(weapon_action(true, "Sheath"), &[], "draw"),
            5 => play(weapon_action(false, "Unsheath"), &[], "sheathe"),
            6 => play(weapon_action(true, "Unsheath"), &[], "sheathe"),
            20 | 28 => play(
                Some(ev.text.trim().to_owned()).filter(|t| !t.is_empty()),
                &[],
                "clip sound",
            ),
            1 | 7 => {
                // An attack's impact (1) or a cast's hit (7 with `|PlayHit`): the weapon's material
                // against what the target is made of (AUDIO.md 8.6).
                if ev.id == 7 && !ev.text.contains("|PlayHit") {
                    continue;
                }
                let Some(attacker) = w.get(so.0) else { continue };
                let hands = &attacker.creature.attack.hands;
                let record = hands[usize::from(left)];
                if ev.id == 1 && matches!(record.result, 0 | 3 | 8) {
                    continue;
                }
                let target = w.get(record.target);
                let path = match target {
                    Some(t) if t.kind == paragon_core::ObjectType::Creature => {
                        let label = impact_armour_label(install, t);
                        cell_text(install, "sound_weapon_hits.gda", hand_material(left), &label)
                    }
                    // A placeable's own impact (`CCPlaceable::PlayImpactSound` 0x0074C110: the material's label against
                    // placeable_types, played by the placeable's slot 0x24).
                    Some(t) if t.kind == paragon_core::ObjectType::Placeable => {
                        material_label(install, hand_material(left))
                            .and_then(|l| cell_text(install, "placeable_types.gda", t.appearance, &l))
                    }
                    _ if ev.id == 7 => material_label(install, 0)
                        .and_then(|l| cell_text(install, "sound_weapon_hits.gda", hand_material(left), &l)),
                    _ => None,
                };
                play(path, &[], "hit");
            }
            _ => {}
        }
        for old in to_stop {
            mixer.stop_event(old);
        }
        state.emitter.retain(|&v| mixer.alive(v));
        state.emitter.extend(emitted.into_inner());
    }
}

/// m2da_base's Projectiles, prj_base.
const PROJECTILES: i32 = 1006;

/// A projectile's flying sound under way.
struct InFlight {
    shooter: u32,
    target: u32,
    from: Vec3,
    to: Vec3,
    started: f32,
    seconds: f32,
    voices: Vec<VoiceId>,
}

#[derive(Resource, Default)]
struct Flights(Vec<InFlight>);

/// A flying sound left without its arrival (the shot cleared in flight) is stopped this long after it was due.
const FLIGHT_GRACE: f32 = 1.0;

/// The projectiles' sounds (`ProjectileSound`): the flying loop started at the launch and moved along the flight each
/// frame, stopped at the arrival, and the impact on the target.
#[allow(clippy::too_many_arguments)]
fn projectile_sounds(
    mut events: MessageReader<ProjectileSound>,
    time: Res<Time>,
    install: Res<Install>,
    world: Res<ScriptWorld>,
    listener: Res<Listener>,
    mut mixer: ResMut<Mixer>,
    mut flights: ResMut<Flights>,
) {
    let now = time.elapsed_secs();
    let install = &install.0;
    let prj_text = |row: i32, column: &str| {
        install
            .worksheet_cell(PROJECTILES, row, column)
            .ok()
            .and_then(|c| c.text().map(|t| t.trim().to_owned()))
            .filter(|t| !t.is_empty())
    };
    for ev in events.read() {
        match ev.phase {
            ProjectilePhase::Launched { from, to, seconds } => {
                let voices = prj_text(ev.row, "SoundFlying").map_or_else(Vec::new, |path| {
                    start_event(&mut mixer, &listener, &path, from, true, true, false, &[], "projectile")
                });
                flights.0.push(InFlight {
                    shooter: ev.shooter,
                    target: ev.target,
                    from,
                    to,
                    started: now,
                    seconds,
                    voices,
                });
            }
            ProjectilePhase::Wall { at, surface } => {
                let material = install
                    .worksheet_cell(PROJECTILES, ev.row, "SoundMatType")
                    .ok()
                    .and_then(|c| c.number())
                    .map(|v| v as i32);
                match wall_impact(install, material, surface) {
                    Some(p) => play_event(&mut mixer, &listener, &p, at, true, &[], "projectile on a wall"),
                    None => debug!("sound: projectile {} on surface {surface} has no impact event", ev.row),
                }
            }
            ProjectilePhase::Arrived { hit } => {
                let found = flights
                    .0
                    .iter()
                    .position(|f| f.shooter == ev.shooter && f.target == ev.target);
                let at = found.map(|i| flights.0[i].to);
                if let Some(i) = found {
                    for v in flights.0.remove(i).voices {
                        mixer.stop_event(v);
                    }
                }
                if !hit {
                    continue;
                }
                let Some(at) = at.or_else(|| world.0.get(ev.target).map(|o| Vec3::from_array(o.position) + Vec3::Z))
                else {
                    continue;
                };
                let material = install
                    .worksheet_cell(PROJECTILES, ev.row, "SoundMatType")
                    .ok()
                    .and_then(|c| c.number())
                    .map_or(0, |v| v as i32);
                let armour = materials(install, &world.0, ev.target).map_or(0, |m| m.armour);
                let path = material_label(install, armour)
                    .and_then(|l| cell_text(install, "sound_weapon_hits.gda", material, &l));
                match path {
                    Some(p) => play_event(&mut mixer, &listener, &p, at, true, &[], "projectile hit"),
                    None => debug!("sound: projectile {} on {} has no hit event", ev.row, ev.target),
                }
            }
        }
    }
    flights.0.retain(|f| {
        let t = now - f.started;
        if t > f.seconds + FLIGHT_GRACE {
            for &v in &f.voices {
                mixer.stop_event(v);
            }
            return false;
        }
        let along = if f.seconds > 0.0 { (t / f.seconds).min(1.0) } else { 1.0 };
        for &v in &f.voices {
            mixer.set_at(v, f.from.lerp(f.to, along));
        }
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x006B6290: a step passes when the foot's last was before now - 560 ms (foley 260); a clock below the gap wraps and
    /// lets the first through; a step 560 ms after the last is not past it (the compare is strict).
    #[test]
    fn a_step_and_a_foley_are_gated_by_the_exes_literal_gaps() {
        assert_eq!((STEP_GAP_MS, FOLEY_GAP_MS), (560, 260));
        assert!(gap_passed(0, 100, STEP_GAP_MS));
        assert!(!gap_passed(1000, 1560, STEP_GAP_MS));
        assert!(gap_passed(1000, 1561, STEP_GAP_MS));
        assert!(!gap_passed(1000, 1260, FOLEY_GAP_MS));
        assert!(gap_passed(1000, 1261, FOLEY_GAP_MS));
    }

    /// The movement state byte the walk/run parameter ramps by (0x006AD8F0): 1 walking, 2 running, 0 standing.
    #[test]
    fn the_sound_state_is_the_controllers() {
        use crate::movement::transition::Motion;
        use crate::world::level::Walker;
        let mut w = Walker::default();
        assert_eq!(w.sound_state(), 0);
        w.motion = Motion::Moving;
        assert_eq!(w.sound_state(), 1);
        w.running = true;
        assert_eq!(w.sound_state(), 2);
        w.motion = Motion::Stopping;
        assert_eq!(w.sound_state(), 3);
        w.motion = Motion::Turning;
        assert_eq!(w.sound_state(), 4);
    }

    #[test]
    fn an_armour_material_the_tables_have_no_row_for_is_flesh() {
        for v in [10, 13, 16, 18, 23, 25] {
            assert_eq!(clamp_armour(v), v);
        }
        for v in [0, 9, 14, 15, 19, 22, 26, 99] {
            assert_eq!(clamp_armour(v), 16);
        }
    }

    /// The tables a footstep, a hit and an interface click read, over this machine's install: a human
    /// on stone, a sword on chain mail, the menu's click.
    #[test]
    fn the_sound_tables_give_the_events_the_engine_builds() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let text = |t: &str, row, column: &str| cell_text(&install, t, row, column);
        // Surface 5 is Stone (AUDIO.md 8.3).
        assert_eq!(
            text("sound_movement_footsteps.gda", 5, "Humanoid_Large").as_deref(),
            Some("glo_fly_fs/humanoid/large/stone")
        );
        assert_eq!(
            text("sound_movement_scuffing.gda", 5, "ScuffingSound").as_deref(),
            Some("glo_fly_fs/scuff/stone")
        );
        // Sword (1) against chain (armour material 12 is Armor-Chain).
        let label = material_label(&install, 12).expect("a label");
        assert!(label.eq_ignore_ascii_case("Armor-Chain"));
        assert_eq!(
            text("sound_weapon_hits.gda", 1, &label).as_deref(),
            Some("glo_fly_wep/weapon_impacts/sword/impact_armor/chain_arm")
        );
        assert_eq!(
            text("sound_weapon_actions.gda", 1, "Swish").as_deref(),
            Some("glo_fly_wep/weapon_impacts/sword/movement/swish")
        );
        // The click of the button row.
        assert!(text("sound_gui.gda", 1, "Click").is_some_and(|p| p.starts_with("glo_gui/gui/")));
        // An arrow (prj_base SoundMatType 21) on a wall: surface 5 is Stone, 12 "Hollow_wood" (the column "Hollow_Wood"),
        // a row past the table none; no SoundMatType none.
        assert_eq!(
            wall_impact(&install, Some(21), 5).as_deref(),
            Some("glo_fly_wep/weapon_impacts/arrow/impact_materials/metal")
        );
        assert_eq!(
            wall_impact(&install, Some(21), 12).as_deref(),
            Some("glo_fly_wep/weapon_impacts/arrow/impact_materials/wood")
        );
        assert_eq!(wall_impact(&install, Some(21), 99), None);
        assert_eq!(wall_impact(&install, None, 5), None);
    }

    /// `CCCreature::StopAllSounds` (0x0069E590, the calls at 0x0069E599 and 0x0069E5A5): every sound the creature's emitters hold is
    /// stopped by its own fade-out, and the list is emptied; another creature's sounds play on.
    #[test]
    fn stop_all_sounds_ends_the_creatures_emitter_sounds() {
        use crate::audio::mixer::VoiceSpec;
        use crate::audio::soundbank::SoundBank;
        use crate::audio::soundbank::Wave;
        use std::sync::Arc;
        bevy::tasks::AsyncComputeTaskPool::get_or_init(Default::default);
        let mut mixer = Mixer::new(Arc::new(SoundBank::new(std::path::Path::new("."))));
        mixer.off = false;
        let mut play = || {
            mixer.play(VoiceSpec::new(
                "test",
                Wave {
                    bank: "none".into(),
                    index: 0,
                },
                1.0,
            ))
        };
        let (mine, other) = (play(), play());
        let mut app = App::new();
        let (a, b) = (app.world_mut().spawn_empty().id(), app.world_mut().spawn_empty().id());
        let mut voices = Voices::default();
        voices.0.entry(a).or_default().emitter.push(mine);
        voices.0.entry(b).or_default().emitter.push(other);
        app.insert_resource(mixer)
            .insert_resource(voices)
            .add_message::<StopAllSounds>()
            .add_systems(Update, stop_all_sounds);
        app.world_mut().write_message(StopAllSounds(a));
        app.update();
        assert!(app.world().resource::<Voices>().0[&a].emitter.is_empty());
        assert_eq!(app.world().resource::<Voices>().0[&b].emitter, vec![other]);
    }
}
