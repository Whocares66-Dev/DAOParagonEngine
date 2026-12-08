mod load_material_tests {
    //! `MaterialManager::LoadMaterial` (0x004F8150) and its caller `GetMaterial` (0x004F8370), as [`Materials`] draws a
    //! definition name with. They read the install's materials.erf and pass where there is none.
    use crate::{Materials, Pass};
    use std::path::PathBuf;

    /// Fixture: the default material the engine draws in place of a name it cannot load (0x00C30974).
    const DEFAULT_MATERIAL: &str = "Default_Missing.mat";
    /// Fixture: a definition the install has.
    const STATIC: &str = "Static.mat";
    /// Fixture: a definition the install has whose ".xml" name is 29 characters.
    const LONG_ONE: &str = "DistortionMaskDiffuse.mat";

    fn materials() -> Option<Materials> {
        let game = std::env::var("PARAGON_GAME").map_or_else(
            |_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
            PathBuf::from,
        );
        game.join("bin_ship")
            .exists()
            .then(|| Materials::open(&game).expect("materials.erf"))
    }

    fn drawn(pass: &Pass) -> (String, String, String, String) {
        (
            pass.vertex_shader.clone(),
            pass.pixel_shader.clone(),
            pass.state.clone(),
            pass.render_class.clone(),
        )
    }

    fn drawn_as(materials: &Materials, name: &str) -> (String, String, String, String) {
        drawn(&materials.pass(name, "").unwrap_or_else(|e| panic!("{name}: {e:?}")))
    }

    /// The resource of a name is the name with ".xml" appended (0x004F81A8): "Static.mat" is read from
    /// "static.mat.xml", and a name given with ".xml" is looked up as "static.mat.xml.xml", which the install lacks.
    #[test]
    fn load_material_0x004f8150_reads_the_name_with_xml_appended() {
        let Some(materials) = materials() else { return };
        assert!(materials.has_definition(STATIC));
        assert!(!materials.has_definition("Static.mat.xml"));
        assert_ne!(drawn_as(&materials, STATIC), drawn_as(&materials, DEFAULT_MATERIAL));
    }

    /// A name whose ".xml" resource name is over 32 characters is drawn as the default material (0x004F81AD, JBE
    /// 0x004F81BB, 0x004F81BD); one of 32 or fewer is its own.
    #[test]
    fn load_material_0x004f8150_a_name_over_32_with_xml_is_the_default() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        // 29 characters with ".xml": kept.
        assert!(LONG_ONE.len() + ".xml".len() <= 32);
        assert_ne!(drawn_as(&materials, LONG_ONE), default);
        // 33 characters with ".xml": the default.
        let long = format!("{}.mat", "a".repeat(25));
        assert_eq!(long.len() + ".xml".len(), 33);
        assert_eq!(drawn_as(&materials, &long), default);
    }

    /// A name with a character outside 0-9 a-z A-Z _ - ( ) . (IsValidResourceName 0x004F7AA0, called at 0x004F81DD)
    /// is drawn as the default material (0x004F81E9), every time it is asked for (it is registered under the asked
    /// name, 0x004F8309, 0x004F831E).
    #[test]
    fn load_material_0x004f8150_a_name_with_an_invalid_character_is_the_default() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        for name in ["Static mat", "Static/.mat", "Static!.mat"] {
            assert_eq!(drawn_as(&materials, name), default, "{name}");
            assert_eq!(drawn_as(&materials, name), default, "{name} again");
        }
    }

    /// A name whose resource exists is built from its XML and drawn as itself (0x004F8262-0x004F82B2).
    #[test]
    fn load_material_0x004f8150_a_name_the_install_has_is_its_own_material() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        for name in [STATIC, "Water.mat", "Clouds.mat", LONG_ONE] {
            assert!(materials.has_definition(name), "{name}");
            assert_ne!(drawn_as(&materials, name), default, "{name}");
        }
    }

    /// A name the install lacks loads nothing (the handle stays null, 0x004F821D, JZ 0x004F8248), and GetMaterial
    /// draws it as the default material (0x004F845A); the default is asked for as itself (0x004F8444).
    #[test]
    fn load_material_0x004f8150_a_name_the_install_lacks_is_the_default() {
        let Some(materials) = materials() else { return };
        assert!(!materials.has_definition("NoSuchMaterial.mat"));
        assert!(materials.has_definition(DEFAULT_MATERIAL));
        assert_eq!(
            drawn_as(&materials, "NoSuchMaterial.mat"),
            drawn_as(&materials, DEFAULT_MATERIAL)
        );
    }

    /// A loaded material is kept (AddMaterial 0x004F80F0 at 0x004F831E) and found again by its name without regard to
    /// case (GetMaterial's EqualsNoCase, 0x004F8406): asking again, in any case, draws the same material.
    #[test]
    fn load_material_0x004f8150_a_loaded_material_is_found_again_in_any_case() {
        let Some(materials) = materials() else { return };
        let first = drawn_as(&materials, STATIC);
        assert_eq!(drawn_as(&materials, STATIC), first);
        assert_eq!(drawn_as(&materials, "STATIC.MAT"), first);
        assert_eq!(drawn_as(&materials, "static.mat"), first);
        assert!(materials.has_definition("STATIC.MAT"));
    }

    /// GetMaterial (0x004F8370) answers the default material's own name, in any case, with the default itself: it is
    /// not asked for again when its name is compared without regard to case (0x004F8444, JNZ 0x004F844B).
    #[test]
    fn get_material_0x004f8370_the_default_name_in_any_case_is_the_default_itself() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        assert_eq!(drawn_as(&materials, &DEFAULT_MATERIAL.to_uppercase()), default);
        assert_eq!(drawn_as(&materials, &DEFAULT_MATERIAL.to_lowercase()), default);
    }

    /// GetMaterial (0x004F8370) keeps only a material that loads (LoadMaterial adds it at 0x004F831E): a name that
    /// loads nothing is answered with the default every time, and asking for it changes nothing a held name draws.
    #[test]
    fn get_material_0x004f8370_a_name_that_loads_nothing_is_the_default_each_time() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        let held = drawn_as(&materials, STATIC);
        for _ in 0..2 {
            assert_eq!(drawn_as(&materials, "NoSuchMaterial.mat"), default);
            assert_eq!(drawn_as(&materials, "NOSUCHMATERIAL.MAT"), default);
        }
        assert_eq!(drawn_as(&materials, STATIC), held);
        assert!(!materials.has_definition("NoSuchMaterial.mat"));
    }
}

