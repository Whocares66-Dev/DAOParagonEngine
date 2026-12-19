use super::{DEFAULT_BUILD_NUMBER, DEFAULT_SAVE_VERSION, blank, write_metadata, write_save};
use crate::gff4::{File, NULL};
use crate::save::area::{SavedAoe, SavedArea, SavedSound, SavedStore, SavedWaypoint};
use crate::save::campaign::{SavedBark, SavedCampaign};
use crate::save::creature::{
    Quickslot, SavedAppearance, SavedCreature, SavedPortrait, SavedTacticEntry, SavedTactics, Stat,
};
use crate::save::effect::{DataArrays, SavedCommand, SavedEffect, SavedSubaction};
use crate::save::events::{SavedEvent, SavedScriptEvent};
use crate::save::item::SavedItem;
use crate::save::journal::{SavedJournalGroup, SavedPlot, SavedQuest};
use crate::save::meta::{ADD_IN_LANGUAGES, Meta, SavedAddIn};
use crate::save::party::{SavedParty, SavedStoredItem};
use crate::save::placeable::SavedPlaceable;
use crate::save::story::{StoryEvent, StoryItem, StoryLevelUp, StorySoFar};
use crate::save::trigger::SavedTrigger;
use crate::save::variables::{Var, VarValue};
use crate::save::{NO_OBJECT, Save};
use crate::save::{SavedMap, SavedPin, SavedWorldMap};

use crate::save::area::SavedMapNote;
use crate::save::meta::Version;
use crate::save::trigger::SavedMusic;

#[test]
fn blank_save_has_valid_header_and_supported_version() {
    let bytes = blank();
    let file = File::parse(&bytes).expect("valid GFF4");
    assert_eq!(file.file_type(), "SAVE");
    assert_eq!(file.type_version(), "V1.1");
    assert_eq!(file.templates().len(), 78);

    let parsed = Save::parse(&bytes).expect("valid Save");
    // SaveGame::StampVersion (0x006434F0) stamps BuildVersion (0x004DF4E0) and internal version 1.
    assert_eq!(parsed.version.build, 13263);
    assert_eq!(parsed.version.save_version, 1);
    assert!(parsed.version.supported());
    assert!(!parsed.version.cheat_used);
    assert!(parsed.hero.is_none());
    assert!(parsed.areas.is_empty());
    assert!(parsed.events.is_empty());
    assert_eq!(parsed.add_ins, Some(Vec::new()));
    assert_eq!(parsed.story, Some(StorySoFar::default()));
}

#[test]
fn metadata_round_trips() {
    let meta = Meta {
        area: "Castle Cousland".to_owned(),
        character: "Aedan".to_owned(),
        name: "Before the feast".to_owned(),
        seconds_played: 1234,
        level: 3,
        class: 1,
        gender: 1,
        race: 3,
        background: 5,
        story: "The journey begins.".to_owned(),
        modules: "single player;".to_owned(),
        module_overrides: "SP;".to_owned(),
    };
    let blank = Meta {
        modules: "single player;".into(),
        module_overrides: "SP;".into(),
        ..Default::default()
    };
    for input in [blank, meta] {
        let bytes = write_metadata(&input);
        let file = File::parse(&bytes).expect("valid GFF4");
        assert_eq!(file.file_type(), "SVMT");
        assert_eq!(file.type_version(), "V1.1");
        assert_eq!(file.data_offset(), 0xBC);
        let parsed = Meta::parse(&bytes).expect("valid Meta");
        assert_eq!(parsed, input);
    }
}

