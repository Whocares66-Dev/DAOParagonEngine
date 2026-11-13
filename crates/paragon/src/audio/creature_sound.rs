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
use bevy::animation::graph::{AnimationGraph, AnimationNodeType};
use bevy::camera::primitives::Aabb;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::Index;
use paragon_core::animation::character::slot_of_inventory_slot;
use std::sync::Arc;

/// The animation event ids that make a sound (events.gda; AUDIO.md 8.2).
const SOUND_IDS: [u32; 14] = [1, 3, 4, 5, 6, 7, 9, 10, 14, 17, 18, 19, 20, 28];

/// A sound event of a clip, reached.
#[derive(Message, Clone, Debug)]
pub struct ClipSound {
    pub entity: Entity,
    /// The name of the clip that raised it (the event's +0x18, `PlayAnimationEventSound` 0x006B6290): what the sounds it
    /// keeps are filed under (`KeepClipEventHandle` 0x00A60260).
    pub clip: Arc<str>,
    pub id: u32,
    pub text: String,
    pub weight: f32,
}

/// The names of the clips `add_events` made, by asset, written where a clip is put into the assets ([`NamedClips::add`]): a clip let go is
/// named by its node's clip (the name `SetWeight` 0x00A605E0 gives `ReleaseClipAttachments` 0x00A603C0).
#[derive(Resource, Default)]
pub struct ClipNames(std::collections::HashMap<AssetId<AnimationClip>, Arc<str>>);

impl ClipNames {
    /// Records the name of the clip `handle` holds, made by [`add_events`] for `file`.
    pub fn insert(&mut self, handle: &Handle<AnimationClip>, file: &str) {
        self.0.insert(handle.id(), clip_name(file));
    }

    fn name_of(&self, id: AssetId<AnimationClip>) -> Option<Arc<str>> {
        self.0.get(&id).cloned()
    }
}

/// The animation clip assets with the names of their clips, for a system that makes clips with [`add_events`].
#[derive(bevy::ecs::system::SystemParam)]
pub struct NamedClips<'w> {
    pub assets: ResMut<'w, Assets<AnimationClip>>,
    pub names: ResMut<'w, ClipNames>,
}

impl NamedClips<'_> {
    /// Puts the clip made for `file` into the assets and records its name.
    pub fn add(&mut self, clip: AnimationClip, file: &str) -> Handle<AnimationClip> {
        let handle = self.assets.add(clip);
        self.names.insert(&handle, file);
        handle
    }
}

/// A clip's name: its file's, without the extension.
pub fn clip_name(file: &str) -> Arc<str> {
    Arc::from(file.strip_suffix(".ani").unwrap_or(file))
}

/// The sounds kept under `name` leave `attached`, in the order they were kept: `ReleaseClipAttachments` stops each handle of
/// the key and erases it.
fn release_named(attached: &mut Vec<(Arc<str>, VoiceId)>, name: &str) -> Vec<VoiceId> {
    let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(attached).into_iter().partition(|(n, _)| &**n == name);
    *attached = kept;
    gone.into_iter().map(|(_, v)| v).collect()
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
    // The empty/INVALID test is on the untrimmed label (0x005BCB34); the trim (`ECString::Trim`) follows, so a label of
    // only spaces or tabs makes the exe's `substr` throw: nothing plays.
    let column = if label.is_empty() || label == "INVALID" {
        "Unknown"
    } else {
        paragon_core::ec_string::trim(&label, &paragon_core::ec_string::SPACE_AND_TAB)?
    };
    cell_text(install, "sound_weapon_hits.gda", material, column)
}

