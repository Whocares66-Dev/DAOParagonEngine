use super::{Choices, FloatyLayer, Frame, Kind, raised};
use crate::gui::{FloatyRequest, explore_actions, floaty_stats};
use crate::math::Vec3;
use crate::world::state::object::ObjectType;

/// The message styles (FloatyMessage.as `MESSAGE_STYLE_*`).
pub const STYLE_HIT: i32 = 1;
pub const STYLE_CRITICAL: i32 = 2;
pub const STYLE_AMBIENT: i32 = 3;
pub const STYLE_DESCRIPTION: i32 = 4;

/// `AddMessageFloaty` (0x0063FB15): the messages an object may have at once.
pub(super) const MESSAGES_PER_OWNER: usize = 6;
/// `SetMessage` (0x00765120): a hit's or a critical hit's lifetime (0x00ADEEB0), what a timed message gets over its
/// duration (0x00AE7108), and the duration an ambient line is sent with (0x00AF9C88).
pub(super) const HIT_SECONDS: f32 = 1.25;
pub(super) const MESSAGE_EXTRA: f32 = 2.0;
pub(super) const AMBIENT_DURATION: f32 = 2_147_483_648.0;

/// The ambient manager's bark colour (0x006FE779: 0xFFFFFF).
pub(super) const WHITE: u32 = 0x00FF_FFFF;

impl FloatyLayer {
    /// `AddMessageFloaty` (0x0063FAF0): refused for a description while the owner has one (`HasDescriptionFloaty`
    /// 0x0063C320) and for a seventh message (`CountFloatiesOfKind` 0x0063C3F0); else made and set (`SetMessage`
    /// 0x00765120): a hit or a critical hit lives 1.25 s fixed at `at`, an ambient line until removed (sent with 2^31),
    /// the rest their duration and 2 s. `at` is the owner's raised place.
    pub fn add_message_floaty(
        &mut self,
        owner: u32,
        text: &str,
        style: i32,
        colour: u32,
        duration: f32,
        at: Option<Vec3>,
    ) -> Option<u32> {
        self.queue_message(owner, text, style, colour, duration, at)
    }

    fn queue_message(
        &mut self,
        owner: u32,
        text: impl Into<String>,
        style: i32,
        colour: u32,
        duration: f32,
        at: Option<Vec3>,
    ) -> Option<u32> {
        let messages = self
            .floaties
            .values()
            .filter(|f| f.owner == owner && f.kind == Kind::Message);
        for (index, floaty) in messages.enumerate() {
            // `MessageFloaty::HasStyle` (0x00764600) is this comparison.
            if index + 1 == MESSAGES_PER_OWNER || (style == STYLE_DESCRIPTION && floaty.style == STYLE_DESCRIPTION) {
                return None;
            }
        }
        let id = self.add_floaty(owner, Kind::Message);
        let floaty = self.floaties.get_mut(&id)?;
        floaty.style = style;
        let mut sent = duration;
        match style {
            STYLE_HIT | STYLE_CRITICAL => {
                floaty.lifetime = HIT_SECONDS;
                floaty.fixed = at;
            }
            STYLE_AMBIENT => {
                floaty.lifetime = 0.0;
                sent = AMBIENT_DURATION;
            }
            _ => floaty.lifetime = duration + MESSAGE_EXTRA,
        }
        let b = &mut self.batch;
        b.message_ids.push(id);
        b.message_strings.push(text.into());
        b.message_styles.push(style);
        b.message_colours.push(colour);
        b.message_durations.push(sent);
        Some(id)
    }

