# Tor onion service of the server (BA-20, D-26). Debian's tor package (security updates via the
# base image rebuild); runs as uid 10002 with a read-only root fs; state only in /daten.
FROM docker.io/library/debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
RUN apt-get update && apt-get install -y --no-install-recommends tor \
 && rm -rf /var/lib/apt/lists/* \
 && groupadd -g 10002 onion && useradd -u 10002 -g 10002 -M -d /daten -s /usr/sbin/nologin onion
# mode explicit: the deploy mirrors the Werkstatt checkout (640), user onion must read it
COPY --chmod=644 torrc /etc/tor/torrc
USER onion:onion
ENTRYPOINT ["tor", "-f", "/etc/tor/torrc"]
