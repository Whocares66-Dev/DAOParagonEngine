//! A model made by its name, with or without its extension (`Eclipse::IGraphicsInternal::CreateModelNode`, 0x005275C0:
//! the graphics interface's slot 0x88, which makes a crust model over a target through the structures manager's
//! `CreateCrustObject` 0x005733C0, or `CreateCrustObjectDirect` 0x00579EB0 on the streaming thread), as a pure rule;
//! and a model's levels of detail: the file each level is drawn with, the names a holder leaves undrawn at a level, and
//! the level a band draws (moved from the app's creature/character.rs and creature/model_lod.rs, #392).

/// Stack buffer capacity used to avoid heap allocations when building temporary asset names.
const STACK_NAME_CAP: usize = 128;

/// What the second attempt adds to the name (the wide string at 0x00AF6C70).
pub const MODEL_EXTENSION: &str = ".mmh";

/// `Eclipse::IGraphicsInternal::CreateModelNode` (0x005275C0): the model `create` makes of `name` as given (the calls
/// at 0x00527669 and 0x0052763B) and, where that makes nothing (the test at 0x0052766B), of `name` with
/// [`MODEL_EXTENSION`] added (0x005276FC, 0x005276A2), whose answer is the function's whatever it is (0x00527724).
///
/// Left: which of the manager's two slots is called and the pool id handed to the direct one (the streaming-thread test
/// at 0x005275E7 and 0x00527673) are the exe's threading and allocator; the other five arguments go to both attempts
/// unchanged and are `create`'s own.
pub fn create_model_node<T, E>(name: &str, mut create: impl FnMut(&str) -> Result<T, E>) -> Result<T, E> {
    create(name).or_else(|_| {
        let total = name.len() + MODEL_EXTENSION.len();
        if total <= STACK_NAME_CAP {
            let mut buf = [0u8; STACK_NAME_CAP];
            buf[..name.len()].copy_from_slice(name.as_bytes());
            buf[name.len()..total].copy_from_slice(MODEL_EXTENSION.as_bytes());
            if let Ok(extended) = std::str::from_utf8(&buf[..total]) {
                return create(extended);
            }
        }
        let mut extended = String::with_capacity(total);
        extended.push_str(name);
        extended.push_str(MODEL_EXTENSION);
        create(&extended)
    })
}

/// What `CreateCrustObjectDirect` cuts from a crust's name (`g_mmhExtension`, the wide string at 0x00C31DA8, pushed at
/// 0x00579F3F).
pub const CRUST_NAME_EXTENSION: &str = ".mmh";

/// `GraphicsStructures::GraphicsStructuresManager::CreateCrustObjectDirect` (0x00579EB0; the manager's slot 0x18, which
/// `CreateCrustObject` 0x005733C0 calls on the graphics thread and queues to it from any other): the blueprint of
/// `name` lowercased A to Z (`String::ToLowerAscii`, CALL 0x004C3970 at 0x00579F38) and cut before its first
/// [`CRUST_NAME_EXTENSION`] (the `find` at 0x00579F4D from 0, the `substr(0, at)` at 0x00579F63 where it is there), so
/// a name with the extension and one without ask for the same blueprint; `blueprint` is the manager's lookup of that
/// name (slot 0x94, CALL at 0x00579F99) and, where it has none (the test at 0x00579F9B), its load (slot 0x9C, CALL at
/// 0x00579FBF), whose nothing is the function's (0x00579FDE). Only a crust row's model comes here
/// (`AnimBaseVFX::LoadModel` 0x00A67860 tests the row's crust flag at 0x00A67884 and takes any other row's model to
/// `AnimModelLods::LoadModel` 0x00A68B30, which never asks for a crust object).
///
/// Left: the test of the crust's target (none, at 0x00579F0B, or its slot 0x6C answering 0, at 0x00579F2B, which
/// make nothing) is the drawing's crust-hook test (render/vfx/start.rs), and the blueprint's `InstantiateAsCrust`
/// (0x00567F80, CALL at 0x0057A056) over the target with the remaining arguments is the effect's spawn; the pool id
/// pushed and popped (0x00579F03, 0x0057A002, 0x0057A083) is the exe's allocator.
pub fn create_crust_object_direct<T, E>(name: &str, blueprint: impl FnOnce(&str) -> Result<T, E>) -> Result<T, E> {
    if !name.bytes().any(|b| b.is_ascii_uppercase()) {
        let cut = name.find(CRUST_NAME_EXTENSION).map_or(name, |at| &name[..at]);
        return blueprint(cut);
    }
    if name.len() <= STACK_NAME_CAP {
        let mut buf = [0u8; STACK_NAME_CAP];
        let slice = &mut buf[..name.len()];
        slice.copy_from_slice(name.as_bytes());
        slice.make_ascii_lowercase();
        if let Ok(lower) = std::str::from_utf8(slice) {
            let cut = lower.find(CRUST_NAME_EXTENSION).map_or(lower, |at| &lower[..at]);
            return blueprint(cut);
        }
    }
    let mut name = name.to_ascii_lowercase();
    if let Some(at) = name.find(CRUST_NAME_EXTENSION) {
        name.truncate(at);
    }
    blueprint(&name)
}

