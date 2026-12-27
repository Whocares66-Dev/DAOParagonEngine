use super::*;

/// A project's bytes, built field by field.
#[derive(Default)]
struct Build(Vec<u8>);

impl Build {
    fn u16(mut self, v: u16) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn i16(mut self, v: i16) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn u32(mut self, v: u32) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn i32(mut self, v: i32) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn f32(mut self, v: f32) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn zeros(mut self, n: usize) -> Self {
        self.0.extend(std::iter::repeat_n(0u8, n));
        self
    }
    /// A string as the file has one: its length with the NUL, the bytes, the NUL.
    fn text(mut self, s: &str) -> Self {
        self.0.extend((s.len() as u32 + 1).to_le_bytes());
        self.0.extend(s.as_bytes());
        self.0.push(0);
        self
    }
    fn raw(mut self, bytes: &[u8]) -> Self {
        self.0.extend(bytes);
        self
    }
    /// Writes `write` only when `version >= min_version`.
    fn since(self, version: u32, min_version: u32, write: impl FnOnce(Self) -> Self) -> Self {
        if version >= min_version { write(self) } else { self }
    }
    /// The header, one bank and the root category with no children.
    fn head(name: &str) -> Self {
        Self::head_in(name, VERSION)
    }
    /// [`Build::head`] with an explicit FEV1 version.
    fn head_in(name: &str, version: u32) -> Self {
        Self::default()
            .raw(b"FEV1")
            .u32(version)
            .u32(20)
            .u32(21)
            .text(name)
            .u32(1) // banks
            .u32(0x80)
            .u32(2)
            .text("music_bank")
            .text("master")
            .f32(1.0)
            .f32(0.0)
            .u32(0)
            .u32(0)
            .u32(0) // children
    }
    /// An instance's 58 bytes: definition 3, from 0.25 for 0.5 of the range, looping without limit.
    fn instance(self) -> Self {
        self.u16(3)
            .f32(0.25)
            .f32(0.5)
            .u32(1)
            .u32(2)
            .i32(-1)
            .zeros(16)
            .f32(1.0)
            .f32(-1.0)
            .f32(-1.0)
            .u32(4)
            .u32(5)
    }
    /// An event up to its layer count: type, name, GUID and the 132 bytes of fixed properties, with a volume of
    /// 0.5, fades of 100 and 200 ms and 3 playbacks at most.
    fn event_head(self, kind: u32, name: &str, layers: u32) -> Self {
        self.event_head_in(kind, name, layers, VERSION)
    }
    /// [`Build::event_head`] at an explicit FEV1 version.
    fn event_head_in(self, kind: u32, name: &str, layers: u32, version: u32) -> Self {
        self.u32(kind)
            .text(name)
            .since(version, VERSION_EVENT_GUID, |b| b.raw(&[7; 16]))
            .f32(0.5) // volume
            .zeros(12)
            .u32(41)
            .u32(3) // max playbacks
            .since(version, VERSION_EVENT_UNKNOWN24, |b| b.u32(10000))
            .u32(0x10) // mode
            .f32(1.0)
            .f32(40.0)
            .u32(0)
            .zeros(32) // speakers
            .zeros(12) // cone
            .zeros(20) // max playbacks behaviour to spread
            .u32(100)
            .u32(200)
            .zeros(16)
            .u32(layers)
    }
    /// The parts after the groups, all empty.
    fn tail(self) -> Vec<u8> {
        self.u32(0).u32(0).u32(0).raw(b"comp\0\0\0\0").0
    }
}

/// A project of one group "VO" (with a user property), holding a subgroup "deep" with one simple event and one
/// complex event of its own.
fn sample() -> Vec<u8> {
    sample_in(VERSION)
}

