#!/bin/sh
# Makes the clip of the main benchmark, about 20 seconds of 1080p H.264:
#   scripts/gen-benchmark-clip.sh target/benchmark.mkv
# It is too large for the repository. Needs ffmpeg with libx264. The noise
# brings the bit rate near that of a Blu-ray disc.
set -eu
exec ffmpeg -hide_banner -loglevel error -y \
    -f lavfi -i "testsrc2=size=1920x1080:rate=24000/1001:duration=20,noise=alls=12:allf=t" \
    -pix_fmt yuv420p -c:v libx264 -preset medium -b:v 25M -maxrate 40M -bufsize 30M \
    -bf 3 -g 240 -threads 8 "$1"