    /// The scripts' requests, as their handlers take them.
    ///
    /// - A message (`DisplayFloatyMessage` 0x00662180): only for an object in the world within 50 m (2-D) of the area's
    ///   floaty point (`IsObjectInFloatyRange` 0x007C4AE0). A creature's (0x006A73E0) hit or critical hit only for a
    ///   party member with ShowPartyDamageNumbers or a hostile with ShowHostileDamageNumbers; a placeable's
    ///   (0x0074BE30) always a description; anything else has no handler.
    /// - An icon (`ShowFloatyIcon`), the status line.
    /// - A damage signal (0x00662310): the target in the party, the damager hostile, the target on screen and the
    ///   damager
    ///   not: the damager's arrow.
    pub fn requests_taken(&mut self, f: &impl Frame, options: &Choices, requests: Vec<FloatyRequest>) {
        let w = f.world();
        for r in requests {
            match r {
                FloatyRequest::Message {
                    object,
                    text,
                    style,
                    colour,
                    duration,
                } => {
                    let Some(o) = w.get(object) else { continue };
                    // `DisplayFloatyMessage` (0x00662180) asks `IsObjectNearCameraFocus` (0x007C4AE0): the object's
                    // visible byte (+0x1AC), a creature's +0xCFC (0x007C4B14) and its 2-D range from the area layout's
                    // point (0x007C4B2F).
                    if !floaty_stats::is_object_near_camera_focus(w, object) {
                        continue;
                    }
                    let style = match o.kind {
                        // `CCCreature::HandleMessage_DisplayFloatyMessage` (0x006A73E0): a hit or a critical is shown
                        // for a party member with the party's numbers on, else for a creature whose cached IsHostile
                        // byte (+0x4E8, [`explore_actions::is_hostile`]) is set with the hostiles' numbers on.
                        ObjectType::Creature => {
                            let party = f.members().contains(&object);
                            let damage = matches!(style, STYLE_HIT | STYLE_CRITICAL);
                            let hostile = explore_actions::is_hostile(w, object);
                            if damage && !(party && options.party_numbers || hostile && options.hostile_numbers) {
                                continue;
                            }
                            style
                        }
                        ObjectType::Placeable => STYLE_DESCRIPTION,
                        _ => continue,
                    };
                    self.queue_message(object, text, style, colour, duration, raised(f, object));
                }
                FloatyRequest::Icon { creature, icon } => self.queue_icon(creature, icon),
                FloatyRequest::Status { text, colour } => self.batch.status.push((text, colour)),
                FloatyRequest::Damage { damager, target } => {
                    let (Some(d), Some(t)) = (w.place(damager), w.place(target)) else {
                        continue;
                    };
                    // `ScriptCommand::SIGNALDAMAGE` (0x00662310): the target's in-party byte (+0x4F8, 0x0066237C), the
                    // damager's cached IsHostile byte (+0x4E8, 0x0066238B: [`crate::gui::explore_actions::is_hostile`],
                    // as the layer's `OnSignalDamage` reads it, not the group hostility worked out now), the target on
                    // screen (0x006623A1) and the damager not (0x006623B4).
                    if f.members().contains(&target)
                        && explore_actions::is_hostile(w, damager)
                        && f.on_screen(t.position)
                        && !f.on_screen(d.position)
                    {
                        self.signal_damage(damager, true);
                    }
                }
            }
        }
    }

    /// The barks that ended (`CAmbientDialogManager::EndEntry` 0x006FF020): the line's floaty of each entry no longer
    /// `playing` is removed.
    pub fn end_entries(&mut self, playing: impl Fn(u64) -> bool) {
        let gone: Vec<u64> = self.barks.keys().copied().filter(|e| !playing(*e)).collect();
        for e in gone {
            if let Some((_, Some(id))) = self.barks.remove(&e) {
                self.remove_floaty(id);
            }
        }
    }

    /// Part of a bark's line (`CAmbientDialogManager::PlayLine` 0x006FE4A0): its speaker's white ambient message, the
    /// entry's line before it removed; a voiced line's only with the subtitles above 1. A line the entry already shows
    /// is left.
    pub fn play_line(
        &mut self,
        f: &impl Frame,
        entry: u64,
        line: u32,
        voiced: bool,
        subtitles: i32,
        speaker: u32,
        text: &str,
    ) {
        if self.barks.get(&entry).is_some_and(|(l, _)| *l == line) {
            return;
        }
        if let Some((_, Some(old))) = self.barks.remove(&entry) {
            self.remove_floaty(old);
        }
        let shown = !voiced || subtitles > 1;
        let id = shown
            .then(|| self.add_message_floaty(speaker, text, STYLE_AMBIENT, WHITE, 0.0, raised(f, speaker)))
            .flatten();
        self.barks.insert(entry, (line, id));
    }
}
