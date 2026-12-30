//! What the test files share.

use revontulet_api::Clip;
use revontulet_api::Frame;
use revontulet_api::SampleFormat;

pub fn rendered(clip: &Clip, n: usize) -> Frame {
    revontulet_testkit::render_frame(clip, n).expect("the frame renders")
}

/// All samples of all frames, as FFmpeg stores raw video.
pub fn raw(clip: &Clip) -> Vec<u8> {
    let mut bytes = Vec::new();
    for n in 0..clip.info().frame_count {
        let frame = rendered(clip, n);
        for plane in 0..clip.info().plane_count() {
            if clip.info().sample == SampleFormat::U8 {
                for row in frame.rows::<u8>(plane).expect("bytes") {
                    bytes.extend_from_slice(row);
                }
            } else {
                for row in frame.rows::<u16>(plane).expect("two bytes") {
                    bytes.extend(row.iter().flat_map(|sample| sample.to_le_bytes()));
                }
            }
        }
    }
    bytes
}