/// [`sample`] at an explicit FEV1 version.
fn sample_in(version: u32) -> Vec<u8> {
    Build::head_in("proj", version)
        .u32(1) // groups
        .text("VO")
        .u32(1) // properties
        .text("Disable2DAProbabilities")
        .u32(0)
        .i32(1)
        .u32(1) // subgroups
        .u32(1) // events
        // the subgroup
        .text("deep")
        .u32(0)
        .u32(0)
        .u32(1)
        .event_head_in(16, "one", 1, version)
        .instance()
        .u32(1)
        .text("VOambient")
        // the group's own event
        .event_head_in(8, "two", 1, version)
        .u16(9) // layer flags
        .i16(-2) // priority
        .i16(0) // parameter
        .u16(1) // instances
        .u16(1) // envelopes
        .instance()
        .i32(0) // envelope's parameter
        .text("FMOD Lowpass Simple")
        .u32(11)
        .u32(0x204)
        .since(version, VERSION_ENVELOPE_UNKNOWN2, |b| b.u32(12))
        .u32(2) // points
        .f32(0.0)
        .f32(1.0)
        .u32(1)
        .f32(1.0)
        .f32(0.25)
        .u32(2)
        .u32(13)
        .u32(14)
        .u32(2) // parameters
        .text("time")
        .f32(0.2)
        .f32(0.0)
        .f32(5.0)
        .u32(3)
        .f32(0.5)
        .u32(15)
        .u32(16)
        .text("#music: bhm_mage_end , 1")
        .zeros(28)
        .u32(3) // properties
        .text("UseMaxPlaybacksFix")
        .u32(0)
        .i32(1)
        .text("gain")
        .u32(1)
        .f32(0.75)
        .text("note")
        .u32(2)
        .text("hello")
        .u32(1)
        .text("music")
        .tail()
}

/// A project shall give its name, its banks and its category tree as the file has them, and every event with the
/// path made of the project's name, its groups from the top and its own name, a group's subgroups before the
/// group's own events.
#[test]
fn a_project_gives_its_banks_categories_and_events_by_path_in_file_order() {
    let project = Project::parse(&sample()).unwrap();
    assert_eq!((project.name.as_str(), project.unknown), ("proj", [20, 21]));
    assert_eq!(
        project.banks,
        [Bank {
            flags: 0x80,
            unknown: 2,
            name: "music_bank".into()
        }]
    );
    assert_eq!(
        (project.categories.name.as_str(), project.categories.volume),
        ("master", 1.0)
    );
    let paths: Vec<_> = project.events().into_iter().map(|e| e.path).collect();
    assert_eq!(paths, ["proj/VO/deep/one", "proj/VO/two"]);
    assert_eq!(project.groups[0].events[0].category, "music");
    assert_eq!(project.trailer, b"comp\0\0\0\0");
}

#[test]
fn event_listing_keeps_duplicate_paths_in_subgroup_first_order() {
    let mut project = Project::parse(&sample()).unwrap();
    project.name = "audio/proj".into();
    let top = &mut project.groups[0];
    top.events[0].name = "deep/one".into();

    // paragon-data's Project::position takes the first match in this listing.
    let events = project.events();
    let listed: Vec<_> = events
        .iter()
        .map(|e| (e.path.as_str(), e.event.category.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            ("audio/proj/VO/deep/one", "VOambient"),
            ("audio/proj/VO/deep/one", "music")
        ]
    );
}

/// A simple event shall be read as one layer of one instance with no controlling parameter, no parameters and no
/// user properties; its fixed properties, its last word and its category are read as a complex event's are.
#[test]
fn a_simple_event_is_one_layer_of_one_instance() {
    let project = Project::parse(&sample()).unwrap();
    let one = &project.groups[0].groups[0].events[0];
    assert!(one.simple);
    assert_eq!(
        (
            one.volume,
            one.priority,
            one.max_playbacks,
            one.fade_in_ms,
            one.fade_out_ms
        ),
        (0.5, 41, 3, 100, 200)
    );
    assert_eq!((one.min_distance, one.max_distance, one.mode), (1.0, 40.0, 0x10));
    assert_eq!(one.guid, [7; 16]);
    assert_eq!(one.layers.len(), 1);
    assert_eq!(one.layers[0].parameter_index(), None);
    let instance = &one.layers[0].instances[0];
    assert_eq!((instance.definition, instance.start, instance.length), (3, 0.25, 0.5));
    assert_eq!((instance.loop_mode, instance.unknown1, instance.loop_count), (1, 2, -1));
    assert_eq!(
        (instance.unknown3, instance.fade_in_curve, instance.fade_out_curve),
        ([1.0, -1.0, -1.0], 4, 5)
    );
    assert!(one.parameters.is_empty() && one.properties.is_empty());
    assert_eq!((one.unknown_tail, one.category.as_str()), (1, "VOambient"));
}

