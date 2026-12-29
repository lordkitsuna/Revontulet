FROM rust:slim-trixie
RUN apt-get update && apt-get install -y --no-install-recommends git ffmpeg python3 pkg-config libssl-dev cmake make g++ && rm -rf /var/lib/apt/lists/*
RUN rustup component add rustfmt clippy
RUN cargo install --locked cargo-deny cargo-semver-checks && rm -rf /usr/local/cargo/registry
# Mesa's Vulkan driver for the CPU, so that tests of GPU filters run without a
# GPU. It decodes no video: those tests are still skipped.
RUN apt-get update && apt-get install -y --no-install-recommends libvulkan1 mesa-vulkan-drivers && rm -rf /var/lib/apt/lists/*
ENV REVONTULET_SOFTWARE_GPU=1
