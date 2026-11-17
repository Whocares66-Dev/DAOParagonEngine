//! A line's voice: which sound event and which line name it is (`Conversation::BuildVoiceOverName` 0x007F2B70, which a
//! creature's sound set and a cut's speak-line action share).
//!
//! A line's voice is `<bank>/VO/<strref>` with a suffix: `_f` where the party's leader is a woman and the bank has that event,
//! else `_m`. The speaker's own gender is never read: a bark's voice follows the leader as a dialogue's does.

use crate::world::World;

/// Whether an object is a woman (gender 2), as the voice and the talk tables ask.
fn is_female(world: &World, id: u32) -> bool {
    world
        .get(id)
        .is_some_and(|o| o.state.get("gender") == Some(&VOICE_FEMALE_GENDER))
}

/// The gender `Conversation::BuildVoiceOverName` compares the party leader's with (`CMP ..., 2` at 0x007F2C2A): 2, a woman.
const VOICE_FEMALE_GENDER: i32 = 2;

/// Whether a line's voice is looked for as `_f` first: `BuildVoiceOverName` (0x007F2B70) takes the party leader (the party's
/// attribute +0x1E8, then `GetCreatureById`, whose null answer is `_m`, 0x007F2C1F) and asks for the female event when that
/// creature's gender is 2 (0x007F2C2A); the voice is the `_f` event where it exists (0x007F2C5E), else `_m`. The speaker's own
/// gender is never read, so a bark's voice follows the leader as a conversation's does.
pub fn voice_female(world: &World) -> bool {
    is_female(world, world.party_state.leader)
}

/// The suffix of a line's voice for a female party leader (the wide string at 0x00B2466C).
pub const VOICE_SUFFIX_FEMALE: &str = "_f";
/// The suffix of a line's voice otherwise (the wide string at 0x00B23654).
pub const VOICE_SUFFIX_MALE: &str = "_m";

/// What `BuildVoiceOverName` (0x007F2B70) writes: the voice's event path (`outEventPath`, 0x007F2CAA) and the line's name
/// (`outLineName`, 0x007F2CF2), the strref in decimal (`FromUnsignedLong` 0x004C2840) with the same suffix: the name of the
/// line's sample and of its face (`<line>.fxe`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceOverName {
    pub event: String,
    pub line: String,
}

/// `Conversation::BuildVoiceOverName` (0x007F2B70): the voice of a line of a bank, the event `<bank>/VO/<strref>` (the format at
/// 0x007F2BEF) and the line `<strref>`, each with `_f` where the party leader is a woman ([`voice_female`]) and the bank has
/// that event (`SoundManager::EventExists`, 0x007F2C5E), else with `_m`, which is not looked for.
///
/// The event's strref is written signed (`%ls/VO/%ld`, the wide string at 0x00B24674) and the line's unsigned
/// (`FromUnsignedLong`'s `%lu`, 0x007F2CCC): a line with no text, which `ShowLine` hands over unguarded (0x0068E89C), is
/// the event `<bank>/VO/-1_m` and the line `4294967295_m`.
///
/// Left: the client app not yet made (0x007F2BFF), which no caller in play meets; the null tests of the two outputs
/// (0x007F2C8E, 0x007F2CC3), which only skip a write the caller did not ask for, where both are returned here.
pub fn build_voice_over_name(
    bank: &str,
    strref: u32,
    leader_female: bool,
    event_exists: impl Fn(&str) -> bool,
) -> VoiceOverName {
    let base = format!("{bank}/VO/{}", strref.cast_signed());
    let suffix = if leader_female && event_exists(&format!("{base}{VOICE_SUFFIX_FEMALE}")) {
        VOICE_SUFFIX_FEMALE
    } else {
        VOICE_SUFFIX_MALE
    };
    VoiceOverName {
        event: format!("{base}{suffix}"),
        line: format!("{strref}{suffix}"),
    }
}