#[test]
fn full_save_round_trips() {
    let sample_data = DataArrays {
        ints: vec![1, -2, 3],
        floats: vec![0.5, -1.25],
        bools: vec![0, 1],
        objects: vec![10, 20],
        strings: vec!["alpha".to_owned(), "beta".to_owned()],
        vectors: vec![[1.0, 2.0, 3.0]],
        quaternions: vec![[0.0, 0.0, 0.0, 1.0]],
    };
    let sample_vars = vec![
        Var {
            name: "v_int".to_owned(),
            value: VarValue::Int(-42),
        },
        Var {
            name: "v_flt".to_owned(),
            value: VarValue::Float(2.5),
        },
        Var {
            name: "v_str".to_owned(),
            value: VarValue::Text("hello".to_owned()),
        },
        Var {
            name: "v_obj".to_owned(),
            value: VarValue::Object(999),
        },
        Var {
            name: "v_res".to_owned(),
            value: VarValue::Resource("gen00pt_main".to_owned()),
        },
    ];
    let sample_effect = SavedEffect {
        id: 7,
        kind: 101,
        duration_type: 1,
        duration_ms: 5000,
        elapsed_ms: 1200,
        animation: 3,
        saved_priority: Some(10),
        creator: 42,
        ability: 4001,
        aoe_object_id: Some(77),
        flags: Some(5),
        engine: DataArrays::default(),
        data: sample_data.clone(),
    };
    let sample_item = SavedItem {
        id: Some(500),
        template: Some("gen_im_wep_mel_lsw_lsw".to_owned()),
        tag: Some("my_sword".to_owned()),
        position: Some([0.0, 0.0, 0.0]),
        cost: Some(1500),
        base_cost: Some(1000),
        stack: Some(1),
        ability: Some(0),
        has_property_lists: true,
        properties: vec![1001],
        powers: vec![5],
        property_effects: vec![12],
        property_vfx: vec![0],
        subitems: vec!["rune_fire".to_owned()],
        crafting_recipe: Some(0),
        droppable: Some(true),
        damaged: Some(253),
        irremovable: Some(false),
        indestructible: Some(true),
        stealable: Some(false),
        infinite: None,
        plot: Some(false),
        material: Some(4),
        vars: vec![Var {
            name: "blade".to_owned(),
            value: VarValue::Int(1),
        }],
        effects: vec![sample_effect.clone()],
        current_vfx: None,
        current_vfx_power: Some(2),
        heraldry: None,
    };
    let hero = SavedCreature {
        plot_giver: Some(false),
        id: Some(100),
        template: Some("player".to_owned()),
        tag: Some("player".to_owned()),
        position: Some([10.0, 20.0, 1.5]),
        orientation: Some([0.0, 0.0, 0.0, 1.0]),
        interaction_radius: Some(1.0),
        looping_animation: Some(0),
        active: Some(true),
        follower_state: Some(1),
        event_script: Some("player_core".to_owned()),
        name_strref: Some(NULL),
        name: Some("Aedan".to_owned()),
        immortal: Some(false),
        plot: Some(false),
        group: Some(1),
        team: Some(1),
        race: Some(3),
        rank: Some(1),
        importance: None,
        no_perm_death: None,
        time_since_death: None,
        body_bag_id: Some(NO_OBJECT),
        stealth: Some(0),
        ghost: Some(7),
        is_statue: Some(true),
        treasure_category: Some(70_002),
        can_change_equipment: Some(true),
        show_as_ally_on_map: Some(true),
        minimized_skill_headers: Some(vec![6, -1]),
        minimized_talent_headers: Some(vec![9, 24]),
        max_items: Some(0),
        recipes: Some(vec![]),
        items_scaled: Some(false),
        can_level_up: Some(1),
        controllable: Some(true),
        interactive: Some(true),
        trackable: Some(true),
        non_party: Some(false),
        follower_substate: Some(0),
        follower_locked: Some(false),
        follower_follow: Some(true),
        heartbeat_interval: Some(1.0),
        roam_radius: None,
        roam_center: None,
        pool_name: None,
        pool_available: None,
        has_stats: true,
        spells: vec![10001],
        talents: vec![20001, 20002],
        skills: vec![30001],
        modal_abilities: vec![40001],
        stats: vec![
            Stat {
                property: 1,
                base: Some(15.0),
                modifier: None,
                current: None,
                regen: None,
                combat_regen: None,
            },
            Stat {
                property: 2,
                base: Some(12.0),
                modifier: Some(3.0),
                current: None,
                regen: None,
                combat_regen: None,
            },
            Stat {
                property: 3,
                base: Some(100.0),
                modifier: Some(10.0),
                current: Some(85.0),
                regen: Some(2),
                combat_regen: Some(1),
            },
        ],
        heroic_stats: vec![],
        heroic_party_stats: vec![],
        quickslots: vec![Quickslot {
            ability: 20001,
            item_tag: String::new(),
            template: String::new(),
            number: Some(0),
            bar: 0,
        }],
        has_quickbar: true,
        current_quickbar: Some(0),
        quickbar_locked: Some(true),
        auto_level_up: Some(0),
        module_names: Some("single player;".to_owned()),
        module_overrides: Some("SP;".to_owned()),
        appearance: SavedAppearance {
            kind: Some(10),
            gender: Some(1),
            original: Some(10),
            gore: Some(0.25),
            decapitated: Some(false),
            heraldry: Some(vec![0, 1, 2]),
            morph_name: Some("hm_cps_p01.mop".to_owned()),
        },
        equipment_set: Some(0),
        equipment: Some(vec![sample_item.clone()]),
        backpack: Some(vec![]),
        plot_items: Some(vec![]),
        money: Some(0),
        effects: vec![sample_effect],
        vars: sample_vars.clone(),
        morph: vec![0x47, 0x46, 0x46, 0x20],
        sound_set: Some("ss_pc_m_suave".to_owned()),
        default_sound_set: Some("ss_pc_m_wise".to_owned()),
        class_ranks: Some(vec![(1, 3)]),
        commands: vec![SavedCommand {
            kind: 4,
            is_static: false,
            player_issued: true,
            data: DataArrays::default(),
        }],
        current_command: Some(SavedCommand {
            kind: 2,
            is_static: true,
            player_issued: false,
            data: DataArrays::default(),
        }),
        current_subactions: Some(vec![SavedSubaction {
            kind: 14,
            flag: true,
            interruptable: 1,
            elapsed_ms: 100,
            last_ms: 50,
            length_ms: 500,
            delay_ms: 0,
            data: DataArrays::default(),
        }]),
        tactics: Some(SavedTactics {
            enabled: true,
            dirty: false,
            preset_type: 2,
            preset_index: 1,
            entries: vec![SavedTacticEntry {
                target_object: NO_OBJECT,
                condition_object: NO_OBJECT,
                enabled: true,
                target: 1,
                condition: 2,
                command: 3,
                command_param: 4,
                item_tag: String::new(),
                item_resref: String::new(),
            }],
            preset_list: vec![1, 2],
            custom: vec![vec![]],
        }),
        portrait: Some(SavedPortrait {
            pitch: Some(0.1),
            yaw: Some(-0.2),
            tint: None,
            expression: None,
            distance: Some(1.5),
            position_h: None,
            position_v: None,
        }),
    };

    let save = Save {
        campaign: SavedCampaign {
            id: 1,
            resource: "single player".to_owned(),
            creature_time_before_decay: None,
            vars: sample_vars,
            entry_area: "bhn100ar_castle_cousland".to_owned(),
            entry_area_list: "bhn100al_castle_cousland".to_owned(),
            entry_position: [1.0, 2.0, 3.0],
            entry_orientation: [0.0, 1.0, 0.0],
            groups: Some(vec![(1, vec![2, 3])]),
            journal_active: vec![SavedQuest {
                resref: "bhn100pt_main".to_owned(),
                parent: String::new(),
                group: "main".to_owned(),
                completed: false,
                title: Some(1000),
                text: Some(1001),
                title_string: "A Noble's Duty".to_owned(),
                text_string: String::new(),
                updated: true,
                area: Some("bhn100ar_castle_cousland".to_owned()),
                offer_id: None,
            }],
            journal_completed: vec![],
            journal_bare: vec![],
            plot_actions: vec![[10, 2, 1, 0]],
            plot_actions_enabled: true,
            plot_actions_set: 1,
            world_map: SavedWorldMap {
                primary: "ferelden".into(),
                secondary: String::new(),
                gui_status: 2,
                last_clicked_pin: 7,
                maps: vec![SavedMap {
                    id: Some(0x8000_0234),
                    tag: "ferelden".into(),
                    player_area: "denerim".into(),
                    before: vec![(1.0, 2.0)],
                    after: vec![(3.0, 4.0)],
                    pins: vec![SavedPin {
                        id: Some(0x4000_0007),
                        tag: "denerim".into(),
                        status: 2,
                        last_state: Some(1),
                        recently_activated: true,
                        activated_once: Some(true),
                        name: Some(crate::plot::LocalisedString {
                            strref: 5555,
                            text: String::new(),
                        }),
                    }],
                }],
            },
            plot_destinations: vec![("dest_tag".to_owned(), vec!["0123456789abcdef".to_owned()])],
            journal_groups: vec![SavedJournalGroup {
                resref: "main".to_owned(),
                priority: 1,
                open_in_current: true,
                open_in_completed: false,
            }],
            journal_conversations: vec![vec![[0, 12345, 1]]],
            journal_marked: "bhn100pt_main".to_owned(),
            journal_story_text: Some(9999),
            journal_story_text_string: "The story so far".to_owned(),
            ambient_dialogs: vec![SavedBark {
                owner: 10,
                speaker: 11,
                conversation: "bark_dlg".to_owned(),
                line: 42,
            }],
        },
        hero: Some(hero),
        party: Some(SavedParty {
            id: 50,
            pool: vec![],
            backpack: Some(vec![sample_item]),
            plot_items: Some(vec![]),
            money: Some(25000),
            max_items: Some(70),
            recipes: Some(vec![101, 102]),
            selected: 100,
            leader: Some(100),
            approval: vec![(1, 50), (2, -10)],
            approval_desc: vec![(1, 7777)],
            approval_desc_text: vec![(1, "Warm".to_owned())],
            picker_gui_status: 2,
            hold_positions: Some(false),
            run_in_drive_mode: None,
            quickbar_locked: Some(true),
            auto_level_default: Some(false),
            backpack_sort: Some(1),
            quickbar_expand: None,
            stored_items: vec![SavedStoredItem {
                item: 500,
                owner: 100,
                slot: 0,
                weapon_set: 0,
            }],
            new_items: vec![500],
            plots: vec![SavedPlot {
                guid: "0123456789abcdef0123456789abcdef".to_owned(),
                words: [1, 2, 3, 4],
            }],
            seen_lines: Some(vec![10, 20, 30]),
            unread_codex: vec!["cod_01".to_owned()],
        }),
        areas: vec![SavedArea {
            tag: "bhn100ar_castle_cousland".to_owned(),
            id: 200,
            placeables: vec![SavedPlaceable {
                plot_giver: Some(false),
                id: Some(201),
                template: Some("plc_chest".to_owned()),
                tag: Some("chest_1".to_owned()),
                position: Some([1.0, 2.0, 3.0]),
                orientation: Some([0.0, 0.0, 0.0, 1.0]),
                state: Some(1),
                useable: Some(true),
                active: Some(true),
                immortal: Some(false),
                plot: Some(false),
                health: Some(100),
                max_health: Some(100),
                event_script: Some("placeable_core".to_owned()),
                items: vec![],
                max_items: Some(10),
                treasure_group: Some(0),
                rank: Some(0),
                team: Some(0),
                pick_lock: Some(10),
                trap_detected: Some(false),
                detect_check: Some(0),
                disarm_check: Some(0),
                name_strref: Some(NULL),
                name_text: None,
                body_bag: Some(false),
                lootable_object: Some(NO_OBJECT),
                lootable_appearance: Some(0),
                interaction_radius: Some(1.5),
                effects: vec![],
                vars: vec![],
                commands: vec![],
                current_command: None,
                current_subactions: Some(vec![]),
                source: Default::default(),
            }],
            creatures: vec![],
            triggers: vec![
                SavedTrigger {
                    id: Some(202),
                    kind: "TRAM".to_owned(),
                    template: Some("trg_music".to_owned()),
                    tag: Some("music_1".to_owned()),
                    position: Some([0.0, 0.0, 0.0]),
                    orientation: Some([0.0, 0.0, 0.0, 1.0]),
                    active: Some(true),
                    event_script: Some(String::new()),
                    geometry: vec![[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [5.0, 5.0, 0.0]],
                    vars: vec![],
                    commands: vec![],
                    current_command: None,
                    current_subactions: Some(vec![]),
                    reverb: None,
                    sounds: vec![],
                    music: Some(SavedMusic {
                        enter_state: Some(1),
                        exit_state: Some(2),
                        enter_delay_s: Some(0.5),
                        exit_delay_s: Some(1.0),
                    }),
                    trigger_type: Some(5),
                    detect_check: None,
                    disarm_check: None,
                },
                SavedTrigger {
                    id: Some(205),
                    kind: "TRTP".to_owned(),
                    template: Some("trg_trap".to_owned()),
                    tag: Some("trap_1".to_owned()),
                    position: Some([1.0, 2.0, 0.0]),
                    orientation: Some([0.0, 0.0, 0.0, 1.0]),
                    active: Some(true),
                    event_script: Some(String::new()),
                    geometry: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0]],
                    vars: vec![],
                    commands: vec![],
                    current_command: None,
                    current_subactions: Some(vec![]),
                    reverb: None,
                    sounds: vec![],
                    music: None,
                    trigger_type: Some(2),
                    detect_check: Some(35),
                    disarm_check: Some(42),
                },
            ],
            waypoints: vec![SavedWaypoint {
                id: Some(203),
                tag: Some("wp_start".to_owned()),
                position: Some([1.0, 2.0, 3.0]),
                orientation: Some([0.0, 0.0, 0.0, 1.0]),
                active: Some(true),
                map_note: Some(SavedMapNote {
                    enabled: true,
                    kind: 2,
                    text: Some(crate::save::NO_STRREF),
                    text_string: "Great Hall".to_owned(),
                }),
            }],
            rooms_viewed: vec![1, 2],
            effects: vec![],
            vars: vec![],
            aoe_objects: vec![SavedAoe {
                id: Some(204),
                position: Some([4.0, 5.0, 0.0]),
                orientation: Some([0.0, 0.0, 0.0, 1.0]),
                event_script: Some(String::new()),
                tag: Some("aoe_fire".to_owned()),
                row: Some(12),
                shape: Some(1),
                radius: Some(5.0),
                width: Some(0.0),
                length: Some(0.0),
                creator: Some(100),
                duration_ms: Some(3000),
                duration_type: Some(1),
                linked: Some(false),
                ability: Some(10001),
                flags: Some(0),
                stationary: Some(true),
            }],
            sound_objects: vec![SavedSound {
                id: 205,
                tag: "snd_fire".to_owned(),
                event: "amb/fire".to_owned(),
                position: [1.0, 2.0, 3.0],
                orientation: [0.0, 0.0, 0.0, 1.0],
                active: true,
                volume: 0.0,
                pitch: 1.0,
                fade_in_ms: 100,
                fade_out_ms: 200,
                max_distance_mult: 1.0,
                cone_inside: 360.0,
                cone_outside: 360.0,
                cone_volume: 0.0,
                priority: 5,
                occludable: true,
            }],
            stores: vec![SavedStore {
                id: Some(206),
                template: Some("sto_merch".to_owned()),
                tag: Some("merchant".to_owned()),
                position: Some([2.0, 3.0, 0.0]),
                event_script: Some(String::new()),
                markup: Some(100),
                markdown: Some(25),
                gold: Some(-1),
                max_buy_price: Some(-1),
                will_not_buy: vec![1],
                will_only_buy: vec![2],
                items: vec![],
                max_items: Some(50),
            }],
            explored: vec![0xFF, 0x0F],
            min_creature_importance: None,
            whole: true,
        }],
        seconds_played: 3600,
        version: Version {
            build: DEFAULT_BUILD_NUMBER,
            save_version: DEFAULT_SAVE_VERSION,
            cheat_used: false,
        },
        map_zoom: Some(1.25),
        map_legend: Some(true),
        add_ins: Some(vec![SavedAddIn {
            uid: "dao_prc_cp_1".to_owned(),
            names: vec!["The Stone Prisoner".to_owned(); ADD_IN_LANGUAGES],
        }]),
        world_timer: (3, 45_000),
        next_effect_id: None,
        id_pools: vec![(1, 0x4000_0005), (0, 500), (2, 0x8000_0001)],
        events: vec![
            SavedEvent {
                kind: "EBAS".to_owned(),
                day: 3,
                time: 50_000,
                caller: 100,
                target: 200,
                id: 6,
                script: None,
            },
            SavedEvent {
                kind: "ESCR".to_owned(),
                day: 3,
                time: 60_000,
                caller: 100,
                target: 201,
                id: 10,
                script: Some(SavedScriptEvent {
                    kind: 5000,
                    creator: 100,
                    target: 201,
                    script: "my_script".to_owned(),
                    data: crate::save::events::ScriptEventData {
                        arrays: sample_data,
                        resources: vec!["probe.utc".into(), String::new(), "last.uti".into()],
                    },
                }),
            },
        ],
        story: Some(StorySoFar {
            events: vec![StoryEvent {
                id: 1,
                play_time: 100,
                logged_at: 1_700_000_000,
                screenshot: "shot1.tga".to_owned(),
            }],
            level_ups: vec![StoryLevelUp {
                id: 2,
                play_time: 200,
                logged_at: 1_700_000_100,
                area: "bhn100ar_castle_cousland".to_owned(),
                level: 2,
                money: 1000,
                current_health: 100,
                total_health: 100,
                current_stamina: 80,
                total_stamina: 80,
                current_xp: 2000,
                spells: vec![],
                talents: vec![20001],
                skills: vec![30001],
                attributes: vec![(15, 2)],
                equipment: vec![StoryItem {
                    slot: 0,
                    resref: "gen_im_wep_mel_lsw_lsw".to_owned(),
                    stack: 1,
                    properties: vec![(1001, 5)],
                }],
            }],
        }),
    };

    let bytes = write_save(&save);
    let mut parsed = Save::parse(&bytes).expect("valid written Save");
    // `SavedPlaceable::source` records the struct's file offset; normalize before equality check.
    for area in &mut parsed.areas {
        for plc in &mut area.placeables {
            plc.source = Default::default();
        }
    }
    assert_eq!(parsed, save);

    // Resolve the two edited words through the original GFF4 descriptors so the check survives
    // changes to field order or to the size of an unrelated list in this save.
    let file = File::parse(&bytes).unwrap();
    let player = file.root().unwrap().child(16002).unwrap();
    let hero = player.child(16208).unwrap();
    let time_at = player.offset() + player.field(16298).unwrap().offset as usize; // Time played
    let money_at = hero.offset() + hero.field(16212).unwrap().offset as usize; // Hero money
    let mut changed = save;
    changed.seconds_played += 1;
    changed.hero.as_mut().unwrap().money = Some(12345);
    let rewritten = changed.write_original(&bytes).unwrap().bytes;
    assert_ne!(rewritten, bytes);
    let mut expected = bytes;
    expected[time_at..time_at + 4].copy_from_slice(&3601u32.to_le_bytes());
    expected[money_at..money_at + 4].copy_from_slice(&12345i32.to_le_bytes());
    assert_eq!(rewritten, expected);
    let parsed = Save::parse(&rewritten).unwrap();
    assert_eq!((parsed.seconds_played, parsed.hero.unwrap().money), (3601, Some(12345)));
}

