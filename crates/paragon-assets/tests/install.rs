//! The shim over this machine's install: skipped where there is none
//! (PARAGON_GAME names another).

use paragon_assets::{Index, Mao, Mesh, Model, Room, Strings, Usage};
use paragon_formats::gda;
use std::path::PathBuf;

fn game() -> Option<PathBuf> {
    let path = paragon_assets::game_install();
    path.join("bin_ship").exists().then_some(path)
}

/// The install's index, built once for the file's tests (#405): they only read it. The add-in tests build their own,
/// with other copies.
fn index() -> Option<&'static Index> {
    static INDEX: std::sync::OnceLock<Option<Index>> = std::sync::OnceLock::new();
    INDEX
        .get_or_init(|| {
            let game = game()?;
            let cache = std::env::temp_dir().join("paragon-index");
            Some(Index::build(&game, None, Some(&cache)).expect("index"))
        })
        .as_ref()
}

/// A table file the game takes, read by paragon-formats (the tables left DAOLib's side in #565's tables stage).
fn table_file(index: &Index, name: &str) -> Option<gda::Table> {
    gda::Table::parse(index.read(name).ok()?).ok()
}

/// The IDs of a table file's rows in its order: each row's ID cell that is an int.
fn table_ids(table: &gda::Table) -> Vec<i32> {
    let Some(id) = table.find_column(gda::ID) else {
        return Vec::new();
    };
    (0..table.row_count())
        .filter_map(|row| match table.cell(row, id) {
            Some(gda::Cell::Int(n)) => Some(n as i32),
            _ => None,
        })
        .collect()
}

/// A text cell of a table file by its row's ID and its column's name.
fn table_text(table: &gda::Table, id: i32, column: &str) -> Option<String> {
    match table.cell(table.find_row(id)?, table.find_column(gda::hash(column))?)? {
        gda::Cell::Text(text) => Some(text),
        _ => None,
    }
}

#[test]
fn a_room_its_models_meshes_and_materials() {
    let Some(index) = index() else { return };
    assert!(index.names().count() > 200_000);

    // Denerim's market: one of its outdoor tiles, a room like any other.
    let room = Room::parse(&index.read("den000d_2_3_0.rml").expect("room")).expect("parse room");
    let models = room.models();
    assert!(!models.is_empty());
    let placed = &models[0];
    println!(
        "{} models; first {} at {:?}, {} lightmapped parts",
        models.len(),
        placed.file,
        placed.at,
        placed.parts.len()
    );

    let model = Model::parse(&index.read(&format!("{}.mmh", placed.file)).expect("mmh")).expect("parse mmh");
    let nodes = model.nodes();
    let mesh_node = nodes.iter().find_map(|n| n.mesh.as_ref()).expect("a mesh node");
    println!(
        "model {} -> {} ({} nodes), chunk {} material {}",
        model.name(),
        model.mesh_file(),
        nodes.len(),
        mesh_node.chunk,
        mesh_node.material
    );

    let mesh_name = model.mesh_file();
    let mesh_name = if mesh_name.contains('.') {
        mesh_name
    } else {
        format!("{mesh_name}.msh")
    };
    let mesh = Mesh::parse(&index.read(&mesh_name).expect("msh")).expect("parse msh");
    let chunk = (0..mesh.chunk_count())
        .find(|&c| mesh.chunk_name(c).eq_ignore_ascii_case(&mesh_node.chunk))
        .expect("the chunk");
    let positions = mesh.floats(chunk, Usage::Position, 0).expect("positions");
    let indices = mesh.indices(chunk).expect("indices");
    assert_eq!(indices.len() % 3, 0);
    assert!(indices.iter().all(|&i| (i as usize) < positions.len()));
    println!(
        "chunk {}: {} vertices, {} triangles",
        mesh.chunk_name(chunk),
        positions.len(),
        indices.len() / 3
    );

    let mao = Mao::parse(&index.read(&format!("{}.mao", mesh_node.material)).expect("mao")).expect("parse mao");
    println!(
        "material {} semantic {:?} textures {:?}",
        mao.material(),
        mao.semantic(),
        mao.textures()
    );
}

#[test]
fn a_made_head_written_as_a_morph_file_reads_back_the_same() {
    let Some(index) = index() else { return };

    // A preset with a jaw target moved far, written over character creation's base head (DAOLib #237's morph::Write).
    let mut preset = paragon_assets::HeadPreset::parse(&index.read("hm_cps_p01.mop").expect("mop")).expect("preset");
    preset.set_model("UH_JAW_06a_0", 1.0);
    let base = index.read("hm_pcc_b01.mor").expect("base mor");
    let (made, file) = preset.compose_file(index, &base, "Head_Morph").expect("written");
    assert!(file.starts_with(b"GFF V4.0PC  MORPV0.1"));
    let read = paragon_assets::Morph::parse(&file).expect("read back");
    assert_eq!(read.parts, made.parts);
    assert_eq!(read.tints, made.tints);
    assert_eq!(read.meshes, made.meshes);
    assert_eq!(read.parameters.len(), made.parameters.len());
    assert!(
        made.meshes
            .iter()
            .any(|(n, places)| n == "FaceM1" && !places.is_empty())
    );
}

#[test]
fn a_swords_weapon_trail() {
    let Some(index) = index() else { return };

    // A longsword's wtrl node, Cylinder04 (DAOLib #236): its streak's material, 0.925 m long, kept 0.5 s.
    let model = Model::parse(&index.read("w_lsw_ls01a_0.mmh").expect("mmh")).expect("parse mmh");
    let nodes = model.nodes();
    let node = nodes
        .iter()
        .find(|n| n.kind == paragon_assets::NodeKind::WeaponTrail)
        .expect("a wtrl node");
    assert_eq!(node.name, "Cylinder04");
    let trail = node.trail.as_ref().expect("its trail");
    assert_eq!(trail.material, "weapontrail_streaks");
    assert!((trail.segment_length - 0.925).abs() < 1e-4, "{}", trail.segment_length);
    assert!((trail.duration - 0.5).abs() < 1e-4, "{}", trail.duration);
    assert!(
        nodes
            .iter()
            .filter(|n| n.kind != paragon_assets::NodeKind::WeaponTrail)
            .all(|n| n.trail.is_none())
    );
}

#[test]
fn a_banners_cloth_and_a_levels_cloth_wind() {
    let Some(game) = game() else { return };
    let cache = std::env::temp_dir().join("paragon-index");
    let index = Index::build(&game, None, Some(&cache)).expect("index");

    // Redcliffe's banner (DAOLib dev/SCENE.md section 8): 16 vertices and 42 indices at rest, one attachment of type 1,
    // gravity, bending and damping set.
    let model = Model::parse(&index.read("prp_bannerred_04_0.mmh").expect("mmh")).expect("parse mmh");
    let at = model
        .nodes()
        .iter()
        .position(|n| n.kind == paragon_assets::NodeKind::Cloth)
        .expect("an nclt node");
    let cloth = model.cloth(at).expect("its cloth");
    assert_eq!(cloth.positions.len(), 16);
    assert_eq!(cloth.uvs.len(), 16);
    assert_eq!(cloth.indices.len(), 42);
    assert_eq!(cloth.solver_iterations, 5);
    assert_eq!(cloth.attachments.len(), 1);
    assert_eq!(cloth.attachments[0].kind, 1);
    assert!(cloth.flags & paragon_assets::Cloth::GRAVITY != 0 && cloth.flags & paragon_assets::Cloth::BENDING != 0);
    assert!(model.cloth(0).is_none() || model.nodes()[0].kind == paragon_assets::NodeKind::Cloth);

    // Redcliffe's wind (lak200d_13380.wnd, render-49): response 10, limit 7, strength 0, gusts of 2 for 0.1 to 0.2 s
    // every 0.1 to 0.2 s.
    let wind = paragon_assets::wind_cloth_read(&index.read("lak200d_13380.wnd").expect("wnd")).expect("wind");
    assert_eq!((wind.response, wind.response_limit, wind.strength), (10.0, 7.0, 0.0));
    assert_eq!(wind.gust_strength, [2.0, 2.0]);
    assert!((wind.gust_duration[0] - 0.1).abs() < 1e-6 && (wind.gust_duration[1] - 0.2).abs() < 1e-6);
}

#[test]
fn a_material_objects_pass_and_defaults() {
    let Some(game) = game() else { return };
    let materials = paragon_assets::Materials::open(&game).expect("materials.erf");
    let pass = materials.pass("Static.mat", "").expect("static's default pass");
    assert_eq!(pass.pixel_shader.to_ascii_lowercase(), "static1.psh");
    let falloff = pass
        .parameters
        .iter()
        .find(|p| p.name == "mml_vFalloffParams")
        .expect("falloff");
    assert_eq!(falloff.default, "0 0 1.5 1.5");
    println!(
        "{} / {} / {} / {}: {} parameters",
        pass.vertex_shader,
        pass.pixel_shader,
        pass.state,
        pass.render_class,
        pass.parameters.len()
    );
}

#[test]
fn a_levels_layout() {
    let Some(index) = index() else { return };
    let level = paragon_assets::LevelLayout::parse(&index.read("lak303d.arl").expect("arl")).expect("parse arl");
    let bloom = level.effect("da_bloom").expect("bloom");
    assert_eq!(bloom.parameter("GlowIntensity"), Some(0.25));
    let fog = level.atmosphere("AtmoFogIntensity").expect("fog");
    assert!((fog[0] - 0.0208).abs() < 1e-4);
    println!(
        "sky {:?}, sun {:?} {:?}, effects {:?}",
        level.sky_dome,
        level.sun_direction,
        level.sun_colour,
        level.effects.iter().map(|e| &e.name).collect::<Vec<_>>()
    );
}

#[test]
fn a_levels_trees() {
    let Some(index) = index() else { return };
    // The Harrowing's Fade (DAOLib dev/TREES.md): 9 trees listed, 343 placed, of the first five; a tile's far copy (_1) places them again.
    let level = paragon_assets::LevelLayout::parse(&index.read("oth000d.arl").expect("arl")).expect("parse arl");
    println!("trees {:?}, tint {:?}", level.trees, level.tree_tint);
    assert_eq!(level.trees.len(), 9);
    let mut placed = Vec::new();
    for name in index
        .names()
        .filter(|n| n.starts_with("oth000d") && n.ends_with(".rml") && !n.ends_with("_1.rml"))
    {
        let room = Room::parse(&index.read(&name).expect("room")).expect("parse room");
        placed.extend(room.trees());
    }
    assert_eq!(placed.len(), 343);
    assert!(
        placed
            .iter()
            .all(|t| (0..5).contains(&t.tree) && t.scale > 0.2 && t.scale < 0.5)
    );
}

#[test]
fn a_walk_cycle() {
    let Some(index) = index() else { return };
    let clip = paragon_assets::Clip::parse(&index.read("mov.walkf.ani").expect("ani")).expect("parse ani");
    assert!(clip.length > 0.0 && !clip.channels.is_empty());
    let rotations = clip.channels.iter().filter(|c| c.is_rotation).count();
    println!(
        "mov.walkf: {} s, {} channels ({} rotations); first {:?} {:?} with {} keys",
        clip.length,
        clip.channels.len(),
        rotations,
        clip.channels[0].node,
        clip.channels[0].what,
        clip.channels[0].keys.len()
    );
    for channel in clip.channels.iter().filter(|c| c.is_rotation) {
        for (_, q) in &channel.keys {
            let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
            assert!((n - 1.0).abs() < 1e-2, "{} has a rotation of length {n}", channel.node);
        }
    }
}

/// sf-creatures (#18): an area's objects' own VarTables carry strings and floats as well as ints:
/// the king's camp's vet talk trigger (a gen00tr_talk) names its speaker, and the ambient trigger
/// at Duncan's fire its target and its frequency.
#[test]
fn an_area_objects_own_strings_and_floats() {
    let Some(index) = index() else { return };
    let area = paragon_assets::Area::parse(&index.read("pre100ar_kings_camp.are").expect("are")).expect("parse are");
    let vet = area
        .triggers
        .iter()
        .find(|t| t.object.tag == "pre100tr_vet_talk")
        .expect("the vet's talk trigger");
    assert!(
        vet.object
            .texts
            .contains(&("TRIG_TALK_SPEAKER".to_owned(), 3, "pre100cr_vet".to_owned()))
    );
    let fire = area
        .triggers
        .iter()
        .find(|t| t.object.tag == "gentr_ambient_duncan")
        .expect("the ambient trigger at Duncan's fire");
    assert!(
        fire.object
            .floats
            .contains(&("AMBIENT_ANIM_FREQ_OVERRIDE".to_owned(), -1.0))
    );
    assert!(
        fire.object
            .vars
            .contains(&("AMBIENT_ANIM_PATTERN_OVERRIDE".to_owned(), 70))
    );
}