/// Whether the hero is female (gender 2), who hears a line's female voice where there is one.
pub fn hero_female(world: &World) -> bool {
    is_female(world, world.hero())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// `Conversation::BuildVoiceOverName` 0x007F2B70: the `_f` voice is asked for when the party leader's gender is 2
    /// (0x007F2C2A), whoever speaks; a leader that is not an object answers `_m` (0x007F2C1F).
    #[test]
    fn build_voice_over_name_0x007f2b70_follows_the_party_leaders_gender() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let leader = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        assert!(!voice_female(&world), "no leader object: _m");
        world.party_state.leader = leader;
        world
            .get_mut(leader)
            .unwrap()
            .state
            .insert("gender", VOICE_FEMALE_GENDER);
        assert!(voice_female(&world));
        world.get_mut(leader).unwrap().state.insert("gender", 1);
        assert!(!voice_female(&world));
    }

    /// A spoken line's voice (`ActionSpeakLine::ActionSpeakLine` 0x007DC0D0, CALL 0x007DC329 with the line's strref and the
    /// field-5563 bank): `<bank>/VO/<strref>` (0x007F2BEF) with `_f` only for a female leader where that event exists
    /// (0x007F2C5E), else `_m`, which is not looked for.
    #[test]
    fn action_speak_line_0x007dc0d0_builds_its_voice_from_the_bank_and_the_strref() {
        let asked = std::cell::RefCell::new(Vec::new());
        let exists = |found: bool| {
            let asked = &asked;
            move |name: &str| {
                asked.borrow_mut().push(name.to_owned());
                found
            }
        };
        assert_eq!(
            build_voice_over_name("vo_bank", 123, true, exists(true)).event,
            "vo_bank/VO/123_f"
        );
        assert_eq!(
            build_voice_over_name("vo_bank", 123, true, exists(false)).event,
            "vo_bank/VO/123_m"
        );
        assert_eq!(*asked.borrow(), ["vo_bank/VO/123_f", "vo_bank/VO/123_f"]);
        asked.borrow_mut().clear();
        assert_eq!(
            build_voice_over_name("vo_bank", 123, false, exists(true)).event,
            "vo_bank/VO/123_m"
        );
        assert!(asked.borrow().is_empty(), "a male leader's line asks for no event");
    }

    /// `BuildVoiceOverName` (0x007F2B70): the event path is `%ls/VO/%ld` (0x00B24674, formatted at 0x007F2BEF) with the
    /// suffix after it.
    #[test]
    fn build_voice_over_name_0x007f2b70_formats_the_event_path() {
        let name = build_voice_over_name("bhm100_jowan", 36451, false, |_| true);
        assert_eq!(name.event, format!("bhm100_jowan/VO/36451{VOICE_SUFFIX_MALE}"));
        let name = build_voice_over_name("bhm100_jowan", 7, true, |_| true);
        assert_eq!(name.event, format!("bhm100_jowan/VO/7{VOICE_SUFFIX_FEMALE}"));
    }

    /// `BuildVoiceOverName` (0x007F2B70): the line name is the strref in decimal (`FromUnsignedLong` 0x004C2840, 0x007F2CCC),
    /// no bank, with the event's own suffix (0x007F2CD1 pushes the same ESI).
    #[test]
    fn build_voice_over_name_0x007f2b70_names_the_line_with_the_events_suffix() {
        let female = build_voice_over_name("b", 36454, true, |_| true);
        assert_eq!(female.line, format!("36454{VOICE_SUFFIX_FEMALE}"));
        assert!(female.event.ends_with(VOICE_SUFFIX_FEMALE));
        let male = build_voice_over_name("b", 36454, true, |_| false);
        assert_eq!(male.line, format!("36454{VOICE_SUFFIX_MALE}"));
        assert!(male.event.ends_with(VOICE_SUFFIX_MALE));
    }

    /// `BuildVoiceOverName` (0x007F2B70): the event's strref is written signed (`%ld` of 0x00B24674, 0x007F2BEF), so the
    /// line with no text `ShowLine` hands over (0x0068E89C) is the event `<bank>/VO/-1`, and the `_f` event asked about is
    /// that one's.
    #[test]
    fn build_voice_over_name_0x007f2b70_writes_the_events_strref_signed() {
        let name = build_voice_over_name("b", u32::MAX, false, |_| false);
        assert_eq!(name.event, "b/VO/-1_m");
        let asked = std::cell::RefCell::new(Vec::new());
        let name = build_voice_over_name("b", 0x8000_0000, true, |event| {
            asked.borrow_mut().push(event.to_owned());
            true
        });
        assert_eq!(name.event, "b/VO/-2147483648_f");
        assert_eq!(*asked.borrow(), ["b/VO/-2147483648_f"]);
        assert_eq!(
            build_voice_over_name("b", 0x7FFF_FFFF, false, |_| false).event,
            "b/VO/2147483647_m"
        );
    }

    /// `BuildVoiceOverName` (0x007F2B70): the line's strref is written unsigned (`FromUnsignedLong`'s `%lu`, 0x007F2CCC),
    /// where the same call's event is signed: the line with no text is `4294967295`.
    #[test]
    fn build_voice_over_name_0x007f2b70_writes_the_lines_strref_unsigned() {
        let name = build_voice_over_name("b", u32::MAX, true, |_| true);
        assert_eq!(name.line, "4294967295_f");
        assert_eq!(name.event, "b/VO/-1_f");
        assert_eq!(
            build_voice_over_name("b", 0x8000_0000, false, |_| false).line,
            "2147483648_m"
        );
    }

    /// `BuildVoiceOverName` (0x007F2B70): a female leader whose `_f` event is missing gets `_m` in both names, and the `_m`
    /// event is never asked about (JZ 0x007F2C5E, no second `EventExists`).
    #[test]
    fn build_voice_over_name_0x007f2b70_does_not_look_for_the_m_event() {
        let asked = std::cell::RefCell::new(Vec::new());
        let name = build_voice_over_name("b", 5, true, |event| {
            asked.borrow_mut().push(event.to_owned());
            false
        });
        assert_eq!(
            name,
            VoiceOverName {
                event: "b/VO/5_m".into(),
                line: "5_m".into()
            }
        );
        assert_eq!(*asked.borrow(), ["b/VO/5_f"]);
    }

    /// `BuildVoiceOverName` (0x007F2B70): `_f` only for a female leader (0x007F2C2A) whose `_f` event exists (0x007F2C5E), the
    /// event asked being the `_f` one; any other way `_m`.
    #[test]
    fn build_voice_over_name_0x007f2b70_takes_f_only_where_its_event_exists() {
        let asked = std::cell::RefCell::new(Vec::new());
        let only = |event: &str| {
            asked.borrow_mut().push(event.to_owned());
            event == "b/VO/9_f"
        };
        let name = build_voice_over_name("b", 9, true, only);
        assert_eq!(
            name,
            VoiceOverName {
                event: "b/VO/9_f".into(),
                line: "9_f".into()
            }
        );
        assert_eq!(*asked.borrow(), ["b/VO/9_f"]);
        let name = build_voice_over_name("b", 10, true, only);
        assert_eq!(
            name,
            VoiceOverName {
                event: "b/VO/10_m".into(),
                line: "10_m".into()
            }
        );
    }

    /// `BuildVoiceOverName` (0x007F2B70): a party leader that is no creature (`GetCreatureById` null, 0x007F2C1F) or not
    /// female asks for no event and names `_m`.
    #[test]
    fn build_voice_over_name_0x007f2b70_asks_nothing_for_a_male_or_missing_leader() {
        let mut world = World::default();
        assert!(!voice_female(&world), "no leader");
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let leader = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        world.party_state.leader = leader;
        world.get_mut(leader).unwrap().state.insert("gender", 1);
        let asked = std::cell::Cell::new(false);
        let name = build_voice_over_name("b", 3, voice_female(&world), |_| {
            asked.set(true);
            true
        });
        assert!(!asked.get());
        assert_eq!(name.line, "3_m");
        assert_eq!(name.event, "b/VO/3_m");
    }

    /// `BuildVoiceOverName` (0x007F2B70) reads the party leader alone (`GetParty` +0x1E8, 0x007F2C06): a female hero who does
    /// not lead hears the male voice, a female leader the female one, whoever speaks.
    #[test]
    fn build_voice_over_name_0x007f2b70_follows_the_leader_not_the_hero() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let leader = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        world.party_state.leader = leader;
        world.get_mut(leader).unwrap().state.insert("gender", 1);
        let hero = world.hero();
        if let Some(h) = world.get_mut(hero) {
            h.state.insert("gender", VOICE_FEMALE_GENDER);
        }
        assert_eq!(
            build_voice_over_name("b", 1, voice_female(&world), |_| true).line,
            "1_m"
        );
        world
            .get_mut(leader)
            .unwrap()
            .state
            .insert("gender", VOICE_FEMALE_GENDER);
        assert_eq!(
            build_voice_over_name("b", 1, voice_female(&world), |_| true).line,
            "1_f"
        );
    }
}
