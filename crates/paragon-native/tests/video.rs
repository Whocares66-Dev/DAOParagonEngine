//! Decoder failures that need no game install.

use paragon_native::Video;
use std::path::Path;

#[test]
fn invalid_movie_bytes_report_decoder_errors() {
    for bytes in [b"".as_slice(), b"not a movie".as_slice()] {
        let Err(error) = Video::from_bytes(bytes) else {
            panic!("invalid bytes opened as a movie");
        };
        assert!(!error.is_empty());
    }
}

#[test]
fn movie_paths_reject_embedded_nuls() {
    assert!(Video::open(Path::new("invalid\0movie.bik")).is_err());
}

#[test]
fn packed_rgb_frame_is_rejected_without_crashing() {
    // Minimal valid 2x2 24-bit BMP (BGR24 packed format, no chroma planes).
    // System FFmpeg on macOS can demux/decode BMP; native/video.cpp must reject unsupported
    // non-planar formats cleanly instead of dereferencing null chroma planes.
    let mut bmp = vec![0u8; 54 + 16];
    let bmp_len = bmp.len() as u32;
    bmp[0..2].copy_from_slice(b"BM");
    bmp[2..6].copy_from_slice(&bmp_len.to_le_bytes());
    bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
    bmp[14..18].copy_from_slice(&40u32.to_le_bytes()); // BITMAPINFOHEADER
    bmp[18..22].copy_from_slice(&2i32.to_le_bytes()); // width = 2
    bmp[22..26].copy_from_slice(&2i32.to_le_bytes()); // height = 2
    bmp[26..28].copy_from_slice(&1u16.to_le_bytes()); // planes = 1
    bmp[28..30].copy_from_slice(&24u16.to_le_bytes()); // bpp = 24
    bmp[34..38].copy_from_slice(&16u32.to_le_bytes()); // image size
    let outcome = Video::from_bytes(&bmp).and_then(|mut video| video.step());
    assert!(outcome.is_err(), "packed BGR24 BMP must be rejected cleanly");
}

#[test]
fn valid_yuv420p_decodes_and_corrupt_trailing_frame_reports_error_not_eof() {
    // Minimal YUV4MPEG2 stream: 1 valid 2x2 YUV420P frame followed by a corrupt frame header
    // (causes av_read_frame to return AVERROR_INVALIDDATA rather than AVERROR_EOF).
    let mut y4m = b"YUV4MPEG2 W2 H2 F30:1 C420\nFRAME\n".to_vec();
    y4m.extend_from_slice(&[235, 235, 235, 235, 128, 128]); // 2x2 white Y + neutral U/V
    y4m.extend_from_slice(b"CORRUPT_HEADER\n");

    // System FFmpeg on macOS/Linux includes yuv4mpegpipe; Windows vcpkg builds Bink-only.
    let Ok(mut video) = Video::from_bytes(&y4m) else {
        return;
    };
    let mut saw_frame = false;
    loop {
        match video.step() {
            Ok(paragon_native::Decoded::Frame { rgba, .. }) => {
                assert_eq!(rgba.len(), 2 * 2 * 4);
                assert!(
                    rgba.as_chunks::<4>()
                        .0
                        .iter()
                        .all(|px| px[0] > 240 && px[1] > 240 && px[2] > 240 && px[3] == 255)
                );
                saw_frame = true;
            }
            Ok(paragon_native::Decoded::Audio { .. }) => {}
            Ok(paragon_native::Decoded::End) => {
                panic!("corrupt trailing frame must report a read error, not clean EOF");
            }
            Err(err) => {
                assert!(!err.is_empty());
                break;
            }
        }
    }
    assert!(saw_frame, "first valid YUV420P frame must decode");
    // Subsequent step must continue reporting the terminal error, never clean EOF.
    assert!(video.step().is_err());
}
