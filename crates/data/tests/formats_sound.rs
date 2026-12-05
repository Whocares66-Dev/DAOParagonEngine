//! paragon-formats' readers of the sound projects (`.fev`) and the sample banks (`.fsb`) against DAOLib's, the oracle
//! until the switch: every such file of the player's install is read both ways and every value the bindings give of
//! DAOLib's reading is compared, the first file and field that differ named. A bank's first and last samples' bytes are
//! compared too (those of a megabyte or less), which checks where the new reader places each sample's data, and the
//! first IMA ADPCM sample of each bank is decoded both ways. Skipped where there is no install (PARAGON_GAME names
//! another than GOG's).

use daolib_sys::{Codec, Fev, FevPropertyValue, Fsb};
use paragon_formats::{fev, fsb};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// The install's folder; none where the game is not installed.
fn game() -> Option<PathBuf> {
    let game = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
    game.join("bin_ship").exists().then_some(game)
}

/// Every file under `folder` with that extension, in any case, sorted.
fn files(folder: &Path, extension: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut left = vec![folder.to_path_buf()];
    while let Some(next) = left.pop() {
        let Ok(entries) = std::fs::read_dir(&next) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                left.push(path);
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension)) {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// Fails naming the file and the field where the two readings differ.
fn same<T: PartialEq + std::fmt::Debug>(file: &Path, field: &str, new: T, old: T) {
    assert!(
        new == old,
        "{}: {field}: paragon-formats {new:?}, DAOLib {old:?}",
        file.display()
    );
}

/// A float as its bits, so that a NaN compares as itself.
fn bits(v: f32) -> u32 {
    v.to_bits()
}

fn property(value: &fev::PropertyValue) -> FevPropertyValue {
    match value {
        fev::PropertyValue::Integer(v) => FevPropertyValue::Integer(*v),
        fev::PropertyValue::Float(v) => FevPropertyValue::Float(*v),
        fev::PropertyValue::Text(v) => FevPropertyValue::Text(v.clone()),
    }
}

/// A user property as (name, type, the value's bits or text), so that floats compare by their bits.
fn property_key(name: &str, value: &FevPropertyValue) -> (String, u8, u32, String) {
    match value {
        FevPropertyValue::Integer(v) => (name.to_owned(), 0, *v as u32, String::new()),
        FevPropertyValue::Float(v) => (name.to_owned(), 1, v.to_bits(), String::new()),
        FevPropertyValue::Text(v) => (name.to_owned(), 2, 0, v.clone()),
    }
}

fn compare_event(file: &Path, new: &fev::EventPath<'_>, old: &daolib_sys::FevEvent) {
    let at = |field: &str| format!("event {}: {field}", new.path);
    let e = new.event;
    same(file, &at("path"), new.path.as_str(), old.path.as_str());
    same(file, &at("category"), e.category.as_str(), old.category.as_str());
    same(file, &at("simple"), e.simple, old.simple);
    same(file, &at("volume"), bits(e.volume), bits(old.volume));
    same(file, &at("pitch"), bits(e.pitch), bits(old.pitch));
    same(
        file,
        &at("pitch randomization"),
        bits(e.pitch_randomization),
        bits(old.pitch_randomization),
    );
    same(
        file,
        &at("volume randomization"),
        bits(e.volume_randomization),
        bits(old.volume_randomization),
    );
    same(file, &at("max playbacks"), e.max_playbacks, old.max_playbacks);
    same(file, &at("mode"), e.mode, old.mode);
    same(file, &at("min distance"), bits(e.min_distance), bits(old.min_distance));
    same(file, &at("max distance"), bits(e.max_distance), bits(old.max_distance));
    same(file, &at("cone inside"), bits(e.cone_inside), bits(old.cone_inside));
    same(file, &at("cone outside"), bits(e.cone_outside), bits(old.cone_outside));
    same(
        file,
        &at("cone outside volume"),
        bits(e.cone_outside_volume),
        bits(old.cone_outside_volume),
    );
    same(file, &at("fade in"), e.fade_in_ms, old.fade_in_ms);
    same(file, &at("fade out"), e.fade_out_ms, old.fade_out_ms);

    let new_parameters: Vec<_> = e
        .parameters
        .iter()
        .map(|p| (p.name.clone(), bits(p.min), bits(p.max)))
        .collect();
    let old_parameters: Vec<_> = old
        .parameters
        .iter()
        .map(|p| (p.name.clone(), bits(p.min), bits(p.max)))
        .collect();
    same(file, &at("parameters"), new_parameters, old_parameters);

    let new_properties: Vec<_> = e
        .properties
        .iter()
        .map(|p| property_key(&p.name, &property(&p.value)))
        .collect();
    let old_properties: Vec<_> = old
        .properties
        .iter()
        .map(|(name, value)| property_key(name, value))
        .collect();
    same(file, &at("user properties"), new_properties, old_properties);

    same(file, &at("layer count"), e.layers.len(), old.layers.len());
    for (l, (layer, old_layer)) in e.layers.iter().zip(&old.layers).enumerate() {
        let at = |field: &str| format!("event {} layer {l}: {field}", new.path);
        same(file, &at("parameter"), layer.parameter_index(), old_layer.parameter);
        let new_instances: Vec<_> = layer
            .instances
            .iter()
            .map(|i| {
                (
                    u32::from(i.definition),
                    bits(i.start),
                    bits(i.length),
                    i.loop_mode,
                    i.loop_count,
                    i.unknown1,
                )
            })
            .collect();
        let old_instances: Vec<_> = old_layer
            .instances
            .iter()
            .map(|i| {
                (
                    i.definition,
                    bits(i.start),
                    bits(i.length),
                    i.loop_mode,
                    i.loop_count,
                    i.mode,
                )
            })
            .collect();
        same(file, &at("instances"), new_instances, old_instances);
        same(
            file,
            &at("envelope count"),
            layer.envelopes.len(),
            old_layer.envelopes.len(),
        );
        for (n, (envelope, old_envelope)) in layer.envelopes.iter().zip(&old_layer.envelopes).enumerate() {
            let at = |field: &str| format!("event {} layer {l} envelope {n}: {field}", new.path);
            same(
                file,
                &at("parameter"),
                envelope.parameter_index(),
                old_envelope.parameter,
            );
            same(file, &at("effect"), envelope.dsp.as_str(), old_envelope.dsp.as_str());
            same(file, &at("flags"), envelope.flags, old_envelope.flags);
            let new_points: Vec<_> = envelope
                .points
                .iter()
                .map(|p| (bits(p.x), bits(p.y), p.curve))
                .collect();
            let old_points: Vec<_> = old_envelope
                .points
                .iter()
                .map(|p| (bits(p.0), bits(p.1), p.2))
                .collect();
            same(file, &at("points"), new_points, old_points);
        }
    }
}

fn compare_project(file: &Path, new: &fev::Project, old: &Fev) {
    same(file, "name", new.name.as_str(), old.name.as_str());
    let banks: Vec<_> = new.banks.iter().map(|b| b.name.clone()).collect();
    same(file, "banks", banks, old.banks.clone());

    let events = new.events();
    same(file, "event count", events.len(), old.events.len());
    for (event, old_event) in events.iter().zip(&old.events) {
        compare_event(file, event, old_event);
    }

    // The bindings give the top-level groups' user properties in one list, each with its group's name.
    let new_groups: Vec<_> = new
        .groups
        .iter()
        .flat_map(|g| {
            g.properties
                .iter()
                .map(|p| (g.name.clone(), property_key(&p.name, &property(&p.value))))
        })
        .collect();
    let old_groups: Vec<_> = old
        .group_properties
        .iter()
        .map(|p| (p.group.clone(), property_key(&p.name, &p.value)))
        .collect();
    same(file, "group properties", new_groups, old_groups);

    same(
        file,
        "sound definition count",
        new.definitions.len(),
        old.definitions.len(),
    );
    for (d, (definition, old_definition)) in new.definitions.iter().zip(&old.definitions).enumerate() {
        let at = |field: &str| format!("sound definition {d} ({}): {field}", definition.name);
        same(
            file,
            &at("name"),
            definition.name.as_str(),
            old_definition.name.as_str(),
        );
        // The bindings give a definition its template's values, zeros where it names a template the project lacks.
        let template = new.templates.get(definition.template as usize);
        let new_template = template.map_or((0, 0, 0, 0, 0, 0, 0, 0, [0; 6]), |t| {
            (
                t.play_mode,
                bits(t.volume),
                bits(t.pitch),
                bits(t.volume_randomization),
                bits(t.pitch_randomization),
                t.spawn_min,
                t.spawn_max,
                t.max_spawned,
                [
                    t.unknown1[0],
                    t.unknown1[1],
                    t.unknown1[2],
                    t.unknown2[0],
                    t.unknown2[1],
                    t.unknown2[2],
                ],
            )
        });
        let old_template = (
            old_definition.play_mode,
            bits(old_definition.volume),
            bits(old_definition.pitch),
            bits(old_definition.volume_randomization),
            bits(old_definition.pitch_randomization),
            old_definition.spawn_min,
            old_definition.spawn_max,
            old_definition.max_spawned,
            old_definition.unknown,
        );
        same(file, &at("template"), new_template, old_template);
        let new_entries: Vec<_> = definition
            .entries
            .iter()
            .map(|e| match &e.sound {
                fev::Sound::Wave {
                    file,
                    bank,
                    sample_index,
                    length_ms,
                } => (0, e.weight, bank.clone(), file.clone(), *sample_index, *length_ms),
                fev::Sound::Oscillator { .. } => (1, e.weight, String::new(), String::new(), 0, 0),
                fev::Sound::Silence => (2, e.weight, String::new(), String::new(), 0, 0),
            })
            .collect();
        let old_entries: Vec<_> = old_definition
            .entries
            .iter()
            .map(|e| {
                (
                    e.kind,
                    e.weight,
                    e.bank.clone(),
                    e.file.clone(),
                    e.sample_index,
                    e.length_ms,
                )
            })
            .collect();
        same(file, &at("entries"), new_entries, old_entries);
    }

    same(file, "reverb count", new.reverbs.len(), old.reverbs.len());
    for (r, (reverb, old_reverb)) in new.reverbs.iter().zip(&old.reverbs).enumerate() {
        let new_values = (
            reverb.name.clone(),
            [
                reverb.room,
                reverb.room_hf,
                reverb.reflections,
                reverb.reverb,
                reverb.room_lf,
            ],
            [
                reverb.room_rolloff,
                reverb.decay_time,
                reverb.decay_hf_ratio,
                reverb.reflect_delay,
                reverb.reverb_delay,
                reverb.diffusion,
                reverb.density,
                reverb.hf_reference,
                reverb.lf_reference,
            ]
            .map(bits),
        );
        let old_values = (
            old_reverb.name.clone(),
            [
                old_reverb.room,
                old_reverb.room_hf,
                old_reverb.reflections,
                old_reverb.reverb,
                old_reverb.room_lf,
            ],
            [
                old_reverb.room_rolloff,
                old_reverb.decay_time,
                old_reverb.decay_hf_ratio,
                old_reverb.reflect_delay,
                old_reverb.reverb_delay,
                old_reverb.diffusion,
                old_reverb.density,
                old_reverb.hf_reference,
                old_reverb.lf_reference,
            ]
            .map(bits),
        );
        same(file, &format!("reverb {r}"), new_values, old_values);
    }
}

/// For every event project of the install, paragon-formats' reader shall accept it where DAOLib's does and refuse it
/// where DAOLib's does, and give the same project: its name, its banks, every event by path with its fixed
/// properties, parameters, layers, instances, envelopes and user properties, the groups' user properties, every sound
/// definition with its template and entries, and the reverb presets.
#[test]
fn every_event_project_of_the_install_reads_as_daolib_reads_it() {
    let Some(game) = game() else { return };
    let projects = files(&game, "fev");
    assert!(!projects.is_empty(), "the install has no .fev");
    for file in &projects {
        let bytes = std::fs::read(file).expect("the project's bytes");
        match (fev::Project::parse(&bytes), Fev::parse(&bytes)) {
            (Ok(new), Ok(old)) => compare_project(file, &new, &old),
            (Err(_), Err(_)) => {}
            (Ok(_), Err(old)) => panic!("{}: paragon-formats reads it, DAOLib does not: {old}", file.display()),
            (Err(new), Ok(_)) => panic!("{}: DAOLib reads it, paragon-formats does not: {new}", file.display()),
        }
    }
}

/// The start of a bank's file that holds its header and its samples' headers, and the file's size.
fn bank_headers(file: &Path) -> std::io::Result<(Vec<u8>, u64)> {
    let mut input = std::fs::File::open(file)?;
    let size = input.metadata()?.len();
    let mut head = vec![0; fsb::HEADER_SIZE.min(size as usize)];
    input.read_exact(&mut head)?;
    // A file that is no bank is handed on as it is, for the reader to refuse.
    let wanted = fsb::headers_len(&head)
        .map_or(head.len() as u64, |len| len as u64)
        .min(size);
    head.resize(wanted as usize, 0);
    input.seek(SeekFrom::Start(0))?;
    input.read_exact(&mut head)?;
    Ok((head, size))
}

/// The bytes of `file` from `offset` for `size`.
fn bytes_at(file: &Path, offset: u64, size: u32) -> std::io::Result<Vec<u8>> {
    let mut input = std::fs::File::open(file)?;
    input.seek(SeekFrom::Start(offset))?;
    let mut out = vec![0; size as usize];
    input.read_exact(&mut out)?;
    Ok(out)
}

fn codec(codec: fsb::Codec) -> Codec {
    match codec {
        fsb::Codec::Pcm8 => Codec::Pcm8,
        fsb::Codec::Pcm16 => Codec::Pcm16,
        fsb::Codec::ImaAdpcm => Codec::ImaAdpcm,
        fsb::Codec::Mpeg => Codec::Mpeg,
        fsb::Codec::Other => Codec::Other,
    }
}

/// The most of a sample's bytes this test reads to compare them: the music's samples are tens of megabytes.
const COMPARED_BYTES: u32 = 1 << 20;

/// For every sample bank of the install, paragon-formats' reader shall accept it where DAOLib's does and refuse it
/// where DAOLib's does, and give the same samples in the same order: each one's name, length, size, rate, channels,
/// codec, mode and sync points; the first and the last sample's bytes shall be the bytes DAOLib reads for them; and
/// the bank's first IMA ADPCM sample shall decode to the same PCM.
#[test]
fn every_sample_bank_of_the_install_reads_as_daolib_reads_it() {
    let Some(game) = game() else { return };
    let banks = files(&game, "fsb");
    assert!(!banks.is_empty(), "the install has no .fsb");
    for file in &banks {
        let (headers, size) = bank_headers(file).expect("the bank's headers");
        let (new, old) = match (fsb::Bank::parse_headers(&headers, size), Fsb::open(file)) {
            (Ok(new), Ok(old)) => (new, old),
            (Err(_), Err(_)) => continue,
            (Ok(_), Err(old)) => panic!("{}: paragon-formats reads it, DAOLib does not: {old}", file.display()),
            (Err(new), Ok(_)) => panic!("{}: DAOLib reads it, paragon-formats does not: {new}", file.display()),
        };
        same(file, "sample count", new.samples.len(), old.samples.len());
        for (i, (sample, old_sample)) in new.samples.iter().zip(&old.samples).enumerate() {
            let at = |field: &str| format!("sample {i} ({}): {field}", sample.name);
            same(file, &at("name"), sample.name.as_str(), old_sample.name.as_str());
            same(file, &at("frames"), sample.frames, old_sample.frames);
            same(file, &at("size"), sample.size, old_sample.size);
            same(file, &at("rate"), sample.rate.max(0) as u32, old_sample.rate);
            same(file, &at("channels"), u32::from(sample.channels), old_sample.channels);
            same(file, &at("codec"), codec(sample.codec), old_sample.codec);
            same(file, &at("mode"), sample.mode, old_sample.mode);
            same(
                file,
                &at("sync points"),
                sample.sync_points.as_slice(),
                old_sample.sync_points.as_slice(),
            );
        }
        let last = new.samples.len().saturating_sub(1);
        for i in [0, last] {
            let Some(sample) = new.samples.get(i).filter(|s| s.size <= COMPARED_BYTES) else {
                continue;
            };
            let bytes = bytes_at(file, sample.offset, sample.size).expect("the sample's bytes");
            let old_bytes = old.read(i).expect("DAOLib's bytes of the sample");
            assert!(
                bytes == old_bytes,
                "{}: sample {i} ({}): its bytes differ from DAOLib's",
                file.display(),
                sample.name
            );
        }
        let ima = new
            .samples
            .iter()
            .position(|s| s.codec == fsb::Codec::ImaAdpcm && s.size <= COMPARED_BYTES);
        if let Some(i) = ima {
            let sample = &new.samples[i];
            let bytes = bytes_at(file, sample.offset, sample.size).expect("the sample's bytes");
            let pcm = fsb::decode_ima(&bytes, sample.frames, sample.channels).expect("the sample decoded");
            let old_pcm = old.decode_ima(i).expect("DAOLib's decode of the sample");
            assert!(
                pcm == old_pcm,
                "{}: sample {i} ({}): its PCM differs from DAOLib's",
                file.display(),
                sample.name
            );
        }
    }
}