/// A placeable's and a creature's own fields as the area places them (dl_area_object_fields, #275): the Circle tower's
/// second floor's Metal Door has PickLock 10000 (1 in its .utp); a waypoint has none.
#[test]
fn an_area_objects_own_fields() {
    let Some(index) = index() else { return };
    let area = paragon_assets::Area::parse(&index.read("cir210ar_tower_level_2.are").expect("are")).expect("parse are");
    let door = area
        .placeables
        .iter()
        .find(|p| p.template == "genip_door_tev_lrg_r" && (p.at[0] + 19.88).abs() < 0.1 && (p.at[1] - 6.2).abs() < 0.1)
        .expect("the Metal Door");
    assert_eq!(door.fields.pick_lock, Some(10000));
    // Its Useable 0 and InitialState 1 (locked; DAOLib dev/PLACEABLES.md), and a team and rank of its own.
    assert_eq!((door.fields.useable, door.state), (Some(false), 1));
    assert!(door.fields.team.is_some() && door.fields.rank.is_some());
    assert!(door.fields.trap_detection.is_some() && door.fields.is_selectable.is_none());
    let creature = area.creatures.first().expect("a creature");
    assert!(creature.fields.is_selectable.is_some() && creature.fields.pick_lock.is_none());
    assert!(area.waypoints.iter().all(|w| w.fields == Default::default()));
}

/// A GFF V3.2 `.are` with one creature and one placeable, each with its TemplateResRef alone (DAOLib's
/// tests/files_builder.h's Gff3 laid out by hand): the structs, fields, labels, field data, field indices and lists.
fn bare_are() -> Vec<u8> {
    are_with_interact_radius(None, None)
}

/// The GFF3 field type of a FLOAT, the only one CResGFF::ReadFieldFLOAT reads (`CMP dword ptr [EAX], 0x8`, 0x00A370E8).
const GFF3_FLOAT: u32 = 8;

/// `bare_are` with an InteractRadius field in the creature's struct, the placeable's, both or neither: each one's field
/// type and the 32-bit data word the field holds in place.
fn are_with_interact_radius(creature: Option<(u32, u32)>, placeable: Option<(u32, u32)>) -> Vec<u8> {
    let le = |out: &mut Vec<u8>, v: &[u32]| v.iter().for_each(|v| out.extend(v.to_le_bytes()));
    let (mut data, mut fields, mut structs) = (Vec::new(), Vec::new(), Vec::new());
    for name in ["gen00fl_dog", "genip_chest"] {
        data.push(name.len() as u8);
        data.extend(name.bytes());
    }
    // Fields: 0 CreatureList, 1 PlaceableList (lists at 0 and 8), 2 and 3 TemplateResRef (11) at 0 and 12, and after
    // them each InteractRadius there is (label 3).
    le(&mut fields, &[15, 0, 0, 15, 1, 8, 11, 2, 0, 11, 2, 12]);
    let mut field_count = 4u32;
    // The top's two fields by the indices at 0.
    let mut indices = Vec::new();
    le(&mut indices, &[0, 1]);
    // Structs: the top, the creature (4) and the placeable (9). A struct of one field names it; one of two names where
    // its fields' indices are.
    le(&mut structs, &[u32::MAX, 0, 2]);
    for (id, template, radius) in [(4u32, 2u32, creature), (9, 3, placeable)] {
        match radius {
            Some((kind, word)) => {
                le(&mut fields, &[kind, 3, word]);
                let at = indices.len() as u32;
                le(&mut indices, &[template, field_count]);
                le(&mut structs, &[id, at, 2]);
                field_count += 1;
            }
            None => le(&mut structs, &[id, template, 1]),
        }
    }
    let mut labels = Vec::new();
    for label in ["CreatureList", "PlaceableList", "TemplateResRef", "InteractRadius"] {
        let mut l = label.as_bytes().to_vec();
        l.resize(16, 0);
        labels.extend(l);
    }
    let mut lists = Vec::new();
    le(&mut lists, &[1, 1, 1, 2]);
    let mut out = b"ARE V3.2".to_vec();
    let mut at = 56u32;
    for (part, count) in [
        (&structs, 3),
        (&fields, field_count),
        (&labels, 4),
        (&data, data.len() as u32),
        (&indices, indices.len() as u32),
        (&lists, lists.len() as u32),
    ] {
        le(&mut out, &[at, count]);
        at += part.len() as u32;
    }
    for part in [&structs, &fields, &labels, &data, &indices, &lists] {
        out.extend(part);
    }
    out
}

/// The InteractRadius of the creature and of the placeable of an `are_with_interact_radius`.
fn interact_radii(creature: Option<(u32, u32)>, placeable: Option<(u32, u32)>) -> (Option<f32>, Option<f32>) {
    let area = paragon_assets::Area::parse(&are_with_interact_radius(creature, placeable)).expect("parse the .are");
    (
        area.creatures[0].fields.interact_radius,
        area.placeables[0].fields.interact_radius,
    )
}

/// CResGFF::ReadFieldFLOAT (0x00A370C0) gives a type-8 field's data word as a float with found 1 (0x00A370E8 to
/// 0x00A370FE): the instance's InteractRadius is the word's bits, whatever they are.
#[test]
fn a_float_field_reads_as_its_data_word() {
    let (creature, placeable) = interact_radii(Some((GFF3_FLOAT, 1.5f32.to_bits())), Some((GFF3_FLOAT, 0x8000_0000)));
    assert_eq!(creature.map(f32::to_bits), Some(1.5f32.to_bits()));
    assert_eq!(placeable.map(f32::to_bits), Some(0x8000_0000), "-0 as stored, not 0");
}

/// A struct without the field gives the default with found 0 (GetStructField's null, 0x00A370E4): an instance lacking
/// InteractRadius has none, and the field of the area's other instance is not its own.
#[test]
fn a_missing_float_field_is_not_found() {
    let float = Some((GFF3_FLOAT, 2.25f32.to_bits()));
    assert_eq!(interact_radii(float, None), (Some(2.25), None));
    assert_eq!(interact_radii(None, float), (None, Some(2.25)));
    assert_eq!(interact_radii(None, None), (None, None));
}

/// A field of the label whose type is other than 8 takes the branch to the default (`CMP dword ptr [EAX], 0x8` and
/// `JNZ`, 0x00A370E8 and 0x00A370EB): the default with found 0, for an Int or a Dword holding a float's bits and for a
/// Double alike.
#[test]
fn a_field_of_another_type_is_not_read_as_a_float() {
    let float = Some((GFF3_FLOAT, 3.0f32.to_bits()));
    // BYTE 0, CHAR 1, WORD 2, SHORT 3, DWORD 4 and INT 5 hold their value in place.
    for kind in [0, 1, 2, 3, 4, 5] {
        let other = Some((kind, 1.5f32.to_bits()));
        assert_eq!(interact_radii(other, float), (None, Some(3.0)), "type {kind}");
        assert_eq!(interact_radii(float, other), (Some(3.0), None), "type {kind}");
    }
    // DWORD64 6, INT64 7 and DOUBLE 9 hold an offset into the field data, 0 here.
    for kind in [6, 7, 9] {
        assert_eq!(interact_radii(Some((kind, 0)), float), (None, Some(3.0)), "type {kind}");
    }
}

/// Found is 1 with a type-8 field's value whatever the value (0x00A370F1) and 0 only with the default (0x00A37110): a
/// Float of 0 is found, and is told from no field and from an Int of 0.
#[test]
fn a_float_field_of_zero_is_found() {
    assert_eq!(interact_radii(Some((GFF3_FLOAT, 0)), None), (Some(0.0), None));
    assert_eq!(interact_radii(Some((5, 0)), Some((GFF3_FLOAT, 0))), (None, Some(0.0)));
}

/// An instance without its own fields has none (DAOLib cc9b742, #263): the shim marks none present, so the template's
/// stands, as the engine's field reader leaves it (CCPlaceable::ReadFields 0x00750370, CCCreature::ReadFields
/// 0x006C06F0, each field's default the current value, 0x00A37050); InitialState and WeaponsDrawn, which no template
/// has, read 0 and false (#275).
#[test]
fn an_instance_without_its_fields_keeps_the_templates() {
    let area = paragon_assets::Area::parse(&bare_are()).expect("parse the bare .are");
    let (dog, chest) = (&area.creatures[0], &area.placeables[0]);
    assert_eq!(
        (dog.template.as_str(), chest.template.as_str()),
        ("gen00fl_dog", "genip_chest")
    );
    assert_eq!(dog.fields, Default::default());
    assert_eq!(chest.fields, Default::default());
    assert_eq!((chest.state, dog.weapons_drawn, chest.rooms), (0, false, (-1, -1)));
}

/// The single player campaign's tree: each area under its area list, the top-level group (the day
/// and night camps in two lists, the night's with the betrayal's charge).
#[test]
fn a_campaigns_area_lists() {
    let Some(game) = game() else { return };
    let file = game.join("modules").join("single player").join("singleplayer.cif");
    let campaign = paragon_assets::Campaign::parse(&std::fs::read(file).expect("cif")).expect("parse cif");
    let list_of = |area: &str| {
        campaign
            .areas
            .iter()
            .find(|a| a.resref == area)
            .map(|a| a.list.as_str())
    };
    assert_eq!(list_of("pre100ar_kings_camp"), Some("pre01al_kings_camp"));
    assert_eq!(list_of("pre100ar_kings_camp_night"), Some("pre04al_kings_camp_night"));
    assert_eq!(list_of("charge_betrayal_ostagar"), Some("pre04al_kings_camp_night"));
    assert_eq!(list_of("bhm100ar_tower_level_1"), Some("bhm100ar_tower_level_1"));
    assert!(campaign.areas.len() > 190, "{}", campaign.areas.len());
}

#[test]
fn the_wisps_crust_effect() {
    let Some(index) = index() else { return };

    // apr_base's Cn_WISPa gives Crust_Effect 3006, "Wisp Crust" (DAOLib's dev/EFFECTS.md).
    let row = index.effect_row(3006).expect("row 3006");
    assert_eq!(row.model, "fxc_wisp_c");
    assert_eq!(row.tree, "fxc_wisp_c");
    assert_eq!(row.kind, "D");
    assert!(row.crust);
    assert_eq!(row.sizes.first().map(|s| s.0.as_str()), Some("fxc_wisp_c"));
    assert!(index.effect_row(-5).is_err());
    // The torch's three fires, by size (vfx_base 4007), and Heal's tint (90091).
    let torch = index.effect_row(4007).expect("row 4007");
    assert_eq!(torch.sizes.len(), 3);
    assert!(torch.sizes[0].1 < torch.sizes[1].1 && torch.sizes[1].1 < torch.sizes[2].1);
    assert_eq!(index.effect_row(90091).expect("row 90091").tint.trim(), "4283203583");

    let effect = paragon_assets::Effect::parse(&index.read("fxc_wisp_c.mmh").expect("mmh")).expect("an effect's model");
    let hook = effect.find("CrustHook1").expect("its hook");
    assert_eq!(hook.crust_hook, Some(1));
    let glow = effect
        .find("glow")
        .and_then(|g| g.emitter.as_ref())
        .expect("the glow emitter");
    assert_eq!(glow.birth_rate, 7.0);
    assert_eq!(glow.particle_inheritance, 1);
    assert!(!glow.age_map.is_empty());
    assert!(!glow.material.is_empty());
    let expiration = effect
        .find("expiration")
        .and_then(|e| e.emitter.as_ref())
        .expect("expiration");
    assert_eq!(expiration.kind, 1);
    assert!(effect.items.iter().any(|i| i.light.is_some()));
    assert!(
        effect
            .find("rays")
            .is_some_and(|r| r.exports.iter().any(|e| e.name == "rays_birthrate" && e.parameter == 8))
    );

    // The phases by their animations' rows (vfxduration 501, vfxcessation 503; no impact, 502):
    // the duration and the cessation, whose events fire the expiration's bursts.
    assert_eq!(
        index.anim_clip_in_tree("fxc_wisp_c.anb", 501).as_deref(),
        Some("fxc_wisp_c.dura.ani")
    );
    assert_eq!(
        index.anim_clip_in_tree("fxc_wisp_c.anb", 503).as_deref(),
        Some("fxc_wisp_c.cess.ani")
    );
    assert_eq!(index.anim_clip_in_tree("fxc_wisp_c.anb", 502), None);
    let events =
        paragon_assets::clip_events(&index.read("fxc_wisp_c.cess.evt").expect("evt")).expect("the cessation's events");
    assert!(
        events
            .iter()
            .any(|e| e.id == 16 && e.text.eq_ignore_ascii_case("expiration"))
    );

    // A mesh spawn volume carries its own points and triangles (fxa_lit_cone_c's CO_Mesh*).
    let cone = paragon_assets::Effect::parse(&index.read("fxa_lit_cone_c.mmh").expect("cone")).expect("cone");
    let mesh = cone
        .items
        .iter()
        .filter_map(|i| i.emitter.as_ref()?.spawn_volume.as_ref())
        .find(|v| v.kind == 0)
        .expect("a mesh volume");
    assert!(!mesh.points.is_empty() && mesh.indices.len() % 3 == 0);
    assert!(mesh.indices.iter().all(|&i| usize::from(i) < mesh.points.len()));

    // A creature's own model gives its hooks the same way.
    let wisp = paragon_assets::Effect::parse(&index.read("cn_wispa_0.mmh").expect("cn_wispa_0")).expect("a model");
    assert!(wisp.items.iter().any(|i| i.crust_hook == Some(1)));
}

