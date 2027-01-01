# cros-codecs 0.0.6, patched for Foxden

cros-codecs 0.0.6 as published on crates.io (`.cargo_vcs_info.json`
names the upstream commit), used by its path in the workspace manifest.
`rustfmt.toml` keeps our formatter away from it. Removed: the test data its unit tests
read (`src/**/test_data`, so those tests do not build) and the ChromeOS
build, CI and ownership files.

Changed:

- `src/codec/h265/parser.rs`, `Parser::parse_slice_header`: keeps the
  first 32 `entry_point_offset_minus1` values and reads past the rest
  instead of indexing out of bounds (more than 32 entry points: WPP in
  4K and up); reads offsets longer than 16 bits in two parts, as
  `read_bits` takes at most 31. Reported upstream as
  chromeos/cros-codecs#108.
- `src/codec/h265/parser.rs`, `Parser::parse_slice_header`: more than
  16 long-term pictures in a slice header (`num_long_term_sps +
  num_long_term_pics`, which the 16-entry arrays hold and a conforming
  stream never exceeds) is a parse error instead of an index out of
  bounds: chromeos/cros-codecs#100.
- `src/codec/h264/parser.rs` and `src/codec/h265/parser.rs`,
  `visible_rectangle`, and `src/codec/h264/picture.rs`,
  `PictureData::new_from_slice`: the crop arithmetic saturates. Crop
  offsets come from the stream unchecked, so a hostile SPS panicked here
  in debug builds and wrapped in release. (`max` is the visible size,
  not the end point, which `new_from_slice` misreads; foxden-media
  computes the visible rectangle itself.)

- `Cargo.toml`: `mismatched_lifetime_syntaxes` allowed, since cargo does
  not cap the lints of a path dependency (the build showed its warnings).

Drop this copy when a release fixes both.

## Changed for Revontulet

This copy came from Foxden, commit b0d540c, and keeps its patches above.
Revontulet uses only the H.264, H.265 and AV1 parsers and picture buffers, so
everything else was removed: the VA-API and V4L2 backends, decoders, encoders,
the VP8 and VP9 parsers, stream writers, examples and the unit tests that need
the removed test data.

- `src/codec/h264/dpb.rs`, `build_ref_pic_lists`: finds entries by comparing
  references instead of subtracting raw pointers. With that, `src/lib.rs`
  forbids unsafe code.
- `src/codec/h265/parser.rs`: parse errors instead of panics for a NAL unit
  shorter than its header, `max_sub_layers_minus1` of 7 and a scaling list that
  refers to one before the first. The range extension's `log2_sao_offset_scale`
  limit no longer underflows at 8 bits, which sound streams have too.
- `src/codec/av1/parser.rs`: parse errors instead of panics for tiles that reach
  past their tile group and for a frame OBU shorter than its header.
  `setup_shear` computes in 64 bits, as 7.11.3.6 asks, and clamps `gamma0` at
  -32768 (it was -32678).
