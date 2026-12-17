use super::*;

/// A sample's header: its name, frames, stored size, mode and rate, with what follows the 80 bytes.
fn sample_header(name: &str, frames: u32, size: u32, mode: u32, rate: i32, extra: &[u8]) -> Vec<u8> {
    let mut h = vec![0u8; SAMPLE_HEADER_SIZE];
    h[..2].copy_from_slice(&((SAMPLE_HEADER_SIZE + extra.len()) as u16).to_le_bytes());
    h[2..2 + name.len()].copy_from_slice(name.as_bytes());
    h[32..36].copy_from_slice(&frames.to_le_bytes());
    h[36..40].copy_from_slice(&size.to_le_bytes());
    h[40..44].copy_from_slice(&0u32.to_le_bytes());
    h[44..48].copy_from_slice(&frames.saturating_sub(1).to_le_bytes());
    h[48..52].copy_from_slice(&mode.to_le_bytes());
    h[52..56].copy_from_slice(&rate.to_le_bytes());
    h[56..58].copy_from_slice(&255u16.to_le_bytes());
    h[58..60].copy_from_slice(&128i16.to_le_bytes());
    h[60..62].copy_from_slice(&128u16.to_le_bytes());
    h[62..64].copy_from_slice(&(if mode & mode::STEREO != 0 { 2u16 } else { 1 }).to_le_bytes());
    h[64..68].copy_from_slice(&1.0f32.to_le_bytes());
    h[68..72].copy_from_slice(&10000.0f32.to_le_bytes());
    h.extend(extra);
    h
}

/// A bank of those sample headers, `pad` bytes after them and `data` bytes of data.
fn bank(headers: &[Vec<u8>], pad: usize, data: usize) -> Vec<u8> {
    let table: usize = headers.iter().map(Vec::len).sum::<usize>() + pad;
    let mut b = Vec::new();
    b.extend(b"FSB4");
    b.extend((headers.len() as u32).to_le_bytes());
    b.extend((table as u32).to_le_bytes());
    b.extend((data as u32).to_le_bytes());
    b.extend(0x0004_0000u32.to_le_bytes());
    b.extend(0x20u32.to_le_bytes());
    b.extend([0u8; 8]);
    b.extend([0xABu8; 16]);
    for h in headers {
        b.extend(h);
    }
    b.extend(std::iter::repeat_n(0u8, pad));
    b.extend((0..data).map(|i| i as u8));
    b
}

fn sync(points: &[u32]) -> Vec<u8> {
    let mut out = b"SYNC".to_vec();
    out.extend((points.len() as u32).to_le_bytes());
    for p in points {
        out.extend(p.to_le_bytes());
    }
    out
}

/// A bank shall give its header's words and hash, and each sample its name up to the NUL, its length, size, loop,
/// mode, rate, channels and distances as its header has them, with the codec its mode names.
#[test]
fn a_bank_gives_its_header_and_each_samples_fields() {
    let bytes = bank(
        &[
            sample_header(
                "36451_m.wav",
                1000,
                64,
                mode::MPEG | mode::MONO | mode::IS_3D,
                44100,
                &[],
            ),
            sample_header(
                "fire_lp.wav",
                128,
                96,
                mode::IMA_ADPCM | mode::STEREO | mode::IMA_ADPCM_STEREO,
                22050,
                &[],
            ),
        ],
        0,
        160,
    );
    let bank = Bank::parse(&bytes).unwrap();
    assert_eq!(
        (bank.header.samples, bank.header.headers_size, bank.header.data_size),
        (2, 160, 160)
    );
    assert_eq!(
        (bank.header.version, bank.header.mode, bank.header.hash),
        (0x0004_0000, 0x20, [0xAB; 16])
    );
    let voice = &bank.samples[0];
    assert_eq!(
        (voice.name.as_str(), voice.frames, voice.size, voice.rate),
        ("36451_m.wav", 1000, 64, 44100)
    );
    assert_eq!(
        (voice.loop_start, voice.loop_end, voice.channels, voice.codec),
        (0, 999, 1, Codec::Mpeg)
    );
    assert_eq!((voice.volume, voice.pan, voice.priority), (255, 128, 128));
    assert_eq!((voice.min_distance, voice.max_distance), (1.0, 10000.0));
    assert!(voice.sync_points.is_empty());
    let fire = &bank.samples[1];
    assert_eq!((fire.channels, fire.codec), (2, Codec::ImaAdpcm));
}

/// The data shall start where the samples' headers end by the header's size of them, padding included, and each
/// sample's bytes follow the one before it in the headers' order.
#[test]
fn the_samples_bytes_follow_one_another_after_the_headers_and_their_padding() {
    let bytes = bank(
        &[
            sample_header("a.wav", 10, 64, mode::MPEG, 8000, &[]),
            sample_header("b.wav", 10, 32, mode::MPEG, 8000, &[]),
        ],
        16,
        96,
    );
    let bank = Bank::parse(&bytes).unwrap();
    // FSB4 has a 48-byte header, two 80-byte sample headers here and 16 bytes of padding.
    assert_eq!((bank.samples[0].offset, bank.samples[1].offset), (224, 288));
    assert_eq!(bank.samples[1].size, 32);
    assert_eq!(bytes[bank.samples[1].offset as usize], 64);
    assert!(Bank::parse(&bytes[..bytes.len() - 1]).is_err());
}

