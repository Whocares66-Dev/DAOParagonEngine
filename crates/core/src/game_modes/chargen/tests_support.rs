//! Fixtures the character generation's tests share.

use crate::game_modes::chargen::cc_player::SavedHero;
use crate::game_modes::chargen::gui_char_gen::AppearanceAndSoundSetStep;
use crate::game_modes::chargen::gui_paperdoll::CharData;
use crate::game_modes::chargen::gui_paperdoll::CharFields;
use crate::game_modes::chargen::gui_paperdoll::Hero;
use crate::game_modes::chargen::gui_paperdoll::handle_message_load_seeded_characters;

/// A world with a hero at an appearance row, filed as a party member, whose sound set is not its default.
pub(crate) fn world_with_hero(row: i32) -> (crate::world::World, u32) {
    let mut world = crate::world::World::default();
    let hero = world.create_hero();
    let h = world.get_mut(hero).unwrap();
    h.appearance = row;
    h.lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    h.strings
        .insert(crate::world::creature::set_sound_set::SOUND_SET, "ss_other".into());
    h.strings.insert(
        crate::world::creature::set_sound_set::DEFAULT_SOUND_SET,
        "ss_default".into(),
    );
    (world, hero)
}

/// A hero for the writer's tests.
pub(crate) fn written_hero() -> Hero {
    Hero {
        gender: 2,
        race: 3,
        class: 1,
        background: 4,
        name: "Tester".into(),
    }
}

pub(crate) fn voice_event(steps: &[AppearanceAndSoundSetStep]) -> &crate::scripting::events::EventData {
    match steps.first() {
        Some(AppearanceAndSoundSetStep::DeliverNow(e)) => e,
        other => panic!("the first step is not the event: {other:?}"),
    }
}

pub(crate) fn saved() -> SavedHero {
    SavedHero {
        has_hero: true,
        has_party: true,
    }
}

/// script.ldf's `EVENT_TYPE_ENTER`, which `RaiseEntryEvents` (0x0069DA70) queues to the module.
pub(crate) const ENTER_EVENT: i32 = 8;
/// script.ldf's `FOLLOWER_STATE_ACTIVE` and `FOLLOWER_STATE_AVAILABLE`.
pub(crate) const STATE_ACTIVE: i32 = 1;

pub(crate) fn seeded_file(name: &str, race: u32) -> CharFields {
    CharFields {
        gender: 1,
        race,
        class: 2,
        background: 3,
        name: name.into(),
        attributes: vec![(1, 4), (2, 5)],
        abilities: vec![10, 11],
        portrait: vec![0.5, 1.0],
        filename: format!("{name}.chr"),
    }
}

/// The load with each listed file's read result given in the list's order.
pub(crate) fn load_seeded(
    seeded: &mut Vec<CharData>,
    screen_paperdoll: bool,
    files: impl IntoIterator<Item = Option<CharFields>>,
) -> bool {
    let files: Vec<Option<CharFields>> = files.into_iter().collect();
    let names: Vec<String> = (0..files.len()).map(|i| i.to_string()).collect();
    handle_message_load_seeded_characters(seeded, screen_paperdoll, &names, |name| {
        files[name.parse::<usize>().unwrap()].clone()
    })
}
