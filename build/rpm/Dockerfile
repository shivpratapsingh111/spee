# Makes .rpm packages.
FROM debian:trixie-slim
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends rpm > /dev/null && rm -rf /var/lib/apt/lists/*
