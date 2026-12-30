# Built against the libraries of Ubuntu 22.04 (glibc 2.35), so the program runs on distributions from 2022 on.
# Builds for x86_64 and, with the cross compiler, for aarch64.
FROM rust:1-trixie AS rust
RUN rustup target add aarch64-unknown-linux-gnu
FROM ubuntu:22.04
RUN dpkg --add-architecture arm64 \
 && sed -i 's/^deb /deb [arch=amd64] /' /etc/apt/sources.list \
 && for s in jammy jammy-updates jammy-security; do echo "deb [arch=arm64] http://ports.ubuntu.com/ubuntu-ports $s main universe"; done > /etc/apt/sources.list.d/arm.list \
 && apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
    gcc libc6-dev libpulse-dev gcc-aarch64-linux-gnu libc6-dev-arm64-cross libpulse0:arm64 ca-certificates \
 && ln -s libpulse.so.0 /usr/lib/aarch64-linux-gnu/libpulse.so && rm -rf /var/lib/apt/lists/*
COPY --from=rust /usr/local/cargo /usr/local/cargo
COPY --from=rust /usr/local/rustup /usr/local/rustup
ENV RUSTUP_HOME=/usr/local/rustup PATH=/usr/local/cargo/bin:/usr/bin:/bin \
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-L /usr/lib/aarch64-linux-gnu -C link-arg=-Wl,-rpath-link,/usr/lib/aarch64-linux-gnu:/usr/lib/aarch64-linux-gnu/pulseaudio"