/// g_modelLodOrder (0x00B03B98): for each level of detail, the levels tried in order for a model's file (`AnimBase`
/// 0x00A67C33) and for the level a band draws (0x00A5D5D0).
pub const MODEL_LOD_ORDER: [[usize; 4]; 4] = [[0, 1, 2, 3], [1, 0, 2, 3], [2, 1, 0, 3], [3, 2, 1, 0]];

/// The bit of a level of detail in a mesh's mask.
pub const fn level_bit(lod: usize) -> u8 {
    1 << lod
}

/// The head model slots `BuildAppearanceModel` (0x006C0DE0) leaves undrawn at the lower levels: `PUSH 0x1` at
/// 0x006C11CF and `PUSH 0x5` at 0x006C11F9, the eyes and the lashes of `CAppearance::HeadModels` (0x0074B010).
pub const LOD_UNDRAWN_HEAD_SLOTS: [usize; 2] = [1, 5];

/// The levels of detail those slots are not drawn at: `PUSH 0x2` at 0x006C11CD and `PUSH 0x3` at 0x006C11E2.
pub const LOD_UNDRAWN_LEVELS: [usize; 2] = [2, 3];

/// A model holder's names by the level of detail they are not drawn at (`AnimBase` +0x168: a `StringList` for each of
/// the four levels, `LEA EAX,[EAX+ECX+0x168]` at 0x00A67BF8 with the level `SHL 4`). Names are kept without their
/// file's level ("_0"), as the engine's part names are (`CAppearance::PartModelName` 0x0074AB40 cuts it).
#[derive(Clone, Debug, Default)]
pub struct LodUndrawn([Vec<String>; 4]);

impl LodUndrawn {
    /// Whether the level's list holds the name: `StringList::Contains` (0x004C5B30), which compares with case. A level
    /// past 3 has no list (`CMP ESI,0x3; JA` at 0x00A67BEC).
    fn contains(&self, name: &str, lod: usize) -> bool {
        self.0.get(lod).is_some_and(|names| names.iter().any(|n| n == name))
    }

    /// `AnimBase::AddLodModelName` (0x00A60B30): the name joins the level's list of names not drawn there, once
    /// (0x0054B380 pushes it where the list does not hold it).
    pub fn add_lod_model_name(&mut self, name: &str, lod: usize) {
        let name = name.strip_suffix("_0").unwrap_or(name);
        if !self.contains(name, lod) {
            self.0[lod].push(name.to_owned());
        }
    }

    /// A head part at its slot of the head's models (`CAppearance::HeadModels` 0x0074B010): the eyes and the lashes
    /// are not drawn at levels 2 and 3, as `BuildAppearanceModel` (0x006C0DE0) tells the holder for an appearance
    /// with a head of parts (model kinds 4 and 8) before it loads the models.
    pub fn head_part(&mut self, slot: usize, name: &str) {
        if LOD_UNDRAWN_HEAD_SLOTS.contains(&slot) {
            for lod in LOD_UNDRAWN_LEVELS {
                self.add_lod_model_name(name, lod);
            }
        }
    }
}