/// A clip's sound events (`<stem>.evt`) put into the Bevy clip, and the movement controller's (event 25).
pub fn add_events(install: &Index, file: &str, clip: &mut AnimationClip) {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let clip_name = clip_name(file);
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
        let clip_name = clip_name.clone();
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, weight| {
            commands.write_message(ClipSound {
                entity,
                clip: clip_name.clone(),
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

/// The footstep type and the size `SetSoundMaterials` (0x006A0910) gives a creature whose apr_base row lacks the cell: the default
/// its `CRules::GetString` calls are handed ("Unknown", the string at 0x00AFEBC8).
const MISSING_SOUND_LABEL: &str = "Unknown";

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
    // The chest's looks are the appearance's slot 0 as the equips wrote it (`GetSlotMaterialType` 0x00747DB0 and
    // `GetSlotSoundMatType` 0x007485D0 over the slot's base item and variation), not the equipped item read again.
    let looks = &o.creature.slot_looks;
    let material = looks.get_slot_material_type(CHEST_APPEARANCE_SLOT);
    if !flag("Disabled_Armor_Sounds") && material > 0 {
        if let Some(m) = cell_int(install, "materialtypes.gda", material, "Sound_MatType")
            && m > 0
        {
            armour = m;
        }
        // The slot's variation row's SoundMatType, when above 0, replaces it (CAppearance::GetSlotSoundMatType 0x007485D0, in
        // SetSoundMaterials 0x006A0910 inside the same test: armour sounds on and a material above 0). The row is in the table
        // its base item's Variation_Worksheet names (EquipmentVariationTable 0x00748550); a slot with no variation (0xFF) has none.
        if let Some(m) = chest_variation_sound(
            install,
            i32::from(looks.get_slot_base_item(CHEST_APPEARANCE_SLOT)),
            i32::from(looks.get_slot_variation(CHEST_APPEARANCE_SLOT)),
        ) && m > 0
        {
            armour = m;
        }
    }
    let hand = |slot: u8| {
        // 0x006A0AFC and 0x006A0B03/0x006A0B3C: the flag set or the appearance's slot empty (`GetSlotBaseItem` 0x00747CF0 answering
        // 0xFFFF) reads the unarmed material.
        let base_item = looks.get_slot_base_item(slot);
        if flag("Disabled_Weapon_Sounds") || base_item == paragon_core::animation::character::NO_BASE_ITEM {
            return unarmed.unwrap_or(NO_HAND_MATERIAL);
        }
        // 0x006A0BE0, 0x006A0BF3: a held item stores bitm_base's InvSoundType (0x7E0505A1), -1 where the cell is
        // missing (the local is set to -1 before the read).
        cell_int(install, "bitm_base.gda", i32::from(base_item), "InvSoundType").unwrap_or(NO_HAND_MATERIAL)
    };
    Some(Materials {
        // `CRules::GetString` with the default "Unknown" (the string 0x00AFEBC8 pushed at 0x006A096E and 0x006A0A00), read where the row lacks
        // the cell (the `JNZ` at 0x006A0968 skips both reads only for a caller keeping them).
        footstep: cell_text(install, apr, a, "Sound_Footstep_Type").unwrap_or_else(|| MISSING_SOUND_LABEL.into()),
        size: cell_text(install, apr, a, "Sound_Monster_Size").unwrap_or_else(|| MISSING_SOUND_LABEL.into()),
        armour: clamp_armour(armour),
        // The appearance slots of the hands (`SlotOfInventorySlot` 0x007480D0), whose base items `SetSoundMaterials` 0x006A0910 reads.
        right: hand(slot_of_inventory_slot(paragon_core::SLOT_MAIN)),
        left: hand(slot_of_inventory_slot(paragon_core::SLOT_OFFHAND)),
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
pub fn start_voice(mixer: &mut Mixer, listener: &Listener, path: &str, at: Vec3, reverb: &str) -> Option<Vec<VoiceId>> {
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
        spec.reverb_path = path.to_owned();
        spec.reverb_preset = reverb.to_owned();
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
    /// The sounds kept by the clip that raised them, by its name, released with it (`AnimBase::KeepClipEventHandle` 0x00A60260).
    attached: Vec<(Arc<str>, VoiceId)>,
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
            .init_resource::<ClipNames>()
            .add_systems(Update, cache_model_centres)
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

/// The centre of a model's bounding box in its owner's own space, kept the first time the model's boxes are known: the exe's
/// box is the model's cached static one (`Object::GetWorldBoundingBoxCorners` 0x00543010 reads the box fields it holds), so a
/// node an animation moves later does not move it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ModelCentre(Vec3);

/// Keeps each animated model's [`ModelCentre`] once its meshes have boxes (the first frames after it is drawn, before a clip
/// can have moved a node far: a placeable's sound is a clip's event).
fn cache_model_centres(
    mut commands: Commands,
    roots: Query<(Entity, &GlobalTransform), (With<ScriptObject>, With<AnimationPlayer>, Without<ModelCentre>)>,
    children: Query<&Children>,
    boxes: Query<(&GlobalTransform, &Aabb)>,
) {
    for (entity, root) in &roots {
        let places = children
            .iter_descendants(entity)
            .filter_map(|e| boxes.get(e).ok())
            .map(|(gt, aabb)| (*gt, *aabb));
        // `CCPlaceable::OnAnimationEvent` asks the model for its box corners at 0x0074C609 (slot 0xB0, 0x00543010).
        let centre = model_centre(root, places); // 0x0074C609
        if let Some(centre) = centre {
            commands
                .entity(entity)
                .insert(ModelCentre(root.affine().inverse().transform_point3(centre)));
        }
    }
}

/// Where a placeable's sound is played: the centre of its model's bounding box, in the placeable's own space (the model's boxes
/// joined) taken through the placeable's transform. `CCPlaceable::OnAnimationEvent` (0x0074C360) takes two of the corners
/// `Object::GetWorldBoundingBoxCorners` (0x00543010) gives, the first and the seventh, which are opposite corners of the box, and
/// puts the sound at half of the way from the one to the other (`ScaledXYZ` by 0.5, the `s = 0.5` of 0x0074C360). None where the
/// model has no box, as the exe plays at the object's own position (+0x120) then.
fn model_centre(root: &GlobalTransform, boxes: impl IntoIterator<Item = (GlobalTransform, Aabb)>) -> Option<Vec3> {
    let into_root = root.affine().inverse();
    let (mut least, mut most) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    let mut any = false;
    for (gt, aabb) in boxes {
        let (centre, half) = (Vec3::from(aabb.center), Vec3::from(aabb.half_extents));
        for x in [-1.0, 1.0] {
            for y in [-1.0, 1.0] {
                for z in [-1.0, 1.0] {
                    let corner = into_root.transform_point3(gt.transform_point(centre + half * Vec3::new(x, y, z)));
                    least = least.min(corner);
                    most = most.max(corner);
                    any = true;
                }
            }
        }
    }
    // 0x0074C360: the half way (`ScaledXYZ` by `s = 0.5`) from the one corner to the other.
    any.then(|| root.transform_point((least + most) * 0.5))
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
/// `glo_fly_plc/da_doors/door_open/small_open`; DAOLib dev/AUDIO.md 8.8). Played at the placeable, attenuated: `ForScript_PlaySound`
/// (0x005BC7F0) gives the instance the position with `Set3DPosition`, and a 3-D event's rolloff is the event's own.
pub fn add_placeable_events(install: &Index, file: &str, clip: &mut AnimationClip) {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let clip_name = clip_name(file);
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default();
    for e in events.into_iter().filter(|e| e.id == PLACEABLE_SOUND) {
        let text = e.text;
        let clip_name = clip_name.clone();
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, weight| {
            commands.write_message(ClipSound {
                entity,
                clip: clip_name.clone(),
                id: PLACEABLE_SOUND,
                text: text.clone(),
                weight,
            });
        });
    }
}

/// A clip let go lets go the sounds its events kept: each fades out over 0.4 s (`AnimBase::ReleaseClipAttachments`
/// 0x00A603C0, called from `SetWeight` 0x00A605E0 with weight 0 and from `StopClipGroup` 0x00A60740).
fn release_clip_sounds(
    mut mixer: ResMut<Mixer>,
    mut voices: ResMut<Voices>,
    graphs: Res<Assets<AnimationGraph>>,
    names: Res<ClipNames>,
    mut sets: Query<(Entity, &mut ClipSet, &AnimationGraphHandle)>,
) {
    for (entity, mut set, graph) in &mut sets {
        let released = set.take_released();
        if released.is_empty() {
            continue;
        }
        let Some(voice) = voices.0.get_mut(&entity) else {
            continue;
        };
        let Some(graph) = graphs.get(&graph.0) else {
            continue;
        };
        for node in released {
            let name = graph.get(node).and_then(|n| match &n.node_type {
                AnimationNodeType::Clip(clip) => names.name_of(clip.id()),
                _ => None,
            });
            if let Some(name) = name {
                for id in release_named(&mut voice.attached, &name) {
                    mixer.fade_out(id, CLIP_RELEASE_FADE);
                }
            }
        }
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
    creatures: Query<(&GlobalTransform, &ScriptObject)>,
    names: Query<&Name>,
    centres: Query<&ModelCentre>,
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
        let Ok((g, so)) = creatures.get(ev.entity) else {
            continue;
        };
        let w = &world.0;
        if ev.id == PLACEABLE_SOUND {
            let path = w
                .get(so.0)
                .and_then(|o| cell_text(install, "placeable_types.gda", o.appearance, ev.text.trim()));
            match path {
                Some(path) => {
                    // 0x0074C64C: the sound is at the centre of the model's bounds, else at the object's own place (+0x120).
                    let at = centres
                        .get(ev.entity)
                        .map_or_else(|_| game_at(g), |c| to_game(g.transform_point(c.0)));
                    // 0x0074C6A9: `ForScript_PlaySound(event, position, 0, 0)` (0x005BC7F0): no volume, pitch or parameter block, the
                    // 3-D position set (`Set3DPosition`), so the event's own rolloff applies: `attenuated` follows its 3-D mode.
                    play_event(&mut mixer, &listener, &path, at, true, &[], "placeable")
                }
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
                // (ids 14 and 17). A sound started after the change keeps the volume: the slot instances persist, and the content's gain
                // (+0x68) is written only by its constructor and `SetVolume` (0x005BF570), which `ApplyVolumeAndPitch` 0x005C3D10 applies.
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
        let mut keep = |slot: &mut Vec<VoiceId>, attached: &mut Vec<(Arc<str>, VoiceId)>| {
            let new = std::mem::take(&mut *started.borrow_mut());
            // The slot's old sound is stopped before the new one is resolved and started (`Stop` at 0x006AA9A7 comes before
            // `Resolve` and `Start`; the play is called at 0x006B6612, 0x006B664F and 0x006B66AF of 0x006B6290), so it is gone even where nothing new plays.
            if tried.replace(false) {
                to_stop.append(slot);
            }
            if new.is_empty() {
                return false;
            }
            attached.extend(new.iter().map(|&v| (ev.clip.clone(), v)));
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

    // AnimBase::KeepClipEventHandle 0x00A60260 files a sound under its clip's name and ReleaseClipAttachments 0x00A603C0 stops
    // those of the name it is given, so a sound kept by one clip is not let go with another's.
    #[test]
    fn a_clip_let_go_releases_only_the_sounds_kept_under_its_name() {
        let walk: Arc<str> = clip_name("mh_walk.ani");
        let idle: Arc<str> = clip_name("mh_idle");
        assert_eq!(&*walk, "mh_walk");
        let mut attached = vec![(walk.clone(), 1), (idle.clone(), 2), (walk.clone(), 3)];
        assert_eq!(release_named(&mut attached, "mh_walk"), vec![1, 3]);
        assert_eq!(attached, vec![(idle, 2)]);
        assert!(release_named(&mut attached, "mh_walk").is_empty());
    }

    // Object::GetWorldBoundingBoxCorners 0x00543010 reads the model's cached box: a node moved after it was kept moves nothing.
    #[test]
    fn a_models_centre_is_kept_and_a_node_moved_later_does_not_shift_it() {
        let mut app = App::new();
        app.add_systems(Update, cache_model_centres);
        let root = app
            .world_mut()
            .spawn((ScriptObject(0), AnimationPlayer::default(), GlobalTransform::default()))
            .id();
        let aabb = Aabb::from_min_max(Vec3::new(-1.0, -1.0, -1.0), Vec3::new(1.0, 1.0, 1.0));
        let node = app
            .world_mut()
            .spawn((
                ChildOf(root),
                aabb,
                GlobalTransform::from(Transform::from_translation(Vec3::new(2.0, 0.0, 0.0))),
            ))
            .id();
        app.update();
        let kept = *app.world().get::<ModelCentre>(root).expect("kept");
        assert_eq!(kept, ModelCentre(Vec3::new(2.0, 0.0, 0.0)));
        *app.world_mut().get_mut::<GlobalTransform>(node).unwrap() =
            GlobalTransform::from(Transform::from_translation(Vec3::new(9.0, 3.0, 0.0)));
        app.update();
        assert_eq!(*app.world().get::<ModelCentre>(root).unwrap(), kept);
    }

    // CCPlaceable::OnAnimationEvent 0x0074C360: the sound is at the middle of the model's box, taken through the placeable.
    #[test]
    fn a_placeables_sound_is_at_the_centre_of_its_models_box_through_its_transform() {
        let root = GlobalTransform::from(Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)));
        let part = GlobalTransform::from(Transform::from_translation(Vec3::new(11.0, 0.0, 2.0)));
        let aabb = Aabb::from_min_max(Vec3::new(-1.0, -1.0, -1.0), Vec3::new(1.0, 1.0, 1.0));
        let other = GlobalTransform::from(Transform::from_translation(Vec3::new(13.0, 0.0, 2.0)));
        let centre = model_centre(&root, [(part, aabb), (other, aabb)]).expect("a box");
        assert!((centre - Vec3::new(12.0, 0.0, 2.0)).length() < 1e-5, "{centre}");
        assert_eq!(model_centre(&root, []), None);
    }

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