/// The tower's collision: the ground under a point of the first level's floor is met, and a ray
/// through a wall is not clear (DAOLib dev/COLLISION.md).
#[test]
fn the_towers_collision() {
    let Some(index) = index() else { return };
    let mut scene = paragon_assets::Collision::new();
    let shapes = scene
        .add_level(&index.read("lak303d.opf").expect("opf"))
        .expect("shapes");
    assert!(shapes > 100, "{shapes} shapes");
    // Analytic boxes/capsules no longer generate raycast proxy triangles (#306).
    // Require the authored walkable collision layer rather than a tessellation count.
    assert!(scene.level_meets(0x0200_0000));
    // Walkable floor (0x02000000) is met by a ray straight down somewhere: march a few columns.
    let mut found = 0;
    for x in -40..40 {
        for y in -40..40 {
            let from = [x as f32 * 2.0, y as f32 * 2.0, 30.0];
            if let Some(hit) = scene.cast(from, [from[0], from[1], -30.0], 0x0200_0000) {
                assert!(hit.bits0 & 0x0200_0000 != 0);
                found += 1;
            }
        }
    }
    println!("{found} columns meet walkable floor");
    assert!(found > 10);
}

/// A creature's room is the room id of the static floor under it (DAOLib dev/COLLISION.md section 3), the numbering
/// of the layout's room list, whose rooms' definitions see rooms by those numbers.
#[test]
fn the_towers_rooms_by_the_ray_down() {
    let Some(index) = index() else { return };
    let mut scene = paragon_assets::Collision::new();
    scene
        .add_level(&index.read("lak303d.opf").expect("opf"))
        .expect("shapes");
    let layout = paragon_assets::LevelLayout::parse(&index.read("lak303d.arl").expect("arl")).expect("layout");
    assert!(layout.rooms.len() > 5, "{} rooms", layout.rooms.len());
    let ids: Vec<i32> = layout.rooms.iter().map(|r| r.0).collect();
    let mut found = std::collections::BTreeSet::new();
    for x in -40..40 {
        for y in -40..40 {
            let at = [x as f32 * 2.0, y as f32 * 2.0, 0.0];
            if let Some(room) = scene.room_at(at) {
                assert!(ids.contains(&room), "room {room} is not in the layout's list {ids:?}");
                // The same ray, every hit: the first with a room is the answer.
                let hits = scene.cast_all([at[0], at[1], at[2] + 2.0], [at[0], at[1], -1000.0], 0x20, 64);
                assert_eq!(hits.iter().find_map(|h| h.room), Some(room));
                found.insert(room);
            }
        }
    }
    println!("rooms met: {found:?}");
    assert!(found.len() >= 2, "{found:?}");
    // Each room's definition loads, and what it sees is rooms of the list.
    let mut seeing = 0;
    for (id, file) in &layout.rooms {
        let room =
            paragon_assets::Room::parse(&index.read(&format!("{}.rml", file.to_ascii_lowercase())).expect("rml"))
                .expect("room");
        let sees = room.sees();
        assert!(
            sees.iter().all(|s| ids.contains(&(*s as i32))),
            "room {id} sees {sees:?}"
        );
        seeing += usize::from(!sees.is_empty());
    }
    assert!(seeing > 0);
}

/// Where the tower's walk grid and its walkable floor disagree most, for choosing a place to look
/// (run with --ignored).
#[test]
#[ignore]
fn the_towers_floor_against_the_grid() {
    let Some(index) = index() else { return };
    let mut scene = paragon_assets::Collision::new();
    let level = std::env::var("PARAGON_LEVEL").unwrap_or_else(|_| "lak303d".into());
    scene
        .add_level(&index.read(&format!("{level}.opf")).expect("opf"))
        .expect("shapes");
    let grid = paragon_assets::Grid::parse(&index.read(&format!("{level}.arl")).expect("arl")).expect("grid");
    let mask = if scene.level_meets(0x0200_0000) {
        0x0200_0000
    } else {
        0x24
    };
    let (columns, rows, cell, base) = (grid.columns, grid.rows, grid.cell_size, grid.base);
    let mut worst: Vec<(f32, f32, f32, f32, f32)> = Vec::new();
    for r in 0..rows {
        for c in 0..columns {
            let i = (r * columns + c) as usize;
            if grid.cells[i] & 15 >= 7 {
                continue;
            }
            let (x, y) = (base[0] + (c as f32 + 0.5) * cell, base[1] + (r as f32 + 0.5) * cell);
            let gz = grid.heights[i] as f32 * grid.height_unit;
            let from = [x, y, gz + 3.0];
            if let Some(h) = scene.cast(from, [x, y, gz - 10.0], mask) {
                worst.push(((h.point[2] - gz).abs(), x, y, gz, h.point[2]));
            }
        }
    }
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    for w in worst.iter().take(12) {
        println!(
            "diff {:.2} at ({:.1}, {:.1}): grid {:.2}, floor {:.2}",
            w.0, w.1, w.2, w.3, w.4
        );
    }
    println!("{} cells compared", worst.len());
}

/// A level with no `.opf` has its static physics in its `.arl`'s EnvStatPhysData, NXU's binary form, which core reads
/// into the same shapes (DAOLib #197). The Wilds' creatures stand on it: most placed creatures are within 5 cm of what a
/// ray down from z + 3 m meets under the walk controller's mask (0x2011134), as lib-agent-2 found 79 of 96 in Ostagar's
/// camp. The Wilds' terrain is static geometry not marked Walkable (0x80002020), so GroundHeight's Walkable-only mask
/// mostly misses here: the engine takes 0x24 on an area flag not yet read.
#[test]
fn the_wilds_creatures_stand_on_its_binary_physics() {
    let Some(index) = index() else { return };
    assert!(
        index.read("ost100d.opf").is_err(),
        "the Wilds' level was expected to have no .opf"
    );
    let grid = paragon_assets::Grid::parse(&index.read("ost100d.arl").expect("arl")).expect("grid");
    assert!(!grid.collision.is_empty(), "no EnvStatPhysData");
    let mut scene = paragon_assets::Collision::new();
    let shapes = scene.add_level(&grid.collision).expect("shapes");
    assert!(shapes > 100, "{shapes} shapes");
    let area = paragon_assets::Area::parse(&index.read("pre200ar_korcari_wilds.are").expect("are")).expect("area");
    let (mut near, mut total) = (0, 0);
    for c in &area.creatures {
        let [x, y, z] = c.at;
        total += 1;
        if let Some(hit) = scene.cast([x, y, z + 3.0], [x, y, z - 97.0], 0x0201_1134)
            && (hit.point[2] - z).abs() <= 0.05
        {
            near += 1;
        }
    }
    println!("{near} of {total} placed creatures within 5 cm of the ground");
    assert!(total > 50, "{total} creatures");
    // GroundHeight's mask follows the layout's EnvAreaChunkIsChunk (3122): the Wilds is chunked, so its ray is 0x24
    // and meets that ground too; the tower, an interior, is not.
    let layout = |l: &str| paragon_assets::LevelLayout::parse(&index.read(&format!("{l}.arl")).expect("arl")).expect(l);
    assert!(layout("ost100d").chunked);
    assert!(!layout("lak303d").chunked);
    let under_0x24 = area
        .creatures
        .iter()
        .filter(|c| {
            let [x, y, z] = c.at;
            scene
                .cast([x, y, z + 3.0], [x, y, z - 97.0], 0x24)
                .is_some_and(|h| (h.point[2] - z).abs() <= 0.05)
        })
        .count();
    assert!(
        under_0x24 * 10 >= total * 7,
        "{under_0x24} of {total} within 5 cm under 0x24"
    );
    assert!(near * 10 >= total * 7, "{near} of {total} within 5 cm");
}

#[test]
fn has_says_what_read_finds() {
    let Some(index) = index() else { return };
    for name in ["apr_base.gda", "gen00fl_alistair.utc", "mh_m.p.ani", "den000d.arl"] {
        assert!(index.has(name), "{name}");
        assert!(index.read(name).is_ok(), "{name}");
    }
    // A texture the terrain names and the install does not have, and a name that is nothing.
    for name in ["ter_dirtrock_d.dds", "no such file.dds"] {
        assert!(!index.has(name), "{name}");
        assert!(index.read(name).is_err(), "{name}");
    }
    // Any case, as read takes.
    assert!(index.has("APR_Base.GDA"));
}

/// A placed model's user params (DAOLib #212): the tower's second floor's (lak304d) fire bowls give their emitters "fire" = (1, 1, 1, 1),
/// without which the fire's colour is the default (0, 0, 0, 1) and draws black (DAOLib dev/EFFECTS.md, "An effect a
/// level places").
#[test]
fn the_towers_fire_bowls_give_their_fire() {
    let Some(index) = index() else { return };
    let rooms: Vec<String> = index
        .names()
        .filter(|n| n.starts_with("lak304d") && n.ends_with(".rml"))
        .collect();
    let mut bowls = 0;
    for name in &rooms {
        let room = Room::parse(&index.read(name).expect("room")).expect("parse room");
        for placed in room.models().iter().filter(|p| p.file == "fxe_fire_small_p") {
            assert_eq!(
                placed.user_params,
                vec![("fire".to_string(), [1.0, 1.0, 1.0, 1.0])],
                "{name}"
            );
            bowls += 1;
        }
    }
    println!("{bowls} fire bowls in {} rooms", rooms.len());
    assert!(bowls > 0);
}

/// A room model's default animation (core's level::Placed defaultAnimation and blendTree, and anb::RoomTreeOf; issue
/// #252, where Paragon read them with the generic GFF4 walker). Over every room of Redcliffe's levels (lak1*: the village
/// by day and night, the mill, the boats), each model's EnvModelDefaultAnimation (3504) and EnvModelBlendTreeName (3505) are the
/// file's own, read generically through the room's model list (3050); every one named is a node of its tree with a clip
/// the install has; and Redcliffe's windmill (lak100d_1_3_0) turns its wheel, fhec_windmillwhl_0.wind.ani, looping at
/// speed 1 as the game shows it (room_anim.rs).
#[test]
fn a_room_models_default_animation_is_its_trees_node() {
    /// The .rml's list of placed models and a model's fields in it (DAOLib dev/gff4_fields.csv).
    const ROOM_MODELS: u32 = 3050;
    const DEFAULT_ANIMATION: u32 = 3504;
    const BLEND_TREE: u32 = 3505;
    let Some(index) = index() else { return };
    let rooms: Vec<String> = index
        .names()
        .filter(|n| n.starts_with("lak1") && n.ends_with(".rml"))
        .collect();
    let mut animated = 0;
    let mut windmill = None;
    for name in &rooms {
        let bytes = index.read(name).expect("room");
        let models = Room::parse(&bytes).expect("parse room").models();
        let generic = paragon_formats::gff4::File::parse(&bytes).expect("a GFF4 room");
        let listed = generic.root().expect("the top struct").structs(ROOM_MODELS);
        assert_eq!(models.len(), listed.len(), "{name}");
        for (placed, record) in models.iter().zip(&listed) {
            assert_eq!(
                (placed.default_animation.as_str(), placed.blend_tree.as_str()),
                (
                    record.string(DEFAULT_ANIMATION).unwrap_or_default().as_str(),
                    record.string(BLEND_TREE).unwrap_or_default().as_str()
                ),
                "{name}: {}",
                placed.file
            );
            if placed.default_animation.is_empty() {
                continue;
            }
            let tree = index.read(&format!("{}.anb", placed.blend_tree)).expect("its tree");
            let node = paragon_assets::RoomAnimTree::parse(&tree)
                .expect("parse its tree")
                .find(&placed.default_animation)
                .unwrap_or_else(|| panic!("{name}: {} has no node {}", placed.blend_tree, placed.default_animation));
            assert!(index.has(&node.clip), "{name}: {}", node.clip);
            animated += 1;
            if name == "lak100d_1_3_0.rml" && placed.default_animation == "fhec_windmillwhl_0.wind" {
                windmill = Some(node);
            }
        }
    }
    println!("{animated} animated models in {} rooms", rooms.len());
    let windmill = windmill.expect("Redcliffe's windmill turns its wheel");
    assert_eq!(
        (windmill.clip.as_str(), windmill.speed, windmill.no_loop),
        ("fhec_windmillwhl_0.wind.ani", 1.0, false)
    );
}

