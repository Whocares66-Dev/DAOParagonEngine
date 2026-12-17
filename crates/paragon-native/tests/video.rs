//! Movie playback opens files by path and logs errors before skipping unreadable movies.

use paragon_native::{Decoded, Video};
use std::fs;

#[test]
fn invalid_movies_report_decoder_errors() {
    let path = std::env::temp_dir().join(format!("paragon-invalid-{}.bik", std::process::id()));
    for bytes in [b"".as_slice(), b"not a movie".as_slice()] {
        fs::write(&path, bytes).unwrap();
        let Err(error) = Video::open(&path) else {
            panic!("invalid file opened as a movie");
        };
        assert!(!error.is_empty());
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn bink_chroma_covers_the_last_row_and_column_at_multiple_sizes() {
    // A single BIKk fill frame, Y=128, Cr=80, Cb=144. Non-neutral chroma
    // exposes any unfilled edge left by expanding or rotating the two rows.
    let path = std::env::temp_dir().join(format!("paragon-chroma-{}.bik", std::process::id()));
    for (width, height) in [(2, 6), (6, 2), (6, 6), (16, 18)] {
        let mut movie = b"BIKk".to_vec();
        for word in [
            72u32 - 8,
            1,
            16,
            1,
            width,
            height,
            30,
            1,
            0,
            0,
            0,
            56 | 1,
            72,
            8,
            (128 << 1) | 1,
            (80 << 1) | 1,
            (144 << 1) | 1,
        ] {
            movie.extend_from_slice(&word.to_le_bytes());
        }
        fs::write(&path, movie).unwrap();
        let mut video = Video::open(&path).expect("valid fill frame");
        let Decoded::Frame { rgba, .. } = video.step().expect("decode fill") else {
            panic!("expected one frame");
        };
        assert_eq!(rgba.len(), (width * height * 4) as usize);
        for pixel in rgba.as_chunks::<4>().0 {
            assert_eq!(*pixel, [55, 163, 164, 255], "{width}x{height}");
        }
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn bink_decodes_valid_frames_before_reporting_a_terminal_error() {
    // Both native builds enable only Bink. In BIKk a constant plane is a fill bit
    // followed by an eight-bit sample, padded to a word (FFmpeg 7.1.2, bink_decode_plane).
    let mut movie = b"BIKk".to_vec();
    for word in [
        104u32 - 8,
        3,
        16,
        3, // file length minus 8, frame count, largest frame, frame count
        2,
        2,
        30,
        1, // 2x2 at 30 fps
        0,
        0,
        0, // no alpha, no audio, revision k extra field
        64 | 1,
        80,
        96,
        104, // frame offsets (low bit marks the keyframe), then end
        8,
        (235 << 1) | 1,
        (128 << 1) | 1,
        (128 << 1) | 1, // white Y, neutral Cr and Cb
        8,
        (81 << 1) | 1,
        (240 << 1) | 1,
        (90 << 1) | 1, // red, in Y Cr Cb order
        8,
        0, // incomplete plane header
    ] {
        movie.extend_from_slice(&word.to_le_bytes());
    }

    let path = std::env::temp_dir().join(format!("paragon-corrupt-{}.bik", std::process::id()));
    fs::write(&path, movie).unwrap();
    let mut video = Video::open(&path).expect("the first frame is valid");
    // Truncating the name at the NUL would successfully open this same movie.
    let mut invalid = path.clone().into_os_string();
    invalid.push("\0suffix");
    assert!(Video::open(invalid.as_ref()).is_err());

    let info = video.info();
    assert_eq!((info.width, info.height, info.fps), (2, 2, 30.0));
    // BinkVideo::DrawFrame (0x004D6C50) binds Y, Cr, Cb to binkNoAlpha.psh.
    // The second frame distinguishes the two chroma planes.
    for (expected_time, rgb) in [(0.0, [255u8; 3]), (1.0 / 30.0, [255, 0, 0])] {
        let Decoded::Frame { time, rgba } = video.step().expect("valid Bink packet") else {
            panic!("expected a video frame");
        };
        assert!((time - expected_time).abs() < 1e-6);
        assert_eq!(rgba.len(), 2 * 2 * 4);
        for pixel in rgba.as_chunks::<4>().0 {
            assert!(
                pixel.iter().zip(rgb).all(|(c, expected)| c.abs_diff(expected) <= 2),
                "{pixel:?}"
            );
            assert_eq!(pixel[3], 255);
        }
    }
    for _ in 0..2 {
        let err = video.step().expect_err("corrupt frame must never yield clean EOF");
        assert!(!err.is_empty());
    }
    drop(video);
    fs::remove_file(path).unwrap();
}
