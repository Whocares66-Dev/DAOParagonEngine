mod read_error_tests {
    use crate::{Error, install};

    /// A failed read is reported with [`Error::READ_ERROR_PREFIX`] and told apart from a missing file.
    #[test]
    fn a_read_error_is_told_apart_from_not_found() {
        let err = Error(install::ReadFailure::ReadError("cannot read selftest.uti".into()).to_string());
        assert!(err.is_read_error(), "{err}");
        assert!(err.0.contains("selftest.uti"), "{err}");
        let missing = Error(install::ReadFailure::NotFound("no resource selftest.uti".into()).to_string());
        assert!(!missing.is_read_error(), "{missing}");
    }

    #[test]
    fn only_the_read_errors_prefix_makes_one() {
        assert!(Error(format!("{}cannot open x.uti", Error::READ_ERROR_PREFIX)).is_read_error());
        assert!(!Error("no readable copy of x.uti".into()).is_read_error());
        assert!(!Error("no table apr_base.gda".into()).is_read_error());
    }
}

mod add_in_record_get_localized_text_tests {
    use crate::Index;

    /// The nine languages `AddInRecord::GetLocalizedText` (0x005EDEE0) names (0x00B01828 down to 0x00B017C4), in the
    /// order it tries them; en-us is the slot left for any other Locale (+0x17C).
    const NAMED: [&str; 9] = [
        "fr-fr", "it-it", "de-de", "es-es", "pl-pl", "ru-ru", "pseudo", "cs-cz", "hu-hu",
    ];

    /// The titles `locale` gives two add-ins of an AddIns.xml made here, over an install holding only their folders:
    /// `Full`, whose Title has a text in every language ("Full in <language>"), and `Sparse`, whose Title has a
    /// DefaultText and a German text only.
    fn titles(locale: &str) -> (String, String) {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "paragon-localized-text-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let (game, documents) = (root.join("game"), root.join("documents"));
        for uid in ["paragon_full", "paragon_sparse"] {
            std::fs::create_dir_all(game.join("Addins").join(uid)).unwrap();
        }
        std::fs::create_dir_all(documents.join("Settings")).unwrap();
        let every: String = std::iter::once("en-us")
            .chain(NAMED)
            .map(|language| format!("<{language}>Full in {language}</{language}>"))
            .collect();
        let xml = format!(
            concat!(
                "<AddInsList>\n",
                "<AddInItem UID=\"paragon_full\" Name=\"Full\" Enabled=\"0\" Format=\"1\" Priority=\"1\">\n",
                "<Title DefaultText=\"Default Full\">{every}</Title><Type>1</Type>\n",
                "</AddInItem>\n",
                "<AddInItem UID=\"paragon_sparse\" Name=\"Sparse\" Enabled=\"0\" Format=\"1\" Priority=\"2\">\n",
                "<Title DefaultText=\"Default Sparse\"><de-de>Sparse in de-de</de-de></Title><Type>1</Type>\n",
                "</AddInItem>\n",
                "</AddInsList>\n"
            ),
            every = every
        );
        std::fs::write(documents.join("Settings").join("AddIns.xml"), xml).unwrap();
        let records = {
            let index = Index::build(&game, Some(&documents), None).expect("index");
            index.addins_in(locale)
        };
        let _ = std::fs::remove_dir_all(&root);
        let names: Vec<&str> = records.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["paragon_full", "paragon_sparse"], "the records, by priority");
        (records[0].title.clone(), records[1].title.clone())
    }

    /// A Locale naming one of the nine languages gives the record's text in it (0x005EDF75 to 0x005EE051).
    #[test]
    fn a_named_locale_gives_the_text_in_its_language() {
        for language in NAMED {
            assert_eq!(titles(language).0, format!("Full in {language}"), "{language}");
        }
    }

    /// Any other Locale gives the en-us text, the +0x17C slot (0x005EE059): en-us itself, none, a language with no
    /// slot.
    #[test]
    fn any_other_locale_gives_the_en_us_text() {
        for locale in ["en-us", "", "ja-jp", "en-gb"] {
            assert_eq!(titles(locale).0, "Full in en-us", "{locale:?}");
        }
    }

    /// The Locale is lowercased before it is matched (0x004C3970 at 0x005EDF3D), and matched whole (0x004C0E10): a part
    /// of a language's name, or more than it, is no language and gives en-us's.
    #[test]
    fn the_locale_is_matched_whole_in_any_case() {
        assert_eq!(titles("DE-DE").0, "Full in de-de");
        assert_eq!(titles("De-dE").0, "Full in de-de");
        assert_eq!(titles("Pseudo").0, "Full in pseudo");
        for locale in ["de", "de-de-x", "de-de ", "xde-de", "de_de"] {
            assert_eq!(titles(locale).0, "Full in en-us", "{locale:?}");
        }
    }

    /// The slot is returned as it stands: a record with no text in the language has no title there, neither its
    /// DefaultText nor another language's, and the fall to en-us's slot is as empty where en-us has none.
    #[test]
    fn a_slot_with_no_text_gives_none_and_never_the_default_text() {
        assert_eq!(titles("de-de").1, "Sparse in de-de");
        for locale in ["en-us", "fr-fr", "hu-hu", "ja-jp", ""] {
            assert_eq!(titles(locale).1, "", "{locale:?}");
        }
    }

    /// [`Index::addins`] hands the options' Locale ([`language`]) to the same rule: what it gives is what
    /// [`Index::addins_in`] gives for that language.
    #[test]
    fn the_add_ins_of_the_game_are_those_in_its_language() {
        let root = std::env::temp_dir().join(format!("paragon-localized-text-own-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Settings")).unwrap();
        std::fs::create_dir_all(root.join("game/Addins/paragon_one")).unwrap();
        std::fs::write(
            root.join("Settings").join("AddIns.xml"),
            "<AddInsList><AddInItem UID=\"paragon_one\" Name=\"One\" Enabled=\"0\" Format=\"1\" Priority=\"1\">\
             <Title DefaultText=\"Default\"><fr-fr>Une</fr-fr></Title><Type>1</Type></AddInItem></AddInsList>",
        )
        .unwrap();
        let index = Index::build(&root.join("game"), Some(&root), None).expect("index");
        // Another test sets the language for a moment: either reading of it gives this record no title but fr-fr's.
        let own = index.addins();
        drop(index);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].name, "paragon_one");
        assert_eq!(
            own[0].title, "",
            "en-us (or de-de) has no text; the DefaultText is not taken"
        );
    }
}
