# Production image (BA-11 T02, BA-17). Built on the LXC by `docker compose up -d --build` after
# `werkstatt deployen`. Two steps:
#   bau      – the server binary (toolchain pinned by rust-toolchain.toml, rustup by checksum)
#   laufzeit – slim Debian, non-root, only the binary and CA certificates
# BA-17: the web client is off; the notice and legal pages are compiled into the binary.
FROM docker.io/library/debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0 AS bau

ARG RUSTUP_VERSION=1.28.2
ARG RUSTUP_SHA256=20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c
ENV CARGO_HOME=/cargo RUSTUP_HOME=/rustup PATH=/cargo/bin:$PATH \
    TZ=UTC LC_ALL=C.UTF-8

RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl gcc libc6-dev \
 && rm -rf /var/lib/apt/lists/*
RUN curl -sSf "https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/x86_64-unknown-linux-gnu/rustup-init" -o /tmp/rustup-init \
 && echo "${RUSTUP_SHA256}  /tmp/rustup-init" | sha256sum -c - \
 && chmod +x /tmp/rustup-init && /tmp/rustup-init -y --profile minimal --default-toolchain none \
 && rm /tmp/rustup-init
WORKDIR /quelle
# rustup has no default toolchain: the first cargo call installs the one pinned here.
COPY rust-toolchain.toml ./
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY vendor vendor
RUN cargo build --release --locked -p server

FROM docker.io/library/debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0 AS laufzeit
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && groupadd -g 10001 chat && useradd -u 10001 -g chat -M -d /nonexistent -s /usr/sbin/nologin chat
COPY --from=bau /quelle/target/release/server /app/server
# The Werkstatt deploy lands files as 640/750 (umask 027): make the app world-readable.
RUN chmod -R a+rX /app && install -d -o chat -g chat -m 700 /daten
ENV CHAT_ADRESSE=0.0.0.0:8080 CHAT_DATEN=/daten
USER chat:chat
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 CMD ["/app/server", "gesundheit"]
ENTRYPOINT ["/app/server"]