/// `lod_file`'s rule over what the resource manager has (`ECResMan::ResMan::HasResource` 0x004C5E40, asked each
/// `.mmh` name).
pub fn model_file_for_level(
    undrawn: &LodUndrawn,
    at_lod0: &str,
    lod: usize,
    has: impl Fn(&str) -> bool,
) -> Option<String> {
    let name = at_lod0.strip_suffix("_0").unwrap_or(at_lod0);
    if name.is_empty() || undrawn.contains(name, lod) {
        return None;
    }
    let order = MODEL_LOD_ORDER.get(lod)?;
    let mut probe = String::with_capacity(name.len() + 2 + MODEL_EXTENSION.len());
    probe.push_str(name);
    probe.push('_');
    let digit_at = probe.len();
    for &k in order {
        probe.truncate(digit_at);
        probe.push((b'0' + k as u8) as char);
        probe.push_str(MODEL_EXTENSION);
        if has(&probe) {
            probe.truncate(digit_at + 1);
            return Some(probe);
        }
    }
    probe.truncate(name.len());
    probe.push_str(MODEL_EXTENSION);
    if has(&probe) {
        probe.truncate(name.len());
        return Some(probe);
    }
    probe.truncate(name.len());
    probe.push_str("_0");
    Some(probe)
}

/// The level of detail a band draws (AnimBase slot 0x44, 0x00A5D5D0): its row of g_modelLodOrder, the first level not
/// unavailable, level 1 always unavailable (0x00A5CB10's `| 2`); no band is band 0's row (0x00617020).
pub fn lod_of_band(band: Option<i32>) -> usize {
    lod_of_band_unavailable(band, 0)
}

/// The levels `CCObject::SetUnavailableLevels` (0x00695220 -> `AnimBase::SetUnavailableLevels` 0x00A5CAE0) gives the
/// clone the book's paperdoll draws (`GUIPaperdoll::RefreshPaperCreature` 0x007B8600: `PUSH 0xE` at 0x007B86B3, CALL
/// 0x00695220 at 0x007B86BE) and the portrait renderer's (`PortraitRenderer::Setup` 0x007F3E20: `PUSH 0xE` at
/// 0x007F4005, CALL at 0x007F4009): levels 1, 2 and 3 unavailable, so the clone draws level 0 whatever its band.
pub const CLONE_UNAVAILABLE_LEVELS: u8 = 0xE;

/// The level of detail a band draws with a holder's unavailable levels (`mask`, holder +0x15C, set by
/// `SetUnavailableLevels`): [`lod_level_from_band`]'s level, drawn at level 0 where that is -1 (no band and no level of
/// band 0's row free).
pub fn lod_of_band_unavailable(band: Option<i32>, mask: u8) -> usize {
    lod_level_from_band(band, mask).unwrap_or(0)
}

/// The bits of the four model levels in a holder's unavailable levels (`ForceModelLevel` 0x007CD160).
pub const MODEL_LEVELS: u8 = 0xF;

/// Level 1's bit, which `AnimBase::UnavailableLevels` (0x00A5CB10) always sets (`OR EAX, 2`).
pub const LEVEL_1_UNAVAILABLE: u8 = 2;

/// The model level `CCObject::GetModelLodLevel` (0x00695DE0) answers an object with no model (`-1`).
pub const NO_MODEL_LEVEL: i32 = -1;

/// The unavailable levels `EC::Cutscene::Actor::ForceModelLevel` (0x007CD160) gives the actor's model.
pub fn forced_unavailable_levels(lod: i32) -> u8 {
    (!1u32.wrapping_shl(lod as u32) & u32::from(MODEL_LEVELS)) as u8
}

/// The level `EC::Cutscene::Actor::ForceModelLevel` (0x007CD160) leaves a model holder drawing.
pub fn force_model_level(lod: i32) -> usize {
    lod_of_band_unavailable(Some(lod), forced_unavailable_levels(lod))
}