/// SetPosition's overlap query (DAOLib #233, issue #144): a creature's capsule against the Fade scarecrow's shapes
/// (`plc_fadob04_0.phy`, a placeable of the Harrowing). A thin capsule stood inside it overlaps, one beside it does not,
/// and a switched-off placeable is not met.
#[test]
fn a_capsule_inside_the_scarecrow_overlaps_it() {
    let Some(index) = index() else { return };
    let phy = index.read("plc_fadob04_0.phy").expect("the scarecrow's shapes");
    let mut scene = paragon_assets::Collision::new();
    let at = [126.83f32, 72.42, 19.16];
    let prop = scene.add_prop(&phy, &[], at, [0.0, 0.0, 0.0, 1.0]).expect("shapes");
    let mask = 0x0201_1134;
    // A pin-thin capsule 0.5 m up its middle: wholly inside a solid box, touching none of its triangles.
    assert!(scene.overlaps_capsule(at, 0.02, 0.0, 0.5, mask), "inside");
    assert!(
        scene.overlaps_capsule([at[0], at[1], at[2] - 0.3], 0.3, 0.9, 0.85, mask),
        "a creature on it"
    );
    assert!(
        !scene.overlaps_capsule([at[0] + 6.0, at[1], at[2]], 0.3, 0.9, 0.85, mask),
        "beside it"
    );
    assert!(
        !scene.overlaps_capsule(at, 0.02, 0.0, 0.5, 0x2),
        "a mask it does not meet"
    );
    // The camera's capsule (#151: 0.25 m, 0.1 m tall) swept at it along y half a metre up stops its radius short of where
    // a ray from the same place meets it; one that overlaps it where it starts touches there.
    let middle = [at[0], at[1], at[2] + 0.5];
    let start = [at[0], at[1] + 6.0, at[2] + 0.5];
    let ray = scene.cast(start, middle, mask).expect("the ray meets it");
    let centre = scene
        .sweep_capsule(start, middle, 0.25, 0.1, mask)
        .expect("the capsule touches it");
    assert!(
        (centre[1] - ray.point[1] - 0.25).abs() < 2e-3 && centre[0] == start[0],
        "{centre:?} against the ray's {:?}",
        ray.point
    );
    // From an overlap the touch is at the start (core's startsInside, t = 0), its centre the contact's plus the normal
    // times the radius: within the radius of where it began (what PhysX itself answers there is not read).
    let inside = scene
        .sweep_capsule(middle, start, 0.25, 0.1, mask)
        .expect("from an overlap it touches");
    let off = (0..3).map(|i| (inside[i] - middle[i]).powi(2)).sum::<f32>().sqrt();
    assert!(off <= 0.25 + 1e-3, "from an overlap: {inside:?} against {middle:?}");
    assert_eq!(
        scene.sweep_capsule(start, [start[0], start[1] + 1.0, start[2]], 0.25, 0.1, mask),
        None,
        "away from it"
    );
    // Swept 0.3 m lower, under the box's bottom (0.49 m up), only the capsule's top touches it: the point is its top's.
    let low = [start[0], start[1], at[2] + 0.2];
    let touch = scene
        .sweep_capsule(low, [middle[0], middle[1], low[2]], 0.25, 0.1, mask)
        .expect("its top touches");
    assert!((touch[2] - (low[2] + 0.1)).abs() < 1e-4, "{touch:?}");
    scene.set_prop_enabled(prop, false);
    assert!(!scene.overlaps_capsule(at, 0.02, 0.0, 0.5, mask), "switched off");
}

/// The add-ins' list scripts table's parts (`M2DA::M2DA(L"PRCSCR_")`, 0x006FBA00): with the player's add-ins and a plain
/// copy of their archives (PARAGON_ADDINS), the promo add-ins' prcscr files are among them, in the game's order, each
/// readable with its AreaListName and Script. Skipped without the copies.
#[test]
fn the_list_scripts_tables_parts_of_the_add_ins() {
    let Some(game) = game() else { return };
    let Some(copies) = std::env::var_os("PARAGON_ADDINS")
        .map(PathBuf::from)
        .filter(|d| d.is_dir())
    else {
        return;
    };
    let documents = paragon_assets::documents_folder()
        .map(|d| d.join("BioWare").join("Dragon Age"))
        .filter(|d| d.is_dir());
    let cache = std::env::temp_dir().join("paragon-index");
    let index = Index::build_with_copies(&game, documents.as_deref(), Some(&cache), Some(&copies)).expect("index");
    let files = index.prefix_files("PRCSCR_").expect("prcscr files");
    println!("{files:?}");
    assert!(files.iter().all(|f| f.starts_with("prcscr_") && f.ends_with(".gda")));
    let wolf = "prcscr_promowolfcharm.gda";
    if index.whole("dao_prc_promo_2") {
        assert!(files.iter().any(|f| f == wolf), "{files:?}");
        let table = table_file(&index, wolf).expect("the table");
        assert_eq!(table_ids(&table), [52]);
        let cell = |c| table_text(&table, 52, c);
        assert_eq!(cell("AreaListName").as_deref(), Some("any"));
        assert_eq!(cell("Script").as_deref(), Some("prm000_add_wolfcharm"));
        assert!(
            index.read("prm000_add_wolfcharm.ncs").is_ok(),
            "the add-in's module script is the game's"
        );
    }
    // The offers' tables are among them (the Stone Prisoner's, which gives Sulcher's Pass): an offer is not enciphered.
    assert!(files.iter().any(|f| f == "prcscr_o_shale.gda"), "{files:?}");
}

#[test]
fn the_talk_tables_in_the_games_order() {
    let Some(index) = index() else { return };
    let male = Strings::build(index, false).expect("strings");
    assert_eq!(male.lookup(238_912).as_deref(), Some("Magi"));
    let tables = male.tables();
    // A male hero reverses the plain tables: the campaign's ahead of the core's.
    assert_eq!(
        tables.first().map(|t| t.0.as_str()),
        Some("singleplayer_en-us.tlk"),
        "{tables:?}"
    );
    assert!(tables.iter().any(|t| t.0.starts_with("core_")), "{tables:?}");
    // English has no _f tables: a female hero's plain tables are not reversed.
    let female = Strings::build(index, true).expect("strings");
    assert_eq!(female.tables().first().map(|t| t.0.as_str()), Some("core_en-us.tlk"));
}

#[test]
fn an_addins_string_is_found_where_the_addins_are_given() {
    let Some(game) = game() else { return };
    let Some(copies) = std::env::var_os("PARAGON_ADDINS").map(PathBuf::from) else {
        eprintln!("PARAGON_ADDINS is unset: the add-ins' tables are not read, test skipped");
        return;
    };
    let documents = paragon_assets::documents_folder().map(|d| d.join("BioWare").join("Dragon Age"));
    let cache = std::env::temp_dir().join("paragon-index");
    let index = Index::build_with_copies(&game, documents.as_deref(), Some(&cache), Some(&copies)).expect("index");
    let strings = Strings::build(&index, false).expect("strings");
    // An item of an add-in, in the table of its own.
    let found = strings
        .lookup_in(408_419, paragon_assets::TableKind::Any)
        .expect("an add-in's string");
    assert_eq!(found.0, "Cailan's Breastplate");
    assert!(!strings.tables()[found.1].0.starts_with("core_"));
}

/// A placeable whose only shape is a triangle mesh (DAOLib #275, #334 part 2): the bone pile of a decayed body bag is
/// met by a ray and a capsule, each placement is posed apart, and the model is cooked once for both.
#[test]
fn a_mesh_shaped_placeable_is_met_and_cooked_once() {
    let Some(index) = index() else { return };
    let phy = index.read("plc_bonepile_01_0.phy").expect("the bone pile's shapes");
    let mut scene = paragon_assets::Collision::new();
    let a = [10.0f32, 20.0, 5.0];
    let b = [30.0f32, 20.0, 5.0];
    let first = scene
        .add_prop(&phy, &[], a, [0.0, 0.0, 0.0, 1.0])
        .expect("a mesh shape");
    let triangles = scene.triangle_count();
    assert!(triangles > 0, "the mesh's triangles are counted");
    let second = scene
        .add_prop(&phy, &[], b, [0.0, 0.0, 0.0, 1.0])
        .expect("a mesh shape");
    assert_eq!(scene.triangle_count(), triangles, "one cooking for two placements");
    let mask = scene.prop_own_mask(first);
    assert_ne!(mask, 0);
    for (prop, at) in [(first, a), (second, b)] {
        let hit = scene
            .cast([at[0], at[1], at[2] + 3.0], [at[0], at[1], at[2] - 1.0], mask)
            .unwrap_or_else(|| panic!("a ray down the pile at {at:?}"));
        assert_eq!(hit.prop, Some(prop));
        assert!(hit.point[2] > at[2] && hit.point[2] < at[2] + 2.0, "{:?}", hit.point);
    }
    // A walking capsule is stopped by it (the movement queries see the mesh as the ray does) and not by empty ground.
    let wall = scene.sweep_first([a[0] - 3.0, a[1], a[2] + 0.1], 1.0, 0.3, [6.0, 0.0, 0.0], mask, &[]);
    assert!(
        wall.is_some_and(|h| h.t > 0.0 && h.t < 0.5),
        "a capsule walking into the pile: {wall:?}"
    );
    assert!(
        scene
            .sweep_first(
                [a[0] - 3.0, a[1] + 40.0, a[2] + 0.1],
                1.0,
                0.3,
                [6.0, 0.0, 0.0],
                mask,
                &[]
            )
            .is_none()
    );
    assert!(
        scene.cast([50.0, 20.0, 8.0], [50.0, 20.0, 4.0], mask).is_none(),
        "beside both"
    );
    scene.set_prop_enabled(first, false);
    assert!(
        scene
            .cast([a[0], a[1], a[2] + 3.0], [a[0], a[1], a[2] - 1.0], mask)
            .is_none()
    );
}

/// A mesh-shaped placeable blocks the SDK character controller (#334 part 2): plc_shelf_01_0 (a 3 m high mesh box, group
/// Nonwalkable | placeable bit 4) stops a capsule walked into its side, and a capsule walked beside it goes through.
#[test]
fn a_mesh_shaped_placeable_blocks_the_character_controller() {
    let Some(index) = index() else { return };
    let phy = index.read("plc_shelf_01_0.phy").expect("the shelf's shapes");
    let mut scene = paragon_assets::Collision::new();
    let at = [0.0f32, 0.0, 0.0];
    let prop = scene
        .add_prop(&phy, &[], at, [0.0, 0.0, 0.0, 1.0])
        .expect("a mesh shape");
    let mask = scene.prop_own_mask(prop);
    let walk = |scene: &mut paragon_assets::Collision, from: [f32; 3], motion: [f32; 3]| {
        scene
            .move_controller(
                paragon_assets::ControllerMove {
                    centre: from,
                    radius: 0.3,
                    height: 1.0,
                    motion,
                    step_offset: 0.4,
                    contact_offset: 0.01,
                    slope_limit: 0.7,
                    min_distance: 0.001,
                    elapsed: 0.1,
                    mask,
                },
                &[],
            )
            .expect("the controller moves")
    };
    // Find the shelf's side by casting at it, then walk at it from a metre off along the same ray.
    let hit = scene
        .cast([-20.0, 0.0, 1.0], [20.0, 0.0, 1.0], mask)
        .expect("a ray along x meets the shelf");
    let start = [hit.point[0] - 1.5, 0.0, 1.0];
    let blocked = walk(&mut scene, start, [3.0, 0.0, 0.0]);
    assert!(
        blocked.centre[0] < hit.point[0],
        "stopped by the mesh: {:?} against {:?}",
        blocked.centre,
        hit.point
    );
    assert_ne!(blocked.flags & 1, 0, "a side touch: {}", blocked.flags);
    let beside = walk(&mut scene, [start[0], 30.0, 1.0], [3.0, 0.0, 0.0]);
    assert!(
        (beside.centre[0] - (start[0] + 3.0)).abs() < 1e-3,
        "{:?}",
        beside.centre
    );
}