/// A waypoint's note and the journal's strings shall be written whole (`CCWayPoint::SaveToStruct` 0x007C3C30,
/// `Journal::WriteToSave` 0x006ED770): the text of the string's own beside its string reference, the unset reference
/// where it has none. A note that came from the plain string of a save (16712) goes out in 16714 with 16712 empty, and
/// a note of neither a reference nor a text leaves 16714 unset.
#[test]
fn own_texts_of_map_notes_and_journal_strings_are_written_beside_their_references() {
    use crate::save::labels as l;
    let note = |text, text_string: &str| SavedWaypoint {
        map_note: Some(SavedMapNote {
            enabled: true,
            kind: 1,
            text,
            text_string: text_string.to_owned(),
        }),
        ..Default::default()
    };
    let quest = |title, title_string: &str, text, text_string: &str| SavedQuest {
        resref: "plot".to_owned(),
        title,
        title_string: title_string.to_owned(),
        text,
        text_string: text_string.to_owned(),
        ..Default::default()
    };
    let save = Save {
        areas: vec![SavedArea {
            tag: "ar".to_owned(),
            waypoints: vec![
                note(None, "Camp"),
                note(Some(42), "Old Camp"),
                note(Some(42), ""),
                note(None, ""),
            ],
            ..Default::default()
        }],
        campaign: SavedCampaign {
            journal_active: vec![
                quest(None, "plot", Some(8), "Find the cave"),
                quest(Some(7), "", Some(9), ""),
            ],
            journal_story_text: None,
            journal_story_text_string: "So it began".to_owned(),
            ..Default::default()
        },
        ..Default::default()
    };
    let bytes = write_save(&save);
    let parsed = Save::parse(&bytes).expect("valid written Save");
    let notes: Vec<_> = parsed.areas[0]
        .waypoints
        .iter()
        .map(|w| w.map_note.as_ref().expect("a note"))
        .map(|n| (n.text, n.text_string.as_str()))
        .collect();
    assert_eq!(
        notes,
        [
            (Some(crate::save::NO_STRREF), "Camp"),
            (Some(42), "Old Camp"),
            (Some(42), ""),
            (None, "")
        ]
    );
    let file = File::parse(&bytes).unwrap();
    let plain: Vec<Option<String>> = file
        .root()
        .unwrap()
        .structs_iter(l::AREA_LIST)
        .flat_map(|area| {
            area.structs_iter(l::AREA_WAYPOINTS)
                .map(|w| w.string(l::WAYPOINT_MAP_NOTE_TEXT))
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(plain, vec![Some(String::new()); 4], "16712 is written empty");
    let quests: Vec<_> = parsed
        .campaign
        .journal_active
        .iter()
        .map(|q| (q.title, q.title_string.as_str(), q.text, q.text_string.as_str()))
        .collect();
    assert_eq!(
        quests,
        [
            (Some(crate::save::NO_STRREF), "plot", Some(8), "Find the cave"),
            (Some(7), "", Some(9), "")
        ]
    );
    assert_eq!(
        (
            parsed.campaign.journal_story_text,
            parsed.campaign.journal_story_text_string.as_str()
        ),
        (Some(crate::save::NO_STRREF), "So it began")
    );
}

/// An approval record's description shall be written whole (`CCParty::WriteToSave` 0x006343A0 hands the record's
/// `LocString` to `SetTlkString`, CCParty.cpp:1988), as `CCParty::Load` 0x00637D50 reads it (CCParty.cpp:3014): the
/// text of the string's own beside its string reference, the unset reference where a text has none, and the field
/// left unset for a record with neither.
#[test]
fn own_texts_of_approval_descriptions_are_written_beside_their_references() {
    let save = Save {
        party: Some(SavedParty {
            id: 50,
            approval: vec![(1, 50), (2, -10), (3, 0), (4, 100)],
            approval_desc: vec![(1, 7777), (4, 371)],
            approval_desc_text: vec![(1, "Warm".to_owned()), (2, "Wary".to_owned())],
            ..Default::default()
        }),
        ..Default::default()
    };
    let bytes = write_save(&save);
    let party = Save::parse(&bytes).expect("valid written Save").party.expect("party");
    assert_eq!(party.approval, [(1, 50), (2, -10), (3, 0), (4, 100)]);
    assert_eq!(party.approval_desc, [(1, 7777), (2, crate::save::NO_STRREF), (4, 371)]);
    assert_eq!(
        party.approval_desc_text,
        [(1, "Warm".to_owned()), (2, "Wary".to_owned())]
    );
}

#[test]
fn unlinked_object_id_fields_write_no_object_when_none() {
    let save = Save {
        hero: Some(SavedCreature {
            id: Some(100),
            body_bag_id: None,
            ..Default::default()
        }),
        party: Some(SavedParty {
            id: 50,
            selected: NO_OBJECT,
            leader: None,
            ..Default::default()
        }),
        areas: vec![SavedArea {
            tag: "test_area".to_owned(),
            id: 200,
            creatures: vec![SavedCreature {
                id: Some(201),
                body_bag_id: None,
                ..Default::default()
            }],
            placeables: vec![SavedPlaceable {
                id: Some(202),
                lootable_object: None,
                ..Default::default()
            }],
            aoe_objects: vec![SavedAoe {
                id: Some(203),
                creator: None,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };

    let bytes = write_save(&save);
    let parsed = Save::parse(&bytes).expect("valid written Save");
    assert_eq!(parsed.hero.as_ref().unwrap().body_bag_id, Some(NO_OBJECT));
    assert_eq!(parsed.party.as_ref().unwrap().leader, Some(NO_OBJECT));
    assert_eq!(parsed.areas[0].creatures[0].body_bag_id, Some(NO_OBJECT));
    assert_eq!(parsed.areas[0].placeables[0].lootable_object, Some(NO_OBJECT));
    assert_eq!(parsed.areas[0].aoe_objects[0].creator, Some(NO_OBJECT));
}
