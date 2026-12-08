use crate::bytes::ReadError;

/// A channel's block of IMA ADPCM: a 4-byte header and 32 bytes of nibbles.
const IMA_BLOCK: usize = 36;
/// A channel's block header: an `i16` sample, a `u8` step index and a byte unused.
const IMA_HEADER: usize = 4;
/// The frames a block holds: the header's sample and 63 nibbles, the block's last nibble not played.
const IMA_FRAMES: usize = 64;

/// IMA ADPCM's step sizes.
const IMA_STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107,
    118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963,
    1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894,
    6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794,
    32767,
];
/// How a nibble's low three bits move the step index.
const IMA_INDEX_STEPS: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];
const IMA_LAST_STEP: i32 = IMA_STEPS.len() as i32 - 1;

/// FMOD's IMA ADPCM (the Xbox's, as vgmstream names it) decoded to 16-bit PCM, channels interleaved.
///
/// A block is 36 bytes a channel and 64 frames: the header's sample is the block's first frame and 63 nibbles give the
/// rest, the low nibble of a byte first. A stereo sample's block is 72 bytes: both channels' headers, then 4 bytes of
/// the first channel's nibbles and 4 of the second's in turn. `frames` is the sample's length: the last block is cut to
/// it. Refused: channels other than 1 or 2, and bytes short of the frames' blocks.
pub fn decode_ima(data: &[u8], frames: u32, channels: u16) -> Result<Vec<i16>, ReadError> {
    let channels = usize::from(channels);
    if !(1..=2).contains(&channels) {
        return Err(ReadError {
            at: 0,
            what: "IMA ADPCM of one or two channels",
        });
    }
    let frames = frames as usize;
    let block = IMA_BLOCK * channels;
    let blocks = frames.div_ceil(IMA_FRAMES);
    if data.len() / block < blocks {
        return Err(ReadError {
            at: data.len(),
            what: "IMA ADPCM blocks for every frame",
        });
    }
    let mut pcm = vec![0i16; frames * channels];
    for (b, input) in data.chunks_exact(block).take(blocks).enumerate() {
        let first = b * IMA_FRAMES;
        let count = IMA_FRAMES.min(frames - first);
        for c in 0..channels {
            let mut sample = i32::from(i16::from_le_bytes([input[IMA_HEADER * c], input[IMA_HEADER * c + 1]]));
            let mut index = i32::from(input[IMA_HEADER * c + 2]).min(IMA_LAST_STEP);
            pcm[first * channels + c] = sample as i16;
            // Frame f (1 to 63) is nibble f - 1: in a word of 4 bytes, 8 nibbles, the low first; a channel's words take
            // turns with the other channel's.
            for f in 1..count {
                let n = f - 1;
                let byte = input[IMA_HEADER * channels + ((n / 8) * channels + c) * 4 + (n % 8) / 2];
                let nibble = if n % 2 == 0 { byte & 0xF } else { byte >> 4 };
                let step = IMA_STEPS[index as usize];
                let mut delta = step >> 3;
                if nibble & 1 != 0 {
                    delta += step >> 2;
                }
                if nibble & 2 != 0 {
                    delta += step >> 1;
                }
                if nibble & 4 != 0 {
                    delta += step;
                }
                let moved = if nibble & 8 != 0 {
                    sample - delta
                } else {
                    sample + delta
                };
                sample = moved.clamp(i32::from(i16::MIN), i32::from(i16::MAX));
                index = (index + IMA_INDEX_STEPS[usize::from(nibble & 7)]).clamp(0, IMA_LAST_STEP);
                pcm[(first + f) * channels + c] = sample as i16;
            }
        }
    }
    Ok(pcm)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block of IMA ADPCM shall give its header's sample as its first frame and one frame for each of its first 63
    /// nibbles, the low nibble of a byte first, each moving the sample by the step's eighth plus the step's parts its
    /// low bits name, down where its high bit is set, and moving the step by its low three bits.
    #[test]
    fn an_ima_block_is_its_headers_sample_and_sixty_three_nibbles() {
        let mut block = vec![0u8; IMA_BLOCK];
        block[..2].copy_from_slice(&100i16.to_le_bytes());
        block[2] = 0; // step index 0: a step of 7
        block[4] = 0xC4; // nibble 4 first, then nibble 0xC
        let pcm = decode_ima(&block, 64, 1).unwrap();
        assert_eq!(pcm.len(), 64);
        // Frame 1: step 7, delta 7 >> 3 = 0, plus 7 for bit 4: 107; the index goes 0 + 2 = 2 (a step of 9).
        // Frame 2: step 9, delta 9 >> 3 = 1, plus 9 for bit 4, down for bit 8: 97; the index goes 2 + 2 = 4.
        assert_eq!(&pcm[..3], [100, 107, 97]);
        // A sample of 10 frames takes the block's first ten.
        assert_eq!(decode_ima(&block, 10, 1).unwrap(), pcm[..10]);
    }

    /// A stereo sample's block shall hold both channels' headers and then their nibbles four bytes in turn, the frames
    /// interleaved in the answer; channels other than one or two and bytes short of the frames' blocks are refused.
    #[test]
    fn a_stereo_ima_block_takes_the_channels_words_in_turn() {
        let mut block = vec![0u8; 2 * IMA_BLOCK];
        block[..2].copy_from_slice(&100i16.to_le_bytes());
        block[4..6].copy_from_slice(&(-50i16).to_le_bytes());
        block[8] = 0x04; // the first channel's first nibble: up 7
        block[12] = 0x0C; // the second channel's first nibble: down 7
        let pcm = decode_ima(&block, 64, 2).unwrap();
        assert_eq!(&pcm[..4], [100, -50, 107, -57]);
        assert_eq!(pcm.len(), 128);
        assert!(decode_ima(&block, 65, 2).is_err());
        assert!(decode_ima(&block, 64, 3).is_err() && decode_ima(&block, 64, 0).is_err());
    }
}
