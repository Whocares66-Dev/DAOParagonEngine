//! Integration tests for **Detailed stats** against the real Dragon Age: Origins install (`abi_base.gda`,
//! `properties.gda`, `injuries.gda`, `item_sets.gda`, `talent_modal.ncs`, `spell_modal.ncs`, etc.). Skipped where no
//! install is present.

mod common;

use std::collections::HashMap;
use std::sync::Arc;

use paragon_assets::Index;
use paragon_core::game::data_arrays::{DataArrays, Lists};
use paragon_core::game::effects::EffectData;
use paragon_core::gui::detailed_stats::breakdown::stat_breakdown;
use paragon_core::gui::detailed_stats::{TooltipTheme, annotate_tlk_string, annotate_tlk_string_themed};
use paragon_core::math::Vec3;
use paragon_core::scripting::events::Scripts;
use paragon_core::scripting::machine::Script;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::World;
use paragon_core::world::properties::PropertyValue;
use paragon_core::world::state::object::{ObjectType, TlkString};
use paragon_data::install_data::InstallData;
use paragon_data::save::campaign::load_script;
use paragon_data::talk_tables::Talks;

struct DiskScripts<'a> {
    install: &'a Index,
    cache: HashMap<String, Option<Arc<Script>>>,
}

impl Scripts for DiskScripts<'_> {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        let key = name.to_ascii_lowercase();
        self.cache
            .entry(key)
            .or_insert_with(|| load_script(self.install, name).ok().map(Arc::new))
            .clone()
    }
}

