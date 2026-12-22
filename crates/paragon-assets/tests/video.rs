//! A Bink movie of this machine's install, read through FFmpeg in the shim: skipped where there is none
//! (PARAGON_GAME names another).

use paragon_assets::{Decoded, Index, Video};

#[test]
fn a_movie_is_found_by_its_name_and_read_as_frames_and_sound() {
    let game = paragon_assets::game_install();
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
            Decoded::Frame { time, planes } => {
                assert_eq!(
                    (planes.y.len(), planes.u.len(), planes.v.len()),
                    (1280 * 720, 640 * 360, 640 * 360)
                );
                // game_intro_head.bik gives 10,000,000 / 333,333 frames per second.
                let expected_time = f64::from(frames) * 333_333.0 / 10_000_000.0;
                assert!((time - expected_time).abs() < 1e-6, "frame {frames} at {time}");
                frames += 1;
            }
            Decoded::Audio { samples, .. } => sound += samples.len(),
            Decoded::End => break,
        }
    }
    assert_eq!(frames, 10);
    assert!(sound > 0);
}
