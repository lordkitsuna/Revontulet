FROM rust:slim-trixie
RUN apt-get update && apt-get install -y --no-install-recommends git ffmpeg python3 pkg-config libssl-dev cmake make g++ && rm -rf /var/lib/apt/lists/*
RUN rustup component add rustfmt clippy
RUN cargo install --locked cargo-deny cargo-semver-checks && rm -rf /usr/local/cargo/registry