#[cfg(test)]
mod material_state_load_tests {
    //! `MaterialStateManager::Load` (0x004FC720), as [`Materials::state`] reads a pass's state by its name (core's
    //! `sta::FileNameFor`, then the shim's read of states.erf). Each test makes its own install folder: an empty
    //! materials.erf and a states.erf of its own state files.
    use crate::Materials;
    use std::path::{Path, PathBuf};

    /// The most characters a state's file name may have, ".xml" counted (the CMP at 0x004FC79A).
    const LONGEST_FILE_NAME: usize = 0x20;
    /// The extension the loader appends to the asked name (0x00C31010).
    const EXTENSION: &str = ".xml";
    /// The state the loader reads in place of a name it refuses (0x00C3102C).
    const DEFAULT_STATE: &str = "DefaultState.sta";
    /// `sta::DeviceState::AlphaRef`, the device state these tests tell their files apart by.
    const ALPHA_REF: usize = 9;
    /// Fixture: the alpha reference the tests' default state sets.
    const DEFAULT_REF: u32 = 7;

    /// An archive of version 2.0 (DAOLib's Erf.cpp): "ERF V2.0" as UTF-16, the count, twelve bytes unread, then an
    /// entry of 72 bytes a file (the name as 32 UTF-16 units, where its bytes start, how many) and the files' bytes.
    fn erf(files: &[(&str, &str)]) -> Vec<u8> {
        let mut bytes: Vec<u8> = "ERF V2.0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        bytes.extend((files.len() as u32).to_le_bytes());
        bytes.extend([0u8; 12]);
        let mut at = (32 + 72 * files.len()) as u32;
        for (name, text) in files {
            let mut units: Vec<u16> = name.encode_utf16().collect();
            assert!(units.len() <= 32, "{name} does not fit an entry");
            units.resize(32, 0);
            bytes.extend(units.into_iter().flat_map(u16::to_le_bytes));
            bytes.extend(at.to_le_bytes());
            bytes.extend((text.len() as u32).to_le_bytes());
            at += text.len() as u32;
        }
        for (_, text) in files {
            bytes.extend(text.as_bytes());
        }
        bytes
    }