/// A clip's root motion (DAOLib #287): the walk's stop to the pause carries the creature 0.813 m along +y over 1.033 s,
/// turning nothing; the walk's loop has none.
#[test]
fn a_stop_clips_root_motion() {
    let Some(index) = index() else { return };
    let stop = paragon_assets::Gad::parse(&index.read("mh_m.mov_wf_p_lfoot.gad").expect("gad")).expect("parse gad");
    assert!(stop.has_gob_anim());
    assert!((stop.length() - 1.033).abs() < 0.01, "{}", stop.length());
    let travel = stop.travel();
    assert!(travel[0].abs() < 0.05 && (travel[1] - 0.813).abs() < 0.01, "{travel:?}");
    assert!(stop.yaw_degrees().abs() < 1.0);
    let half = stop.position_at(stop.length() / 2.0).expect("a translation key");
    assert!(half[1] > 0.0 && half[1] < 0.813);
    let walk = paragon_assets::Gad::parse(&index.read("mh_m.mov_wf.gad").expect("gad")).expect("parse gad");
    assert!(walk.position_at(0.5).is_none());
}

/// A placeable's shape answers a ray with its model's sound material (the top node's `MMHNodeSoundMaterial`, 6330;
/// `Physics::GetActorSoundMaterial` 0x0081C4F0 for an actor with an owner), not the 0 of a level actor with no record.
#[test]
fn a_placeables_shape_gives_its_models_sound_material() {
    let Some(index) = index() else { return };
    let mut found = Vec::new();
    let types = table_file(index, "placeable_types.gda").expect("placeable_types");
    for row in 0..3000 {
        let Some(name) = table_text(&types, row, "ModelName") else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let (Ok(phy), Ok(mmh)) = (index.read(&format!("{name}.phy")), index.read(&format!("{name}.mmh"))) else {
            continue;
        };
        let mut scene = paragon_assets::Collision::new();
        if scene.add_prop(&phy, &mmh, [0.0; 3], [0.0, 0.0, 0.0, 1.0]).is_none() {
            continue;
        }
        // Down through the model's middle, and across it, whichever meets a shape.
        let hit = scene
            .cast([0.0, 0.0, 50.0], [0.0, 0.0, -50.0], 0x4)
            .or_else(|| scene.cast([-50.0, 0.0, 0.5], [50.0, 0.0, 0.5], 0x4));
        if let Some(h) = hit.filter(|h| h.sound != 0) {
            found.push((name, h.sound));
        }
        if found.len() >= 3 {
            break;
        }
    }
    println!("{found:?}");
    assert!(
        !found.is_empty(),
        "some model of the install carries a nonzero sound material"
    );
}

/// The shaders a technique loads are the install's: `LoadVertexShader` 0x004FE3D0 finds `<name>.fxo`, so every
/// definition of the install is valid with the install's own lookup, as it is where everything loads.
#[test]
fn validate_0x00503240_the_installs_own_shaders_load() {
    let (Some(game), Some(index)) = (game(), index()) else {
        return;
    };
    let materials = paragon_assets::Materials::open(&game).expect("materials.erf");
    let found = |resource: &str| index.has(resource);
    for definition in ["Static.mat", "Character.mat", "Weapon.mat", "Default_Miss01.mat"] {
        assert!(materials.valid(definition, Some(&found)), "{definition}");
        assert!(materials.valid(definition, None), "{definition}");
        let all = materials.semantics(definition, Some(&found)).expect("semantics");
        assert!(all.iter().any(|s| s.valid), "{definition}: {all:?}");
    }
    // The technique that loads is the one chosen where every one is taken to.
    let loaded = materials
        .pass_loaded("Static.mat", "", 0, Some(&found))
        .expect("loaded");
    let all = materials.pass_at("Static.mat", "", 0).expect("all load");
    assert_eq!(
        (loaded.vertex_shader, loaded.pixel_shader),
        (all.vertex_shader, all.pixel_shader)
    );
    // No shader found: no technique loads and no semantic is valid.
    let nothing = |_: &str| false;
    assert!(!materials.valid("Static.mat", Some(&nothing)));
    assert!(materials.pass_loaded("Static.mat", "", 0, Some(&nothing)).is_err());
}

/// Material::Validate 0x00503240 is whether any semantic is valid, and SetMaterialObject 0x004F49B0 takes the default
/// object only for a material with none: Default_Miss01.mat's vertex shader not loading leaves both semantics without a
/// technique, so a material object of it is replaced.
#[test]
fn validate_0x00503240_a_material_with_no_semantic_that_loads_is_not_valid() {
    let Some(game) = game() else { return };
    let materials = paragon_assets::Materials::open(&game).expect("materials.erf");
    let without = |resource: &str| resource != "defaultvertexshader.vsh.fxo";
    assert!(!materials.valid("Default_Miss01.mat", Some(&without)));
    let all = materials
        .semantics("Default_Miss01.mat", Some(&without))
        .expect("semantics");
    assert!(!all.is_empty() && all.iter().all(|s| !s.valid), "{all:?}");
}

/// Material::Validate 0x00503240 and MaterialSemantic::Validate 0x004F6CD0: Weapon.mat's Default semantic does not load
/// without weapon1.psh, and its other semantics do, so the material stays valid (an object of it keeps its material) while
/// the object's own semantic has no technique and draws nothing; `ApplyMaterialDefaults` takes the other semantics'
/// parameters.
#[test]
fn validate_0x00503240_an_invalid_semantic_beside_a_valid_one_keeps_the_material() {
    let Some(game) = game() else { return };
    let materials = paragon_assets::Materials::open(&game).expect("materials.erf");
    let without = |resource: &str| resource != "weapon1.psh.fxo";
    assert!(materials.valid("Weapon.mat", Some(&without)));
    let all = materials.semantics("Weapon.mat", Some(&without)).expect("semantics");
    let state = |name: &str| {
        all.iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("{name}: {all:?}"))
    };
    assert!(!state("Default").valid);
    assert!(state("Default").technique.is_empty());
    assert!(state("Wireframe").valid && state("PSSM").valid);
    assert!(
        materials
            .pass_loaded("Weapon.mat", "Default", 0, Some(&without))
            .is_err()
    );
    assert!(
        materials
            .pass_loaded("Weapon.mat", "Wireframe", 0, Some(&without))
            .is_ok()
    );
}
/// The draw-order program (dadefaultsub): the sky dome's clouds, then the water, then the transparent geometry.
#[test]
fn the_draw_order_puts_the_sky_then_the_water_before_the_transparent_geometry() {
    use paragon_formats::submission_program::attribute;
    let Some(game) = game() else { return };
    let materials = paragon_assets::Materials::open(&game).expect("materials.erf");
    let groups = materials.draw_groups();
    println!("{groups:?}");
    let of = |definition: &str, semantic: &str| materials.draw_group(definition, semantic);
    let transparent = groups
        .iter()
        .position(|g| g == "TransparentGeometry")
        .expect("TransparentGeometry");
    let sky = of("Sky.mat", "").expect("sky in a group");
    let clouds = of("Clouds.mat", "").expect("clouds in a group");
    let water = of("Water.mat", "").expect("water in a group");
    println!("sky {sky}, clouds {clouds}, water {water}, transparent {transparent}");
    assert_eq!(sky, clouds, "{groups:?}");
    assert!(sky < water && water < transparent, "{groups:?}");

    let group_named = |id: &str| groups.iter().position(|g| g == id).unwrap_or_else(|| panic!("{id}"));
    let pre_emitter = group_named("PreEmitterFadeoutGeometry");
    let fadeout = group_named("FadeoutGeometry");
    let fadeout2 = group_named("FadeoutGeometry2");
    let occluder = group_named("Occluder");
    for (mat, sem) in [("Character.mat", ""), ("Prop.mat", ""), ("Static.mat", "")] {
        assert_eq!(
            materials.draw_group_with_attributes(mat, sem, attribute::FADEOUT_OBJECT),
            Some(fadeout),
            "{mat} under fadeoutobject"
        );
        assert_eq!(
            materials.draw_group_with_attributes(mat, sem, attribute::FADEOUT_OBJECT | attribute::FADEOUT_PRE_EMITTER),
            Some(pre_emitter),
            "{mat} under corpse fadeoutpreemitter"
        );
    }
    assert_eq!(
        materials.draw_group_with_attributes("HairAlpha.mat", "", attribute::FADEOUT_OBJECT),
        Some(fadeout2),
        "multipassHair under fadeoutobject routes to FadeoutGeometry2"
    );
    assert_eq!(
        materials.draw_group_with_attributes("Static.mat", "", attribute::LOD_FADE),
        Some(transparent),
        "LODFade routes to TransparentGeometry"
    );
    assert_eq!(
        materials.draw_group_with_attributes("Static.mat", "", attribute::OCCLUDER),
        Some(occluder),
        "occluder routes to Occluder"
    );
    for mat in ["Terrain.mat", "Static.mat", "HairAlpha.mat", "Vista.mat"] {
        assert_eq!(
            materials.draw_group_with_attributes(mat, "", attribute::HIDDEN),
            None,
            "{mat} under hidden enters no group in dadefaultsub"
        );
    }
    assert_eq!(
        materials.draw_group_with_attributes("Character.mat", "", attribute::FADEOUT_OBJECT | attribute::HIDDEN),
        None,
        "faded character under hidden is excluded by FadeoutGeometry"
    );
}

/// Clouds.sta over DefaultState.sta: SRCALPHA over INVSRCALPHA blended, no culling, depth not written.
#[test]
fn a_pass_states_values_are_its_file_over_the_defaults() {
    let Some(game) = game() else { return };
    let materials = paragon_assets::Materials::open(&game).expect("materials.erf");
    let state = materials.state("Clouds.sta").expect("Clouds.sta");
    // sta::DeviceState: 11 AlphaBlendEnable, 5 SrcBlend, 6 DestBlend, 7 CullMode, 3 ZWriteEnable, 32 ColorWriteMask.
    // sta::DeviceValue: 12 BlendSrcAlpha, 13 BlendInvSrcAlpha, 23 CullNone.
    assert_eq!(state.device[11], Some(1));
    assert_eq!((state.device[5], state.device[6]), (Some(12), Some(13)));
    assert_eq!(state.device[7], Some(23));
    assert_eq!(state.device[3], Some(0));
    assert_eq!(
        state.device[32],
        Some(15),
        "the colour write mask is DefaultState.sta's"
    );
    assert!(materials.state("NoSuchState.sta").is_none());
}

/// Each texture's sampler in its pass (MaterialPass::ResolveParameters 0x00505150, MaterialState::ApplyState 0x004FBFF0):
/// Static.mat's normal map at its written Stage 2, its lightmap at the register Static1.psh gives smpLightmap, which the
/// pass's state clamps by that name; Sky.mat's CelestialBody bordered by Sky.sta's smpCelestialBody in transparent black.
/// A parameter that is not a texture has no sampler.
#[test]
fn a_texture_takes_its_passs_sampler_at_the_unit_its_shader_binds() {
    let Some(game) = game() else { return };
    let materials = paragon_assets::Materials::open(&game).expect("materials.erf");
    // sta::SamplerType: 0 AddressU, 1 AddressV, 11 BorderColor; sta::SamplerValue: 2 TEXADD_CLAMP, 3 TEXADD_BORDER.
    let sampler = |pass: &paragon_assets::Pass, name: &str| {
        let found = pass.parameters.iter().find(|p| p.name.eq_ignore_ascii_case(name));
        found.unwrap_or_else(|| panic!("{name} in {pass:?}")).sampler
    };
    let statics = materials.pass("Static.mat", "").expect("Static.mat's default pass");
    println!("{} {}", statics.pixel_shader, statics.state);
    assert_eq!(sampler(&statics, "mml_tNormalMap").expect("sampled").unit, 2);
    let lightmap = sampler(&statics, "mml_tLightmap").expect("the lightmap is sampled");
    assert_eq!((lightmap.states[0], lightmap.states[1]), (Some(2), Some(2)));
    assert_eq!(sampler(&statics, "mml_vTintColor"), None);
    let sky = materials.pass("Sky.mat", "").expect("Sky.mat's pass");
    let disc = sampler(&sky, "CelestialBody").expect("the disc is sampled");
    assert_eq!((disc.states[0], disc.states[1]), (Some(3), Some(3)));
    assert_eq!(disc.states[11], Some(0));
}

/// ApplyMaterialDefaults fills a name from every pass of every semantic: HairAlpha.mat's first pass has no
/// mml_vHairParameters, a later one does, and an object leaving it out holds that value.
#[test]
fn an_unset_parameter_comes_from_any_pass_of_the_definition() {
    let Some(game) = game() else { return };
    let materials = paragon_assets::Materials::open(&game).expect("materials.erf");
    let pass = materials.pass("HairAlpha.mat", "").expect("hair's default pass");
    let hair = pass
        .parameters
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case("mml_vHairParameters"))
        .expect("the hair parameters are listed");
    assert_eq!(hair.unset, "1 200 30 10");
    assert!(materials.has_definition("HairAlpha.mat"));
    assert!(!materials.has_definition("NoSuchMaterial.mat"));
    // A material the install lacks is drawn as Default_Missing.mat (0x004F845A).
    let missing = materials
        .pass("NoSuchMaterial.mat", "")
        .expect("the missing material's pass");
    let default = materials.pass("Default_Missing.mat", "").expect("Default_Missing.mat");
    assert_eq!(missing.pixel_shader, default.pixel_shader);
}

