//! Writes clips as Y4M, raw video that encoders read.

use std::io::Write;

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::RenderSettings;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_engine::Output;

use crate::sealed::Sealed;

/// The name in this module's errors.
const NAME: &str = "write_y4m";

/// Adds Y4M output to [`Clip`].
pub trait WriteY4mExt: Sealed + Sized {
    /// Renders every frame and writes it as Y4M, with default settings.
    ///
    /// Y4M holds the frame rate, field order, sample format, shape of the pixels,
    /// colour range and, in 8 bits, the chroma location. It has no place for other properties,
    /// such as the colour primaries: tell the encoder those separately.
    ///
    /// # Errors
    /// If the format cannot hold the clip (float or RGB samples, no constant
    /// frame rate, or one of the above changing on the way), if a filter fails, or if writing fails. Nothing is ever converted.
    fn write_y4m(self, writer: impl Write) -> Result<()> {
        self.write_y4m_with(writer, &RenderSettings::default())
    }

    /// Like [`write_y4m`](Self::write_y4m), with chosen settings.
    ///
    /// # Errors
    /// The same as for `write_y4m`.
    fn write_y4m_with(self, writer: impl Write, settings: &RenderSettings) -> Result<()>;
}

impl WriteY4mExt for Clip {
    fn write_y4m_with(self, mut writer: impl Write, settings: &RenderSettings) -> Result<()> {
        let info = self.info();
        info.validate()?;
        // Fails before any frame renders if the format cannot hold the clip.
        let format = Format::try_new(info)?;
        let mut header: Option<String> = None;
        let mut buffer = Vec::new();
        let order = (0..info.frame_count).collect();
        for (n, frame) in Output::start(&self, order, settings)?.enumerate() {
            let frame = frame?;
            let wanted = format.header(&frame)?;
            buffer.clear();
            match &header {
                None => {
                    buffer.extend_from_slice(wanted.as_bytes());
                    header = Some(wanted);
                }
                Some(written) if as_read(written) == as_read(&wanted) => {}
                Some(_) => {
                    return Err(unsupported(format!(
                        "the field order, colour range, chroma location or shape of the pixels \
                         changes at frame {n}"
                    )));
                }
            }
            buffer.extend_from_slice(b"FRAME\n");
            append_samples(&mut buffer, &frame)?;
            // The next frames need the memory more than this one.
            drop(frame);
            writer.write_all(&buffer).map_err(write_error)?;
        }
        writer.flush().map_err(write_error)
    }
}

/// The header with what readers take for an unknown shape of the pixels: square.
fn as_read(header: &str) -> String {
    header.replace(" A0:0 ", " A1:1 ")
}

/// The parts of the header that are the same for the whole clip.
struct Format {
    size_and_rate: String,
    layout: PlaneLayout,
    /// Bits per sample.
    depth: u8,
}

impl Format {
    fn try_new(info: &ClipInfo) -> Result<Self> {
        let depth = match info.sample {
            SampleFormat::U8 => 8,
            SampleFormat::U10 => 10,
            SampleFormat::U12 => 12,
            SampleFormat::U16 => 16,
            found => {
                return Err(Error::unsupported_sample(NAME, found));
            }
        };
        match info.layout {
            PlaneLayout::Grey | PlaneLayout::Yuv420 | PlaneLayout::Yuv422 | PlaneLayout::Yuv444 => {
            }
            found => {
                return Err(Error::unsupported_layout(NAME, found));
            }
        }
        let rate = info.frame_rate.ok_or_else(|| {
            unsupported("it has no constant frame rate. `set_frame_rate` gives it one".to_owned())
        })?;
        Ok(Self {
            size_and_rate: format!(
                "W{} H{} F{}:{}",
                info.width, info.height, rate.numerator, rate.denominator
            ),
            layout: info.layout,
            depth,
        })
    }

    /// The whole header line, if `frame` were the first one.
    fn header(&self, frame: &Frame) -> Result<String> {
        let properties = frame.properties();
        let fields = match properties.field_order {
            FieldOrder::Progressive => "p",
            FieldOrder::TopFirst => "t",
            FieldOrder::BottomFirst => "b",
            _ => "?",
        };
        let range = match properties.colour.range {
            ColourRange::Limited => " XCOLORRANGE=LIMITED",
            ColourRange::Full => " XCOLORRANGE=FULL",
            _ => "",
        };
        // 0:0 says that it is unknown.
        let aspect = properties.pixel_aspect.unwrap_or(Rational::new(0, 0));
        let colour = self.colour(properties.colour.chroma_location)?;
        Ok(format!(
            "YUV4MPEG2 {} I{fields} A{}:{} {colour}{range}\n",
            self.size_and_rate, aspect.numerator, aspect.denominator
        ))
    }

    /// The tag for the sample format, spelled as FFmpeg does.
    fn colour(&self, location: ChromaLocation) -> Result<String> {
        let depth = self.depth;
        let subsampling = match self.layout {
            PlaneLayout::Grey if depth == 8 => return Ok("Cmono".to_owned()),
            PlaneLayout::Grey => return Ok(format!("Cmono{depth}")),
            PlaneLayout::Yuv422 => "422",
            PlaneLayout::Yuv444 => "444",
            _ => "420",
        };
        if depth > 8 {
            return Ok(format!(
                "C{subsampling}p{depth} XYSCSS={subsampling}P{depth}"
            ));
        }
        if subsampling != "420" {
            return Ok(format!("C{subsampling}"));
        }
        match location {
            // What readers assume when the tag is missing.
            ChromaLocation::Unspecified | ChromaLocation::Center => Ok("C420jpeg".to_owned()),
            ChromaLocation::Left => Ok("C420mpeg2".to_owned()),
            ChromaLocation::TopLeft => Ok("C420paldv".to_owned()),
            other => Err(unsupported(format!(
                "Y4M cannot say that the chroma location is {other:?}"
            ))),
        }
    }
}

/// Appends every plane. Samples of more than 8 bits are little-endian.
fn append_samples(buffer: &mut Vec<u8>, frame: &Frame) -> Result<()> {
    let shape = frame.shape();
    for plane in 0..shape.layout.plane_count() {
        if shape.sample == SampleFormat::U8 {
            for row in frame.rows::<u8>(plane)? {
                buffer.extend_from_slice(row);
            }
        } else {
            for row in frame.rows::<u16>(plane)? {
                buffer.extend(row.iter().flat_map(|sample| sample.to_le_bytes()));
            }
        }
    }
    Ok(())
}

fn unsupported(reason: String) -> Error {
    Error::invalid_argument(NAME, "clip", reason)
}

fn write_error(error: std::io::Error) -> Error {
    Error::io("writing the video", error)
}