    /// A state file that sets the alpha reference alone.
    fn state_file(alpha_ref: u32) -> String {
        format!(r#"<MaterialState Name="made"><DeviceState State="DS_ALPHAREF" Value="{alpha_ref}"/></MaterialState>"#)
    }

    /// An install folder of the test's own, holding the default state and the files given (name, text).
    struct Install(PathBuf);

    impl Install {
        fn new(test: &str, files: &[(&str, String)]) -> Self {
            let game = std::env::temp_dir().join(format!("paragon-state-load-{test}-{}", std::process::id()));
            let data = game.join("packages").join("core").join("data");
            std::fs::create_dir_all(&data).unwrap();
            let default = (format!("{DEFAULT_STATE}{EXTENSION}"), state_file(DEFAULT_REF));
            let mut held: Vec<(&str, &str)> = vec![(default.0.as_str(), default.1.as_str())];
            held.extend(files.iter().map(|(name, text)| (*name, text.as_str())));
            std::fs::write(data.join("materials.erf"), erf(&[])).unwrap();
            std::fs::write(data.join("states.erf"), erf(&held)).unwrap();
            Self(game)
        }

        fn materials(&self) -> Materials {
            Materials::open(Path::new(&self.0)).expect("the test's materials.erf")
        }
    }

    impl Drop for Install {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The alpha reference a name's state draws with, `None` where the name gives no state.
    fn alpha_ref(materials: &Materials, name: &str) -> Option<u32> {
        materials
            .state(name)
            .map(|state| state.device[ALPHA_REF].expect("every test file sets it"))
    }

    /// The resource read is the asked name with the extension appended (0x004FC77F-0x004FC795): "Mine.sta" is read
    /// from "Mine.sta.xml", and a name given with the extension is looked up with it twice, which nothing holds.
    #[test]
    fn load_0x004fc720_reads_the_name_with_the_extension_appended() {
        let install = Install::new("appended", &[("Mine.sta.xml", state_file(21))]);
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, "Mine.sta"), Some(21));
        assert_eq!(alpha_ref(&materials, "Mine.sta.xml"), None);
    }

    /// A file name over 0x20 characters, the extension counted, is the default state's (JBE at 0x004FC79F); one of
    /// exactly 0x20 is read as itself.
    #[test]
    fn load_0x004fc720_a_file_name_over_32_characters_is_the_default_state() {
        let fits = "TwentyFourCharactersLong.sta";
        let over = "TwentyFourCharactersLongX.sta";
        assert_eq!(fits.len() + EXTENSION.len(), LONGEST_FILE_NAME);
        assert_eq!(over.len() + EXTENSION.len(), LONGEST_FILE_NAME + 1);
        let file = format!("{fits}{EXTENSION}");
        let install = Install::new("length", &[(file.as_str(), state_file(21))]);
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, fits), Some(21));
        assert_eq!(alpha_ref(&materials, over), Some(DEFAULT_REF));
    }

    /// A file name with a character outside 0-9 a-z A-Z _ - ( ) . is the default state's (IsValidResourceName at
    /// 0x004FC7C1, JNZ at 0x004FC7CB), though a file of that very name is there; the characters it takes read as asked.
    #[test]
    fn load_0x004fc720_a_name_with_an_invalid_character_is_the_default_state() {
        let install = Install::new(
            "characters",
            &[
                ("My State.sta.xml", state_file(21)),
                ("My!State.sta.xml", state_file(22)),
                ("My_State-(2).sta.xml", state_file(23)),
            ],
        );
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, "My State.sta"), Some(DEFAULT_REF));
        assert_eq!(alpha_ref(&materials, "My!State.sta"), Some(DEFAULT_REF));
        assert_eq!(alpha_ref(&materials, "My_State-(2).sta"), Some(23));
    }

    /// A valid name whose file the resources do not hold gives no state (the null of 0x004FC801 kept by the JZ at
    /// 0x004FC831): it is not answered with the default state.
    #[test]
    fn load_0x004fc720_a_missing_file_gives_no_state() {
        let install = Install::new("missing", &[]);
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, "Absent.sta"), None);
        assert_eq!(alpha_ref(&materials, "Absent.sta"), None, "asked again");
        assert_eq!(alpha_ref(&materials, DEFAULT_STATE), Some(DEFAULT_REF));
    }

    /// A file that is there but does not parse gives no state, as a missing one (the parser's answer tested at
    /// 0x004FC888 skips the build).
    #[test]
    fn load_0x004fc720_a_file_that_does_not_parse_gives_no_state() {
        let install = Install::new("unparsed", &[("Broken.sta.xml", "no state is written here".to_owned())]);
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, "Broken.sta"), None);
    }

    /// A loaded state is held under the asked name (SetName at 0x004FC8F9, Register at 0x004FC911): a name that fell
    /// back draws the default state's values each time it is asked, and neither it nor a missing name changes what a
    /// name with its own file draws.
    #[test]
    fn load_0x004fc720_a_state_is_held_under_the_asked_name() {
        let install = Install::new("held", &[("Mine.sta.xml", state_file(21))]);
        let materials = install.materials();
        for _ in 0..2 {
            assert_eq!(alpha_ref(&materials, "Mine.sta"), Some(21));
            assert_eq!(alpha_ref(&materials, "Not Mine.sta"), Some(DEFAULT_REF));
            assert_eq!(alpha_ref(&materials, "Absent.sta"), None);
            assert_eq!(alpha_ref(&materials, DEFAULT_STATE), Some(DEFAULT_REF));
        }
    }
}