/// A complex event's parameter shall be read whole: its name, its velocity, its range, its flags and its seek
/// speed; and a layer's envelope whole: the parameter it runs over, the effect it drives, its flags and each
/// point's place, value and curve shape.
#[test]
fn a_complex_events_parameters_and_envelopes_are_read_whole() {
    let project = Project::parse(&sample()).unwrap();
    let two = &project.groups[0].events[0];
    assert!(!two.simple);
    let time = &two.parameters[0];
    assert_eq!(
        (time.name.as_str(), time.velocity, time.min, time.max),
        ("time", 0.2, 0.0, 5.0)
    );
    assert_eq!((time.flags, time.seek_speed, time.unknown), (3, 0.5, [15, 16]));
    let layer = &two.layers[0];
    assert_eq!((layer.flags, layer.priority, layer.parameter_index()), (9, -2, Some(0)));
    let envelope = &layer.envelopes[0];
    assert_eq!(
        (envelope.parameter_index(), envelope.dsp.as_str()),
        (Some(0), "FMOD Lowpass Simple")
    );
    assert_eq!(
        (envelope.unknown1, envelope.flags, envelope.unknown2, envelope.unknown3),
        (11, 0x204, 12, [13, 14])
    );
    assert_eq!(
        envelope.points,
        [
            EnvelopePoint {
                x: 0.0,
                y: 1.0,
                curve: 1
            },
            EnvelopePoint {
                x: 1.0,
                y: 0.25,
                curve: 2
            }
        ]
    );
}

/// A user property shall be an integer, a float or a text by its type word, on a group and on an event alike, and
/// be found on its event by its name as written.
#[test]
fn a_user_property_is_an_integer_a_float_or_a_text_by_its_type() {
    let project = Project::parse(&sample()).unwrap();
    assert_eq!(
        project.groups[0].properties,
        [Property {
            name: "Disable2DAProbabilities".into(),
            value: PropertyValue::Integer(1)
        }]
    );
    let two = &project.groups[0].events[0];
    assert_eq!(
        two.property("UseMaxPlaybacksFix").map(|p| &p.value),
        Some(&PropertyValue::Integer(1))
    );
    assert_eq!(
        two.property("gain").map(|p| &p.value),
        Some(&PropertyValue::Float(0.75))
    );
    assert_eq!(
        two.property("note").map(|p| &p.value),
        Some(&PropertyValue::Text("hello".into()))
    );
    assert_eq!(two.property("usemaxplaybacksfix"), None);
}

