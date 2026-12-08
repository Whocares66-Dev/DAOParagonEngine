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