#[test]
fn real_install_probes_modal_abilities_and_shield_expertise_synergy() {
    let Some(index) = common::open::<Arc<Index>>() else {
        return;
    };
    let (talks, _) = Talks::new(Arc::clone(&index));
    let data = InstallData::new(&index, Some(&talks));

    let mut world = World::default();
    paragon_core::world::properties::read_property_tables(&mut world, &data);
    world.set_detailed_stats(true);
    let area = world.add(ObjectType::Area, "area", "", OBJECT_INVALID, Vec3::ZERO);
    let hero = world.add(ObjectType::Creature, "hero", "", area, Vec3::ZERO);
    // Give the hero realistic mid-game stats: Level 10, Magic 40 (Spellpower 30), Dex 24
    world.store_property(hero, 15, PropertyValue::Base, 10.0);
    world.store_property(hero, 4, PropertyValue::Base, 40.0);
    world.store_property(hero, 2, PropertyValue::Base, 24.0);

    let mut scripts = DiskScripts {
        install: &index,
        cache: HashMap::new(),
    };

    // 1. Live Defense stat breakdown (StrRef 377759) + companion Missile deflection (`Defense + Missile_Shield`, flat
    //    rating without `%`).
    let shield_wall_missile = EffectData {
        id: 66,
        kind: 1012, // TYPE_MODIFY_PROPERTY
        creator: hero,
        ability: 705,     // Shield Wall
        duration_type: 3, // DURATION_PERMANENT
        script: DataArrays::from(Lists {
            ints: vec![22 /* Missile_Shield */],
            floats: vec![5.0],
            ..Lists::default()
        }),
        ..EffectData::default()
    };
    world
        .effects_mut(hero)
        .unwrap()
        .with_invalid_mut()
        .push(shield_wall_missile);
    world.store_property(hero, 22 /* Missile_Shield */, PropertyValue::Modifier, 5.0);
    let def_html = annotate_tlk_string(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        377_759,
        talks.string(377_759).unwrap_or_default(),
    );
    assert!(
        def_html.starts_with("<paragon-total title='Defense' value='14' tone='good'/>")
            && !def_html.contains("<font size='12'>Defense ("),
        "primary Defense breakdown must sit inline before description without repeating Defense: {def_html}"
    );
    let def_final = paragon_core::gui::detailed_stats::deduplicate_breakdown_summary_lines(&format!(
        "<header>Defense (10 <font color='#00FF00'>+ 4</font>)</header>{def_html}"
    ));
    assert!(
        def_final.starts_with("<header>Defense<font color='#6BE06B'> (14)</font></header><textformat ")
            && !def_final.contains("paragon-total"),
        "Defense header must receive green (14) cleanly: {def_final}"
    );
    assert!(def_html.contains("Dexterity"), "dexterity share missing: {def_html}");
    assert!(def_html.contains("+14"), "dexterity +14 missing: {def_html}");
    assert!(
        def_html
            .contains("<font size='14' color='#CEB874'>Missile deflection<font color='#6BE06B'> (19)</font></font>")
            && def_html.contains("Defense")
            && def_html.contains("+5")
            && !def_html.contains("+5%"),
        "Missile deflection must sum Defense (14) + Missile_Shield (5) = 19 without %: {def_html}"
    );
    world.effects_mut(hero).unwrap().with_invalid_mut().clear();
    world.store_property(hero, 22 /* Missile_Shield */, PropertyValue::Modifier, 0.0);

    // 2. Shield Defense (704, DescStrRef 379449) & Shield Expertise (36, DescStrRef 379428)
    let sd_html = annotate_tlk_string(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        379_449,
        talks.string(379_449).unwrap_or_default(),
    );
    assert!(sd_html.contains("Attack") && sd_html.contains("-5"), "{sd_html}");
    assert!(sd_html.contains("Defense") && sd_html.contains("+5"), "{sd_html}");
    assert!(!sd_html.contains("If learned"), "no unlearned clutter: {sd_html}");
    assert!(!sd_html.contains("Scales with"), "no noisy Scales with: {sd_html}");
    assert!(!sd_html.contains("Upkeep"), "must not duplicate Upkeep: {sd_html}");
    assert!(!sd_html.contains("Cooldown"), "must not duplicate Cooldown: {sd_html}");

    let se_html = annotate_tlk_string_themed(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        379_428,
        talks.string(379_428).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(se_html.contains("<font size='14'>Effects (Self)</font>"), "{se_html}");
    assert!(!se_html.contains("Synergy Effects"), "{se_html}");
    assert!(se_html.contains("Shield Defense"), "{se_html}");
    assert!(se_html.contains("  Defense") && se_html.contains("+5"), "{se_html}");
    assert!(
        se_html.contains("#1E6B24"),
        "parchment forest green expected: {se_html}"
    );

    // 2b. Aim (+1.5 Ranged Aim Speed is detrimental/red), Master Archer (grouped under Aim, Defensive Fire, Rapid
    //     Shot; Rapid Shot -1 Ranged Aim Speed is beneficial/green), and Arrow of Slaying (captures weapon
    //     EffectImpact damage and fits "Combat Stamina Regeneration (10s)" on parchment without ellipsis truncation).
    let find_ability = |needle: &str| -> i32 {
        paragon_core::tables::abi_base::ordered_ids(&data)
            .into_iter()
            .find(|&id| {
                let sref = paragon_core::tables::abi_base::name_str_ref(&data, id);
                sref > 0 && talks.string(sref as u32).as_deref() == Some(needle)
            })
            .unwrap_or_else(|| panic!("ability {needle:?} not found"))
    };
    let aim_id = find_ability("Aim");
    let ma_id = find_ability("Master Archer");
    let aos_id = find_ability("Arrow of Slaying");
    let cs_id = find_ability("Critical Shot");

    let aim_sref = paragon_core::tables::abi_base::desc_str_ref(&data, aim_id) as u32;
    let aim_html = annotate_tlk_string_themed(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        aim_sref,
        talks.string(aim_sref).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        aim_html.contains("Ranged Aim Speed") && aim_html.contains("<font color='#990000'>+1.5s</font>"),
        "Aim +1.5s Ranged Aim Speed must be crimson red on parchment: {aim_html}"
    );
    let ma_sref = paragon_core::tables::abi_base::desc_str_ref(&data, ma_id) as u32;
    let ma_html = annotate_tlk_string_themed(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        ma_sref,
        talks.string(ma_sref).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(ma_html.contains("<font size='14'>Effects (Self)</font>"), "{ma_html}");
    assert!(
        !ma_html.contains("Synergy Effects") && !ma_html.contains("Active:"),
        "{ma_html}"
    );
    assert!(
        ma_html.contains("Aim") && ma_html.contains("Defensive Fire") && ma_html.contains("Rapid Shot"),
        "Master Archer synergies must group under each impacted skill: {ma_html}"
    );
    assert!(
        ma_html.contains("<font color='#1E6B24'>-1s</font>"),
        "Rapid Shot -1s Ranged Aim Speed must be green on parchment: {ma_html}"
    );

    let bow = world.add(ObjectType::Item, "test_bow", "", area, Vec3::ZERO);
    world.insert_part(
        bow,
        paragon_core::game::items::ItemData::of(&paragon_core::game::items::ItemTemplate {
            base_item: 15, // Longbow
            material: 1,
            ..paragon_core::game::items::ItemTemplate::default()
        }),
    );
    world
        .holdings_mut(hero)
        .unwrap()
        .equipped
        .insert(paragon_core::game::items::SLOT_MAIN, bow);
    world.store_property(hero, 50 /* Damage_MainHand */, PropertyValue::Base, 40.0);
    let aos_sref = paragon_core::tables::abi_base::desc_str_ref(&data, aos_id) as u32;
    let aos_html = annotate_tlk_string_themed(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        aos_sref,
        talks.string(aos_sref).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        aos_html.contains("Physical damage\t")
            && aos_html.contains("  (2x maximized critical hit)")
            && aos_html.contains("Bonus damage\t")
            && aos_html.contains("  (Same level)")
            && aos_html.contains("+50-100")
            && !aos_html.contains("Instant kill")
            && !aos_html.contains("Ignores armor")
            && aos_html.contains("Combat stamina regen")
            && aos_html.contains("Effects (Target)")
            && aos_html.contains("Effects (Self)")
            && aos_html.contains("Duration")
            && aos_html.contains("10s")
            && aos_html.contains("parchment_linebreak")
            && !aos_html.contains("..."),
        "Arrow of Slaying must show 2x maximized crit, level-diff bonus damage, self regen penalties, and no instant-kill claim: {aos_html}"
    );
    let cs_sref = paragon_core::tables::abi_base::desc_str_ref(&data, cs_id) as u32;
    let cs_html = annotate_tlk_string_themed(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        cs_sref,
        talks.string(cs_sref).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        cs_html.contains("Physical damage"),
        "Critical Shot must show weapon impact damage: {cs_html}"
    );
    world
        .holdings_mut(hero)
        .unwrap()
        .equipped
        .remove(&paragon_core::game::items::SLOT_MAIN);
    world.store_property(hero, 50 /* Damage_MainHand */, PropertyValue::Base, 0.0);

    // 2c. War Cry, Mind Blast, Disengage, and Shield Balance:
    //     - Radius and shared Duration fold cleanly underneath Effects (`  Radius`, `  Duration`).
    //     - Disengage reports `-100` threat (not clamped to 0 + 1).
    let war_cry_id = find_ability("War Cry");
    let war_cry_sref = paragon_core::tables::abi_base::desc_str_ref(&data, war_cry_id) as u32;
    let war_cry_html = annotate_tlk_string_themed(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        war_cry_sref,
        talks.string(war_cry_sref).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        war_cry_html.contains("Attack")
            && war_cry_html.contains("-10")
            && war_cry_html.contains("Radius")
            && war_cry_html.contains("10m")
            && war_cry_html.contains("Duration")
            && war_cry_html.contains("20s")
            && !war_cry_html.contains(">Details<"),
        "War Cry must fold Radius and Duration under Effects: {war_cry_html}"
    );

    let mind_blast_id = find_ability("Mind Blast");
    let mind_blast_sref = paragon_core::tables::abi_base::desc_str_ref(&data, mind_blast_id) as u32;
    let mind_blast_html = annotate_tlk_string_themed(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        mind_blast_sref,
        talks.string(mind_blast_sref).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        mind_blast_html.contains("Stun") && mind_blast_html.contains("Radius"),
        "Mind Blast must show Stun and Radius: {mind_blast_html}"
    );

    let disengage_id = find_ability("Disengage");
    let disengage_sref = paragon_core::tables::abi_base::desc_str_ref(&data, disengage_id) as u32;
    let disengage_html = annotate_tlk_string_themed(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        disengage_sref,
        talks.string(disengage_sref).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        disengage_html.contains("Threat")
            && disengage_html.contains("-800")
            && disengage_html.contains("Radius")
            && disengage_html.contains("10m"),
        "Disengage must show -800 Threat (from DAO's script) and 10m Radius: {disengage_html}"
    );
    // 2d. Portrait status-icon tooltip (`Item Set Bonus`, ability 200253, TooltipStrRef 384278):
    //     reads live `EffectData` instances on the creature so Item Set Bonus (and active buffs/debuffs) show their
    //     exact active bonuses on dark status tooltips.
    let set_eff = EffectData {
        id: 88,
        kind: 1012, // TYPE_MODIFY_PROPERTY
        creator: hero,
        ability: 200_253,
        duration_type: 3, // DURATION_PERMANENT
        script: DataArrays::from(Lists {
            ints: vec![11 /* Armor */, 41 /* Fatigue */],
            floats: vec![5.0, -10.0],
            ..Lists::default()
        }),
        ..EffectData::default()
    };
    world.effects_mut(hero).unwrap().with_invalid_mut().push(set_eff);
    let set_tip_html = annotate_tlk_string(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        384_278,
        talks.string(384_278).unwrap_or_default(),
    );
    assert!(
        set_tip_html.contains("Effects</font>")
            && set_tip_html.contains("color='#CEB874'")
            && set_tip_html.contains("Armor")
            && set_tip_html.contains("+5")
            && set_tip_html.contains("Fatigue")
            && set_tip_html.contains("-10%"),
        "Item Set Bonus portrait status icon must show active set bonuses: {set_tip_html}"
    );
    world.effects_mut(hero).unwrap().with_invalid_mut().clear();

    // 2e. Whirlwind with dual weapons equipped labels strikes `Main Hand Damage` and `Offhand Damage`, with flush
    //     `Radius` (since it applies to both strikes).
    let mh = world.add(ObjectType::Item, "mh_sword", "", area, Vec3::ZERO);
    world.insert_part(
        mh,
        paragon_core::game::items::ItemData::of(&paragon_core::game::items::ItemTemplate {
            base_item: 2, // Longsword
            material: 1,
            ..paragon_core::game::items::ItemTemplate::default()
        }),
    );
    let oh = world.add(ObjectType::Item, "oh_dagger", "", area, Vec3::ZERO);
    world.insert_part(
        oh,
        paragon_core::game::items::ItemData::of(&paragon_core::game::items::ItemTemplate {
            base_item: 8, // Dagger
            material: 1,
            ..paragon_core::game::items::ItemTemplate::default()
        }),
    );
    world
        .holdings_mut(hero)
        .unwrap()
        .equipped
        .insert(paragon_core::game::items::SLOT_MAIN, mh);
    world
        .holdings_mut(hero)
        .unwrap()
        .equipped
        .insert(paragon_core::game::items::SLOT_OFFHAND, oh);
    let ww_id = find_ability("Whirlwind");
    let ww_sref = paragon_core::tables::abi_base::desc_str_ref(&data, ww_id) as u32;
    let ww_html = annotate_tlk_string_themed(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        ww_sref,
        talks.string(ww_sref).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        ww_html.contains("Physical damage (main hand)")
            && ww_html.contains("Physical damage (offhand)")
            && ww_html.contains("Radius")
            && !ww_html.contains("  Radius"),
        "Whirlwind must distinguish Physical Damage (main hand) / (offhand) with flush Radius: {ww_html}"
    );
    let extract_row_val = |html: &str, label: &str| -> String {
        let pat = format!("{label}\t");
        let rest = html.split_once(&pat).expect(label).1;
        rest.split_once("</textformat>").expect("close").0.to_owned()
    };
    assert_ne!(
        extract_row_val(&ww_html, "Physical damage (main hand)"),
        extract_row_val(&ww_html, "Physical damage (offhand)"),
        "Whirlwind offhand (dagger) damage must differ from main hand (longsword) without duplicate shift: {ww_html}"
    );
    // Flurry (3035): exactly 4 alternating strikes (2 main hand + 2 offhand), never duplicated by SIGNAL_EVENT.
    let flurry_sref = paragon_core::tables::abi_base::desc_str_ref(&data, 3035) as u32;
    let flurry_html = annotate_tlk_string_themed(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        flurry_sref,
        talks.string(flurry_sref).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        flurry_html.matches("Physical damage (main hand)").count() == 2
            && flurry_html.matches("Physical damage (offhand)").count() == 2
            && !flurry_html.contains("Physical damage\t"),
        "Flurry must emit exactly 4 hits (2 main hand, 2 offhand) with no SIGNAL_EVENT duplicates: {flurry_html}"
    );
    world.holdings_mut(hero).unwrap().equipped.clear();
    let shield_balance_id = find_ability("Shield Balance");
    let sb_sref = paragon_core::tables::abi_base::desc_str_ref(&data, shield_balance_id) as u32;
    let sb_html = annotate_tlk_string_themed(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        sb_sref,
        talks.string(sb_sref).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        sb_html.contains("Shield Defense") && sb_html.contains("  Attack") && sb_html.contains("+5"),
        "Shield Balance synergy must show +5 Attack on Shield Defense (cancelling its -5 Attack penalty): {sb_html}"
    );

    // Superiority (Champion passive) adds Knockdown to activated talent War Cry.
    let superiority_id = find_ability("Superiority");
    let sup_sref = paragon_core::tables::abi_base::desc_str_ref(&data, superiority_id) as u32;
    let sup_html = annotate_tlk_string_themed(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        sup_sref,
        talks.string(sup_sref).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        sup_html.contains("<font size='14'>Effects (Self)</font>")
            && sup_html.contains("War Cry")
            && sup_html.contains("  Knockdown"),
        "Superiority must show War Cry -> Knockdown synergy: {sup_html}"
    );

    // Active status indicator tooltips (`abi_base` col 5, 0x2D678F38) such as Shield Wall (379252) must show the
    // creature's live active effects under `Effects`.
    {
        let sw_id = find_ability("Shield Wall");
        world.effects_mut(hero).unwrap().with_invalid_mut().push(EffectData {
            id: 77,
            kind: 1012, // TYPE_MODIFY_PROPERTY
            creator: hero,
            ability: sw_id,
            duration_type: 3, // DURATION_PERMANENT
            script: DataArrays::from(Lists {
                ints: vec![11 /* Armor */, 22 /* Missile_Shield */],
                floats: vec![5.0, 5.0],
                ..Lists::default()
            }),
            ..EffectData::default()
        });
        let sw_status_html = annotate_tlk_string(
            &mut world,
            &data,
            Some(&mut scripts),
            Some(hero),
            379_252,
            talks.string(379_252).unwrap_or_default(),
        );
        assert!(
            sw_status_html.contains("Effects (Self)</font>")
                && sw_status_html.contains("Armor")
                && sw_status_html.contains("+5")
                && sw_status_html.contains("Missile deflection"),
            "Shield Wall status indicator tooltip (379252) must show shared spec Effects (Self): {sw_status_html}"
        );
    }

    // Greater Lyrium Potion (379831) restores 150 Mana via EFFECT_TYPE_MODIFYMANASTAMINA (1008), and still resolves
    // even when inspected by a non-mage via the queried-class Wizard retry.
    {
        let glp_html = annotate_tlk_string(
            &mut world,
            &data,
            Some(&mut scripts),
            Some(hero),
            379_831,
            talks.string(379_831).unwrap_or_default(),
        );
        assert!(
            glp_html.contains("Effects (Self)</font>")
                && glp_html.contains("color='#CEB874'")
                && glp_html.contains("Mana")
                && glp_html.contains("+165"),
            "Greater Lyrium Potion must show Magic-scaled Mana +165 with cream base text: {glp_html}"
        );
    }

    // Verify Cleansing Aura, Flame Blast, Cone of Cold, Chain Lightning, Blizzard, Haste, Glyph of Warding,
    // Spellbloom, Stinging Swarm, Deep Mushroom, and Concentrated Deathroot Extract in the real DAO install!
    {
        use paragon_core::tables::abi_base;
        let render = |world: &mut World, scripts: &mut DiskScripts<'_>, name: &str| {
            let id = find_ability(name);
            let sref = abi_base::desc_str_ref(&data, id) as u32;
            annotate_tlk_string_themed(
                world,
                &data,
                Some(scripts),
                Some(hero),
                sref,
                talks.string(sref).unwrap_or_default(),
                TooltipTheme::Parchment,
            )
        };

        let ca = render(&mut world, &mut scripts, "Cleansing Aura");
        assert!(
            ca.contains("Health") && ca.contains("+39") && ca.contains("Radius") && ca.contains("10m"),
            "Cleansing Aura must show ally Heal + self upkeep penalties: {ca}"
        );

        let fb = render(&mut world, &mut scripts, "Flame Blast");
        assert!(
            fb.contains("Fire damage")
                && fb.contains("Cone length")
                && fb.contains("10m")
                && !fb.contains("35m")
                && fb.contains("Duration"),
            "Flame Blast must show Fire Damage, 10m Cone Length, and Duration: {fb}"
        );

        let coc = render(&mut world, &mut scripts, "Cone of Cold");
        assert!(
            coc.contains("Cold damage") && coc.contains("Cone length") && coc.contains("10m"),
            "Cone of Cold must show Cold Damage and 10m Cone Length: {coc}"
        );

        let cl = render(&mut world, &mut scripts, "Chain Lightning");
        assert!(
            cl.contains("Electricity damage"),
            "Chain Lightning must capture initial Electricity Damage: {cl}"
        );

        let bliz = render(&mut world, &mut scripts, "Blizzard");
        assert!(
            bliz.contains("Cold damage")
                && bliz.contains("Movement speed")
                && bliz.contains("Fire resistance")
                && bliz.contains("+50%")
                && !bliz.contains("+100%")
                && bliz.contains("Defense")
                && bliz.contains("+10")
                && bliz.contains("30s"),
            "Blizzard must show Cold Damage/s, Movement Speed slow, +50% Fire res, +10 Defense, 30s: {bliz}"
        );

        let haste = render(&mut world, &mut scripts, "Haste");
        assert!(
            haste.contains("Movement speed")
                && haste.contains("+30%")
                && haste.contains("Attack speed")
                && haste.contains("+33.3%")
                && haste.contains("Attack")
                && haste.contains("-5"),
            "Haste must show +30% Movement Speed and +33.3% true Attack Speed: {haste}"
        );

        let gow = render(&mut world, &mut scripts, "Glyph of Warding");
        let sb_spell = render(&mut world, &mut scripts, "Spellbloom");
        let ss = render(&mut world, &mut scripts, "Stinging Swarm");
        let cde = render(&mut world, &mut scripts, "Concentrated Deathroot Extract");
        assert!(
            gow.contains("Defense") && gow.contains("Mental resistance") && gow.contains("Missile deflection"),
            "Glyph of Warding must show Defense, Mental resistance, and Missile deflection: {gow}"
        );
        assert!(
            sb_spell.contains("Stamina regen")
                && sb_spell.contains("+3")
                && sb_spell.contains("Duration")
                && sb_spell.contains("20s"),
            "Spellbloom must show regeneration +3 and 20s Duration (even for non-mage hero via class retry): {sb_spell}"
        );
        assert!(
            ss.contains("Nature damage") && ss.contains("Duration") && !ss.contains("Damage over time"),
            "Stinging Swarm must show Nature Damage + Duration: {ss}"
        );
        assert!(
            cde.contains("Melee nature damage")
                && cde.contains("+2")
                && cde.contains("Duration")
                && cde.contains("60s")
                && !cde.contains("Radius"),
            "Concentrated Deathroot Extract must show Melee nature damage +2, Duration 60s, and no phantom Radius: {cde}"
        );

        // Deep Mushroom (Warrior/Rogue only) still shows Stamina +10 even when inspected by a Mage (class = 2).
        world.store_property(hero, 27, PropertyValue::Base, 2.0);
        world.clear_detailed_stats_cache();
        let dm = render(&mut world, &mut scripts, "Deep Mushroom");
        assert!(
            dm.contains("Stamina") && dm.contains("+10"),
            "Deep Mushroom inspected by a Mage must retry as Warrior and show Stamina +10: {dm}"
        );
        world.store_property(hero, 27, PropertyValue::Base, 0.0);
        world.clear_detailed_stats_cache();
    }

    // Heroic Defense dark quickbar tooltip fits inside DAO's 200px `FloatingTooltip` (`quickbar.gfx` MaxTooltipWidth=200)
    // without truncating `Physical resistance` or pushing values past the 200px right edge.
    {
        let hd_id = find_ability("Heroic Defense");
        let hd_sref = paragon_core::tables::abi_base::desc_str_ref(&data, hd_id) as u32;
        let hd_html = annotate_tlk_string(
            &mut world,
            &data,
            Some(&mut scripts),
            Some(hero),
            hd_sref,
            talks.string(hd_sref).unwrap_or_default(),
        );
        assert!(
            hd_html.contains("Physical resistance\t") && !hd_html.contains("..."),
            "Heroic Defense dark tooltip must show Physical resistance without truncation: {hd_html}"
        );
        assert!(
            hd_html.contains("tabstops='13") || hd_html.contains("tabstops='14") || hd_html.contains("tabstops='15"),
            "Heroic Defense dark tooltip must fit tabstops cleanly inside 200px width: {hd_html}"
        );
    }

    // Real effects.gda immunities: Force Field (Damage Ward 1054) and Anti-Magic Ward (Spell Ward 1053).
    let ff_id = find_ability("Force Field");
    let ff_sref = paragon_core::tables::abi_base::desc_str_ref(&data, ff_id) as u32;
    let ff_html = annotate_tlk_string_themed(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        ff_sref,
        talks.string(ff_sref).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        ff_html.contains("Damage") && ff_html.contains("Immune") && ff_html.contains("Paralyze"),
        "Force Field must show Damage Immune + Paralyze: {ff_html}"
    );

    let amw_id = find_ability("Anti-Magic Ward");
    let amw_sref = paragon_core::tables::abi_base::desc_str_ref(&data, amw_id) as u32;
    let amw_html = annotate_tlk_string_themed(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        amw_sref,
        talks.string(amw_sref).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        amw_html.contains("Spells") && amw_html.contains("Immune") && amw_html.contains("Duration"),
        "Anti-Magic Ward must show Spells Immune + Duration: {amw_html}"
    );

    // 3. Rock Armor (SP 30 -> +7.5 Armor), Frost Weapons (SP 30 -> +4 Melee Cold Damage),
    //    Telekinetic Weapons (SP 30 -> +4 Armor Penetration), Precise Striking (Level 10 -> +10 Attack, -10% Speed, +7.5% Crit),
    //    Tempest (SP 30 -> 13 Electricity Damage, 30s)
    let rock = annotate_tlk_string(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        379_547,
        talks.string(379_547).unwrap_or_default(),
    );
    assert!(rock.contains("Armor") && rock.contains("+7.5"), "{rock}");

    let frost = annotate_tlk_string(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        379_552,
        talks.string(379_552).unwrap_or_default(),
    );
    assert!(frost.contains("Melee cold damage") && frost.contains("+4"), "{frost}");

    let tk = annotate_tlk_string(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        379_526,
        talks.string(379_526).unwrap_or_default(),
    );
    assert!(tk.contains("Armor penetration") && tk.contains("+4"), "{tk}");

    let precise_id = find_ability("Precise Striking");
    let p_tip = paragon_core::tables::abi_base::tooltip_str_ref(&data, precise_id) as u32;
    let p_tip_raw = talks.string(p_tip).unwrap_or_default();
    // Even if Precise Striking is active on `hero`, its TooltipStrRef template (`<description/>`) must NOT be
    // annotated — otherwise quickbar tooltips would show two duplicate `Effects` blocks.
    let active_ps = EffectData {
        id: 91,
        kind: 1012,
        creator: hero,
        ability: precise_id,
        duration_type: 3,
        script: DataArrays::from(Lists {
            ints: vec![9 /* Attack */],
            floats: vec![10.0],
            ..Lists::default()
        }),
        ..EffectData::default()
    };
    world.effects_mut(hero).unwrap().with_invalid_mut().push(active_ps);
    let p_tip_annotated = annotate_tlk_string(&mut world, &data, Some(&mut scripts), Some(hero), p_tip, p_tip_raw);
    assert!(
        !p_tip_annotated.contains("Effects") && p_tip_annotated.ends_with("<description/>"),
        "TooltipStrRef templates containing <description/> must never append duplicate Effects blocks: {p_tip_annotated:?}"
    );

    // Active sustained ability fatigue (Song of Courage 5% + Threaten 2% = 7%) is attributed by name, not `Other`.
    for (eff_id, ab) in [(92, 705), (93, 808)] {
        world.effects_mut(hero).unwrap().with_invalid_mut().push(EffectData {
            id: eff_id,
            kind: 1016, // TYPE_UPKEEP
            creator: hero,
            ability: ab,
            duration_type: 3,
            ..EffectData::default()
        });
    }
    world.store_property(hero, 41 /* Fatigue */, PropertyValue::Modifier, 7.0);
    let fat_bd = stat_breakdown(&world, &data, hero, 41).expect("fatigue breakdown");
    assert!(
        fat_bd
            .contributions
            .iter()
            .any(|c| c.label == "Song of Courage" && (c.amount - 5.0).abs() < 0.01)
            && fat_bd
                .contributions
                .iter()
                .any(|c| c.label == "Threaten" && (c.amount - 2.0).abs() < 0.01)
            && !fat_bd.contributions.iter().any(|c| c.label == "Other"),
        "expected active sustained ability fatigue to be attributed by name with no Other: {fat_bd:?}"
    );
    world.effects_mut(hero).unwrap().with_invalid_mut().clear();
    world.store_property(hero, 41 /* Fatigue */, PropertyValue::Modifier, 0.0);

    let precise = annotate_tlk_string(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        379_418,
        talks.string(379_418).unwrap_or_default(),
    );
    assert!(
        precise.contains("+10") && precise.contains("-9.1%") && precise.contains("+7.5%"),
        "{precise}"
    );

    let tempest = annotate_tlk_string(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        379_583,
        talks.string(379_583).unwrap_or_default(),
    );
    assert!(
        tempest.contains("Electricity damage")
            && tempest.contains("13 / 2s")
            && tempest.contains("52 / 2s")
            && tempest.contains("30s")
            && tempest.contains("<br><br><font color='#CEB874'>Storm of the Century"),
        "{tempest}"
    );
    assert_eq!(
        tempest.matches("Electricity damage").count(),
        2,
        "Tempest must have 1 base + 1 Storm of the Century damage line (no friendly-fire duplicate): {tempest}"
    );

    // 4. Fireball (10003): instant AoE with delayed SetIndividualImpactAOEEvent -> Fire Damage + Burning DoT + Knockdown
    let fb_strref = paragon_core::tables::abi_base::desc_str_ref(&data, 10003) as u32;
    let fireball = annotate_tlk_string(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        fb_strref,
        talks.string(fb_strref).unwrap_or_default(),
    );
    assert!(
        fireball.contains("Fire damage")
            && fireball.contains("39")
            && fireball.contains("Fire damage (burn)")
            && fireball.contains("Knockdown")
            && fireball.contains("Radius")
            && !fireball.contains("Cooldown"),
        "{fireball}"
    );

    // 5. Taunt (3041) -> Threat +1000 + `  Radius 10m`; Shield Bash (617) -> Knockdown 0.5s;
    //    Threaten (808) -> no duplicate Upkeep/Fatigue/Cooldown lines.
    let taunt_sref = paragon_core::tables::abi_base::desc_str_ref(&data, 3041) as u32;
    let taunt = annotate_tlk_string(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        taunt_sref,
        talks.string(taunt_sref).unwrap_or_default(),
    );
    assert!(
        taunt.contains("Radius") && taunt.contains("10m") && taunt.contains("Threat") && taunt.contains("+1000"),
        "{taunt}"
    );
    assert!(!taunt.contains("Cooldown"), "{taunt}");

    let bash_sref = paragon_core::tables::abi_base::desc_str_ref(&data, 617) as u32;
    let bash = annotate_tlk_string(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        bash_sref,
        talks.string(bash_sref).unwrap_or_default(),
    );
    assert!(
        bash.contains("Attack")
            && bash.contains("+10")
            && bash.contains("Physical damage (shield)")
            && bash.contains("Knockdown")
            && bash.contains("Physical resistance check"),
        "{bash}"
    );

    let threaten_sref = paragon_core::tables::abi_base::desc_str_ref(&data, 808) as u32;
    let threaten = annotate_tlk_string(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        threaten_sref,
        talks.string(threaten_sref).unwrap_or_default(),
    );
    assert!(
        !threaten.contains("Upkeep") && !threaten.contains("Fatigue") && !threaten.contains("Cooldown"),
        "Threaten must not repeat header metadata: {threaten}"
    );

    // 6. Hidden specialization passive (4015 = Bard) resolves to "Bard" from `cla_data` instead of "Ability #4015".
    let bard_eff = EffectData {
        id: 77,
        kind: 1012, // TYPE_MODIFY_PROPERTY
        creator: hero,
        ability: 4015,
        duration_type: 3, // DURATION_PERMANENT
        script: DataArrays::from(Lists {
            ints: vec![5 /* Cunning */],
            floats: vec![2.0],
            ..Lists::default()
        }),
        ..EffectData::default()
    };
    world.effects_mut(hero).unwrap().with_invalid_mut().push(bard_eff);
    world.store_property(hero, 5 /* Cunning */, PropertyValue::Base, 16.0);
    world.store_property(hero, 5 /* Cunning */, PropertyValue::Modifier, 2.0);
    let cun_bd = stat_breakdown(&world, &data, hero, 5).expect("cunning breakdown");
    assert!(
        cun_bd.contributions.iter().any(|c| c.label == "Bard"),
        "expected hidden passive 4015 to resolve to Bard: {cun_bd:?}"
    );
    assert!(
        !cun_bd.contributions.iter().any(|c| c.label.contains("Ability #")),
        "must not leak raw Ability #ID: {cun_bd:?}"
    );

    // 7. Damage (main hand) skips bare base-only Damage breakdown and shows companion Crit / Armor Pen breakdowns
    //    titled with the stat's own name when non-trivial.
    let sword = world.add(ObjectType::Item, "test_sword", "", area, paragon_core::math::Vec3::ZERO);
    world.get_mut(sword).unwrap().name = TlkString {
        strref: None,
        text: Some("Starfang".to_owned()),
    };
    world.insert_part(
        sword,
        paragon_core::game::items::ItemData::of(&paragon_core::game::items::ItemTemplate {
            base_item: 2, // Longsword (has base CritChanceModifier + ArmorPenetration)
            material: 1,
            ..paragon_core::game::items::ItemTemplate::default()
        }),
    );
    world
        .holdings_mut(hero)
        .unwrap()
        .equipped
        .insert(paragon_core::game::items::SLOT_MAIN, sword);
    world.store_property(hero, 50 /* Damage_MainHand */, PropertyValue::Base, 44.88);
    world.store_property(hero, 50 /* Damage_MainHand */, PropertyValue::Modifier, 0.0);
    let dmg_sref = paragon_core::tables::properties::desc_str_id(&data, 50) as u32;
    let dmg_html = annotate_tlk_string(
        &mut world,
        &data,
        Some(&mut scripts),
        Some(hero),
        dmg_sref,
        talks.string(dmg_sref).unwrap_or_default(),
    );
    assert!(
        !dmg_html.contains("<font size='12'>Damage (main hand)"),
        "bare base-only Damage breakdown must be skipped: {dmg_html}"
    );
    assert!(
        (dmg_html.contains("<font size='14' color='#CEB874'>Melee critical chance (")
            || dmg_html.contains("<font size='14' color='#CEB874'>Melee critical chance<font color='#6BE06B'> ("))
            && dmg_html.contains("Starfang"),
        "expected Melee critical chance breakdown titled cleanly: {dmg_html}"
    );
    assert!(
        (dmg_html.contains("<font size='14' color='#CEB874'>Armor penetration (")
            || dmg_html.contains("<font size='14' color='#CEB874'>Armor penetration<font color='#6BE06B'> ("))
            && dmg_html.contains("Cunning"),
        "expected Armor penetration breakdown titled cleanly: {dmg_html}"
    );

    // 8. Wave 1 structured ability specs + multi-hit .evt playback + dynamic elemental bonus reactivity.
    let render_parchment = |world: &mut World, scripts: &mut DiskScripts<'_>, abi: i32| {
        let sref = paragon_core::tables::abi_base::desc_str_ref(&data, abi) as u32;
        annotate_tlk_string_themed(
            world,
            &data,
            Some(scripts),
            Some(hero),
            sref,
            talks.string(sref).unwrap_or_default(),
            TooltipTheme::Parchment,
        )
    };

    // Riposte (9): Hit 1 offhand + scaled Stun (7s at Level 10) + Hit 2 main hand + If stunned (Crit), even while
    // wearing Sword only!
    let riposte = render_parchment(&mut world, &mut scripts, 9);
    assert!(
        riposte.contains("Physical damage (offhand)")
            && riposte.contains("Stun")
            && riposte.contains("7s")
            && riposte.contains("Physical damage (main hand)")
            && riposte.contains("If stunned (critical hit)"),
        "Riposte must show both hits, stun, and conditional crit: {riposte}"
    );

    // Punisher (7): 4 hits (main, offhand, main critical hit, offhand critical hit) + Attack -10 (20s) / Defense -10 (20s) + Knockdown
    let punisher = render_parchment(&mut world, &mut scripts, 7);
    assert!(
        punisher.matches("Physical damage (main hand)").count() == 2
            && punisher.matches("Physical damage (offhand)").count() == 2
            && punisher.matches("  (Critical hit)").count() == 2
            && punisher.contains("Attack")
            && punisher.contains("-10")
            && punisher.contains("Defense")
            && punisher.matches("Duration").count() == 2
            && punisher.matches("20s").count() == 2
            && punisher.contains("Knockdown"),
        "Punisher must show all 4 strikes, both debuffs with 20s duration, and knockdown: {punisher}"
    );

    // Dual Striking (11): structured Critical hit / Backstab Blocked sub-rows
    let dual_striking = render_parchment(&mut world, &mut scripts, 11);
    assert!(
        dual_striking.contains("Strikes with both weapons")
            && dual_striking.contains("  Critical hit")
            && dual_striking.contains("  Backstab")
            && dual_striking.matches("Blocked").count() == 2
            && !dual_striking.contains("Cannot "),
        "Dual Striking must show structured Critical hit / Backstab Blocked rows: {dual_striking}"
    );

    // Melee Archer (34): Ranged attack interrupt Immune with >33.3% Max Health tooltip
    let melee_archer = render_parchment(&mut world, &mut scripts, 34);
    assert!(
        melee_archer.contains("Ranged attack interrupt")
            && melee_archer.contains("Immune")
            && melee_archer.contains("33.3%25 Max Health"),
        "Melee Archer must show Ranged attack interrupt Immune with formula tooltip: {melee_archer}"
    );

    // Rapid Shot (3071): Critical hit Blocked
    let rapid_shot = render_parchment(&mut world, &mut scripts, 3071);
    assert!(
        rapid_shot.contains("Critical hit") && rapid_shot.contains("Blocked") && !rapid_shot.contains("Cannot "),
        "Rapid Shot must show Critical hit Blocked: {rapid_shot}"
    );

    // Scattershot (800): Effects (Enemies), (Automatic) hit, Stun, flush 15m Radius
    let scattershot = render_parchment(&mut world, &mut scripts, 800);
    assert!(
        scattershot.contains("Effects (Enemies)")
            && scattershot.contains("(Automatic)")
            && !scattershot.contains("Cannot miss")
            && scattershot.contains("Stun")
            && scattershot.contains("Radius")
            && !scattershot.contains("  Radius")
            && scattershot.contains("15m"),
        "Scattershot must use Effects (Enemies), (Automatic), and flush 15m Radius: {scattershot}"
    );

    // Sunder Armor (4): 2 hits + Armor -20 (10s) + Physical resistance check
    let sunder = render_parchment(&mut world, &mut scripts, 4);
    assert_eq!(
        sunder.matches("Physical damage").count(),
        2,
        "Sunder Armor must show 2 hits: {sunder}"
    );
    assert!(
        sunder.contains("Armor") && sunder.contains("-20") && sunder.contains("10s"),
        "Sunder Armor must show -20 Armor for 10s: {sunder}"
    );

    // Mighty Blow (3028): +10 Attack, Physical damage + (Critical hit), Heavy impact
    let mighty = render_parchment(&mut world, &mut scripts, 3028);
    assert!(
        mighty.contains("Attack")
            && mighty.contains("+10")
            && mighty.contains("Physical damage\t")
            && mighty.contains("  (Critical hit)")
            && mighty.contains("Heavy impact"),
        "Mighty Blow must show +10 Attack, critical hit damage, and Heavy impact: {mighty}"
    );

    // Destroyer (3032), Stunning Blows (3000), Staff Focus (200256), Threaten (808), Indomitable (28)
    let destroyer = render_parchment(&mut world, &mut scripts, 3032);
    assert!(
        destroyer.contains("Armor\t")
            && destroyer.contains("-5")
            && destroyer.contains("  (On critical hit)")
            && destroyer.contains("  (Two-handed)")
            && destroyer.contains("3s"),
        "{destroyer}"
    );
    let stunning = render_parchment(&mut world, &mut scripts, 3000);
    assert!(
        stunning.contains("Stun chance\t")
            && stunning.contains("50%")
            && stunning.contains("  (On critical hit)")
            && stunning.contains("  (Two-handed)")
            && stunning.contains("1.5-4s"),
        "{stunning}"
    );
    let staff_focus = render_parchment(&mut world, &mut scripts, 200_256);
    assert!(
        staff_focus.contains("Staff basic attack bonus") && staff_focus.contains("+33.3%"),
        "{staff_focus}"
    );
    let threaten_spec = render_parchment(&mut world, &mut scripts, 808);
    assert!(
        threaten_spec.contains("Threat") && threaten_spec.contains("x2"),
        "{threaten_spec}"
    );
    let indomitable = render_parchment(&mut world, &mut scripts, 28);
    assert!(
        indomitable.contains("Knockdown") && indomitable.contains("Stun") && indomitable.contains("Immune"),
        "{indomitable}"
    );

    // Dynamic CasterSnapshot reactivity: adding +20% Cold Damage (prop 57) boosts Winter's Grasp (13001) live!
    let wg_before = render_parchment(&mut world, &mut scripts, 13_001);
    world.store_property(hero, 57 /* Cold_Damage_Bonus */, PropertyValue::Modifier, 20.0);
    let wg_after = render_parchment(&mut world, &mut scripts, 13_001);
    assert_ne!(
        wg_before, wg_after,
        "equipping +20% Cold Damage must invalidate snapshot and update Winter's Grasp live"
    );

    // 9. Wave 1 polish + Wave 2 Magic Schools + Wave 3 Specializations & Consumables + hover formula links.
    // Taunt (3041) / Threaten (808) color positive Threat red; Critical Strike (3) has no `&lt;`; Shield Mastery (2)
    // computes live Strength bonus with formula tooltip.
    let taunt = render_parchment(&mut world, &mut scripts, 3041);
    assert!(
        taunt.contains("<font color='#990000'>+1000</font>"),
        "Taunt positive Threat must be crimson red: {taunt}"
    );
    assert!(
        threaten_spec.contains("<font color='#990000'>x2</font>"),
        "Threaten x2 must be crimson red: {threaten_spec}"
    );
    let crit_strike = render_parchment(&mut world, &mut scripts, 3);
    assert!(
        !crit_strike.contains("&lt;") && crit_strike.contains("20% Health or less"),
        "Critical Strike must not emit literal &lt;: {crit_strike}"
    );
    let shield_mastery = render_parchment(&mut world, &mut scripts, 2);
    assert!(
        shield_mastery.contains("paragon-formula:") && !shield_mastery.contains("+Str bonus"),
        "Shield Mastery must show live numeric bonus + formula link: {shield_mastery}"
    );

    // Wave 2 spells: Earthquake (11116) Knockdown, Haste (10208) Party/Self split, Rock Armor (11002) clamped formula,
    // Inferno (10002), Chain Lightning (10211), Drain Life (15002) Target/Self split, Mana Clash (11000).
    let earthquake = render_parchment(&mut world, &mut scripts, 11_116);
    assert!(
        earthquake.contains("Movement speed")
            && earthquake.contains("-40%")
            && earthquake.contains("Knockdown")
            && earthquake.contains("Every 4.05s")
            && earthquake.contains("  (While moving)")
            && earthquake.contains("  (Automatic vs. normal)")
            && earthquake.contains("  (Physical resistance check vs. lieutenant+)")
            && earthquake.contains("10m")
            && earthquake.contains("20s"),
        "Earthquake must show slow, Knockdown Every 4.05s with separate sub-notes, radius, and duration: {earthquake}"
    );
    let haste = render_parchment(&mut world, &mut scripts, 10_208);
    let haste_self = haste.find("Effects (Self)");
    let haste_party = haste.find("Effects (Party)");
    assert!(
        haste_self.is_some() && haste_party.is_some() && haste_self < haste_party && haste.contains("+33.3%"),
        "Haste must order Effects (Self) before Effects (Party) and show +33.3% attack speed: {haste}"
    );
    let inferno = render_parchment(&mut world, &mut scripts, 10_002);
    assert!(
        inferno.contains("Fire damage") && inferno.contains("paragon-formula:") && inferno.contains("30s"),
        "Inferno must show Fire Damage/s with hover formula and 30s: {inferno}"
    );
    let chain = render_parchment(&mut world, &mut scripts, 10_211);
    assert!(
        chain.contains("Electricity damage (initial)") && chain.contains("jump 4") && chain.contains("10m"),
        "Chain Lightning must show initial + 4 jump damages and fork radius: {chain}"
    );
    let drain_life = render_parchment(&mut world, &mut scripts, 15_002);
    let dl_self = drain_life.find("Effects (Self)");
    let dl_target = drain_life.find("Effects (Target)");
    assert!(
        dl_self.is_some()
            && dl_target.is_some()
            && dl_self < dl_target
            && drain_life.contains("Health")
            && drain_life.contains("Improved Drain (vs. Vulnerability Hex)"),
        "Drain Life must order Effects (Self) before Effects (Target) and reference Vulnerability Hex: {drain_life}"
    );

    // Wave 3 Specializations & Consumables: Cleansing Aura (10507), Combat Magic (17023), Song of Courage (705),
    // Distraction (701), Feign Death (3023), Injury Kits (200050/200052), Deep Mushroom (200003), Crow Poison (200238).
    let cleansing = render_parchment(&mut world, &mut scripts, 10_507);
    assert!(
        cleansing.contains("Effects (Self)")
            && cleansing.contains("Effects (Allies)")
            && cleansing.contains("Health\t")
            && cleansing.contains(" / 5s")
            && cleansing.contains("Injuries\t")
            && cleansing.contains("  Radius\t5m")
            && cleansing.contains("<font color='#1E6B24'>-1</font>")
            && cleansing.contains("paragon-formula:"),
        "Cleansing Aura must split Effects (Self)/Effects (Allies), show Injuries -1 green with Radius 5m, and formula link: {cleansing}"
    );
    let song_courage = render_parchment(&mut world, &mut scripts, 705);
    assert!(
        song_courage.contains("Effects (Party)")
            && song_courage.contains("Cunning")
            && song_courage.contains("paragon-formula:")
            && song_courage.contains("10m"),
        "Song of Courage must show Effects (Party) stats with Cunning formula: {song_courage}"
    );
    let distraction = render_parchment(&mut world, &mut scripts, 701);
    assert!(
        distraction.contains("Stun\t")
            && distraction.contains("  (Mental resistance check)")
            && distraction.contains("Threat")
            && distraction.contains("Cleared"),
        "Distraction must inline Mental resistance check and show Threat Cleared: {distraction}"
    );
    let feign = render_parchment(&mut world, &mut scripts, 3023);
    assert!(
        feign.contains("Threat")
            && feign.contains("Cleared")
            && feign.contains("Untargetable")
            && !feign.contains("while active"),
        "Feign Death must use structured Threat Cleared + Untargetable without 'while active': {feign}"
    );
    let greater_kit = render_parchment(&mut world, &mut scripts, 200_052);
    assert!(
        greater_kit.contains("Injuries")
            && greater_kit.contains("<font color='#1E6B24'>-All</font>")
            && greater_kit.contains("+40"),
        "Greater Injury Kit must show green Injuries -All + Health: {greater_kit}"
    );
    let soldiers_bane = render_parchment(&mut world, &mut scripts, 200_246);
    assert!(
        soldiers_bane.contains("non-spellcasters.<br><br><font ")
            && soldiers_bane.contains("Stamina\t<font color='#1E6B24'>+10</font>")
            && !soldiers_bane.contains("vanilla")
            && !soldiers_bane.contains("\n<br><br>")
            && !soldiers_bane.contains("<br><br><br>"),
        "Concentrated Soldier's Bane must strip trailing <itemrequirements/> newlines and report actual Stamina +10: {soldiers_bane}"
    );
    let mushroom = render_parchment(&mut world, &mut scripts, 200_003);
    assert!(
        mushroom.contains("Stamina") && mushroom.contains("+10"),
        "Deep Mushroom must show +10 Stamina: {mushroom}"
    );
    let deathroot = render_parchment(&mut world, &mut scripts, 200_236);
    assert!(
        deathroot.contains("+1")
            && deathroot.contains("Stun")
            && deathroot.contains("4s")
            && deathroot.contains("10%")
            && deathroot.contains("60s")
            && !deathroot.contains("Radius"),
        "Deathroot Extract must show +1 Nature, 4s Stun (10% chance), 60s Duration, and no bogus Radius: {deathroot}"
    );
    let crow_poison = render_parchment(&mut world, &mut scripts, 200_238);
    assert!(
        crow_poison.contains("+3") && crow_poison.contains("60s") && !crow_poison.contains("Radius"),
        "Crow Poison must show +3 Nature, 60s Duration, and no bogus Radius: {crow_poison}"
    );
    let quiet_death = render_parchment(&mut world, &mut scripts, 200_249);
    assert!(
        quiet_death.contains("Instant kill")
            && quiet_death.contains("20% Health or less")
            && quiet_death.contains("55%")
            && quiet_death.contains("60s"),
        "Quiet Death must show Instant kill (20% Health or less, 55% chance): {quiet_death}"
    );
    // Paralysis Explosion (Glyph of Repulsion 17000 & Glyph of Paralysis 11001): structured 20s Paralyze + 7.5m radius
    for gid in [11_001, 17_000] {
        let g = render_parchment(&mut world, &mut scripts, gid);
        assert!(
            g.contains("Paralysis Explosion")
                && g.contains("Paralyze")
                && g.contains("20s")
                && g.contains("7.5m")
                && g.contains("Duration")
                && !g.contains("Glyph duration")
                && !g.contains("large area"),
            "Glyph {gid} Paralysis Explosion must show structured 20s Paralyze, 7.5m radius, and Duration: {g}"
        );
    }
    // Death Magic (17002), Death Syphon (10500), Aura of Pain (3067), and Mind Blast (12006)
    let dm = render_parchment(&mut world, &mut scripts, 17_002);
    assert!(
        dm.contains("/ 2s") && dm.contains("Ticks every 2s"),
        "Death Magic must show 2s tick interval: {dm}"
    );
    let ds = render_parchment(&mut world, &mut scripts, 10_500);
    assert!(
        ds.contains("/ 2s") && ds.contains("Ticks every 2s"),
        "Death Syphon must show 2s tick interval: {ds}"
    );
    let aop = render_parchment(&mut world, &mut scripts, 3067);
    assert!(
        aop.contains("/ 4.05s") && aop.contains("Spirit damage"),
        "Aura of Pain must show Spirit damage / 4.05s: {aop}"
    );
    let mb = render_parchment(&mut world, &mut scripts, 12_006);
    assert!(
        mb.contains("Cleared") && mb.contains("(Automatic)") && !mb.contains("Reduced"),
        "Mind Blast must show Threat Cleared and Automatic Stun: {mb}"
    );
    let caltrop = render_parchment(&mut world, &mut scripts, 200_213);
    assert!(
        caltrop.contains("8 / 2s") && caltrop.contains("60s"),
        "Small Caltrop Trap must show 8 / 2s Physical damage and 60s duration: {caltrop}"
    );

    // 14. Wave 4: Rogue Deft Hands / Lockpicking (100001..100004), Stealth (100075..100078), and all 8 Skill trees.
    // Give the hero Cunning 22 (mod +12) and Strength 18 (mod +8) at Level 10 so formula numbers are exercised live.
    world.store_property(hero, 5 /* CUNNING */, PropertyValue::Base, 22.0);
    world.store_property(hero, 5 /* CUNNING */, PropertyValue::Modifier, 0.0);
    world.store_property(hero, 1 /* STRENGTH */, PropertyValue::Base, 18.0);
    world.store_property(hero, 1 /* STRENGTH */, PropertyValue::Modifier, 0.0);

    let deft = render_parchment(&mut world, &mut scripts, 100_001);
    assert!(
        deft.contains("Lockpicking / disarm")
            && deft.contains("+10")
            && deft.contains("22") // (22 - 10) + 10
            && deft.contains("Trap detection range")
            && deft.contains("+1m")
            && deft.contains("11m")
            && deft.contains("paragon-formula:"),
        "Deft Hands must show +10 Lockpicking / Disarm, live Cunning score 22, and +1m (11m) trap detection: {deft}"
    );
    let device_mastery = render_parchment(&mut world, &mut scripts, 100_004);
    assert!(
        device_mastery.contains("52") && device_mastery.contains("14m"),
        "Device Mastery must compute (22 - 10) + 40 = 52 and 14m trap detection: {device_mastery}"
    );

    let stealth = render_parchment(&mut world, &mut scripts, 100_075);
    assert!(
        stealth.contains("Stealth rank")
            && stealth.contains("  Evades\t")
            && stealth.contains("    (In combat)")
            && stealth.contains("Normal")
            && stealth.contains("Lieutenant+")
            && stealth.contains("Movement speed")
            && stealth.contains("-40%")
            && stealth.contains("Auto-crit / backstab"),
        "Stealth must show Stealth Rank, Perception evasion/detection, -40% speed, and Auto-crit: {stealth}"
    );
    // Anti-Magic Burst (11003): concise "Dispels magical effects" without bogus "and AoEs"
    let amb = render_parchment(&mut world, &mut scripts, 11_003);
    assert!(
        amb.contains("Dispels magical effects") && !amb.contains("AoEs"),
        "Anti-Magic Burst must say 'Dispels magical effects' without 'AoEs': {amb}"
    );
    // Spider Shape (17008): actual live stat deltas without "(min)" suffix, and Min/Current in formula tooltip
    let spider = render_parchment(&mut world, &mut scripts, 17_008);
    assert!(
        spider.contains("Armor penetration")
            && !spider.contains("(min)")
            && spider.contains("Min:")
            && spider.contains("Current:"),
        "Spider Shape must show live stat gains without '(min)' and put Min/Current in tooltip: {spider}"
    );
    // Animate Dead (10508): integer `9` and decimal `9.5` must share the exact same tabstop so ones digits align
    let anim = render_parchment(&mut world, &mut scripts, 10_508);
    let stop_for = |needle: &str| -> Option<String> {
        let pos = anim.find(needle)?;
        let prefix = &anim[..pos];
        let ts = prefix.rfind("tabstops='")?;
        let rest = &prefix[ts + "tabstops='".len()..];
        Some(rest[..rest.find('\'')?].to_owned())
    };
    let s_armor = stop_for("Armor\t<a href='paragon-formula:5 + Skeleton Level x 0.5'><u>9</u>");
    let s_adv_armor =
        stop_for("Armor\t<a href='paragon-formula:5 + Skeleton Level x 0.5'><u><font color='#1E6B24'>9.5");
    if let (Some(a), Some(b)) = (s_armor, s_adv_armor) {
        assert_eq!(a, b, "9 and 9.5 must share the same tabstop in Animate Dead: {anim}");
    }
    let stealth_item = render_parchment(&mut world, &mut scripts, 100_076);
    assert!(
        stealth_item.contains("Up to Lieutenant") && stealth_item.contains("90%"),
        "Stealthy Item Use must show Lieutenant perception evasion and 90% keep stealth: {stealth_item}"
    );
    let combat_stealth = render_parchment(&mut world, &mut scripts, 100_077);
    assert!(
        combat_stealth.contains("Up to Boss")
            && combat_stealth.contains("Elite Boss")
            && combat_stealth.contains("No Boss+ within 30m")
            && combat_stealth.contains("10%") // Level 10 * 1%
            && combat_stealth.contains("paragon-formula:"),
        "Combat Stealth must show Boss perception evasion, 30m rule, and 10% stay stealthed on hit: {combat_stealth}"
    );
    let master_stealth = render_parchment(&mut world, &mut scripts, 100_078);
    assert!(
        master_stealth.contains("All")
            && !master_stealth.contains("incl. Elite Boss")
            && master_stealth.contains("No Elite Boss within 30m")
            && master_stealth.contains("20%"), // Level 10 * 2%
        "Master Stealth must show All evasion and 20% stay stealthed on hit: {master_stealth}"
    );

    let coercion = render_parchment(&mut world, &mut scripts, 100_011);
    assert!(
        coercion.contains("Persuade / intimidate")
            && coercion.contains("+25")
            && coercion.contains("37") // (22 - 10) + 25
            && coercion.contains("33"), // (18 - 10) + 25
        "Coercion must show +25 and live Persuade (37) / Intimidate (33) scores: {coercion}"
    );
    let master_stealing = render_parchment(&mut world, &mut scripts, 100_024);
    assert!(
        master_stealing.contains("Stealing bonus")
            && master_stealing.contains("32") // (22 - 10) + 20
            && master_stealing.contains("Combat stealing")
            && master_stealing.contains("+10"),
        "Master Stealing must show score 32 and Combat Stealing (+10 difficulty): {master_stealing}"
    );
    let survival1 = render_parchment(&mut world, &mut scripts, 100_051);
    assert!(
        survival1.contains("Nature resistance")
            && survival1.contains("+5%")
            && survival1.contains("42.6m")
            && survival1.contains("Tracking range"),
        "Survival 1 must show +5% Nature resistance and 42.6m Tracking Range from survival.gda: {survival1}"
    );
    let survival4 = render_parchment(&mut world, &mut scripts, 100_054);
    assert!(
        survival4.contains("+10%")
            && survival4.contains("71m")
            && survival4.contains("Any")
            && survival4.contains("Detects stealthed"),
        "Master Survival must show +10% Nature resistance, 71m range, Any level, and Detects Stealthed: {survival4}"
    );
    let herbalism = render_parchment(&mut world, &mut scripts, 100_061);
    assert!(
        herbalism.contains("Herbalism tier\t1") && !herbalism.contains("Recipes unlocked"),
        "Herbalism 1 must show plain Herbalism tier without Recipes unlocked: {herbalism}"
    );
    let combat_training2 = render_parchment(&mut world, &mut scripts, 100_101);
    assert!(
        combat_training2.contains("+0.5")
            && combat_training2.contains("Tier 2")
            && combat_training2.contains("Spell interrupt threshold")
            && combat_training2.contains("30"), // 5 + floor(10/2) + 20 = 30
        "Improved Combat Training must show +0.5 regen, Tier 2, and Spell Interrupt Threshold 30: {combat_training2}"
    );
    let combat_tactics4 = render_parchment(&mut world, &mut scripts, 100_113);
    assert!(
        combat_tactics4.contains("Effects (Self)")
            && combat_tactics4.contains("Tactics slots")
            && combat_tactics4.contains("+2"),
        "Master Combat Tactics must show Effects (Self) and +2 Tactics Slots: {combat_tactics4}"
    );
    let evasion = render_parchment(&mut world, &mut scripts, 3069);
    assert!(
        evasion.contains("Effects (Self)") && evasion.contains("20%"),
        "Evasion passive must show Effects (Self): {evasion}"
    );
    let captivating = render_parchment(&mut world, &mut scripts, 1000);
    let cap_self = captivating.find("Effects (Self)");
    let cap_enemies = captivating.find("Effects (Enemies)");
    assert!(
        cap_self.is_some() && cap_enemies.is_some() && cap_self < cap_enemies,
        "Captivating Song must order Effects (Self) before Effects (Enemies): {captivating}"
    );

    // 10. Wave 5 Warden's Keep + Wave 6 Shale + Wave 7 base specials, consumables & traps in Single Player.
    let dwarven = render_parchment(&mut world, &mut scripts, 3080);
    assert!(
        dwarven.contains("Effects (Self)") && dwarven.contains("+10%"),
        "Dwarven Resistance must show +10% Spell Resistance: {dwarven}"
    );
    let blood_thirst = render_parchment(&mut world, &mut scripts, 310_020);
    assert!(
        blood_thirst.contains("Effects (Self)") && blood_thirst.contains("+17.6%") && blood_thirst.contains("+20%"),
        "Blood Thirst (Warden's Keep) must show combat speed/damage effects: {blood_thirst}"
    );
    // Polish checks: Cone Angle on Flame Blast (10001), Storm of the Century on Tempest (14002),
    // Nightmare combo block on Horror (11108), Entropic Death block on Death Cloud (15003),
    // Curse of Mortality (11101) out-of-combat regen note, Virulent Walking Bomb (12011) explosion,
    // and Animate Dead (10508) live Skeleton Level + Spell Might upgrade.
    let flame_blast = render_parchment(&mut world, &mut scripts, 10_001);
    assert!(
        flame_blast.contains("Cone length")
            && flame_blast.contains("10m")
            && flame_blast.contains("Cone angle")
            && flame_blast.contains("35°"),
        "Flame Blast must show Cone Length 10m and Cone Angle 35°: {flame_blast}"
    );
    let tempest = render_parchment(&mut world, &mut scripts, 14_002);
    assert!(
        tempest.contains("Storm of the Century"),
        "Tempest must name the Storm of the Century combo: {tempest}"
    );
    let horror = render_parchment(&mut world, &mut scripts, 11_108);
    assert!(
        horror.contains("Nightmare (vs. Sleeping)") && horror.contains("  Spirit damage"),
        "Horror must group Nightmare combo consistently: {horror}"
    );
    let death_cloud = render_parchment(&mut world, &mut scripts, 15_003);
    assert!(
        death_cloud.contains("Entropic Death (vs. Death Hex)") && death_cloud.contains("  Spirit damage"),
        "Death Cloud must group Entropic Death combo consistently: {death_cloud}"
    );
    let curse = render_parchment(&mut world, &mut scripts, 11_101);
    assert!(
        curse.contains("Healing received") && curse.contains("Health regen\t") && curse.contains("  (Out of combat)"),
        "Curse of Mortality must clarify Healing Received vs out-of-combat Health Regen: {curse}"
    );
    let vwb = render_parchment(&mut world, &mut scripts, 12_011);
    assert!(
        vwb.contains("Explodes on death")
            && vwb.contains("  Physical damage")
            && vwb.contains("  Infects nearby enemies\t50%")
            && vwb.contains("  Infection radius\t3m")
            && vwb.contains("  Max targets\t3"),
        "Virulent Walking Bomb must show structured Explodes on death block: {vwb}"
    );
    let anim_dead = render_parchment(&mut world, &mut scripts, 10_508);
    assert!(
        anim_dead.contains("Skeleton level")
            && anim_dead.contains("Armor")
            && anim_dead.contains("Advanced Reanimation (w/ Spell Might)")
            && !anim_dead.contains("+2.5")
            && anim_dead.contains("Extra talent & upgraded weapon tier")
            && !anim_dead.contains("&amp;"),
        "Animate Dead must show Advanced Reanimation stats without bogus +2.5 regen or double-escaped &amp;: {anim_dead}"
    );
    let drain_life = render_parchment(&mut world, &mut scripts, 15_002);
    assert!(
        drain_life.contains("Improved Drain (vs. Vulnerability Hex)"),
        "Drain Life must name Improved Drain (vs. Vulnerability Hex) combo: {drain_life}"
    );
    let blizzard = render_parchment(&mut world, &mut scripts, 13_000);
    assert!(
        blizzard.contains("Storm of the Century (w/ Tempest + Spell Might)")
            && blizzard.contains("Flame-Quencher (vs. Grease Fire)"),
        "Blizzard must name Storm of the Century and Flame-Quencher combos: {blizzard}"
    );
    let mass_para = render_parchment(&mut world, &mut scripts, 11_110);
    assert!(
        mass_para.contains("Paralyze\t")
            && mass_para.contains("  (Automatic vs. normal)")
            && mass_para.contains("  (Physical resistance check vs. lieutenant+)")
            && mass_para.contains("Movement speed\t")
            && mass_para.contains("  (If resisted)")
            && !mass_para.contains("  Movement speed\t"),
        "Mass Paralysis must fold resistance check under Paralyze and keep Movement Speed flush: {mass_para}"
    );
    let miasma = render_parchment(&mut world, &mut scripts, 11_122);
    assert!(
        miasma.contains("Movement speed\t")
            && miasma.contains("  (Physical resistance check)")
            && !miasma.contains("..."),
        "Miasma must put (Physical resistance check) on indented sub-line with no ellipsis: {miasma}"
    );
    let waking = render_parchment(&mut world, &mut scripts, 11_109);
    assert!(
        waking.contains("Confusion\t")
            && waking.contains("  (Mental resistance check)")
            && waking.contains("  (Automatic vs. Sleeping)"),
        "Waking Nightmare must show parenthesized indented conditions under Confusion: {waking}"
    );
    let vuln = render_parchment(&mut world, &mut scripts, 11_112);
    let vuln_self = vuln.find("Effects (Self)");
    let vuln_target = vuln.find("Effects (Target)");
    assert!(
        vuln_self.is_some()
            && vuln_target.is_some()
            && vuln_self < vuln_target
            && vuln.contains("Threat")
            && vuln.contains("+10")
            && vuln.contains("Mental resistance\t")
            && !vuln.contains("Mental resistance check\t"),
        "Vulnerability Hex must place Threat +10 under Effects (Self) and name prop 32 Mental resistance: {vuln}"
    );
    let inferno = render_parchment(&mut world, &mut scripts, 10_002);
    assert!(
        inferno.contains("Fire damage\t")
            && inferno.contains(" / 4.05s")
            && inferno.contains("%0A%0A4s burn, refreshes every 4.05s")
            && !inferno.contains("Fire Damage/s"),
        "Inferno must show damage / 4.05s with blank-line separated 4s burn formula note: {inferno}"
    );
    let tempest_p = render_parchment(&mut world, &mut scripts, 14_002);
    assert!(
        tempest_p.contains("Electricity damage\t")
            && tempest_p.matches(" / 2s").count() == 2
            && tempest_p.contains("%0A%0ATicks every 2s")
            && tempest_p.contains("  Electricity damage\t")
            && tempest_p.contains("%0A%0ATicks every 2.05s")
            && tempest_p.contains("<br><br>Storm of the Century"),
        "Tempest must show / 2s base tick, / 2s (2.05s) Storm of the Century tick, formula tick notes, and blank line before combo: {tempest_p}"
    );
    let ma_p = render_parchment(&mut world, &mut scripts, 35);
    assert!(
        ma_p.contains("Heavy armor aim time\t") && ma_p.contains("-1.2s"),
        "Master Archer must show Heavy armor aim time -1.2s: {ma_p}"
    );
    // Master Archer affected talents must be listed in alphabetical order.
    let ma_order = [
        "Aim",
        "Arrow of Slaying",
        "Crippling Shot",
        "Critical Shot",
        "Defensive Fire",
        "Rapid Shot",
        "Shattering Shot",
    ];
    let ma_body = &ma_p[ma_p.find("Effects (Self)").expect("Master Archer Effects (Self)")..];
    let ma_positions: Vec<usize> = ma_order
        .iter()
        .map(|name| {
            ma_body
                .find(name)
                .unwrap_or_else(|| panic!("missing {name}: {ma_body}"))
        })
        .collect();
    assert!(
        ma_positions.windows(2).all(|w| w[0] < w[1]),
        "Master Archer skill groups must be alphabetical: {ma_positions:?}\n{ma_body}"
    );
    let regen = render_parchment(&mut world, &mut scripts, 10_210);
    assert!(
        regen.contains("Health regen\t") && regen.contains("/s") && !regen.contains("Total heal"),
        "Regeneration must show Health regen /s and Duration without redundant Total heal: {regen}"
    );
    let haste = render_parchment(&mut world, &mut scripts, 10_208);
    assert!(
        haste.contains("+0.8s"),
        "Haste must format Ranged Aim Speed in seconds (+0.8s): {haste}"
    );
    let bear = render_parchment(&mut world, &mut scripts, 17_010);
    assert!(
        bear.contains("Armor")
            && bear.contains("+10")
            && !bear.contains("+50%")
            && bear.contains("Strength")
            && bear.contains("+1") // Min 19 - Base 18 = +1
            && bear.contains("Constitution")
            && bear.contains("Dexterity")
            && !bear.contains("(min)")
            && bear.contains("Min: 19")
            && !bear.contains("Stats scale with Spellpower"),
        "Bear Shape must compute live Spellpower-scaled deltas from shapechange.gda without (min) or skipped Prop3: {bear}"
    );
    let swarm = render_parchment(&mut world, &mut scripts, 17_007);
    assert!(
        swarm.contains("Effects (Self)")
            && swarm.contains("Effects (Enemies)")
            && swarm.contains("+40%")
            && swarm.contains("+100%") // Movement speed +100%
            && swarm.contains("+100")
            && swarm.contains("-75%")
            && swarm.contains("-16.5") // Mana Regen -16.5
            && swarm.contains("Nature damage\t")
            && swarm.contains("10 / 1.5s"), // 5 + 30 / 6 = 10, ticks every 1.5s
        "Flying Swarm must show Swarm Properties and live Nature Damage aura (1.5s tick): {swarm}"
    );
    let master_shape = render_parchment(&mut world, &mut scripts, 17_009);
    let ms_body = &master_shape[master_shape
        .find("Effects (Self)")
        .expect("Master Shapeshifter Effects (Self)")..];
    let ms_bear = ms_body.find("Bear Shape");
    let ms_swarm = ms_body.find("Flying Swarm");
    let ms_spider = ms_body.find("Spider Shape");
    assert!(
        ms_bear.is_some()
            && ms_swarm.is_some()
            && ms_spider.is_some()
            && ms_bear < ms_swarm
            && ms_swarm < ms_spider
            && ms_body.contains("25% of aura damage"),
        "Master Shapeshifter must list forms alphabetically and show 25% of aura damage heal: {master_shape}"
    );
    let misdir = render_parchment(&mut world, &mut scripts, 11_114);
    assert!(
        misdir.contains("Normal attacks miss")
            && misdir.contains("Critical hits become normal hits")
            && misdir.contains("Threat")
            && misdir.contains("+60"),
        "Misdirection Hex must show exact hit/crit rule and dynamic +60 Threat from abi_base threat_impact: {misdir}"
    );
    let crush = render_parchment(&mut world, &mut scripts, 11_123);
    assert!(
        crush.contains("Effects (Area)")
            && crush.contains("Shockwave (vs. Force Field)")
            && crush.contains("  Physical damage")
            && crush.contains("  Knockdown<br>    (Automatic)")
            && !crush.contains("Knockdown (Physical resistance check)")
            && crush.contains("  Radius")
            && crush.contains("5m")
            && crush.contains("Shattering (vs. Frozen / Petrified)")
            && crush.contains("  Instant kill (normal)\t")
            && crush.contains("100%")
            && crush.contains("  Instant kill (lieutenant)\t")
            && crush.contains("20%"),
        "Crushing Prison must place Shockwave in Effects (Area) and show Shattering instant kill chances: {crush}"
    );
    // Stonefist (12004): difficulty-scaled Shattering chance updates live when difficulty changes.
    world.interface_mut().game_difficulty = 3; // Nightmare -> 5% on lieutenants
    let stonefist = render_parchment(&mut world, &mut scripts, 12_004);
    assert!(
        stonefist.contains("Shattering (vs. Frozen / Petrified)")
            && stonefist.contains("  Instant kill (normal)\t")
            && stonefist.contains("100%")
            && stonefist.contains("  Instant kill (lieutenant)\t")
            && stonefist.contains("5%"),
        "Stonefist must show live difficulty-scaled Shattering instant kill chances: {stonefist}"
    );
    world.interface_mut().game_difficulty = 1;
    // Range StrRefs -> exact meters (keeping "Allies" symbolic), plus Cast Time injected into ability header
    // templates immediately before Cooldown.
    let render_raw_tlk =
        |world: &mut World, scripts: &mut dyn paragon_core::scripting::events::Scripts, strref: u32| -> String {
            let base = talks.string(strref).unwrap_or_default();
            annotate_tlk_string_themed(
                world,
                &data,
                Some(scripts),
                Some(hero),
                strref,
                base,
                TooltipTheme::Parchment,
            )
        };
    assert_eq!(
        render_raw_tlk(&mut world, &mut scripts, 380_382),
        "0m",
        "Personal -> 0m"
    );
    assert_eq!(
        render_raw_tlk(&mut world, &mut scripts, 380_383),
        "2.25m",
        "Touch -> 2.25m"
    );
    assert_eq!(render_raw_tlk(&mut world, &mut scripts, 380_384), "8m", "Short -> 8m");
    assert_eq!(
        render_raw_tlk(&mut world, &mut scripts, 380_385),
        "25m",
        "Medium -> 25m"
    );
    assert_eq!(render_raw_tlk(&mut world, &mut scripts, 380_386), "35m", "Long -> 35m");
    assert_eq!(
        render_raw_tlk(&mut world, &mut scripts, 380_387),
        "60m",
        "Very long -> 60m"
    );
    assert_eq!(
        render_raw_tlk(&mut world, &mut scripts, 380_404),
        "Allies",
        "Allies stays symbolic"
    );

    let _ = render_parchment(&mut world, &mut scripts, 12_011); // Virulent Walking Bomb (0.9s cast)
    let vwb_hdr = render_raw_tlk(&mut world, &mut scripts, 367_458);
    let act_pos = vwb_hdr.find("Activation: <cost/>");
    let ct_pos = vwb_hdr.find("Cast Time: 0.9s");
    let cd_pos = vwb_hdr.find("Cooldown: <cooldown/>s");
    assert!(
        act_pos.is_some() && ct_pos.is_some() && cd_pos.is_some() && act_pos < ct_pos && ct_pos < cd_pos,
        "Virulent Walking Bomb header must place Cast Time: 0.9s between Activation and Cooldown: {vwb_hdr:?}"
    );
    let _ = render_parchment(&mut world, &mut scripts, 14_002); // Tempest (conjure + cast = 3.9s)
    let tempest_hdr = render_raw_tlk(&mut world, &mut scripts, 367_458);
    assert!(
        tempest_hdr.contains("Cast Time: 3.9s"),
        "Tempest header must show Cast Time: 3.9s: {tempest_hdr:?}"
    );
    let _ = render_parchment(&mut world, &mut scripts, 704); // Shield Defense (sustained, instant)
    let sd_hdr = render_raw_tlk(&mut world, &mut scripts, 398_957);
    assert!(
        sd_hdr.contains("Cast Time: Instant"),
        "Shield Defense header must show Cast Time: Instant: {sd_hdr:?}"
    );
    world.note_inspected_ability(1); // Shield Pummel (melee weapon talent via WS tree)
    let sp_hdr = render_raw_tlk(&mut world, &mut scripts, 367_458);
    assert!(
        sp_hdr.contains("Cast Time: ") && !sp_hdr.contains("Cast Time: Instant"),
        "Shield Pummel must resolve non-zero melee cast time from WS weapon tree: {sp_hdr:?}"
    );
    world.note_inspected_ability(802); // Arrow of Slaying (archery conjure + cast via bow.anb)
    let aos_hdr = render_raw_tlk(&mut world, &mut scripts, 367_458);
    assert!(
        aos_hdr.contains("Cast Time: 3s") || aos_hdr.contains("Cast Time: 3."),
        "Arrow of Slaying must resolve ~3s bow conjure + release cast time: {aos_hdr:?}"
    );
    world.note_inspected_ability(803); // Pinning Shot (archery conjure + cast via bow.anb)
    let ps_hdr = render_raw_tlk(&mut world, &mut scripts, 367_458);
    assert!(
        ps_hdr.contains("Cast Time: ") && !ps_hdr.contains("Cast Time: Instant"),
        "Pinning Shot must resolve non-zero bow conjure + release cast time: {ps_hdr:?}"
    );
    {
        let mut g = paragon_core::game::Game::bare(&mut world);
        g.tables = &data;
        for abi in [300_101, 300_102] {
            paragon_core::game::abilities::giving::add_ability(
                &mut g,
                hero,
                abi,
                None,
                paragon_core::game::abilities::giving::Acquisition::FromSave,
            );
        }
    }
    let pulv = render_parchment(&mut world, &mut scripts, 300_100);
    assert!(
        pulv.contains("Effects (Self)") && pulv.contains("+8") && pulv.contains("+3") && pulv.contains("-10"),
        "Pulverizing Blows must reflect Slam (+3 dmg) and Quake (+3 armor pen) synergies: {pulv}"
    );
    // Also verify Stone Aura with Inner Reserves (300401) + Renewed Assault (300402):
    // Self gets -50 Defense / -10 Combat Stamina Regen, Party gets +10 Defense / +4 Combat Stamina Regen (never -50/-10!),
    // and Enemies get +5 Attack / +5 Defense (green) and -25% Movement speed (red).
    {
        let mut g = paragon_core::game::Game::bare(&mut world);
        g.tables = &data;
        for abi in [300_401, 300_402] {
            paragon_core::game::abilities::giving::add_ability(
                &mut g,
                hero,
                abi,
                None,
                paragon_core::game::abilities::giving::Acquisition::FromSave,
            );
        }
    }
    let stone_aura = render_parchment(&mut world, &mut scripts, 300_400);
    let sa_self_pos = stone_aura.find("Effects (Self)");
    let sa_party_pos = stone_aura.find("Effects (Party)");
    let sa_enemies_pos = stone_aura.find("Effects (Enemies)");
    assert!(
        sa_self_pos.is_some()
            && sa_party_pos.is_some()
            && sa_enemies_pos.is_some()
            && sa_self_pos < sa_party_pos
            && sa_party_pos < sa_enemies_pos,
        "Stone Aura must order Self -> Party -> Enemies: {stone_aura}"
    );
    let sa_party_slice = &stone_aura[sa_party_pos.unwrap()..sa_enemies_pos.unwrap()];
    assert!(
        sa_party_slice.contains("Defense\t<font color='#1E6B24'>+10</font>")
            && sa_party_slice.contains("Combat stamina regen\t<font color='#1E6B24'>+4</font>")
            && !sa_party_slice.contains("-50")
            && !sa_party_slice.contains("-10"),
        "Stone Aura Effects (Party) must show positive +10 Defense and +4 Combat stamina regen, never Shale's -50/-10 penalties: {sa_party_slice}"
    );
    let sa_enemies_slice = &stone_aura[sa_enemies_pos.unwrap()..];
    assert!(
        sa_enemies_slice.contains("Attack\t<font color='#1E6B24'>+5</font>")
            && sa_enemies_slice.contains("Defense\t<font color='#1E6B24'>+5</font>")
            && sa_enemies_slice.contains("Movement speed\t<font color='#990000'>-25%</font>"),
        "Stone Aura Effects (Enemies) must show +5 Attack/Defense (green) and -25% Movement speed (red): {sa_enemies_slice}"
    );
    let renewed = render_parchment(&mut world, &mut scripts, 300_402);
    let (_, ra_enemies) = renewed
        .split_once("Effects (Enemies)")
        .expect("Renewed Assault must include Effects (Enemies)");
    assert!(
        ra_enemies.contains("Attack\t<font color='#1E6B24'>+5</font>")
            && ra_enemies.contains("Defense\t<font color='#1E6B24'>+5</font>")
            && ra_enemies.contains("Movement speed\t<font color='#990000'>-25%</font>"),
        "Renewed Assault must probe enemy +5 Attack/Defense (green) and -25% Movement speed (red): {ra_enemies}"
    );
    let fire_bomb = render_parchment(&mut world, &mut scripts, 200_121);
    assert!(
        fire_bomb.contains("Effects (Area)") && fire_bomb.contains("Fire damage") && fire_bomb.contains("80"),
        "Fire Bomb must show 80 Fire Damage: {fire_bomb}"
    );
    // Vessel of the Spirit (10510): base tier vs live Aneirin's Token (`gen_im_acc_amu_am11`) upgrade
    world.store_property(hero, 7 /* HEALTH */, PropertyValue::Base, 200.0);
    world.store_property(hero, 8 /* MANA_STAMINA */, PropertyValue::Base, 300.0);
    let wynne_base = render_parchment(&mut world, &mut scripts, 10_510);
    assert!(
        wynne_base.contains("Effects (Self)")
            && wynne_base.contains("Effects (Area)")
            && wynne_base.contains("+100") // 50% of 200 Max Health
            && wynne_base.contains("+150") // 50% of 300 Max Mana
            && wynne_base.contains("+20") // 10 + Level 10 Spellpower
            && !wynne_base.contains("Aneirin's Token"),
        "Vessel of the Spirit (base) must show 50% restore and 10+Level Spellpower: {wynne_base}"
    );
    let amulet = world.add(ObjectType::Item, "gen_im_acc_amu_am11", "", area, Vec3::ZERO);
    world.holdings_mut(hero).unwrap().inventory.push(amulet);
    let wynne_upg = render_parchment(&mut world, &mut scripts, 10_510);
    assert!(
        wynne_upg.contains("Aneirin's Token")
            && wynne_upg.contains("+200") // 100% of 200 Max Health
            && wynne_upg.contains("+300") // 100% of 300 Max Mana
            && wynne_upg.contains("+40") // 20 + Level 10 * 2 Spellpower
            && wynne_upg.contains("5m"),
        "Vessel of the Spirit must dynamically upgrade when Aneirin's Token is possessed: {wynne_upg}"
    );
}