#[test]
fn an_effect_meshs_variation_tint() {
    let Some(index) = index() else { return };
    // The aura's two rings take the effect's tint (MMHUseVariationTint, Object::SetTint 0x00546700); the plain model's
    // meshes do not.
    let flagged = |file: &str| {
        let model = Model::parse(&index.read(file).expect("mmh")).expect("parse mmh");
        model
            .nodes()
            .iter()
            .filter(|n| n.mesh.as_ref().is_some_and(|m| m.use_variation_tint))
            .count()
    };
    assert_eq!(flagged("fxa_aura_p.mmh"), 2);
    assert_eq!(flagged("fxa_aura_c.mmh"), 2);
    assert_eq!(flagged("fxa_met_shrd_p.mmh"), 1);
}

/// A creature's walk loops by its clip node's flag, and an appearance can be taken by the creature made with it
/// (`IsLooping` 0x00813CA0, `SETAPPEARANCETYPE` 0x00674C80).
#[test]
fn a_run_loops_and_an_appearance_takes_itself() {
    let Some(index) = index() else { return };
    let flags = index.anim_clip_flags(1, 1, 70).expect("trees").expect("a run clip");
    assert_eq!(flags & 1, 0, "the run plays on");
    assert_eq!(index.model_takes_appearance(1, 1), Some(true));
}

/// A creature plays a row's own clip, or where its trees lack the row the clip of its Replacement taken once, never a
/// replacement's replacement (`CCObject::Play` 0x0069B3D0 over `GetAnimReplacement` 0x005CA6E0).
#[test]
fn a_missing_row_plays_its_replacement_once() {
    let Some(index) = index() else { return };
    // anim_base, worksheet 0, merged as the game's table store merges it (paragon-formats).
    let listing = index.listed_files(".gda").expect("the tables' listing");
    let store =
        paragon_formats::m2da::Store::load(&listing, |name: &str| table_file(index, name).map(std::sync::Arc::new));
    let anim_base = store.find_table(0).expect("anim_base");
    let replacement = |row: i32| anim_base.int_by_id(row & 0xffff, gda::hash("Replacement")).unwrap_or(0);
    let mut fell_back = 0;
    for row in 1..1200 {
        let exact = index.anim_clip_exact(1, 1, row);
        let played = index.anim_clip(1, 1, row);
        if let Some(own) = &exact {
            assert_eq!(played.as_deref(), Some(own.as_str()), "row {row} has its own clip");
        } else {
            let wanted = (replacement(row) != 0)
                .then(|| index.anim_clip_exact(1, 1, replacement(row)))
                .flatten();
            assert_eq!(played, wanted, "row {row} plays its replacement once");
            fell_back += usize::from(played.is_some());
        }
    }
    assert!(fell_back > 0, "some row of the humanoid falls back");
}

/// Each add-in record the credits' entries walk (0x0064D7A0) has a name.
#[test]
fn each_add_in_record_is_named() {
    let Some(index) = index() else { return };
    let records = index.addins();
    assert!(
        records.iter().all(|r| !r.name.is_empty()),
        "an item with no name: {records:?}"
    );
}

/// An add-in's title is its Title's text in the game's language, en-us's here, as `AddInRecord::GetLocalizedText`
/// (0x005EDEE0) gives the credits' list (0x0064D9D1), and never the DefaultText; one with no text in the language has none.
#[test]
fn an_add_ins_title_is_its_text_in_the_language() {
    let Some(game) = game() else { return };
    let documents = std::env::temp_dir().join(format!("paragon-addin-titles-{}", std::process::id()));
    std::fs::create_dir_all(documents.join("Settings")).unwrap();
    std::fs::write(
        documents.join("Settings").join("AddIns.xml"),
        concat!(
            "<AddInsList>\n",
            "<AddInItem UID=\"DAO_PRC_CP_1\" Name=\"Test_A\" Enabled=\"0\" Format=\"1\" Priority=\"1\">\n",
            "<Title DefaultText=\"Default A\"><en-us>English A</en-us><de-de>Deutsch A</de-de></Title><Type>1</Type>\n",
            "</AddInItem>\n",
            "<AddInItem UID=\"DAO_PRC_CP_2\" Name=\"Test_B\" Enabled=\"0\" Format=\"1\" Priority=\"2\">\n",
            "<Title DefaultText=\"Default B\"><de-de>Deutsch B</de-de></Title><Type>1</Type>\n",
            "</AddInItem>\n",
            "</AddInsList>\n"
        ),
    )
    .unwrap();
    let cache = std::env::temp_dir().join("paragon-index");
    let index = Index::build(&game, Some(&documents), Some(&cache)).expect("index");
    let titles: Vec<(String, String)> = index.addins().into_iter().map(|r| (r.name, r.title)).collect();
    std::fs::remove_dir_all(&documents).unwrap();
    assert_eq!(
        titles,
        [
            ("DAO_PRC_CP_1".to_owned(), "English A".to_owned()),
            ("DAO_PRC_CP_2".to_owned(), String::new())
        ]
    );
}

/// Placeables of the install whose shapes are all primitives under one node (one actor: `ObjectNode::CreatePhysicsActors`
/// 0x0055E310 makes one per node) and carry at least two different masks, with their shapes: the ones whose groups masks
/// an OR can tell apart from any single shape's.
fn placeables_of_mixed_masks(
    index: &Index,
    wanted: usize,
) -> Vec<(String, Vec<u8>, Vec<paragon_assets::PhysicsShape>)> {
    let mut names: Vec<String> = index
        .names()
        .filter(|n| n.starts_with("plc_") && n.ends_with(".phy"))
        .collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|name| {
            let phy = index.read(&name).ok()?;
            let shapes = paragon_assets::physics_shapes(&phy);
            let primitive = shapes.iter().all(|s| s.kind != paragon_assets::ShapeKind::Other);
            let mixed = shapes.iter().any(|s| s.mask != shapes[0].mask);
            let one_node = shapes.iter().all(|s| s.node == shapes[0].node);
            (!shapes.is_empty() && primitive && mixed && one_node).then_some((name, phy, shapes))
        })
        .take(wanted)
        .collect()
}

/// `PhysicsActor::GetGroupsMask` 0x0081E6C0: the OR of bits0 of every shape's groups mask, over all the actor's shapes,
/// and bits0 alone (the first dword of each shape's NxGroupsMask, 0x0081E755). A placeable whose shapes have different
/// masks gives each of their bits and no other.
#[test]
fn physics_actor_get_groups_mask_ors_every_shapes_bits0() {
    let Some(index) = index() else { return };
    let found = placeables_of_mixed_masks(index, 12);
    assert!(!found.is_empty(), "the install has placeables of mixed masks");
    for (name, phy, shapes) in found {
        let mut scene = paragon_assets::Collision::new();
        let prop = scene
            .add_prop(&phy, &[], [0.0; 3], [0.0, 0.0, 0.0, 1.0])
            .unwrap_or_else(|| panic!("{name}'s shapes"));
        let or = shapes.iter().fold(0, |m, s| m | s.mask);
        let mask = scene.prop_own_mask(prop);
        assert_eq!(mask, or, "{name}: {shapes:?}");
    }
}

/// `PhysicsActor::GetGroupsMask` 0x0081E6C0 only reads: asking it twice gives the same, and the shapes keep their own
/// masks, so a capsule of the masks it answers still meets the placeable after.
#[test]
fn physics_actor_get_groups_mask_changes_no_shape() {
    let Some(index) = index() else { return };
    let phy = index.read("plc_fadob04_0.phy").expect("the scarecrow's shapes");
    let mut scene = paragon_assets::Collision::new();
    let at = [0.0f32, 0.0, 0.0];
    let prop = scene.add_prop(&phy, &[], at, [0.0, 0.0, 0.0, 1.0]).expect("shapes");
    let first = scene.prop_own_mask(prop);
    assert_ne!(first, 0);
    assert_eq!(scene.prop_own_mask(prop), first);
    assert!(
        scene.overlaps_capsule(at, 0.02, 0.0, 0.5, first),
        "the shapes still met by their own masks"
    );
}

/// The door's use of `PhysicsActor::GetGroupsMask` 0x0081E6C0: the one actor's OR of its shapes' own masks is kept at
/// the placeable's +0x6D8, so a mask written over every shape after (`PhysicsActor::SetGroupsMask` 0x0081E5F0, an open
/// door's 1) leaves the kept OR as it was, and writing that OR back makes the shapes met by it again.
#[test]
fn physics_actor_get_groups_mask_is_kept_across_a_written_mask() {
    let Some(index) = index() else { return };
    let phy = index.read("plc_fadob04_0.phy").expect("the scarecrow's shapes");
    let mut scene = paragon_assets::Collision::new();
    let at = [0.0f32, 0.0, 0.0];
    let prop = scene.add_prop(&phy, &[], at, [0.0, 0.0, 0.0, 1.0]).expect("shapes");
    let own = scene.prop_own_mask(prop);
    scene.set_prop_mask(prop, Some(1));
    assert_eq!(scene.prop_own_mask(prop), own);
    assert!(
        !scene.overlaps_capsule(at, 0.02, 0.0, 0.5, own & !1),
        "the written mask stands on every shape"
    );
    scene.set_prop_mask(prop, Some(own));
    assert!(scene.overlaps_capsule(at, 0.02, 0.0, 0.5, own));
}

/// A placeable's `.phy` and `.mmh`, with its physics object's actors' masks in the order the object holds them.
struct ActorMasks {
    name: String,
    phy: Vec<u8>,
    mmh: Vec<u8>,
    actors: Vec<u32>,
}

/// The model's nodes in the order their actors are made: each node's children (in the model's order) before the node
/// (`ObjectNode::CreatePhysicsActors` 0x0055E310 asks the children's slot 0x54 first, then makes its own through
/// `PhysicsObject::CreateActor` 0x00839DA0, which appends it).
fn actor_order(nodes: &[paragon_assets::Node]) -> Vec<usize> {
    fn visit(children: &[Vec<usize>], at: usize, out: &mut Vec<usize>) {
        for &child in &children[at] {
            visit(children, child, out);
        }
        out.push(at);
    }
    let mut children = vec![Vec::new(); nodes.len()];
    let mut tops = Vec::new();
    for (at, node) in nodes.iter().enumerate() {
        match node.parent {
            Some(parent) if parent < at => children[parent].push(at),
            _ => tops.push(at),
        }
    }
    let mut out = Vec::new();
    for top in tops {
        visit(&children, top, &mut out);
    }
    out
}

/// Placeables of the install whose shapes are all primitives, each under the one node of its name their model has: one
/// actor per node holding shapes, its mask the OR of their bits0 (`PhysicsActor::GetGroupsMask` 0x0081E6C0), in [`actor_order`].
fn placeables_by_actor(index: &Index) -> Vec<ActorMasks> {
    let mut names: Vec<String> = index
        .names()
        .filter(|n| n.starts_with("plc_") && n.ends_with(".phy"))
        .collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|name| {
            let phy = index.read(&name).ok()?;
            let shapes = paragon_assets::physics_shapes(&phy);
            if shapes.is_empty() || shapes.iter().any(|s| s.kind == paragon_assets::ShapeKind::Other) {
                return None;
            }
            let mmh = index.read(&name.replace(".phy", ".mmh")).ok()?;
            let nodes = Model::parse(&mmh).ok()?.nodes();
            let held = |node: &paragon_assets::Node| shapes.iter().any(|s| s.node == node.name);
            if !shapes
                .iter()
                .all(|s| nodes.iter().filter(|n| n.name == s.node).count() == 1)
            {
                return None;
            }
            let actors = actor_order(&nodes)
                .into_iter()
                .map(|at| &nodes[at])
                .filter(|node| held(node))
                .map(|node| shapes.iter().filter(|s| s.node == node.name).fold(0, |m, s| m | s.mask))
                .collect();
            Some(ActorMasks { name, phy, mmh, actors })
        })
        .collect()
}

