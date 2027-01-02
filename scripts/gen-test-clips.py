#!/usr/bin/env python3
"""Makes the video clips in testdata/video, each with FFmpeg's checksums.

  scripts/gen-test-clips.py

Needs ffmpeg with libx264, libx265, libvpx and libsvtav1. Clips that exist are
kept; delete one to remake it. NAME.crc has a line per output frame, in order:
the CRC-32 of its samples, from decoding the whole file with FFmpeg's software
decoder. NAME.nograin.crc is the same without film grain.

It also makes testdata/streams/hevc_latency.hevc. The other bare streams there are Foxden's.
"""
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "testdata/video"
EXACT = ["-fflags", "+bitexact", "-flags:v", "+bitexact"]
X264 = "keyint=12:min-keyint=12:scenecut=0:threads=1"
X265 = "keyint=12:min-keyint=12:scenecut=0:pools=1:frame-threads=1:log-level=error"
HDR10 = ("colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:range=limited:max-cll=1000,400:"
         "master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,50)")

# File name: pixel format, encoder arguments, size if not 96x64.
CLIPS = {
    "h264_bframes.mkv": ("yuv420p", ["-c:v", "libx264", "-bf", "3", "-x264-params", X264]),
    "h264_open_gop.mkv": ("yuv420p", ["-c:v", "libx264", "-bf", "2", "-x264-params", X264 + ":open-gop=1"]),
    "h264_open_gop.ts": ("yuv420p", ["-c:v", "libx264", "-bf", "2", "-x264-params", X264 + ":open-gop=1"]),
    "h264_intra_refresh.mkv": ("yuv420p", ["-c:v", "libx264", "-x264-params", X264 + ":intra-refresh=1"]),
    "h264_interlaced.mkv": ("yuv420p", ["-vf", "setfield=tff", "-c:v", "libx264", "-flags:v", "+bitexact+ildct+ilme", "-x264-params", X264]),
    "h264_cropped.mp4": ("yuv420p", ["-c:v", "libx264", "-bf", "2", "-x264-params", X264], "98x58"),
    "h264_hdr10.mkv": ("yuv420p", ["-c:v", "libx264", "-x264-params", X264 + ":mastering-display="
                                    "G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1):cll=1000,400"]),
    # Close to a common frame rate, but not equal.
    "h264_odd_rate.mp4": ("yuv420p", ["-vf", "settb=1/2398,setpts=N*100", "-r", "2398/100", "-c:v", "libx264", "-x264-params", X264]),
    "h264_high10.mkv": ("yuv420p10le", ["-c:v", "libx264", "-bf", "2", "-x264-params", X264]),
    "h264_slices.mkv": ("yuv420p", ["-c:v", "libx264", "-bf", "2", "-x264-params", X264 + ":slices=3"]),
    "h264_gray.mkv": ("gray", ["-c:v", "libx264", "-bf", "2", "-x264-params", X264]),
    "h264_422.mkv": ("yuv422p", ["-c:v", "libx264", "-x264-params", X264]),
    "h264_444.mkv": ("yuv444p", ["-c:v", "libx264", "-x264-params", X264]),
    "h264_rgb.mkv": ("gbrp", ["-c:v", "libx264rgb", "-x264-params", X264]),
    "h264_full_range.mp4": ("yuvj420p", ["-c:v", "libx264", "-x264-params", X264]),
    "hevc_open_gop.mkv": ("yuv420p", ["-c:v", "libx265", "-x265-params", X265 + ":bframes=3:open-gop=1"]),
    "hevc_hdr10.mp4": ("yuv420p10le", ["-c:v", "libx265", "-tag:v", "hvc1", "-x265-params", f"{X265}:bframes=2:{HDR10}"]),
    "hevc_422_10bit.mkv": ("yuv422p10le", ["-c:v", "libx265", "-x265-params", X265 + ":bframes=2"]),
    "vp8_altref.webm": ("yuv420p", ["-c:v", "libvpx", "-g", "12", "-auto-alt-ref", "1", "-lag-in-frames", "10", "-b:v", "200k", "-threads", "1"]),
    "vp9_altref.webm": ("yuv420p", ["-c:v", "libvpx-vp9", "-g", "12", "-auto-alt-ref", "1", "-lag-in-frames", "10", "-b:v", "200k", "-threads", "1"]),
    "vp9_10bit.webm": ("yuv420p10le", ["-c:v", "libvpx-vp9", "-profile:v", "2", "-g", "12", "-b:v", "200k", "-threads", "1"]),
    "av1_grain.mkv": ("yuv420p", ["-c:v", "libsvtav1", "-g", "12", "-preset", "8", "-svtav1-params", "film-grain=20:lp=1"]),
    "av1_plain.mkv": ("yuv420p", ["-c:v", "libsvtav1", "-g", "12", "-preset", "8", "-svtav1-params", "lp=1"]),
    "ffv1_10bit.mkv": ("yuv422p10le", ["-c:v", "ffv1", "-level", "3", "-g", "1"]),
    "ffv1_interlaced.mkv": ("yuv420p", ["-vf", "setfield=bff", "-c:v", "ffv1", "-level", "3", "-g", "6"]),
    # The container says that pixels are wide, and the video that they are square.
    "h264_container_pixels.mp4": ("yuv420p", ["-aspect", "16:9", "-c:v", "libx264", "-bf", "2", "-x264-params", X264,
                                              "-bsf:v", "h264_metadata=sample_aspect_ratio=1/1"]),
    # Wide pixels, of which only the video knows.
    "h264_wide_pixels.mkv": ("yuv420p", ["-vf", "setsar=0", "-c:v", "libx264", "-x264-params", X264,
                                         "-bsf:v", "h264_metadata=sample_aspect_ratio=40/33"]),
    "hevc_wide_pixels.mkv": ("yuv420p", ["-vf", "setsar=0", "-c:v", "libx265", "-x265-params", X265,
                                         "-bsf:v", "hevc_metadata=sample_aspect_ratio=32/27"]),
    "mpeg2.ts": ("yuv420p", ["-c:v", "mpeg2video", "-g", "12", "-bf", "2", "-b:v", "500k"]),
    # B-frames in AVI have no presentation times.
    "mpeg4_bframes.avi": ("yuv420p", ["-c:v", "mpeg4", "-g", "12", "-bf", "2", "-b:v", "500k"]),
}

