//! `CodecProfile`: the profiles the decoders handle.

/// A codec profile with its bit depth. Chroma is always 4:2:0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CodecProfile {
    /// Baseline, Main and High, 8 bits.
    H264,
    HevcMain,
    HevcMain10,
    /// AV1 Main profile, 8 bits.
    Av1Main,
    /// AV1 Main profile, 10 bits.
    Av1Main10,
    /// VP9 profile 0 (8 bits).
    Vp9Profile0,
    /// VP9 profile 2 (10 bits).
    Vp9Profile2,
}