/// `PhysicsObject::GetGroupsMask` 0x00839080: the mask of the first of the object's actors whose own is not 0
/// (0x008390C8-0x008390CA), the actors asked from index 0 up (0x008390CC-0x008390D1).
#[test]
fn physics_object_get_groups_mask_is_the_first_actors_mask_not_zero() {
    let Some(index) = index() else { return };
    let placeables = placeables_by_actor(index);
    assert!(
        placeables
            .iter()
            .any(|p| p.actors.iter().filter(|&&m| m != 0).count() >= 2),
        "the install has placeables of two actors with masks"
    );
    for p in placeables {
        let first = p.actors.iter().copied().find(|&m| m != 0).unwrap_or(0);
        assert_eq!(
            paragon_assets::physics_object_get_groups_mask(&p.phy, &p.mmh),
            first,
            "{}: {:x?}",
            p.name,
            p.actors
        );
    }
}

/// `PhysicsObject::GetGroupsMask` 0x00839080 stops at the first actor of a mask (0x008390CA), each node's children's
/// actors before its own (0x0055E310): where two actors' masks are not 0 and differ, the answer is the earlier actor's
/// alone, and no bit only a later actor has shows in it (not the OR, `GetCombinedGroupsMask` 0x008390E0).
#[test]
fn physics_object_get_groups_mask_takes_the_earlier_actor_alone() {
    let Some(index) = index() else { return };
    for p in placeables_by_actor(index) {
        let masks: Vec<u32> = p.actors.iter().copied().filter(|&m| m != 0).collect();
        let Some(&first) = masks.first() else { continue };
        if masks.iter().all(|&m| m == first) {
            continue;
        }
        let mask = paragon_assets::physics_object_get_groups_mask(&p.phy, &p.mmh);
        assert_eq!(mask, first, "{}: {:x?}", p.name, p.actors);
        let later = masks[1..].iter().fold(0, |m, &s| m | s);
        assert_eq!(mask & later & !first, 0, "{}: a later actor's bit", p.name);
    }
}

/// `PhysicsObject::GetGroupsMask` 0x00839080 passes over an actor whose mask is 0 (0x008390CA falls through to the
/// next index): it neither ends the search nor adds to the answer; actors all of mask 0 give 0 (0x008390D1 leaves with
/// the last 0).
#[test]
fn physics_object_get_groups_mask_skips_actors_of_mask_zero() {
    let Some(index) = index() else { return };
    for p in placeables_by_actor(index) {
        let mask = paragon_assets::physics_object_get_groups_mask(&p.phy, &p.mmh);
        match p.actors.iter().position(|&m| m != 0) {
            None => assert_eq!(mask, 0, "{}: no actor of a mask", p.name),
            Some(at) => assert_eq!(mask, p.actors[at], "{}: past {at} actors of mask 0", p.name),
        }
    }
}

/// `PhysicsObject::GetGroupsMask` 0x00839080 answers one actor's own mask, the OR of the bits0 of the shapes under that
/// actor's node alone (`PhysicsActor::GetGroupsMask` 0x0081E6C0): the answer is the OR of one node's shapes, and where
/// the shapes under the other nodes have bits those lack, it is less than the OR of every shape of the model.
#[test]
fn physics_object_get_groups_mask_is_one_actors_shapes_alone() {
    let Some(index) = index() else { return };
    let mut less = 0;
    for p in placeables_by_actor(index) {
        let mask = paragon_assets::physics_object_get_groups_mask(&p.phy, &p.mmh);
        if mask == 0 {
            continue;
        }
        let shapes = paragon_assets::physics_shapes(&p.phy);
        let of_node = |node: &str| shapes.iter().filter(|s| s.node == node).fold(0, |m, s| m | s.mask);
        assert!(
            shapes.iter().any(|s| of_node(&s.node) == mask),
            "{}: {mask:#x} is no one node's shapes' OR",
            p.name
        );
        if shapes.iter().fold(0, |m, s| m | s.mask) != mask {
            less += 1;
        }
    }
    assert!(less > 0, "the install has placeables whose nodes' masks differ");
}

/// `PhysicsObject::GetGroupsMask` 0x00839080 only reads: asked twice it answers the same, the shapes keep their own
/// masks, and what was kept of it (the placeable's +0x6D8) is as it was after a mask is written over every shape of
/// the scene's placeable (`PhysicsActor::SetGroupsMask` 0x0081E5F0, an open door's 1), which the kept one then
/// restores.
#[test]
fn physics_object_get_groups_mask_changes_nothing() {
    let Some(index) = index() else { return };
    let placeables = placeables_by_actor(index);
    let p = placeables
        .iter()
        .find(|p| p.actors.len() >= 2 && p.actors.iter().any(|&m| m != 0))
        .expect("a placeable of two actors with a mask");
    let mut scene = paragon_assets::Collision::new();
    let prop = scene
        .add_prop(&p.phy, &p.mmh, [0.0; 3], [0.0, 0.0, 0.0, 1.0])
        .expect("shapes");
    let own: Vec<u32> = paragon_assets::physics_shapes(&p.phy).iter().map(|s| s.mask).collect();
    let mask = paragon_assets::physics_object_get_groups_mask(&p.phy, &p.mmh);
    assert_ne!(mask, 0, "{}", p.name);
    assert_eq!(paragon_assets::physics_object_get_groups_mask(&p.phy, &p.mmh), mask);
    let after: Vec<u32> = paragon_assets::physics_shapes(&p.phy).iter().map(|s| s.mask).collect();
    assert_eq!(after, own, "{}: the shapes' own masks", p.name);
    scene.set_prop_mask(prop, Some(1));
    assert_eq!(paragon_assets::physics_object_get_groups_mask(&p.phy, &p.mmh), mask);
    scene.set_prop_mask(prop, Some(mask));
}

/// The scarecrow of the Harrowing (`plc_fadob04_0.phy`, solid shapes) and the shelf (`plc_shelf_01_0.phy`, a triangle
/// mesh), each placed in one scene, with the OR of their own masks and the lowest bit neither has.
struct MaskScene {
    scene: paragon_assets::Collision,
    scarecrow: (u32, [f32; 3]),
    shelf: u32,
    own: u32,
    bit: u32,
}

fn mask_scene() -> Option<MaskScene> {
    let index = index()?;
    let mut scene = paragon_assets::Collision::new();
    let at = [126.83f32, 72.42, 19.16];
    let phy = index.read("plc_fadob04_0.phy").expect("the scarecrow's shapes");
    let scarecrow = scene.add_prop(&phy, &[], at, [0.0, 0.0, 0.0, 1.0]).expect("shapes");
    let phy = index.read("plc_shelf_01_0.phy").expect("the shelf's shapes");
    let shelf = scene
        .add_prop(&phy, &[], [0.0; 3], [0.0, 0.0, 0.0, 1.0])
        .expect("a mesh shape");
    let own = scene.prop_own_mask(scarecrow) | scene.prop_own_mask(shelf);
    assert_ne!(own, 0);
    let bit = 1u32 << (!own).trailing_zeros();
    Some(MaskScene {
        scene,
        scarecrow: (scarecrow, at),
        shelf,
        own,
        bit,
    })
}

impl MaskScene {
    /// Whether a query under `mask` meets the scarecrow: a pin-thin capsule up its middle, inside a solid box.
    fn scarecrow_meets(&self, mask: u32) -> bool {
        self.scene.overlaps_capsule(self.scarecrow.1, 0.02, 0.0, 0.5, mask)
    }

    /// Whether a ray along x a metre up meets the shelf's mesh.
    fn shelf_meets(&self, mask: u32) -> bool {
        self.scene
            .cast([-20.0, 0.0, 1.0], [20.0, 0.0, 1.0], mask)
            .is_some_and(|h| h.prop == Some(self.shelf))
    }
}

/// `PhysicsActor::SetGroupsMask` (0x0081E5F0) writes the mask over every shape of every actor the placeable holds (slots 0x4C
/// and 0x50 of each actor, slot 0x8C of each shape): its solids and its meshes alike leave the masks they had and meet what
/// the written one meets.
#[test]
fn set_groups_mask_writes_every_shape_of_a_placeable() {
    let Some(mut s) = mask_scene() else { return };
    assert!(
        s.scarecrow_meets(s.own) && s.shelf_meets(s.own),
        "their own masks first"
    );
    s.scene.set_prop_mask(s.scarecrow.0, Some(s.bit));
    s.scene.set_prop_mask(s.shelf, Some(s.bit));
    assert!(!s.scarecrow_meets(s.own), "the solids no longer have their own");
    assert!(!s.shelf_meets(s.own), "the mesh no longer has its own");
    assert!(s.scarecrow_meets(s.bit) && s.shelf_meets(s.bit));
}

/// 0x0081E676-0x0081E689: each shape is given {mask, 0, 0, 0}, the mask alone, not ORed with the shape's own: a bit no shape
/// had is met, and the shapes' own bits are not.
#[test]
fn set_groups_mask_gives_the_mask_alone_not_combined_with_the_shapes_own() {
    let Some(mut s) = mask_scene() else { return };
    assert!(!s.scarecrow_meets(s.bit), "a bit the scarecrow's shapes lack");
    s.scene.set_prop_mask(s.scarecrow.0, Some(s.bit));
    assert!(s.scarecrow_meets(s.bit));
    assert!(!s.scarecrow_meets(s.own & !s.bit), "none of its own bits kept");
}

/// A later write replaces an earlier one; the shapes go back to their own only by writing them (a blocking door's OR of its
/// shapes' masks, +0x6D8, `CCPlaceable::SetCollisionBlocking` 0x0074D350).
#[test]
fn set_groups_mask_last_write_wins_and_the_own_mask_is_written_back() {
    let Some(mut s) = mask_scene() else { return };
    let other = 1u32 << (!(s.own | s.bit)).trailing_zeros();
    s.scene.set_prop_mask(s.scarecrow.0, Some(s.bit));
    s.scene.set_prop_mask(s.scarecrow.0, Some(other));
    assert!(!s.scarecrow_meets(s.bit), "the first write is gone");
    assert!(s.scarecrow_meets(other));
    let own = s.scene.prop_own_mask(s.scarecrow.0);
    s.scene.set_prop_mask(s.scarecrow.0, Some(own));
    assert!(s.scarecrow_meets(own) && !s.scarecrow_meets(other));
}

/// The write reaches only the actors the physics actor holds (+0x10 to +0x14; none at all with an empty array, 0x0081E605):
/// another placeable's shapes keep their masks.
#[test]
fn set_groups_mask_leaves_other_placeables_shapes_alone() {
    let Some(mut s) = mask_scene() else { return };
    s.scene.set_prop_mask(s.scarecrow.0, Some(s.bit));
    assert!(s.shelf_meets(s.own), "the shelf keeps its own");
    assert!(!s.shelf_meets(s.bit));
}

/// `ModelAnimation::BindTracks` (0x008164C0) performs an ordered merge-join of exact UTF-16 names (`wcscmp`) between
/// a clip's `.ani` channels and a model's `.mmh` `xprt` export slots (`BuildExportValues` 0x005665B0 skips slots with
/// `controller_index == u32::MAX`). Across the entire shipped install, every `.ani` clip and every `.mmh` model stores
/// lowercase names in non-decreasing UTF-16 order (and valid `.mmh` export slots are strictly ascending with no
/// duplicates), so Paragon's lowercased hash binding (`creature/anim.rs` `target_of`) produces identical bone bindings
/// on all shipped assets (#483).
#[test]
fn shipped_clips_and_model_exports_are_lowercase_and_sorted_for_bind_tracks() {
    let Some(index) = index() else { return };

    let anis = index.listed_files("ani").expect("list ani");
    assert!(!anis.is_empty(), "shipped install has animation clips");
    for file in &anis {
        let Ok(bytes) = index.read(file) else { continue };
        let Ok(clip) = paragon_formats::clip::read(&bytes) else {
            continue;
        };
        for (i, ch) in clip.channels.iter().enumerate() {
            assert!(
                !ch.name.chars().any(char::is_uppercase),
                "{file}: uppercase channel name {:?}",
                ch.name
            );
            if i > 0 {
                let prev = &clip.channels[i - 1];
                let ord = prev.name.encode_utf16().cmp(ch.name.encode_utf16());
                assert_ne!(
                    ord,
                    std::cmp::Ordering::Greater,
                    "{file}: channel[{i}] {:?} out of UTF-16 order after {:?}",
                    ch.name,
                    prev.name
                );
                if ord == std::cmp::Ordering::Equal {
                    assert!(
                        file.to_ascii_lowercase().starts_with("fx"),
                        "{file}: non-VFX duplicate channel {:?}",
                        ch.name
                    );
                }
            }
        }
    }

    let mmhs = index.listed_files("mmh").expect("list mmh");
    assert!(!mmhs.is_empty(), "shipped install has model hierarchies");
    for file in &mmhs {
        let Ok(bytes) = index.read(file) else { continue };
        let Ok(h) = paragon_formats::model::read(&bytes) else {
            continue;
        };
        let mut valid_slots: Vec<(u32, &str)> = Vec::new();
        for node in &h.nodes {
            for export in &node.exports {
                assert!(
                    !export.name.chars().any(char::is_uppercase),
                    "{file}: uppercase export name {:?}",
                    export.name
                );
                if export.controller_index != u32::MAX {
                    valid_slots.push((export.controller_index, export.name.as_str()));
                }
            }
        }
        valid_slots.sort_by_key(|&(slot, _)| slot);
        for pair in valid_slots.windows(2) {
            assert_ne!(pair[0].0, pair[1].0, "{file}: duplicate export slot {}", pair[0].0);
            assert_ne!(
                pair[0].1.encode_utf16().cmp(pair[1].1.encode_utf16()),
                std::cmp::Ordering::Greater,
                "{file}: export slot {} ({:?}) out of UTF-16 order before slot {} ({:?})",
                pair[0].0,
                pair[0].1,
                pair[1].0,
                pair[1].1
            );
        }
    }
}