# What FFmpeg decodes a clip to, if not to the pixel format it was made from.
DECODED_AS = {"h264_gray.mkv": "yuvj420p"}

# Copies of those above, with other parameters or another container.
CONTAINER_COLOUR = ["-color_primaries", "bt2020", "-color_trc", "smpte2084", "-colorspace", "bt2020nc",
                    "-color_range", "pc", "-chroma_sample_location", "topleft"]
LEFT_CROP = "crop_left=2:crop_right=6:crop_top=4"
UNSPECIFIED = "colour_primaries=2:transfer_characteristics=2:matrix_coefficients=2"
COPIES = {
    "h264_left_crop.mkv": ("h264_bframes.mkv", ["-bsf:v", "h264_metadata=" + LEFT_CROP]),
    "hevc_left_crop.mkv": ("hevc_open_gop.mkv", ["-bsf:v", "hevc_metadata=" + LEFT_CROP]),
    "h264_container_colour.mkv": ("h264_bframes.mkv", CONTAINER_COLOUR),
    "h264_unspecified_colour.mkv": ("h264_bframes.mkv", ["-bsf:v", "h264_metadata=" + UNSPECIFIED, *CONTAINER_COLOUR]),
    "hevc_container_colour.mkv": ("hevc_open_gop.mkv", CONTAINER_COLOUR),
    "vp9_container_colour.webm": ("vp9_altref.webm", CONTAINER_COLOUR),
    "av1_container_colour.mkv": ("av1_plain.mkv", CONTAINER_COLOUR),
    # Wide pixels, of which only the container knows.
    "h264_container_pixels.mkv": ("h264_bframes.mkv", ["-aspect", "16:9"]),
}


def ffmpeg(*arguments):
    subprocess.run(["ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y", *map(str, arguments)], check=True)


def source(size="96x64"):
    return ["-f", "lavfi", "-i", f"testsrc2=size={size}:rate=24000/1001:duration=2"]


def checksums(clip, name, decoder=()):
    pixel_format = DECODED_AS.get(clip.name) or CLIPS.get(clip.name, ["yuv420p"])[0]
    command = ["ffmpeg", "-nostdin", "-loglevel", "error", "-copyts", "-noautorotate", *decoder, "-i", str(clip),
               "-map", "0:V:0", "-fps_mode", "passthrough", "-pix_fmt", pixel_format, "-f", "framehash", "-hash", "CRC32", "-"]
    lines = subprocess.run(command, check=True, capture_output=True, text=True).stdout.splitlines()
    result = [line.split(",")[5].strip() + "\n" for line in lines if not line.startswith("#")]
    (OUT / name).write_text("".join(result))
    return len(result)


