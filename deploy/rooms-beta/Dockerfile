# syntax=docker/dockerfile:1
FROM rust:slim-bookworm AS build
RUN apt-get update && apt-get install -y --no-install-recommends libssl-dev pkg-config curl ca-certificates && rm -rf /var/lib/apt/lists/*
RUN curl -fsSL https://supabase-downloads.s3-ap-southeast-1.amazonaws.com/prod/ssl/prod-ca-2021.crt -o /ca.crt && echo "700723581420dd1ac98fd7e9ac529f0ef210eadcaf87fc868a3ad7d114c2f3b7  /ca.crt" | sha256sum -c -
WORKDIR /src
COPY . .
ENV TCGGYM_ONEPIECE_ARCHIVE=/src/game.tar
# One long-lived process: spend build time on the fastest code.
ENV CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target cargo build --release --locked -p tcggym-server --features hosted-game --bin tcggym-server && cp target/release/tcggym-server /rooms

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libssl3 && rm -rf /var/lib/apt/lists/*
COPY --from=build /ca.crt /etc/tcggym-ca.crt
COPY --from=build /rooms /usr/local/bin/rooms
# Public card releases, verified by the server at start (TCGGYM_CARD_RELEASES in fly.toml).
COPY --chmod=0755 card-releases /srv/card-releases
# The beta rules release (TCGGYM_ROOM_PACKS in fly.toml), checked against its published SHA-256 by context.sh.
COPY --chmod=0755 rules /srv/rules
USER 65534:65534
ENTRYPOINT ["/usr/local/bin/rooms"]