#[cfg(test)]
mod find_semantic_tests {
    //! `Material::FindSemanticByName` (0x00503140), the search [`Materials::pass`] makes for an object's semantic
    //! (core's `Definition::SemanticNamed`). They read the install's materials.erf and pass where there is none.
    use crate::{Materials, Pass};
    use std::path::PathBuf;

    /// Fixture: a definition with "Default" (Water0.psh) and "NoSpec" (Water0NoSpec.psh) semantics.
    const WATER: &str = "Water.mat";

    fn materials() -> Option<Materials> {
        let game = std::env::var("PARAGON_GAME").map_or_else(
            |_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
            PathBuf::from,
        );
        game.join("bin_ship")
            .exists()
            .then(|| Materials::open(&game).expect("materials.erf"))
    }

    fn drawn(pass: &Pass) -> (String, String, String, String) {
        (
            pass.vertex_shader.clone(),
            pass.pixel_shader.clone(),
            pass.state.clone(),
            pass.render_class.clone(),
        )
    }

    fn drawn_as(materials: &Materials, definition: &str, semantic: &str) -> (String, String, String, String) {
        drawn(
            &materials
                .pass(definition, semantic)
                .unwrap_or_else(|e| panic!("{definition} {semantic}: {e:?}")),
        )
    }

    /// A semantic is found by its name in any case (`EqualsNoCase` 0x004C0A50 at 0x0050318E): "noSPEC" and "NOSPEC"
    /// are Water.mat's NoSpec, not its default.
    #[test]
    fn find_semantic_by_name_0x00503140_matches_the_name_in_any_case() {
        let Some(materials) = materials() else { return };
        let no_spec = drawn_as(&materials, WATER, "NoSpec");
        assert!(no_spec.1.eq_ignore_ascii_case("Water0NoSpec.psh"), "{no_spec:?}");
        assert_eq!(drawn_as(&materials, WATER, "noSPEC"), no_spec);
        assert_eq!(drawn_as(&materials, WATER, "NOSPEC"), no_spec);
        assert_ne!(drawn_as(&materials, WATER, ""), no_spec);
    }

    /// A name that no semantic has finds nothing (0x00503197 to 0x0050319E), and the caller draws the definition's
    /// default in its place (0x00507BB2): Water.mat's Default, not its NoSpec or any other.
    #[test]
    fn find_semantic_by_name_0x00503140_a_name_no_semantic_has_finds_nothing() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, WATER, "");
        assert_eq!(drawn_as(&materials, WATER, "NoSuchSemantic"), default);
        assert_eq!(drawn_as(&materials, WATER, "NoSpe"), default);
        assert_eq!(drawn_as(&materials, WATER, "NoSpecX"), default);
        assert_eq!(drawn_as(&materials, WATER, "Default"), default);
        assert_ne!(drawn_as(&materials, WATER, "NoSpec"), default);
    }
}

