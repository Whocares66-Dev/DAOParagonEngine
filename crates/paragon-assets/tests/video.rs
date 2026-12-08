//! A Bink movie of this machine's install, read through FFmpeg in the shim: skipped where there is none
//! (PARAGON_GAME names another).

use paragon_assets::{Decoded, Index, Video};
use std::path::PathBuf;

#[test]
fn a_movie_is_found_by_its_name_and_read_as_frames_and_sound() {
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        PathBuf::from,
    );
    if !game.join("bin_ship").exists() {
        return;
    }
    let cache = std::env::temp_dir().join("paragon-index");
    let index = Index::build(&game, None, Some(&cache)).expect("index");
    let path = index
        .file("game_intro_head.bik")
        .expect("the movie among the folder sources");
    let mut video = Video::open(&path).expect("open");
    let info = video.info();
    assert_eq!((info.width, info.height), (1280, 720));
    assert!((info.fps - 30.0).abs() < 0.1 && info.audio_rate > 0 && info.audio_channels > 0);
    let (mut frames, mut sound) = (0, 0usize);
    while frames < 10 {
        match video.step().expect("decode") {
            Decoded::Frame { time, rgba } => {
                assert_eq!(rgba.len(), 1280 * 720 * 4);
                assert!(time >= 0.0);
                frames += 1;
            }
            Decoded::Audio { samples, .. } => sound += samples.len(),
            Decoded::End => break,
        }
    }
    assert_eq!(frames, 10);
    assert!(sound > 0);
    // The same movie from its bytes.
    let bytes = std::fs::read(&path).expect("bytes");
    let mut again = Video::from_bytes(&bytes).expect("open bytes");
    assert!(matches!(
        again.step().expect("decode"),
        Decoded::Frame { .. } | Decoded::Audio { .. }
    ));
    assert!(Video::from_bytes(b"not a movie").is_err());
}
