//! Movie playback opens files by path and logs errors before skipping unreadable movies.

use paragon_native::{Decoded, Planes, Video};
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
    // The second frame distinguishes the two chroma planes.
    assert!(!info.alpha);
    for (expected_time, [y, u, v]) in [(0.0, [235, 128, 128]), (1.0 / 30.0, [81, 90, 240])] {
        let Decoded::Frame { time, planes } = video.step().expect("valid Bink packet") else {
            panic!("expected a video frame");
        };
        assert!((time - expected_time).abs() < 1e-6);
        let expected = Planes {
            y: vec![y; 4],
            u: vec![u],
            v: vec![v],
            alpha: None,
        };
        assert_eq!(planes, expected);
    }
    for _ in 0..2 {
        let err = video.step().expect_err("corrupt frame must never yield clean EOF");
        assert!(!err.is_empty());
    }
    drop(video);
    fs::remove_file(path).unwrap();
}