/// A sound definition shall name its template by index and hold its entries, each a wave of a bank by the sample's
/// index there, an oscillator or a silence by its type word; and a reverb preset its name and fourteen values.
#[test]
fn definitions_templates_and_reverbs_follow_the_groups() {
    let bytes = Build::head("p")
        .u32(0) // groups
        .u32(1) // templates
        .u32(5)
        .u32(100)
        .u32(200)
        .u32(2)
        .f32(0.5)
        .zeros(12)
        .f32(0.1)
        .f32(-1.0)
        .zeros(12)
        .f32(0.2)
        .f32(3.0)
        .u32(1) // definitions
        .text("/vo/line")
        .u32(0)
        .u32(3)
        .u32(0)
        .u32(100)
        .text("vo/36641_m.wav")
        .text("music_bank")
        .u32(7)
        .u32(1500)
        .u32(1)
        .u32(50)
        .u32(2)
        .f32(440.0)
        .u32(2)
        .u32(25)
        .u32(1) // reverbs
        .text("DA_parking_lot")
        .i32(-1000)
        .i32(-200)
        .f32(0.0)
        .f32(1.5)
        .f32(0.8)
        .i32(-300)
        .f32(0.01)
        .i32(-400)
        .f32(0.02)
        .f32(100.0)
        .f32(90.0)
        .f32(5000.0)
        .i32(-50)
        .f32(250.0)
        .zeros(76)
        .0;
    let project = Project::parse(&bytes).unwrap();
    let template = &project.templates[0];
    assert_eq!(
        (
            template.play_mode,
            template.spawn_min,
            template.spawn_max,
            template.max_spawned
        ),
        (5, 100, 200, 2)
    );
    assert_eq!(
        (template.volume, template.volume_randomization, template.pitch),
        (0.5, 0.1, -1.0)
    );
    assert_eq!(
        (template.pitch_randomization, template.position_randomization),
        (0.2, 3.0)
    );
    let definition = &project.definitions[0];
    assert_eq!(definition.name, "/vo/line");
    assert_eq!(definition.template, 0);
    assert_eq!(
        definition.entries,
        [
            Entry {
                weight: 100,
                sound: Sound::Wave {
                    file: "vo/36641_m.wav".into(),
                    bank: "music_bank".into(),
                    sample_index: 7,
                    length_ms: 1500
                }
            },
            Entry {
                weight: 50,
                sound: Sound::Oscillator {
                    oscillator: 2,
                    frequency: 440.0
                }
            },
            Entry {
                weight: 25,
                sound: Sound::Silence
            },
        ]
    );
    let reverb = &project.reverbs[0];
    assert_eq!(
        (reverb.name.as_str(), reverb.room, reverb.room_hf, reverb.decay_time),
        ("DA_parking_lot", -1000, -200, 1.5)
    );
    assert_eq!(
        (reverb.reflections, reverb.reverb, reverb.room_lf, reverb.lf_reference),
        (-300, -400, -50, 250.0)
    );
    assert!(project.trailer.is_empty());
}

#[test]
fn an_embedded_nul_ends_the_name_but_consumes_the_whole_field() {
    let bytes = Build::head("a\0b").zeros(16).raw(b"tail").0;
    let project = Project::parse(&bytes).unwrap();
    assert_eq!(project.name, "a");
    assert_eq!(project.trailer, b"tail");
}

/// Every version in `TOOLSET_VERSION..=VERSION` reads with `fmod_event.dll`'s exact per-field version gates:
/// `Event::unknown24` (`>= 0x380000`, default `10000`), `Envelope::unknown2` (`>= 0x390000`, default `0`), and
/// `Event::guid` (`>= 0x3A0000`, default zeros).
#[test]
fn fev1_versions_between_toolset_and_game_gate_each_field_per_fmod() {
    let game_bytes = sample();
    let game = Project::parse(&game_bytes).unwrap();
    for (version, expected_shorter, has_guid, has_env_u2) in [
        (TOOLSET_VERSION, 2 * (16 + 4) + 4, false, false),
        (0x0035_0000, 2 * (16 + 4) + 4, false, false),
        (VERSION_EVENT_UNKNOWN24, 2 * 16 + 4, false, false),
        (VERSION_ENVELOPE_UNKNOWN2, 2 * 16, false, true),
        (VERSION, 0, true, true),
    ] {
        let bytes = sample_in(version);
        assert_eq!(game_bytes.len() - bytes.len(), expected_shorter, "{version:#010x}");
        let parsed = Project::parse(&bytes).unwrap();
        let mut expected = game.clone();
        expected.version = version;
        if !has_guid {
            expected.groups[0].groups[0].events[0].guid = [0; 16];
            expected.groups[0].events[0].guid = [0; 16];
        }
        if !has_env_u2 {
            expected.groups[0].events[0].layers[0].envelopes[0].unknown2 = 0;
        }
        assert_eq!(parsed, expected, "{version:#010x}");
        let two = &parsed.groups[0].events[0];
        assert_eq!((two.unknown24, two.layers[0].envelopes[0].flags), (10000, 0x204));
        assert_eq!(parsed.trailer, b"comp\0\0\0\0");
    }
}