/// A caller that reads only the start of a bank's file shall be told from the bank's header how many bytes hold
/// every sample's header. paragon-data reads only those bytes and checks the sample against the file size.
#[test]
fn a_bank_is_read_from_its_headers_and_its_files_size_alone() {
    let bytes = bank(
        &[sample_header("a.wav", 10, 64, mode::MPEG, 8000, &sync(&[0, 5]))],
        0,
        64,
    );
    let len = headers_len(&bytes[..HEADER_SIZE]).unwrap();
    assert_eq!(len, 144);
    let headers = &bytes[..len];
    let bank = Bank::parse_headers(headers, 208).unwrap();
    let sample = &bank.samples[0];
    assert_eq!((sample.name.as_str(), sample.offset, sample.size), ("a.wav", 144, 64));
    assert_eq!(sample.sync_points, [0, 5]);
    assert!(Bank::parse_headers(headers, 207).is_err());
}

/// Where a sample's header is larger than 80 bytes and goes on with `SYNC`, the sample shall have that many sync
/// points, in frames; a header that goes on with something else has none; and a count the header cannot hold is
/// refused.
#[test]
fn a_larger_sample_header_holds_its_sync_points() {
    fn with(extra: &[u8]) -> Result<Bank, ReadError> {
        Bank::parse(&bank(
            &[sample_header("m.wav", 100, 32, mode::MPEG, 8000, extra)],
            0,
            32,
        ))
    }
    assert_eq!(with(&sync(&[0, 40, 80])).unwrap().samples[0].sync_points, [0, 40, 80]);
    assert!(with(b"JUNKJUNKJUNK").unwrap().samples[0].sync_points.is_empty());
    let mut short = sync(&[0, 40]);
    short[4] = 3;
    assert_eq!(
        with(&short).unwrap_err().what,
        "a sample's sync points within its header"
    );
}

/// A sample shall be found by its name in any case, with or without its extension; a name no sample has finds none.
#[test]
fn a_sample_is_found_by_name_in_any_case_with_or_without_its_extension() {
    let bytes = bank(&[sample_header("Fire_LP.wav", 10, 32, mode::MPEG, 8000, &[])], 0, 32);
    let bank = Bank::parse(&bytes).unwrap();
    assert!(bank.find("fire_lp").is_some() && bank.find("FIRE_LP.WAV").is_some());
    assert!(bank.find("fire").is_none() && bank.find("fire_lp.mp3").is_none());
}

/// Bytes that are not an FSB4 bank of the game's version shall be refused, and so shall a bank with basic headers
/// or enciphered, headers cut short, a sample header smaller than 80 bytes, and a sample whose bytes would pass the
/// file's end.
#[test]
fn what_is_not_a_whole_bank_this_reads_is_refused() {
    let good = bank(&[sample_header("a.wav", 10, 64, mode::MPEG, 8000, &[])], 0, 64);
    assert!(Bank::parse(&good).is_ok());
    let mut magic = good.clone();
    magic[3] = b'3';
    assert_eq!(Bank::parse(&magic).unwrap_err().what, "the FSB4 magic");
    let mut version = good.clone();
    version[16] = 1;
    assert_eq!(Bank::parse(&version).unwrap_err().at, 16);
    for bit in [bank_mode::BASIC_HEADERS, bank_mode::ENCRYPTED] {
        let mut moded = good.clone();
        moded[20] |= bit as u8;
        assert_eq!(Bank::parse(&moded).unwrap_err().at, 20);
    }
    for cut in 0..HEADER_SIZE + SAMPLE_HEADER_SIZE {
        assert!(Bank::parse(&good[..cut]).is_err(), "cut at {cut}");
    }
    let mut small = good.clone();
    small[HEADER_SIZE] = 79;
    assert_eq!(
        Bank::parse(&small).unwrap_err().what,
        "a sample header of 80 bytes or more"
    );
    assert_eq!(
        Bank::parse(&good[..good.len() - 1]).unwrap_err().what,
        "a sample's bytes within the file"
    );
    let mut many = good;
    many[4] = 2;
    assert!(Bank::parse(&many).is_err());
}

/// The codec of a sample shall be IMA ADPCM where its mode has that bit, else MPEG for any MPEG bit, else other for
/// a console's or Ogg's, else PCM of 8 bits for that bit and of 16 without it.
#[test]
fn a_samples_codec_is_named_by_its_mode_bits() {
    // FSOUND mode words in an FSB4 sample header, independent of the reader's masks.
    for (mode, codec) in [
        (0x0040_0200, Codec::ImaAdpcm),
        (0x1000_0010, Codec::Mpeg),
        (0x0800_0000, Codec::Other),
        (0x28, Codec::Pcm8),
        (0x20, Codec::Pcm16),
    ] {
        let bytes = bank(&[sample_header("a.wav", 10, 64, mode, 8000, &[])], 0, 64);
        assert_eq!(Bank::parse(&bytes).unwrap().samples[0].codec, codec, "{mode:#x}");
    }
}