class Bits:
    """Writes a bitstream, as H.264 and HEVC define it."""

    def __init__(self):
        self.text = ""

    def u(self, count, value):
        self.text += format(value, f"0{count}b")

    def ue(self, value):
        bits = format(value + 1, "b")
        self.text += "0" * (len(bits) - 1) + bits

    def se(self, value):
        self.ue(2 * value - 1 if value > 0 else -2 * value)

    def bytes(self):
        text = self.text + "1"
        text += "0" * (-len(text) % 8)
        return int(text, 2).to_bytes(len(text) // 8)


def grain_message(codec):
    """The payload of a film grain characteristics message (number 19)."""
    bits = Bits()
    bits.u(1, 0)  # not cancelled
    bits.u(2, 0)  # frequency filtering
    bits.u(1, 0)  # no separate colour description
    bits.u(2, 0)  # additive
    bits.u(4, 2)  # scale
    for present in (1, 1, 1):
        bits.u(1, present)
    for _ in range(3):
        bits.u(8, 0)  # one intensity interval
        bits.u(3, 2)  # three values
        bits.u(8, 0)
        bits.u(8, 255)
        for value in (60, 8, 8):  # strength, horizontal and vertical cut-off
            bits.se(value)
    if codec == "h264":
        bits.ue(1)  # stays until the next sequence
    else:
        bits.u(1, 1)
    return bits.bytes()


def add_grain(stream, codec, frames):
    """Puts the message before the first slice of every picture in `frames`."""
    payload = grain_message(codec)
    message = bytes([19, len(payload)]) + payload + b"\x80"
    escaped, zeros = bytearray(), 0
    for byte in message:
        if zeros >= 2 and byte <= 3:
            escaped.append(3)
            zeros = 0
        escaped.append(byte)
        zeros = zeros + 1 if byte == 0 else 0
    header = b"\x06" if codec == "h264" else struct.pack(">H", 39 << 9 | 1)
    unit = b"\x00\x00\x01" + header + bytes(escaped)
    output, picture = bytearray(), -1
    for part in stream.split(b"\x00\x00\x01")[1:]:
        if codec == "h264":
            first_slice = part[0] & 31 in (1, 5) and part[1] & 0x80
        else:
            first_slice = part[0] >> 1 & 63 < 32 and part[2] & 0x80
        picture += bool(first_slice)
        output += (unit if first_slice and picture in frames else b"") + b"\x00\x00\x01" + part.rstrip(b"\x00")
    return bytes(output)


def grain_clip(codec, clip, frames=range(48)):
    encoder = {"h264": ["-c:v", "libx264", "-bf", "0", "-x264-params", X264],
               "hevc": ["-c:v", "libx265", "-x265-params", X265 + ":bframes=0"]}[codec]
    with tempfile.TemporaryDirectory() as folder:
        stream = Path(folder) / f"clip.{codec}"
        ffmpeg(*source(), "-pix_fmt", "yuv420p", *encoder, *EXACT, "-f", codec, stream)
        stream.write_bytes(add_grain(stream.read_bytes(), codec, frames))
        ffmpeg("-framerate", "24000/1001", "-i", stream, "-c", "copy", *EXACT, clip)


def latency_stream(stream):
    """A bare stream with the lowest limit for the latency that fits 5 B-frames in a row."""
    with tempfile.TemporaryDirectory() as folder:
        original, timed = Path(folder) / "clip.hevc", Path(folder) / "clip.mkv"
        ffmpeg(*source(), "-frames:v", "24", "-pix_fmt", "yuv420p", "-c:v", "libx265", "-x265-params",
               X265 + ":bframes=5:b-adapt=0", *EXACT, timed)
        ffmpeg("-i", timed, "-c", "copy", *EXACT, "-f", "hevc", original)
        times = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "packet=pts", "-of", "csv=p=0", str(timed)],
                               check=True, capture_output=True, text=True).stdout
        parts = original.read_bytes().split(b"\0\0\1")
    for number, part in enumerate(parts):
        if part and part[0] >> 1 & 63 in (32, 33):  # VPS and SPS
            bits = "".join(f"{byte:08b}" for byte in part)
            # 5 pictures, 2 of them out of order. Then 6 as the limit, which becomes 4.
            limits = "00101" + "011"
            assert bits.count(limits + "00111") == 1
            bits = bits.replace(limits + "00111", limits + "00101")
            parts[number] = int(bits, 2).to_bytes(len(part))
    stream.write_bytes(b"\0\0\1".join(parts))
    checksums(stream, stream.with_name(stream.name + ".crc"))
    stream.with_name(stream.stem + ".pts.txt").write_text(times)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    made = []
    for name, (pixel_format, encoder, *size) in CLIPS.items():
        clip = OUT / name
        if not clip.exists():
            ffmpeg(*source(*size), "-pix_fmt", pixel_format, *EXACT, *encoder, clip)
            made.append(clip)
    for codec in ("h264", "hevc"):
        clip = OUT / f"{codec}_grain.mkv"
        if not clip.exists():
            grain_clip(codec, clip)
            made.append(clip)
    late = OUT / "h264_late_grain.mkv"
    if not late.exists():
        # None of these is a keyframe.
        grain_clip("h264", late, range(18, 24))
        made.append(late)
    for name, (original, arguments) in COPIES.items():
        clip = OUT / name
        if not clip.exists():
            ffmpeg("-i", OUT / original, "-c", "copy", *EXACT, *arguments, clip)
            made.append(clip)
    # Frames 10 to 19 are shown twice as long.
    variable = OUT / "variable_rate.mkv"
    if not variable.exists():
        ffmpeg(*source(), "-vf", "setpts=N+clip(N-10\\,0\\,10)", "-fps_mode", "passthrough",
               "-pix_fmt", "yuv420p", "-c:v", "libx264", "-x264-params", X264, *EXACT, variable)
        made.append(variable)
    latency = OUT.parent / "streams/hevc_latency.hevc"
    if not latency.exists():
        latency_stream(latency)
    for clip in made:
        count = checksums(clip, clip.name + ".crc")
        if "grain" in clip.name:
            checksums(clip, clip.name + ".nograin.crc", ["-export_side_data", "film_grain"])
        print(f"{clip.name}: {count} frames, {clip.stat().st_size} bytes")


if __name__ == "__main__":
    sys.exit(main())