mod select_technique_tests {
    //! `MaterialLogicBlock::SelectTechnique` (0x005073C0), the walk [`Materials::semantics`] and
    //! [`Materials::pass_loaded`] choose a semantic's technique by (core's `mat::Select`), on a shader model 3 device.
    //! Each test writes its own materials.erf of one definition under the temporary directory; none reads the install.
    use crate::Materials;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Fixture: the definition each archive holds, and its one semantic.
    const DEFINITION: &str = "M.mat";
    const SEMANTIC: &str = "S";
    /// Fixture: the shader of a technique whose passes do not load (`ValidatePasses` 0x00506E40 false).
    const GONE: &str = "gone";
    /// Fixture: the shader of a technique whose passes load.
    const THERE: &str = "there";

    /// A version 2.0 archive of one file (DAOLib dao/core/Erf.cpp: "ERF V2.0" as UTF-16, the count at 16, entries of 72
    /// bytes from 32: the name as 32 UTF-16 units, where the bytes start, how many).
    fn archive(name: &str, bytes: &[u8]) -> Vec<u8> {
        let utf16 = |text: &str, units: usize| {
            let mut out: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            out.resize(units * 2, 0);
            out
        };
        let mut out = utf16("ERF V2.0", 8);
        out.extend(1u32.to_le_bytes());
        out.extend([0u8; 12]);
        out.extend(utf16(name, 32));
        out.extend(104u32.to_le_bytes());
        out.extend(u32::try_from(bytes.len()).expect("a small file").to_le_bytes());
        assert_eq!(out.len(), 104);
        out.extend(bytes);
        out
    }