#[test]
fn ost100d_chunk_tiles_pair_fine_only_placements_and_shipped_states_carry_stencil() {
    let Some(game) = game() else { return };
    let Some(index) = index() else { return };
    let materials = paragon_assets::Materials::open(&game).expect("open materials.erf");

    // Stencil device states (19..=26) in real shipped states.erf files.
    let character = materials.state("Character.sta").expect("Character.sta");
    assert_eq!(character.device[19], Some(1));
    assert_eq!(character.device[22], Some(41)); // STENCILOP_INCRSAT
    assert_eq!(character.device[23], Some(33)); // CMP_ALWAYS

    let static_opaque = materials.state("DAMshOpqe1S.sta").expect("DAMshOpqe1S.sta");
    assert_eq!(static_opaque.device[19], Some(1));
    assert_eq!(static_opaque.device[22], Some(39)); // STENCILOP_ZERO

    let highlight = materials.state("CharHighlight.sta").expect("CharHighlight.sta");
    assert_eq!(highlight.device[19], Some(1));
    assert_eq!(highlight.device[23], Some(28)); // CMP_EQUAL
    assert_eq!(highlight.device[24], Some(0)); // DS_STENCILREF = 0

    // Chunked exterior terrain level ost100d: parallel <chunk>_0.rml / <chunk>_1.rml placement lists.
    let mut fine_only = 0usize;
    let mut coarse_only = 0usize;
    for name in index
        .names()
        .filter(|n| n.starts_with("ost100d_") && n.ends_with("_0.rml"))
    {
        let stem = name.strip_suffix("_0.rml").unwrap();
        let Ok(coarse_bytes) = index.read(&format!("{stem}_1.rml")) else {
            continue;
        };
        let fine_room = Room::parse(&index.read(&name).expect("fine rml")).expect("parse fine rml");
        let coarse_room = Room::parse(&coarse_bytes).expect("parse coarse rml");
        let fine_models = fine_room.models();
        let coarse_models = coarse_room.models();
        assert_eq!(fine_models.len(), coarse_models.len(), "{name}");
        for (f, c) in fine_models.iter().zip(&coarse_models) {
            match (!f.file.is_empty(), !c.file.is_empty()) {
                (true, false) => {
                    fine_only += 1;
                    assert!(f.bounds_center.is_some(), "{name} fine-only model has bounds center");
                    assert!(f.bounds_radius >= 0.0);
                }
                (false, true) => coarse_only += 1,
                _ => {}
            }
        }
    }
    assert_eq!(fine_only, 166);
    assert_eq!(coarse_only, 0);
}

fn level_controller(centre: [f32; 3], dx: f32, dy: f32) -> paragon_assets::ControllerMove {
    paragon_assets::ControllerMove {
        centre,
        radius: 0.21,
        height: 0.98,
        motion: [dx, dy, -9.81],
        step_offset: 0.5,
        contact_offset: 0.1,
        slope_limit: 0.500_001_7,
        min_distance: 0.001,
        elapsed: dx.hypot(dy) / 5.0,
        mask: paragon_formats::collision::PLACEMENT_MASK,
    }
}

fn installed_collision(level: &str) -> Option<paragon_assets::Collision> {
    let index = index()?;
    let grid = paragon_assets::Grid::parse(&index.read(&format!("{level}.arl")).unwrap()).unwrap();
    let mut scene = paragon_assets::Collision::new();
    let opf = index.read(&format!("{level}.opf")).ok();
    scene.add_level(opf.as_deref().unwrap_or(&grid.collision)).unwrap();
    Some(scene)
}

#[test]
fn ortan_floor_clutter_crosses_in_both_directions_without_stalling() {
    let Some(mut scene) = installed_collision("orz702d") else {
        return;
    };
    for (actor, x, y, floor, ux, uy) in [
        (427, 1.25181, -61.73307, -19.97176, 0.42262, 0.90631),
        (433, 41.995, -86.08183, -20.03276, -0.92388, 0.38268),
    ] {
        for sign in [-1., 1.] {
            let (dx, dy) = (sign * ux, sign * uy);
            for pace in [0.025_f32, 0.05, 0.1, 0.2] {
                let z = floor + 0.8;
                let mut centre = [x - dx * 0.8, y - dy * 0.8, z];
                let mut peak = z;
                for _ in 0..(1.6 / pace).round() as usize {
                    let prev = centre;
                    centre = scene
                        .move_controller(level_controller(centre, dx * pace, dy * pace), &[])
                        .unwrap()
                        .centre;
                    let progress = (centre[0] - prev[0]) * dx + (centre[1] - prev[1]) * dy;
                    assert!(progress > pace * 0.5, "{actor} {sign} {pace}: {prev:?} -> {centre:?}");
                    peak = peak.max(centre[2]);
                }
                assert!(
                    (centre[0] - x) * dx + (centre[1] - y) * dy > 0.6
                        && (centre[2] - z).abs() < 0.04
                        && peak > z + 0.2
                        && peak < z + 0.5,
                    "{actor} {sign} {pace}: {centre:?} peak {peak}"
                );
            }
        }
    }
}

/// The Spoiled Princess's taproom (lak103d). Its tables (a box whose top is 0.72 m over the floor, a capsule lying
/// 1.04 m high) and its cooking spit (a capsule lying across its stand 1.05 m high, four spheres at its feet) rise
/// above the capsule's 0.5 m step: walked into, each stops the capsule on the floor, and a sideways push slides it
/// along. The hearth's slab (actor 40's lower box, 0.29 m over the floor) is within the step and is climbed, though its
/// mask says Nonwalkable (0x81002020): the exe's controller move reads no mask (`CCCreature::UpdateController`
/// 0x006B6880, NxCharacter's tests of the touch alone; DAOLib dev/PATHFINDING.md, "moveCharacter"). No walk leads onto
/// it, as the walk grid has its cells closed (kind 9); only steering does.
#[test]
fn tavern_tables_and_spit_block_the_controller_and_the_hearths_slab_is_a_step() {
    let Some(mut scene) = installed_collision("lak103d") else {
        return;
    };
    let diagonal = std::f32::consts::FRAC_1_SQRT_2;
    let z = 0.03533 + 0.8;
    // The slab's top, 0.29 m over the floor.
    let slab = 0.122_493 + 0.200_444 + 0.8;
    for (actor, x, y, dx, dy, climbed) in [
        // Approach the exposed left half of the hearth, clear of adjacent props.
        (40, 16.8674 - 0.5, -4.9164 - 0.5, diagonal, -diagonal, true),
        (76, 13.4975, -4.959, 0., -1., false),
        (77, 11.7598, -2.1073, 0., 1., false),
        (151, 1.3632, -15.4932, -diagonal, -diagonal, false),
    ] {
        let mut centre = [x - dx * 1.2, y - dy * 1.2, z];
        let mut peak = z;
        for i in 0..24 {
            let lateral = if i < 12 { 0. } else { 0.02 };
            centre = scene
                .move_controller(
                    level_controller(centre, dx * 0.06 - dy * lateral, dy * 0.06 + dx * lateral),
                    &[],
                )
                .unwrap()
                .centre;
            peak = peak.max(centre[2]);
            let remaining = (x - centre[0]) * dx + (y - centre[1]) * dy;
            assert!(
                climbed || (remaining > 0.5 && (centre[2] - z).abs() < 0.06),
                "actor {actor} step {i}: {centre:?}"
            );
        }
        if climbed {
            assert!(
                (peak - slab).abs() < 0.06 && (centre[2] - slab).abs() < 0.06,
                "{actor}: {centre:?} peak {peak}"
            );
        } else {
            let slide = (x - centre[0]) * dy - (y - centre[1]) * dx;
            assert!(slide > 0.1, "{actor}: {centre:?} slide {slide}");
        }
    }
}

/// Ostagar's ramp up to the old temple: the tapering north end of its west side wall (a mesh of the level whose mask
/// says Nonwalkable, 0x81002020, its top 0.36 m above the floor at y 485.6) lies over cells the walk grid has open, and
/// a path from beside the wall to the upper level runs east along that row (the hero ordered from (656.0, 485.4) to
/// (662, 470)). The capsule steps over it within its 0.5 m step and comes down on the ramp's foot, as the exe's
/// controller, which reads no mask, would (`CCCreature::UpdateController` 0x006B6880); taken for a prop it slid south
/// along the wall's face and stopped at x 656.0.
#[test]
fn ostagars_ramp_wall_end_is_stepped_over() {
    let Some(mut scene) = installed_collision("ost000t") else {
        return;
    };
    let floor = 5.10;
    let mut centre = [655.6, 485.6, floor + 0.8];
    let mut peak = centre[2];
    for _ in 0..40 {
        centre = scene
            .move_controller(level_controller(centre, 0.06, 0.), &[])
            .expect("controller step")
            .centre;
        peak = peak.max(centre[2]);
    }
    assert!(
        centre[0] > 657.4 && peak > floor + 0.8 + 0.3 && (centre[2] - floor - 0.8).abs() < 0.1,
        "ended at {centre:?}, peak {peak}"
    );
}

/// The last tread below the villagers in Wilhelm's cellar has a raised lip on the walkable floor.
#[test]
fn the_honnleath_cellar_stair_reaches_the_landing() {
    let Some(index) = index() else { return };
    if !index.has("shl100d.arl") {
        return;
    }
    let mut scene = installed_collision("shl100d").expect("cellar physics");
    for pace in [0.05, 0.1, 0.2] {
        let mut centre = [-24.47, 54.415, -4.392 + 0.8];
        for _ in 0..40 {
            centre = scene
                .move_controller(level_controller(centre, 0., -pace), &[])
                .expect("controller step")
                .centre;
            if centre[1] < 53.0 {
                break;
            }
        }
        assert!(
            centre[1] < 53.0 && (centre[2] + 3.609).abs() < 0.1,
            "pace {pace} ended at {centre:?}"
        );
    }
}

/// Warden's Keep (DAO_PRC_CP_2) and Witch Hunt (DAO_PRC_STR) both ship Soldier's Peak's exterior chunk RIMs
/// (`core/env/shl200d/shl200d_*_*_*.rim`) under the same names and with different models. `ApplyChanges`
/// (0x005F4610) mounts each enabled add-in's `core\env\` at its slot, whatever the campaign, and
/// `ResMan::RegisterRim` (0x004C7B00) keeps, per RIM name, the source that sorts first (`ComesBefore` 0x004E6660):
/// the add-in that comes first in the manager's records. Paragon reads that add-in's copy, the same one in either
/// campaign.
#[test]
fn shared_level_chunks_come_from_the_first_add_in_in_every_campaign() {
    let Some(game) = game() else { return };
    let model = "shl200d_10_-1_0_lc.mmh";
    let copy = |uid: &str| {
        let path = game
            .join("Addins")
            .join(uid)
            .join("core/env/shl200d/shl200d_10_-1_0.rim");
        let bytes = std::fs::read(path).expect("the add-in's chunk RIM");
        let directory = paragon_formats::erf::Directory::read(&bytes).expect("a RIM");
        let entry = directory.find(model).expect("the chunk model");
        directory.bytes_of(&bytes, entry).expect("the model's bytes").to_vec()
    };
    let (keep, hunt) = (copy("dao_prc_cp_2"), copy("dao_prc_str"));
    assert_ne!(keep, hunt, "the two add-ins' copies differ");
    for campaign in ["Single Player", "DAO_PRC_STR"] {
        let index = Index::build_for_campaign(&game, None, None, campaign).expect("index");
        let first = index
            .addins()
            .into_iter()
            .map(|record| record.name.to_ascii_lowercase())
            .find(|uid| uid == "dao_prc_cp_2" || uid == "dao_prc_str")
            .expect("both add-ins are records");
        let expected = if first == "dao_prc_cp_2" { &keep } else { &hunt };
        assert_eq!(
            &index.read(model).expect("the chunk model"),
            expected,
            "{campaign}: {first}'s copy"
        );
    }
}
