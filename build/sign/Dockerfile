# The tool that signs releases.
FROM debian:trixie
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends minisign && rm -rf /var/lib/apt/lists/*
