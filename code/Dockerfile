# Production image (BA-11 T02). Built on the LXC by `docker compose up -d --build` after
# `werkstatt deployen`. Three steps:
#   bau      – the reproducible web build (same pins as build/Dockerfile.build) and the server binary
#   pruefung – the built dist must match the signed release manifest in release/manifest.sig.json
#              (signed on the Werkstatt host with the vault key, see README „Betrieb“); otherwise
#              the build fails and the old container keeps running
#   laufzeit – slim Debian, non-root, only the binary, the checked dist and CA certificates
FROM docker.io/library/node:24.22.3-bookworm-slim@sha256:873f586f3794f52281bd039bf02c048a0be08fde619338f9941bad1eb6b34530 AS bau

ARG RUSTUP_VERSION=1.28.2
ARG RUSTUP_SHA256=20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c
ARG WASM_PACK_VERSION=0.15.1
# Only used for wasm/web reproducibility metadata; the deploy has no .git, so pass a constant.
ARG SOURCE_DATE_EPOCH=0
ENV SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH} \
    CARGO_HOME=/cargo RUSTUP_HOME=/rustup PATH=/cargo/bin:$PATH \
    TZ=UTC LC_ALL=C.UTF-8

RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl gcc libc6-dev git \
 && rm -rf /var/lib/apt/lists/*
RUN curl -sSf "https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/x86_64-unknown-linux-gnu/rustup-init" -o /tmp/rustup-init \
 && echo "${RUSTUP_SHA256}  /tmp/rustup-init" | sha256sum -c - \
 && chmod +x /tmp/rustup-init && /tmp/rustup-init -y --profile minimal --default-toolchain none \
 && rm /tmp/rustup-init
WORKDIR /quelle
# rustup has no default toolchain: the first cargo call installs the one pinned here.
COPY rust-toolchain.toml ./
RUN cargo install --locked wasm-pack --version "${WASM_PACK_VERSION}"
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY web/package.json web/package-lock.json web/index.html web/svelte.config.js web/tsconfig.json \
     web/vite.config.ts web/vite.sw.config.ts web/versionshinweise.json web/datenschutz.html web/impressum.html web/
COPY web/public web/public
COPY web/src web/src
COPY build build
RUN rm -rf web/src/kern/pkg && bash build/bauen.sh
RUN cargo build --release --locked -p server

FROM bau AS pruefung
COPY werkzeuge werkzeuge
COPY release/manifest.sig.json web/dist/manifest.sig.json
COPY release/versionen.json web/dist/versionen.json
RUN node werkzeuge/release.mjs pruefen

FROM docker.io/library/debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0 AS laufzeit
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && groupadd -g 10001 chat && useradd -u 10001 -g chat -M -d /nonexistent -s /usr/sbin/nologin chat
COPY --from=bau /quelle/target/release/server /app/server
COPY --from=pruefung /quelle/web/dist /app/web
# The Werkstatt deploy lands files as 640/750 (umask 027): make the app world-readable.
RUN chmod -R a+rX /app && install -d -o chat -g chat -m 700 /daten
ENV CHAT_ADRESSE=0.0.0.0:8080 CHAT_DATEN=/daten CHAT_WEB=/app/web
USER chat:chat
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 CMD ["/app/server", "gesundheit"]
ENTRYPOINT ["/app/server"]