#[test]
fn real_install_covers_awakening_golems_and_darkspawn_dlc_specs() {
    let Some(game) = common::open::<std::path::PathBuf>() else {
        return;
    };

    // Awakening (`DAO_PRC_EP_1`)
    let ep1_index = Arc::new(Index::build_for_campaign(&game, None, None, "DAO_PRC_EP_1").expect("EP1 index"));
    let (ep1_talks, _) = Talks::new(Arc::clone(&ep1_index));
    let ep1_data = InstallData::new(&ep1_index, Some(&ep1_talks));
    let mut ep1_scripts = DiskScripts {
        install: &ep1_index,
        cache: HashMap::new(),
    };
    let mut world = World::default();
    paragon_core::world::properties::read_property_tables(&mut world, &ep1_data);
    world.set_detailed_stats(true);
    let area = world.add(ObjectType::Area, "ep1_area", "", OBJECT_INVALID, Vec3::ZERO);
    let hero = world.add(ObjectType::Creature, "ep1_hero", "", area, Vec3::ZERO);
    // Level 25, Magic 77 (Spellpower 67), Dexterity 30
    world.store_property(hero, 15, PropertyValue::Base, 25.0);
    world.store_property(hero, 4, PropertyValue::Base, 77.0);
    world.store_property(hero, 2, PropertyValue::Base, 30.0);

    let render_ep1 = |world: &mut World, scripts: &mut DiskScripts<'_>, abi: i32| {
        let sref = paragon_core::tables::abi_base::desc_str_ref(&ep1_data, abi) as u32;
        annotate_tlk_string_themed(
            world,
            &ep1_data,
            Some(scripts),
            Some(hero),
            sref,
            ep1_talks.string(sref).unwrap_or_default(),
            TooltipTheme::Parchment,
        )
    };

    // Elemental Mastery (400101): Min(5 + 67 * 0.1, 15) = +11.7% across all 5 elements + formula tooltip
    let elem = render_ep1(&mut world, &mut ep1_scripts, 400_101);
    assert!(
        elem.contains("Effects (Self)")
            && elem.contains("+11.7%")
            && elem.contains("paragon-formula:")
            && elem.contains("Spellpower"),
        "Elemental Mastery must show +11.7% and Spellpower formula: {elem}"
    );

    // Time Spiral (400103)
    let ts = render_ep1(&mut world, &mut ep1_scripts, 400_103);
    assert!(
        ts.contains("Effects (Self)") && ts.contains("Ability cooldowns") && ts.contains("Reset all"),
        "Time Spiral must show cooldown reset effect: {ts}"
    );

    // Repulsion Field (400110): Self mana cost before Enemies Knockback (Physical resistance check) every 4s
    let rep = render_ep1(&mut world, &mut ep1_scripts, 400_110);
    let rep_self = rep.find("Effects (Self)");
    let rep_en = rep.find("Effects (Enemies)");
    assert!(
        rep_self.is_some()
            && rep_en.is_some()
            && rep_self < rep_en
            && rep.contains("-20")
            && rep.contains("Physical resistance check")
            && rep.contains("4s")
            && rep.contains("5m"),
        "Repulsion Field must split Self mana cost and Enemies Knockback (Physical resistance check): {rep}"
    );

    // Invigorate (400111): Self regen drain before Party -20% Fatigue
    let inv = render_ep1(&mut world, &mut ep1_scripts, 400_111);
    let inv_self = inv.find("Effects (Self)");
    let inv_party = inv.find("Effects (Party)");
    assert!(
        inv_self.is_some()
            && inv_party.is_some()
            && inv_self < inv_party
            && inv.contains("-10")
            && inv.contains("-20%"),
        "Invigorate must put regen drain under Effects (Self) and -20% Fatigue under Effects (Party): {inv}"
    );

    // Arcane Field (400112): Self -15 Mana per bolt before Enemies Spirit Damage every 4s
    let af = render_ep1(&mut world, &mut ep1_scripts, 400_112);
    let af_self = af.find("Effects (Self)");
    let af_en = af.find("Effects (Enemies)");
    assert!(
        af_self.is_some()
            && af_en.is_some()
            && af_self < af_en
            && af.contains("-15")
            && af.contains("Spirit damage")
            && af.contains("4s")
            && af.contains("5m"),
        "Arcane Field must split Self mana cost and Enemies Spirit Damage every 4s: {af}"
    );

    // Mystical Negation (400113): Self -30 Mana before Area dispel every 4s in 7.5m
    let mn = render_ep1(&mut world, &mut ep1_scripts, 400_113);
    let mn_self = mn.find("Effects (Self)");
    let mn_area = mn.find("Effects (Area)");
    assert!(
        mn_self.is_some()
            && mn_area.is_some()
            && mn_self < mn_area
            && mn.contains("-30")
            && mn.contains("4s")
            && mn.contains("7.5m"),
        "Mystical Negation must split Self mana cost and Area dispel every 4s: {mn}"
    );

    // Fade Shield (400100) + Arcane Shield (200255) synergy
    {
        let mut g = paragon_core::game::Game::bare(&mut world);
        g.tables = &ep1_data;
        paragon_core::game::abilities::giving::add_ability(
            &mut g,
            hero,
            400_100,
            None,
            paragon_core::game::abilities::giving::Acquisition::FromSave,
        );
    }
    let arc_shield = render_ep1(&mut world, &mut ep1_scripts, 200_255);
    assert!(
        arc_shield.contains("+15%") && arc_shield.contains("Displacement"),
        "Arcane Shield must show +15% Displacement & Spell Resistance when Fade Shield is learned: {arc_shield}"
    );

    // Accuracy (402000): Dexterity 30 -> dex_mod = 20 -> +20 Attack/Damage/Crit Dmg, +10% Ranged Crit Chance
    let acc = render_ep1(&mut world, &mut ep1_scripts, 402_000);
    assert!(
        acc.contains("+20") && acc.contains("+10%") && acc.contains("Dexterity"),
        "Accuracy must scale dynamically with Dexterity: {acc}"
    );

    // Awakening Elemental Trap (430061): 40 across all 5 elements, 5m (hostile enemies)
    let etrap = render_ep1(&mut world, &mut ep1_scripts, 430_061);
    assert!(
        etrap.contains("Effects (Enemies)")
            && etrap.contains("Fire damage")
            && etrap.contains("Spirit damage")
            && etrap.contains("40"),
        "Awakening Elemental Trap must show 40 damage across all 5 elements: {etrap}"
    );
    // Weak Points (400202) & Elemental Coating (430051)
    let wp = render_ep1(&mut world, &mut ep1_scripts, 400_202);
    assert!(
        wp.contains("+5%") && wp.contains("9s"),
        "Weak Points must show +5% Damage taken for 9s: {wp}"
    );
    let ecoat = render_ep1(&mut world, &mut ep1_scripts, 430_051);
    assert!(
        ecoat.contains("Dispels magical effects") && ecoat.contains("  (On hit)") && ecoat.contains("60s"),
        "Elemental Coating must reflect vanilla rules_core dispel bug + 60s duration: {ecoat}"
    );

    // Golems of Amgarrak (`DAO_PRC_GIB`)
    let gib_index = Arc::new(Index::build_for_campaign(&game, None, None, "DAO_PRC_GIB").expect("GIB index"));
    let (gib_talks, _) = Talks::new(Arc::clone(&gib_index));
    let gib_data = InstallData::new(&gib_index, Some(&gib_talks));
    let mut gib_scripts = DiskScripts {
        install: &gib_index,
        cache: HashMap::new(),
    };
    let sref_gh = paragon_core::tables::abi_base::desc_str_ref(&gib_data, 480_014) as u32;
    let gh = annotate_tlk_string_themed(
        &mut world,
        &gib_data,
        Some(&mut gib_scripts),
        Some(hero),
        sref_gh,
        gib_talks.string(sref_gh).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        gh.contains("Effects (Party)") && gh.contains("Health") && gh.contains("+83.5"),
        "Runic Golem Group Heal must show Effects (Party) Heal +83.5: {gh}"
    );

    // Darkspawn Chronicles (`DAO_PRC_DRK`)
    world.clear_detailed_stats_cache();
    let drk_index = Arc::new(Index::build_for_campaign(&game, None, None, "DAO_PRC_DRK").expect("DRK index"));
    let (drk_talks, _) = Talks::new(Arc::clone(&drk_index));
    let drk_data = InstallData::new(&drk_index, Some(&drk_talks));
    let mut drk_scripts = DiskScripts {
        install: &drk_index,
        cache: HashMap::new(),
    };
    let sref_ent = paragon_core::tables::abi_base::desc_str_ref(&drk_data, 460_000) as u32;
    let ent = annotate_tlk_string_themed(
        &mut world,
        &drk_data,
        Some(&mut drk_scripts),
        Some(hero),
        sref_ent,
        drk_talks.string(sref_ent).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        ent.contains("Effects (Target)") && ent.contains("max 3"),
        "Darkspawn Chronicles Enthrall must show max 3 thralls: {ent}"
    );
    let sref_ter = paragon_core::tables::abi_base::desc_str_ref(&drk_data, 460_012) as u32;
    let ter = annotate_tlk_string_themed(
        &mut world,
        &drk_data,
        Some(&mut drk_scripts),
        Some(hero),
        sref_ter,
        drk_talks.string(sref_ter).unwrap_or_default(),
        TooltipTheme::Parchment,
    );
    assert!(
        ter.contains("Effects (Enemies)") && ter.contains("Spirit damage") && ter.contains("50") && ter.contains("8m"),
        "Shriek Terrorize must show Level x 2 (50) Spirit Damage and 8m radius: {ter}"
    );
}