    /// The technique the semantic of a definition whose tree is `logic` draws with at `detail`, and whether the
    /// semantic is valid; "" for no technique. A shader named [`GONE`] is not found, every other is.
    fn chosen(logic: &str, detail: i32) -> (String, bool) {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let game: PathBuf = std::env::temp_dir().join(format!(
            "paragon_select_technique_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let data = game.join("packages").join("core").join("data");
        std::fs::create_dir_all(&data).expect("a temporary directory");
        let xml = format!(r#"<Material Name="M"><Semantic Name="{SEMANTIC}">{logic}</Semantic></Material>"#);
        std::fs::write(
            data.join("materials.erf"),
            archive(&format!("{DEFINITION}.xml").to_ascii_lowercase(), xml.as_bytes()),
        )
        .expect("the archive written");
        let found = {
            let materials = Materials::open(&game).expect("the archive opened");
            materials.set_detail(detail);
            let exists = |resource: &str| !resource.starts_with(GONE);
            let semantics = materials
                .semantics(DEFINITION, Some(&exists))
                .unwrap_or_else(|e| panic!("{logic}: {e:?}"));
            assert_eq!(semantics.len(), 1, "{logic}");
            assert_eq!(semantics[0].name, SEMANTIC);
            (semantics[0].technique.clone(), semantics[0].valid)
        };
        let _ = std::fs::remove_dir_all(&game);
        found
    }

    /// A technique called `name` of one pass whose two shaders are `shader`'s.
    fn technique(name: &str, shader: &str) -> String {
        format!(
            r#"<Technique Name="{name}"><Pass Name="P" VertexShader="{shader}.vsh" PixelShader="{shader}.psh" State="a.sta"/></Technique>"#
        )
    }

    /// A block with the test `test` ("" for none) holding the technique `name`, whose passes load.
    fn leaf(test: &str, name: &str) -> String {
        leaf_of(test, name, THERE)
    }

    /// [`leaf`] with the technique's shaders named `shader`.
    fn leaf_of(test: &str, name: &str, shader: &str) -> String {
        let test = if test.is_empty() {
            String::new()
        } else {
            format!("<LogicTest {test}/>")
        };
        format!("<Logic>{test}{}</Logic>", technique(name, shader))
    }

    /// A block whose tests fail gives nothing and the blocks inside it are not walked (0x005073D0): a shader model 2
    /// block fails on the shader model 3 device above detail 0 (`TestsPass` 0x00507280), with the block inside that
    /// would have given a technique; at detail 0 the same tree gives it.
    #[test]
    fn select_technique_0x005073c0_a_block_whose_tests_fail_gives_nothing_with_its_blocks() {
        let tree = format!(r#"<Logic><LogicTest ShaderModel="2"/>{}</Logic>"#, leaf("", "inner"));
        assert_eq!(chosen(&tree, 3), (String::new(), false));
        assert_eq!(chosen(&tree, 0), ("inner".to_owned(), true));
    }

    /// A block whose tests pass gives its own technique when its passes load (0x005073EC), with a test or with none.
    #[test]
    fn select_technique_0x005073c0_a_block_gives_its_technique_when_its_passes_load() {
        assert_eq!(chosen(&leaf(r#"ShaderModel="3""#, "own"), 3), ("own".to_owned(), true));
        assert_eq!(chosen(&leaf("", "own"), 3), ("own".to_owned(), true));
    }

    /// A block whose technique's passes do not load gives nothing (0x005073E0 to 0x005073E9), and the semantic is left
    /// without a technique.
    #[test]
    fn select_technique_0x005073c0_a_technique_whose_passes_do_not_load_gives_nothing() {
        assert_eq!(chosen(&leaf_of("", "own", GONE), 3), (String::new(), false));
        assert_eq!(
            chosen(&leaf_of(r#"ShaderModel="3""#, "own", GONE), 3),
            (String::new(), false)
        );
    }

    /// A block with no technique gives the first technique the blocks inside it give, in the file's order; one whose
    /// tests fail and one whose passes do not load do not stop the ones after them (0x00507437 to 0x00507440).
    #[test]
    fn select_technique_0x005073c0_the_first_inner_block_that_gives_a_technique_is_taken() {
        let tree = format!(
            "<Logic>{}{}{}{}</Logic>",
            leaf(r#"ShaderModel="2""#, "fails"),
            leaf_of("", "unloaded", GONE),
            leaf("", "first"),
            leaf("", "second"),
        );
        assert_eq!(chosen(&tree, 3), ("first".to_owned(), true));
    }

    /// The walk goes into a block inside a block (the call to itself at 0x00507432): the inner one's technique comes
    /// back through both, ahead of a later block of the root; an inner block none of whose own gives one hands on to
    /// the root's next.
    #[test]
    fn select_technique_0x005073c0_an_inner_blocks_inner_block_is_walked() {
        let tree = format!(
            r#"<Logic><Logic><LogicTest ShaderModel="3"/>{}{}</Logic>{}</Logic>"#,
            leaf_of("", "unloaded", GONE),
            leaf("", "deep"),
            leaf("", "later"),
        );
        assert_eq!(chosen(&tree, 3), ("deep".to_owned(), true));
        let tree = format!(
            "<Logic><Logic>{}{}</Logic>{}</Logic>",
            leaf_of("", "unloaded", GONE),
            leaf(r#"ShaderModel="2""#, "fails"),
            leaf("", "later"),
        );
        assert_eq!(chosen(&tree, 3), ("later".to_owned(), true));
    }

    /// A block with no technique, none of whose inner blocks gives one, gives nothing (0x00507442 to 0x00507446), and
    /// the semantic it is the tree of is not valid.
    #[test]
    fn select_technique_0x005073c0_no_inner_block_giving_one_gives_nothing() {
        let tree = format!(
            "<Logic>{}{}</Logic>",
            leaf(r#"ShaderModel="2""#, "fails"),
            leaf_of("", "unloaded", GONE),
        );
        assert_eq!(chosen(&tree, 3), (String::new(), false));
    }

    /// The blocks are taken by `TestsPass` 0x00507280 at the graphics detail: of blocks for HIGH, MEDIUM, LOW and
    /// shader model 2 in that order, detail 3 takes the first, 2 the MEDIUM one (HIGH is admitted at 3 alone), 1 the
    /// LOW one, and 0, where every detail test and shader model 3 test fails, the shader model 2 one.
    #[test]
    fn select_technique_0x005073c0_the_detail_level_picks_the_first_block_it_admits() {
        let tree = format!(
            "<Logic>{}{}{}{}</Logic>",
            leaf(r#"ShaderModel="3" Detail="HIGH""#, "high"),
            leaf(r#"ShaderModel="3" Detail="MEDIUM""#, "medium"),
            leaf(r#"ShaderModel="3" Detail="LOW""#, "low"),
            leaf(r#"ShaderModel="2""#, "sm2"),
        );
        for (detail, wanted) in [(3, "high"), (2, "medium"), (1, "low"), (0, "sm2")] {
            assert_eq!(chosen(&tree, detail), (wanted.to_owned(), true), "detail {detail}");
        }
    }
}
