FROM debian:trixie-slim
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends pulseaudio pulseaudio-utils procps && rm -rf /var/lib/apt/lists/* && useradd -m -u 1000 u
USER u