/// Bytes that are not an FEV1 project of a version this reads shall be refused, and so shall a project cut short
/// anywhere, with an error and never a panic.
#[test]
fn what_is_not_a_whole_fev1_project_is_refused() {
    let whole = sample();
    for bytes in [b"FEV2....".as_slice(), b"FE"] {
        let error = Project::parse(bytes).unwrap_err();
        assert_eq!((error.at, error.what), (0, "the FEV1 magic"));
    }
    let error = Project::parse(&whole[..15]).unwrap_err();
    assert_eq!((error.at, error.what), (12, "the header's unknown words"));
    for version in [0x0040_0000u32, 0x003A_0001, 0x0033_FFFF, 0x0033_0000] {
        let mut other = whole.clone();
        other[4..8].copy_from_slice(&version.to_le_bytes());
        assert_eq!(Project::parse(&other).unwrap_err().at, 4, "{version:#010x}");
    }
    // The last eight bytes are the trailer, which may be any length; every cut before them falls inside a part.
    for whole in [
        whole,
        sample_in(VERSION_ENVELOPE_UNKNOWN2),
        sample_in(VERSION_EVENT_UNKNOWN24),
        sample_in(TOOLSET_VERSION),
    ] {
        for cut in 0..whole.len() - 8 {
            assert!(Project::parse(&whole[..cut]).is_err(), "cut at {cut}");
        }
    }
}

/// A count that asks for more than the rest of the file could hold shall be refused where it is read, before
/// anything is made for it: a bank count, a string's length, a layer's instance count, a group's counts.
#[test]
fn a_count_the_file_cannot_hold_is_refused() {
    let banks = Build::default()
        .raw(b"FEV1")
        .u32(0x003A_0000)
        .u32(0)
        .u32(0)
        .text("p")
        .u32(u32::MAX)
        .zeros(64)
        .0;
    assert_eq!(Project::parse(&banks).unwrap_err().what, "the bank count");
    let name = Build::default()
        .raw(b"FEV1")
        .u32(0x003A_0000)
        .u32(0)
        .u32(0)
        .u32(u32::MAX)
        .zeros(64)
        .0;
    let error = Project::parse(&name).unwrap_err();
    assert_eq!((error.at, error.what), (16, "the project's name"));
    let layer = Build::head("p")
        .u32(1)
        .text("g")
        .u32(0)
        .u32(0)
        .u32(1)
        .event_head(8, "e", 1)
        .u16(0)
        .i16(0)
        .i16(-1)
        .u16(u16::MAX)
        .u16(0)
        .zeros(64)
        .0;
    assert_eq!(Project::parse(&layer).unwrap_err().what, "a layer's instance count");
    let group = Build::head("p")
        .u32(1)
        .text("g")
        .u32(0)
        .u32(u32::MAX)
        .u32(u32::MAX)
        .zeros(64)
        .0;
    assert_eq!(Project::parse(&group).unwrap_err().what, "a group's counts");
}

/// An event of a type other than 8 or 16, a simple event with a layer count other than 1, and a user property or
/// an entry of a type other than 0, 1 or 2 shall be refused.
#[test]
fn an_unknown_type_word_is_refused() {
    let event = |kind, layers| {
        Build::head("p")
            .u32(1)
            .text("g")
            .u32(0)
            .u32(0)
            .u32(1)
            .event_head(kind, "e", layers)
            .zeros(128)
            .0
    };
    assert_eq!(
        Project::parse(&event(4, 1)).unwrap_err().what,
        "an event's type (8 or 16)"
    );
    assert_eq!(
        Project::parse(&event(16, 2)).unwrap_err().what,
        "a simple event's layer count (1)"
    );
    let property = Build::head("p").u32(1).text("g").u32(1).text("n").u32(3).zeros(64).0;
    assert_eq!(
        Project::parse(&property).unwrap_err().what,
        "a user property's type (0, 1 or 2)"
    );
    let entry = Build::head("p")
        .u32(0)
        .u32(0)
        .u32(1)
        .text("d")
        .u32(0)
        .u32(1)
        .u32(9)
        .u32(1)
        .zeros(64)
        .0;
    assert_eq!(Project::parse(&entry).unwrap_err().what, "an entry's type (0, 1 or 2)");
}