/// `AnimBase::LodLevelFromBand` (slot 0x44, 0x00A5D5D0): the level a model holder takes for a band with its unavailable
/// levels (`mask`, holder +0x15C). The levels are read with level 1 always set (`AnimBase::UnavailableLevels`
/// 0x00A5CB10 at 0x00A5D5D5, [`crate::model_lod_level::LEVEL_1_UNAVAILABLE`]); the band's row of
/// g_modelLodOrder is `LodManager::LevelOrderRow`'s (0x00617020), no band (-1) taking band 0's row (0x00617024); the
/// first level of the row not unavailable is taken (0x00A5D5F0-0x00A5D608), and with none free the band itself (EBP
/// kept, 0x00A5D606). None is the level -1: no band with no level of its row free. Whether the level differs from the
/// one held, and the reload it then makes (0x00A5D60A- 0x00A5D621), are the holder's
/// ([`crate::lod_band::set_band`]).
///
/// Left: a band past 3, which `LevelOrderRow` reads past the table with (0x0061702B): the band pass hands 0 to 3
/// ([`crate::lod_band::band_of`]), a deactivation 3 (`party::DEACTIVATED_BAND`, 0x00698DE9) and
/// `RestoreLodState` a kept level, 0 to 3 or -1 ([`crate::world::World::restore_lod_state`]).
pub fn lod_level_from_band(band: Option<i32>, mask: u8) -> Option<usize> {
    let unavailable = LEVEL_1_UNAVAILABLE | mask;
    let band = band
        .and_then(|b| usize::try_from(b).ok())
        .filter(|&b| b < MODEL_LOD_ORDER.len());
    MODEL_LOD_ORDER[band.unwrap_or(0)]
        .into_iter()
        .find(|&lod| unavailable & level_bit(lod) == 0)
        .or(band)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Actor::Bind` 0x007E36B0 (0x007E39BA..0x007E39C6) through `ForceModelLevel` 0x007CD160: the model `GetEntity`
    /// gives has every level but the actor's CutsceneActorLod made unavailable and its band choice asked with that lod
    /// (the CALL at 0x007CD1A0), so it draws that level; a lod of 1, the level always unavailable (0x00A5CB10), leaves
    /// none free and the choice keeps the band it was asked with (0x00A5D606), 1.
    #[test]
    fn actor_bind_0x007e36b0_forces_its_model_to_the_actors_level() {
        assert_eq!(force_model_level(0), 0);
        assert_eq!(force_model_level(2), 2);
        assert_eq!(force_model_level(3), 3);
        assert_eq!(force_model_level(1), 1);
    }

    /// Makes only the names in `models`, and keeps each name it was asked for.
    fn maker<'a>(models: &'a [&'a str], asked: &'a mut Vec<String>) -> impl FnMut(&str) -> Result<String, String> + 'a {
        move |name| {
            asked.push(name.to_owned());
            if models.contains(&name) {
                Ok(format!("model of {name}"))
            } else {
                Err(format!("no {name}"))
            }
        }
    }

    /// A name without its extension is asked for as given, then with `.mmh`, and that model is the answer (0x0052766B,
    /// 0x005276FC).
    #[test]
    fn create_model_node_0x005275c0_a_bare_name_is_found_with_its_extension() {
        let mut asked = Vec::new();
        let made = create_model_node("fxc_fire", maker(&["fxc_fire.mmh"], &mut asked));
        assert_eq!(made, Ok("model of fxc_fire.mmh".to_owned()));
        assert_eq!(asked, ["fxc_fire".to_owned(), format!("fxc_fire{MODEL_EXTENSION}")]);
    }

    /// A name the first attempt makes is the answer, and nothing is asked for again: the extension is never doubled
    /// (the jump at 0x0052766D).
    #[test]
    fn create_model_node_0x005275c0_a_name_made_as_given_is_not_asked_again() {
        let mut asked = Vec::new();
        let made = create_model_node("fxc_fire.mmh", maker(&["fxc_fire.mmh"], &mut asked));
        assert_eq!(made, Ok("model of fxc_fire.mmh".to_owned()));
        assert_eq!(asked, ["fxc_fire.mmh"]);
    }

    /// A name no model has makes nothing, and the answer is the second attempt's (0x00527724..0x00527733).
    #[test]
    fn create_model_node_0x005275c0_no_model_is_the_second_attempts_answer() {
        let mut asked = Vec::new();
        let made = create_model_node("nothing", maker(&["other.mmh"], &mut asked));
        assert_eq!(made, Err("no nothing.mmh".to_owned()));
        assert_eq!(asked, ["nothing", "nothing.mmh"]);
    }

    /// Asks `create_crust_object_direct` for `name`, keeping each blueprint name asked for; the blueprints there are
    /// `there`.
    fn crust_asked(name: &str, there: &[&str]) -> (Result<String, String>, Vec<String>) {
        let mut asked = Vec::new();
        let made = create_crust_object_direct(name, |blueprint| {
            asked.push(blueprint.to_owned());
            if there.contains(&blueprint) {
                Ok(format!("crust of {blueprint}"))
            } else {
                Err(format!("no {blueprint}"))
            }
        });
        (made, asked)
    }

    /// 0x00579F38: the name is lowercased A to Z only; other letters are kept as they are.
    #[test]
    fn create_crust_object_direct_0x00579eb0_lowercases_a_to_z_only() {
        assert_eq!(crust_asked("FXC_Fire", &[]).1, ["fxc_fire"]);
        assert_eq!(crust_asked("FXC_ÉCLAT", &[]).1, ["fxc_Éclat"]);
    }

    /// 0x00579F4D..0x00579F72: the name is cut before its first extension, whatever follows it; the cut follows the
    /// lowering, so an uppercase extension is cut too; a name without one is asked for whole.
    #[test]
    fn create_crust_object_direct_0x00579eb0_cuts_before_the_first_extension() {
        assert_eq!(
            crust_asked(&format!("fxc_fire{CRUST_NAME_EXTENSION}"), &[]).1,
            ["fxc_fire"]
        );
        assert_eq!(crust_asked("fxc_fire.MMH", &[]).1, ["fxc_fire"]);
        assert_eq!(crust_asked("a.mmh.b.mmh", &[]).1, ["a"]);
        assert_eq!(crust_asked("fxc_fire.mmhx", &[]).1, ["fxc_fire"]);
        assert_eq!(crust_asked("fxc_fire.msh", &[]).1, ["fxc_fire.msh"]);
        assert_eq!(crust_asked(".mmh", &[]).1, [""]);
    }

    /// A name with the extension and one without it make the same crust.
    #[test]
    fn create_crust_object_direct_0x00579eb0_with_and_without_the_extension_are_one_blueprint() {
        let bare = crust_asked("fxc_fire", &["fxc_fire"]);
        let full = crust_asked("fxc_fire.mmh", &["fxc_fire"]);
        assert_eq!(bare, full);
        assert_eq!(bare.0, Ok("crust of fxc_fire".to_owned()));
    }

    /// 0x00579FDE, 0x0057A00A: the blueprint's answer is the function's; no blueprint makes nothing.
    #[test]
    fn create_crust_object_direct_0x00579eb0_answers_the_blueprints_answer() {
        assert_eq!(
            crust_asked("fxc_fire", &["fxc_fire"]).0,
            Ok("crust of fxc_fire".to_owned())
        );
        assert_eq!(crust_asked("fxc_ice", &["fxc_fire"]).0, Err("no fxc_ice".to_owned()));
    }

    /// The blueprint is asked for once, by the cut name, found or not.
    #[test]
    fn create_crust_object_direct_0x00579eb0_asks_once() {
        assert_eq!(crust_asked("fxc_ice.mmh", &[]).1, ["fxc_ice"]);
        assert_eq!(crust_asked("fxc_fire.mmh", &["fxc_fire"]).1, ["fxc_fire"]);
    }

    /// Through `CreateModelNode` (0x005275C0): its retry with the extension asks the same blueprint again, so a crust
    /// missing as given is missing with the extension too, and one there is found on the first attempt.
    #[test]
    fn create_crust_object_direct_0x00579eb0_under_create_model_node_retries_the_same_blueprint() {
        let mut asked = Vec::new();
        let made: Result<String, String> = create_model_node("fxc_ice", |name| {
            create_crust_object_direct(name, |blueprint| {
                asked.push(blueprint.to_owned());
                Err(format!("no {blueprint}"))
            })
        });
        assert_eq!(made, Err("no fxc_ice".to_owned()));
        assert_eq!(asked, ["fxc_ice", "fxc_ice"]);
        let mut asked = Vec::new();
        let made: Result<String, String> = create_model_node("FXC_Fire.mmh", |name| {
            create_crust_object_direct(name, |blueprint| {
                asked.push(blueprint.to_owned());
                Ok(blueprint.to_owned())
            })
        });
        assert_eq!(made, Ok("fxc_fire".to_owned()));
        assert_eq!(asked, ["fxc_fire"]);
    }

    /// Names longer than the stack scratch buffer follow the same extension and lowercasing rules.
    #[test]
    fn long_names_exceeding_stack_buffer_match_short_name_rules() {
        let long_base = "a".repeat(STACK_NAME_CAP + 8);
        let long_mmh = format!("{long_base}{MODEL_EXTENSION}");
        let mut asked = Vec::new();
        let made = create_model_node(&long_base, maker(&[long_mmh.as_str()], &mut asked));
        assert_eq!(made, Ok(format!("model of {long_mmh}")));
        assert_eq!(asked, [long_base.clone(), long_mmh]);

        let long_upper = format!("{}.MMH", "A".repeat(STACK_NAME_CAP + 8));
        assert_eq!(crust_asked(&long_upper, &[]).1, [long_base]);
    }

    /// The file `model_file_for_level` answers with these `.mmh` files there and nothing on the holder's lists.
    fn level_file(there: &[&str], name: &str, lod: usize) -> Option<String> {
        model_file_for_level(&LodUndrawn::default(), name, lod, |file| there.contains(&file))
    }

    /// The lists of a holder told these names are not drawn at these levels.
    fn undrawn(names: &[(&str, usize)]) -> LodUndrawn {
        let mut lists = LodUndrawn::default();
        for (name, lod) in names {
            lists.add_lod_model_name(name, *lod);
        }
        lists
    }

    /// 0x00A67C03: an empty name has no file, whatever is there.
    #[test]
    fn an_empty_name_has_no_file_at_any_level() {
        for lod in 0..4 {
            assert_eq!(level_file(&[".mmh", "_0.mmh", "_2.mmh", "_3.mmh"], "", lod), None);
        }
    }

    /// 0x00A67C14: a name on the level's list has no file there, its files being there or not.
    #[test]
    fn a_name_on_the_levels_list_has_no_file() {
        let lists = undrawn(&[("eyes", 2), ("eyes", 3)]);
        let has = |file: &str| ["eyes_0.mmh", "eyes_2.mmh", "eyes_3.mmh"].contains(&file);
        assert_eq!(model_file_for_level(&lists, "eyes", 2, has), None);
        assert_eq!(model_file_for_level(&lists, "eyes", 3, has), None);
        assert_eq!(model_file_for_level(&lists, "eyes", 3, |_| false), None);
    }

    /// The lists are one a level (+0x168 + level * 0x10): a name on another level's list is answered.
    #[test]
    fn a_list_refuses_at_its_own_level_only() {
        let lists = undrawn(&[("eyes", 2)]);
        let has = |file: &str| file == "eyes_0.mmh";
        assert_eq!(model_file_for_level(&lists, "eyes", 0, has).as_deref(), Some("eyes_0"));
        assert_eq!(model_file_for_level(&lists, "eyes", 3, has).as_deref(), Some("eyes_0"));
        assert_eq!(model_file_for_level(&lists, "eyes", 2, has), None);
    }

    /// `StringList::Contains` (0x004C5B30) compares whole names with case.
    #[test]
    fn a_list_matches_the_whole_name_with_case() {
        let lists = undrawn(&[("eyes", 2)]);
        let has = |file: &str| file.ends_with("_0.mmh");
        assert_eq!(model_file_for_level(&lists, "Eyes", 2, has).as_deref(), Some("Eyes_0"));
        assert_eq!(
            model_file_for_level(&lists, "eyesa", 2, has).as_deref(),
            Some("eyesa_0")
        );
        assert_eq!(model_file_for_level(&lists, "eye", 2, has).as_deref(), Some("eye_0"));
    }

    /// The loop at 0x00A67C33 over the level's row of g_modelLodOrder (0x00B03B98): the first file there in the row's
    /// order.
    #[test]
    fn the_first_file_of_the_levels_row_is_taken() {
        let rows = [[0, 1, 2, 3], [1, 0, 2, 3], [2, 1, 0, 3], [3, 2, 1, 0]];
        for (lod, row) in rows.iter().enumerate() {
            // With the row's first `gone` files missing, the next of the row is the one taken.
            for gone in 0..4 {
                let there: Vec<String> = row[gone..].iter().map(|k| format!("body_{k}.mmh")).collect();
                let there: Vec<&str> = there.iter().map(String::as_str).chain(["body.mmh"]).collect();
                assert_eq!(
                    level_file(&there, "body", lod),
                    Some(format!("body_{}", row[gone])),
                    "level {lod}, the row's first {gone} missing"
                );
            }
        }
    }

    /// 0x00A67C84: with no file of any level, the name alone where its file is there.
    #[test]
    fn the_bare_file_is_taken_where_no_levels_file_is_there() {
        for lod in 0..4 {
            assert_eq!(level_file(&["body.mmh"], "body", lod).as_deref(), Some("body"));
        }
    }

    /// 0x00A67CAB: with no file at all, the name with level 0's suffix.
    #[test]
    fn level_0s_name_is_answered_where_no_file_is_there() {
        for lod in 0..4 {
            assert_eq!(level_file(&[], "body", lod).as_deref(), Some("body_0"));
        }
    }

    /// 0x00A67CBB: the answer has no `.mmh`.
    #[test]
    fn the_answer_is_without_its_extension() {
        for there in [&["body_2.mmh"][..], &["body.mmh"], &[]] {
            let file = level_file(there, "body", 2).expect("a file");
            assert!(!file.ends_with(".mmh"), "{file}");
        }
    }

    /// The file a part is drawn with at 0, as Paragon passes it, is the engine's name with "_0": the other levels'
    /// files are the name's, and the lists hold names (`CAppearance::PartModelName` 0x0074AB40 cuts the level).
    #[test]
    fn level_0s_file_stands_for_its_name() {
        assert_eq!(
            level_file(&["body_0.mmh", "body_3.mmh"], "body_0", 3).as_deref(),
            Some("body_3")
        );
        let lists = undrawn(&[("eyes_0", 2)]);
        assert_eq!(model_file_for_level(&lists, "eyes_0", 2, |_| true), None);
        assert_eq!(model_file_for_level(&lists, "eyes", 2, |_| true), None);
    }

    /// `BuildAppearanceModel` (0x006C0DE0) lists the head's eyes and lashes (slots 1 and 5) at levels 2 and 3 and no
    /// other head part, so they alone lose their file there.
    #[test]
    fn a_heads_eyes_and_lashes_are_not_drawn_at_the_lower_levels() {
        assert_eq!((LOD_UNDRAWN_HEAD_SLOTS, LOD_UNDRAWN_LEVELS), ([1, 5], [2, 3]));
        let mut lists = LodUndrawn::default();
        let names = ["face_0", "eyes_0", "hair_0", "beard_0", "", "lashes_0"];
        for (slot, name) in names.iter().enumerate() {
            lists.head_part(slot, name);
        }
        for (slot, name) in names.iter().enumerate().filter(|(_, n)| !n.is_empty()) {
            for lod in 0..4 {
                let file = model_file_for_level(&lists, name, lod, |_| true);
                let undrawn = LOD_UNDRAWN_HEAD_SLOTS.contains(&slot) && LOD_UNDRAWN_LEVELS.contains(&lod);
                assert_eq!(file.is_none(), undrawn, "{name} at {lod}");
            }
        }
    }

    #[test]
    fn a_band_draws_its_level_and_never_level_1() {
        for (band, lod) in [
            (None, 0),
            (Some(0), 0),
            (Some(1), 0),
            (Some(2), 2),
            (Some(3), 3),
            (Some(-1), 0),
        ] {
            assert_eq!(lod_of_band(band), lod, "{band:?}");
        }
    }

    /// `CCObject::SetUnavailableLevels(0xE)` (0x00695220, the JZ at 0x0069522D not taken): a clone draws level 0 in
    /// every band.
    #[test]
    fn set_unavailable_levels_of_a_clone_draw_level_0_in_every_band() {
        /// Fixture: a band whose own level is available when nothing is masked.
        const MID_BAND: i32 = 2;

        /// Fixture: every band a figure can be in (none, then 0 to 3).
        const BANDS: [Option<i32>; 5] = [None, Some(0), Some(1), Some(2), Some(3)];
        for band in BANDS {
            assert_eq!(lod_of_band_unavailable(band, CLONE_UNAVAILABLE_LEVELS), 0);
        }
        assert_eq!(lod_of_band_unavailable(Some(MID_BAND), 0), MID_BAND as usize);
    }

    /// A cut actor's lod -1 (`ForceModelLevel` 0x007CD160: 0xF) leaves no level free, so the band's choice takes the
    /// band itself (0x00A5D5D0), level 1 included; a lod of 2 draws level 2 in every band.
    #[test]
    fn lod_level_from_band_0x00a5d5d0_with_a_forced_level() {
        for band in 0..4 {
            assert_eq!(
                lod_of_band_unavailable(Some(band), forced_unavailable_levels(-1)),
                band as usize
            );
            assert_eq!(lod_of_band_unavailable(Some(band), forced_unavailable_levels(2)), 2);
        }
    }

    #[test]
    fn lod_level_from_band_0x00a5d5d0() {
        let only_3 = forced_unavailable_levels(3);
        for (band, mask, lod) in [
            // The row's first level not unavailable is taken (0x00A5D5F0-0x00A5D608): with nothing else unavailable,
            // bands 0, 2 and 3, whose rows start with themselves, take themselves.
            (0, 0, 0),
            (2, 0, 2),
            (3, 0, 3),
            // Level 1 is always passed over (`OR EAX, 2` of 0x00A5CB10, called at 0x00A5D5D5), in the holder's levels
            // or not: band 1's row 1, 0, 2, 3 gives 0, and band 2's row 2, 1, 0, 3 without level 2 gives 0, not 1.
            (1, 0, 0),
            (1, LEVEL_1_UNAVAILABLE, 0),
            (2, level_bit(2), 0),
            // The holder's unavailable levels move the choice down the row in g_modelLodOrder's order: band 3's row 3,
            // 2, 1, 0 without 3 is 2, without 3 and 2 is 0; band 0's row 0, 1, 2, 3 without 0 is 2; a holder with one
            // level free takes it in every band.
            (3, level_bit(3), 2),
            (3, level_bit(3) | level_bit(2), 0),
            (0, level_bit(0), 2),
            (0, only_3, 3),
            (1, only_3, 3),
            (2, only_3, 3),
            (3, only_3, 3),
            // No level of the row free: the loop runs out (0x00A5D601-0x00A5D606) and the band itself is the level,
            // level 1 too.
            (0, MODEL_LEVELS, 0),
            (1, MODEL_LEVELS, 1),
            (2, MODEL_LEVELS, 2),
            (3, MODEL_LEVELS, 3),
        ] {
            assert_eq!(
                lod_level_from_band(Some(band), mask),
                Some(lod),
                "band {band}, mask {mask:#x}"
            );
        }
    }

    /// No band (-1) reads band 0's row (`LevelOrderRow` 0x00617024): band 0's first free level, and with none free the
    /// band -1 itself (None), which is drawn at level 0.
    #[test]
    fn lod_level_from_band_0x00a5d5d0_no_band_reads_band_0s_row() {
        for band in [None, Some(-1)] {
            assert_eq!(lod_level_from_band(band, 0), Some(0), "{band:?}");
            assert_eq!(lod_level_from_band(band, level_bit(0)), Some(2), "{band:?}");
            assert_eq!(
                lod_level_from_band(band, forced_unavailable_levels(3)),
                Some(3),
                "{band:?}"
            );
            assert_eq!(lod_level_from_band(band, MODEL_LEVELS), None, "{band:?}");
            assert_eq!(lod_of_band_unavailable(band, MODEL_LEVELS), 0, "{band:?}");
        }
    }

    /// `LodManager::LevelOrderRow` (0x0061702B-0x0061702E): a band 0 to 3 reads its own row of g_modelLodOrder, so the
    /// levels a holder takes as its levels are made unavailable one by one come in that row's order (level 1, always
    /// unavailable, skipped): band 0 0 1 2 3, band 1 1 0 2 3, band 2 2 1 0 3, band 3 3 2 1 0.
    #[test]
    fn level_order_row_0x00617020_a_band_reads_its_own_row() {
        let rows = [[0, 1, 2, 3], [1, 0, 2, 3], [2, 1, 0, 3], [3, 2, 1, 0]];
        for (band, row) in rows.iter().enumerate() {
            let mut mask = 0;
            let mut taken = Vec::new();
            while let Some(lod) = lod_level_from_band(Some(band as i32), mask) {
                if (mask | LEVEL_1_UNAVAILABLE) & level_bit(lod) != 0 {
                    break; // none free: the band itself
                }
                taken.push(lod);
                mask |= level_bit(lod);
            }
            let expected: Vec<usize> = row.iter().copied().filter(|&l| l != 1).collect();
            assert_eq!(taken, expected, "band {band}");
        }
    }

    /// `LodManager::LevelOrderRow` (0x00617024-0x00617029): no band (-1) reads band 0's row, so it takes band 0's level
    /// under any unavailable levels that leave one of the row free.
    #[test]
    fn level_order_row_0x00617020_no_band_reads_band_0s_row() {
        for mask in 0..=MODEL_LEVELS {
            if mask | LEVEL_1_UNAVAILABLE == MODEL_LEVELS {
                continue; // none free: the band itself, -1 or 0
            }
            let row_0 = lod_level_from_band(Some(0), mask);
            assert_eq!(lod_level_from_band(Some(-1), mask), row_0, "mask {mask:#x}");
            assert_eq!(lod_level_from_band(None, mask), row_0, "mask {mask:#x}");
        }
        assert_eq!(lod_of_band(Some(-1)), 0);
    }
}
