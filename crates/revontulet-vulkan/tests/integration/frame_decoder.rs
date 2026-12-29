//! `FrameDecoder` with streams that no encoder makes. Sound ones are tested
//! through the source crate, seeks included.

use revontulet_vulkan::Codec;
use revontulet_vulkan::FrameDecoder;
use revontulet_vulkan::VideoError;

use crate::common;

const SLICE: u8 = 1;
const IDR_SLICE: u8 = 5;
const SPS: u8 = 7;
const PPS: u8 = 8;
/// `profile_idc` of the Main profile.
const MAIN: u8 = 77;

/// A sequence parameter set with another profile needs a new decoder, which
/// does not hold the pictures that the next one predicts from.
#[test]
fn a_new_decoder_does_not_use_pictures_it_never_decoded() {
    let Some(device) = common::video_device() else {
        return;
    };
    let data = std::fs::read(common::fixture("h264_baseline", "h264")).expect("fixture stream");
    let units = common::nal_units(&data);
    let unit = |kind: u8| {
        let index = units
            .iter()
            .position(|unit| data[unit.start] & 0x1F == kind)
            .expect("the stream has one");
        let end = units
            .get(index + 1)
            .map_or(data.len(), |next| next.start - 3);
        let mut unit = vec![0, 0, 1];
        unit.extend_from_slice(&data[units[index].start..end]);
        unit
    };
    let mut decoder = FrameDecoder::new(&device, Codec::H264);
    let mut decode = |units: &[Vec<u8>]| -> Result<(), VideoError> {
        decoder.push(0, &units.concat())?;
        while decoder.next_frame(&|_| true)?.is_some() {}
        Ok(())
    };
    decode(&[unit(SPS), unit(PPS), unit(IDR_SLICE)]).expect("a sound start");
    let mut other_profile = unit(SPS);
    other_profile[4] = MAIN;
    let mut result = decode(&[other_profile, unit(PPS), unit(SLICE)]);
    if result.is_ok() {
        // The picture is complete only when the next one starts.
        result = decode(&[unit(SPS)]);
    }
    match result {
        Err(VideoError::Stream(error)) => {
            assert!(error.to_string().contains("another sequence"), "{error}");
        }
        other => panic!("{other:?}"),
    }
}