#[test]
fn real_install_with_dains_fixes_reflects_modded_scripts_and_gdas() {
    let Some(game) = common::open::<std::path::PathBuf>() else {
        return;
    };
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else {
        return;
    };
    let dains_dir = home.join("Downloads/Dain's Fixes");
    if !dains_dir.is_dir() {
        return;
    }

    // Load Awakening (`DAO_PRC_EP_1`) so both base DAO and Awakening abilities/coatings (Find Vitals, Beyond the Veil,
    // Shadow Form, Dispel/Elemental Coating) are present, then overlay Dain's Fixes Core + Fixes + Tweaks + QoL.
    let index = Arc::new(Index::build_for_campaign(&game, None, None, "DAO_PRC_EP_1").expect("EP1 index"));
    for sub in ["0. Core", "1. Fixes", "2. Tweaks", "3. Quality of Life"] {
        let p = dains_dir.join(sub);
        if p.is_dir() {
            index.add_override_folder(&format!("dains_{sub}"), &p);
        }
    }
    let (talks, _) = Talks::new(Arc::clone(&index));
    let data = InstallData::new(&index, Some(&talks));

    let mut world = World::default();
    paragon_core::world::properties::read_property_tables(&mut world, &data);
    world.set_detailed_stats(true);
    let area = world.add(ObjectType::Area, "area", "", OBJECT_INVALID, Vec3::ZERO);
    let hero = world.add(ObjectType::Creature, "hero", "", area, Vec3::ZERO);
    world.store_property(hero, 15, PropertyValue::Base, 20.0); // Level 20
    world.store_property(hero, 4, PropertyValue::Base, 40.0); // Magic 40 (SP 30)
    world.store_property(hero, 1, PropertyValue::Base, 30.0); // Strength 30
    world.store_property(hero, 2, PropertyValue::Base, 26.0); // Dexterity 26
    world.store_property(hero, 27, PropertyValue::Base, 2.0); // Wizard

    // Equip a Staff on the Wizard hero (matching Morrigan / Wynne inspecting coatings in inventory!) so we verify
    // weapon-coating probing still works when the inspected character is holding a Staff rather than a melee weapon.
    let staff = world.add(ObjectType::Item, "hero_staff", "", area, Vec3::ZERO);
    world.insert_part(
        staff,
        paragon_core::game::items::ItemData::of(&paragon_core::game::items::ItemTemplate {
            base_item: 26, // Staff (`bitm_base` Type 5)
            material: 1,
            ..paragon_core::game::items::ItemTemplate::default()
        }),
    );
    world
        .holdings_mut(hero)
        .unwrap()
        .equipped
        .insert(paragon_core::game::items::SLOT_MAIN, staff);

    let mut scripts = DiskScripts {
        install: &index,
        cache: HashMap::new(),
    };

    let render = |world: &mut World, scripts: &mut DiskScripts<'_>, ab: i32| -> String {
        let sref = paragon_core::tables::abi_base::desc_str_ref(&data, ab) as u32;
        annotate_tlk_string_themed(
            world,
            &data,
            Some(scripts),
            Some(hero),
            sref,
            talks.string(sref).unwrap_or_default(),
            TooltipTheme::Parchment,
        )
    };

    // 1. Automatic probe-driven script & GDA discovery (zero mod-specific hardcoding):
    // Haste (10208) & Swift Salve (200042): Dain's Fixes changes Ranged Aim Speed from a penalty (+0.8s / +0.9s)
    // into a speed bonus (-0.2s / -0.1s).
    let haste = render(&mut world, &mut scripts, 10_208);
    assert!(
        haste.contains("Ranged Aim Speed") && haste.contains("-0.2s") && !haste.contains("+0.8s"),
        "Dain's Fixes Haste must reflect -0.2s Ranged Aim Speed: {haste}"
    );
    let salve = render(&mut world, &mut scripts, 200_042);
    assert!(
        salve.contains("Ranged Aim Speed") && salve.contains("-0.1s") && !salve.contains("+0.9s"),
        "Dain's Fixes Swift Salve must reflect -0.1s Ranged Aim Speed: {salve}"
    );

    // Curse of Mortality (11101): Dain's `spell_curse_of_mortality.ncs` also blocks combat health regen.
    let com = render(&mut world, &mut scripts, 11_101);
    assert!(
        com.contains("Combat health regen") && com.contains("Blocked"),
        "Dain's Fixes Curse of Mortality must show Combat health regen Blocked: {com}"
    );

    // Shield Wall (12): Dain's `talent_shield_wall.ncs` applies its damage penalty (`Damage bonus`), surfaced
    // automatically via `emit_extra_probed_mods`.
    let sw = render(&mut world, &mut scripts, 12);
    assert!(
        sw.contains("Armor") && sw.contains("Damage bonus") && sw.contains('-'),
        "Dain's Fixes Shield Wall must surface probed Damage bonus penalty: {sw}"
    );

    // Mighty Blow (3028): Dain's `talent_mighty_blow.ncs` adds a -50% Movement speed slow (8s).
    let mb = render(&mut world, &mut scripts, 3028);
    assert!(
        mb.contains("Movement speed") && mb.contains("-50%") && mb.contains("8s"),
        "Dain's Fixes Mighty Blow must surface probed Movement speed slow: {mb}"
    );

    // Arrow of Slaying (802): Dain's `talent_arrow_slaying.ncs` replaces vanilla's `(diff XOR 2)` formula with
    // lower-level non-boss Instant kill (`Current Health + 1`) and `(Level - Target Level)^2` Boss bonus damage.
    let aos = render(&mut world, &mut scripts, 802);
    assert!(
        aos.contains("Instant kill")
            && aos.contains("(Non-boss)")
            && aos.contains("(Lower level than caster)")
            && aos.contains("+22.5-45")
            && aos.contains("(Boss, 3 levels lower)")
            && aos.contains("(Level - Target Level)^2")
            && !aos.contains("XOR"),
        "Dain's Fixes Arrow of Slaying must probe squared Boss scaling + lower-level non-boss Instant kill: {aos}"
    );

    // Weapon coatings via `EVENT_TYPE_ITEM_ONHIT` (`engineevents.gda` row 65 -> `iohmanager.ncs`):
    // Soldier's Bane / Concentrated Soldier's Bane & Magebane / Concentrated Magebane drain -5/-10 Stamina / Mana
    // instead of vanilla's +5/+10 bug — even when inspecting a Mage holding a Staff.
    let sb = render(&mut world, &mut scripts, 200_240);
    assert!(
        sb.contains("Stamina") && sb.contains("-5") && !sb.contains("+5"),
        "Dain's Fixes Soldier's Bane must probe -5 Stamina drain: {sb}"
    );
    let csb = render(&mut world, &mut scripts, 200_246);
    assert!(
        csb.contains("Stamina") && csb.contains("-10") && !csb.contains("+10"),
        "Dain's Fixes Concentrated Soldier's Bane must probe -10 Stamina drain even on a Staff-wielding Mage: {csb}"
    );
    let magebane = render(&mut world, &mut scripts, 200_241);
    assert!(
        magebane.contains("Mana") && magebane.contains("-5") && !magebane.contains("+5"),
        "Dain's Fixes Magebane must probe -5 Mana drain: {magebane}"
    );
    let cmagebane = render(&mut world, &mut scripts, 200_247);
    assert!(
        cmagebane.contains("Mana") && cmagebane.contains("-10") && !cmagebane.contains("+10"),
        "Dain's Fixes Concentrated Magebane must probe -10 Mana drain even on a Staff-wielding Mage: {cmagebane}"
    );
    // Dispel Coating (430050) dispels magical effects on hit; Elemental Coating (430051) deals +2 of all 5 elements.
    let disp = render(&mut world, &mut scripts, 430_050);
    assert!(
        disp.contains("Dispels magical effects") && disp.contains("(On hit)"),
        "Dain's Fixes Dispel Coating must probe dispel on hit: {disp}"
    );
    let elem = render(&mut world, &mut scripts, 430_051);
    for label in [
        "Melee fire damage",
        "Melee cold damage",
        "Melee electricity damage",
        "Melee nature damage",
        "Melee spirit damage",
    ] {
        assert!(
            elem.contains(label) && elem.contains("+2"),
            "Dain's Fixes Elemental Coating must probe {label} +2: {elem}"
        );
    }
    assert!(
        !elem.contains("Dispels magical effects"),
        "Dain's Fixes Elemental Coating must not show vanilla dispel bug: {elem}"
    );

    // Crow Poison (200238), Bear Shape (17010), Find Vitals (402101), Shadow Form (401310), Berserk (700):
    let crow = render(&mut world, &mut scripts, 200_238);
    assert!(
        crow.contains("Stun") && crow.contains("7s"),
        "Dain's Fixes Crow Poison must pick up itemprps_crowpoison.gda Stun: {crow}"
    );
    let bear = render(&mut world, &mut scripts, 17_010);
    assert!(
        bear.contains("Nature resistance") && bear.contains("+50%"),
        "Dain's Fixes Bear Shape must show +50% Nature resistance: {bear}"
    );
    let fv = render(&mut world, &mut scripts, 402_101);
    assert!(
        fv.contains("+10%") && fv.contains("+20%"),
        "Dain's Fixes Find Vitals must pick up passive_abilities_fv.gda (+10% crit, +20% crit dmg): {fv}"
    );
    let sf = render(&mut world, &mut scripts, 401_310);
    assert!(
        sf.contains("Threat decrease rate") && sf.contains("+2"),
        "Dain's Fixes Shadow Form must surface Threat decrease rate +2: {sf}"
    );
    // Berserk (700), Beyond the Veil (401100), Blood Thirst (310020), Chain Lightning (10211), Winter's Grasp
    // (13001), Weak Points (400202), Overpower (3073):
    let berserk = render(&mut world, &mut scripts, 700);
    assert!(
        berserk.contains("Damage bonus") && berserk.contains("+8") && !berserk.contains("-17.5"),
        "Dain's Fixes Berserk (talent_modal_explore.ncs) must probe combat buffs and omit out-of-combat drain: {berserk}"
    );
    let btv = render(&mut world, &mut scripts, 401_100);
    assert!(
        btv.contains("Displacement")
            && btv.contains("+50%")
            && btv.contains("Combat mana regen")
            && !btv.contains(">Mana regen\t"),
        "Dain's Fixes Beyond the Veil must omit out-of-combat stamina/mana drain: {btv}"
    );
    let bt = render(&mut world, &mut scripts, 310_020);
    assert!(
        bt.contains("+25%") && !bt.contains("+17.6%") && !bt.contains("Damage bonus"),
        "Dain's Fixes Blood Thirst must reflect -0.2 (+25%) Attack speed and omit removed Damage bonus: {bt}"
    );
    let cl = render(&mut world, &mut scripts, 10_211);
    assert!(
        cl.contains("((100 + Spellpower) x 0.2)")
            && cl.contains("<u>26</u>")
            && cl.contains("<u>13</u>")
            && !cl.contains("Jump counter starts at 0"),
        "Dain's Fixes Chain Lightning must probe Spellpower scaling and fixed jump progression: {cl}"
    );
    let wg = render(&mut world, &mut scripts, 13_001);
    assert!(
        wg.contains("Freeze") && wg.contains("8s") && wg.contains("Target can be shattered"),
        "Dain's Fixes Winter's Grasp must probe 8s shatterable Freeze: {wg}"
    );
    let wp = render(&mut world, &mut scripts, 400_202);
    assert!(
        wp.contains("+25%") && wp.contains("12s"),
        "Dain's Fixes Weak Points must probe +25% Damage taken for 12s: {wp}"
    );
    let op = render(&mut world, &mut scripts, 3073);
    assert!(
        op.contains("Disorient") && !op.contains("Daze"),
        "Overpower must use canonical Disorient label: {op}"
    );

    // 2. Non-probeable `dfopts` hooks isolated in `detailed_stats::dains_fixes`:
    let cp = render(&mut world, &mut scripts, 11_123);
    assert!(
        !cp.contains("(Non-boss)"),
        "Dain's Fixes Crushing Prison boss tweak must drop (Non-boss): {cp}"
    );
    let ds = render(&mut world, &mut scripts, 11);
    assert!(
        ds.contains("Attack speed") && ds.contains("-33.3%"),
        "Dain's Fixes Dual Striking tweak must show -33.3% Attack speed penalty: {ds}"
    );
    let eva = render(&mut world, &mut scripts, 3069);
    assert!(
        !eva.contains("Stun / knockdown / slip dodge"),
        "Dain's Fixes Evasion tweak must drop interrupt dodge line: {eva}"
    );

    // 3. Also verify the exact live-game startup path (`Index::build_with_copies` on Single Player with the
    //    player's `Documents/BioWare/Dragon Age/packages/core/override/Dain's Fixes` and the shared
    //    `paragon-index` cache) when the mod is installed there.
    if let Some(docs) = paragon_assets::profile_folder()
        && docs.join("packages/core/override/Dain's Fixes").is_dir()
    {
        let cache = std::env::temp_dir().join("paragon-index");
        let sp_index = Arc::new(
            Index::build_with_copies(&game, Some(&docs), Some(&cache), None).expect("Single Player docs index"),
        );
        let (sp_talks, _) = Talks::new(Arc::clone(&sp_index));
        let sp_data = InstallData::new(&sp_index, Some(&sp_talks));
        let mut sp_world = World::default();
        paragon_core::world::properties::read_property_tables(&mut sp_world, &sp_data);
        sp_world.set_detailed_stats(true);
        let sp_area = sp_world.add(ObjectType::Area, "area", "", OBJECT_INVALID, Vec3::ZERO);
        let sp_hero = sp_world.add(ObjectType::Creature, "hero", "", sp_area, Vec3::ZERO);
        sp_world.store_property(sp_hero, 15, PropertyValue::Base, 14.0);
        sp_world.store_property(sp_hero, 4, PropertyValue::Base, 40.0);
        sp_world.store_property(sp_hero, 27, PropertyValue::Base, 2.0); // Wizard
        let sp_staff = sp_world.add(ObjectType::Item, "hero_staff", "", sp_area, Vec3::ZERO);
        sp_world.insert_part(
            sp_staff,
            paragon_core::game::items::ItemData::of(&paragon_core::game::items::ItemTemplate {
                base_item: 26,
                material: 1,
                ..paragon_core::game::items::ItemTemplate::default()
            }),
        );
        sp_world
            .holdings_mut(sp_hero)
            .unwrap()
            .equipped
            .insert(paragon_core::game::items::SLOT_MAIN, sp_staff);
        let mut sp_scripts = DiskScripts {
            install: &sp_index,
            cache: HashMap::new(),
        };
        let csb_sref = paragon_core::tables::abi_base::desc_str_ref(&sp_data, 200_246) as u32;
        let sp_csb = annotate_tlk_string_themed(
            &mut sp_world,
            &sp_data,
            Some(&mut sp_scripts),
            Some(sp_hero),
            csb_sref,
            sp_talks.string(csb_sref).unwrap_or_default(),
            TooltipTheme::Dark,
        );
        assert!(
            sp_csb.contains("Stamina") && sp_csb.contains("-10") && !sp_csb.contains("+10"),
            "Single Player Documents override Concentrated Soldier's Bane must probe -10 Stamina drain: {sp_csb}"
        );
    }
}
