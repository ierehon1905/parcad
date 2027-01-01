#!/bin/bash
# One `parcad serve --hosted` on every address of the container, which is what
# a published port reaches; every request past /api/health needs a bearer from
# the tokens file. Nothing else runs here.
set -eu

tokens=/etc/parcad/tokens

if ! parcad serve --help 2>&1 | grep -q -- '--hosted'; then
    echo "parcad-entrypoint: $(parcad --version) has no 'parcad serve --hosted'; hosted mode arrived in 0.0.14. Build the image from a release that carries it: docker build --build-arg PARCAD_VERSION=<version> packaging/docker" >&2
    exit 64
fi
if [ -z "${PARCAD_PUBLIC_HOST:-}" ]; then
    echo "parcad-entrypoint: PARCAD_PUBLIC_HOST is unset. Set it to the name clients reach this server by (-e PARCAD_PUBLIC_HOST=cad.example.com); without it every request through the proxy is a 403" >&2
    exit 64
fi
# A spare (edge/spare) has nothing mounted: parcad writes its tokens file from storage, and the link secret comes in the environment, which no worker is to inherit.
if [ "${PARCAD_SPARE:-}" = 1 ]; then
    tokens=/tmp/parcad-tokens
    (umask 077 && : > "$tokens")
fi
if [ -n "${PARCAD_LINK_SECRET:-}" ]; then
    (umask 077 && printf '%s' "$PARCAD_LINK_SECRET" | base64 -d > /data/link-secret)
fi
unset PARCAD_LINK_SECRET

if [ ! -r "$tokens" ]; then
    echo "parcad-entrypoint: no tokens file at $tokens. Mount one read-only (-v /srv/parcad/tokens:$tokens:ro), written by 'parcad token new <tenant-id> --tokens <file>'" >&2
    exit 64
fi

# An edge in front (edge/, docs/HOSTING.md "Auth"): its public key, which is
# no secret, and the origin name its passes are addressed to, both or neither.
edge=()
if [ -n "${PARCAD_EDGE_KEY:-}" ] || [ -n "${PARCAD_EDGE_ORIGIN:-}" ]; then
    if [ -z "${PARCAD_EDGE_KEY:-}" ] || [ -z "${PARCAD_EDGE_ORIGIN:-}" ]; then
        echo "parcad-entrypoint: an edge needs both PARCAD_EDGE_KEY (its Ed25519 public key, base64) and PARCAD_EDGE_ORIGIN (the name it forwards to, e.g. origin.example.com); one is unset" >&2
        exit 64
    fi
    printf '%s\n' "$PARCAD_EDGE_KEY" > /tmp/parcad-edge.pub
    edge=(--edge-key /tmp/parcad-edge.pub --edge-origin "$PARCAD_EDGE_ORIGIN")
fi
# PARCAD_LIST_WITHOUT_SIGN_IN=1: /mcp lists its tools to a request with no bearer (docs/HOSTING.md).
if [ "${PARCAD_LIST_WITHOUT_SIGN_IN:-}" = 1 ]; then
    edge+=(--list-without-sign-in)
fi
# PARCAD_GUESTS=1: a person with no account makes a first part before signing in, kept for a day beside the accounts (docs/HOSTING.md).
if [ "${PARCAD_GUESTS:-}" = 1 ]; then
    edge+=(--guests /data/guests)
fi
# PARCAD_WINDOW: the page where an account's user opens their parts, which a model is told (docs/HOSTING.md).
if [ -n "${PARCAD_WINDOW:-}" ]; then
    edge+=(--window "$PARCAD_WINDOW")
fi
# PARCAD_SHARED_AT: where people reach this server's pages of shared parts, ending in /p; unset, no part can be shared by link.
if [ -n "${PARCAD_SHARED_AT:-}" ]; then
    edge+=(--shared-at "$PARCAD_SHARED_AT")
fi
# PARCAD_REVOKED: account ids refused however they arrive, separated by spaces or commas.
if [ -n "${PARCAD_REVOKED:-}" ]; then
    tr -s ', ' '\n' <<<"$PARCAD_REVOKED" > /tmp/parcad-revoked
    edge+=(--revoked /tmp/parcad-revoked)
fi
# PARCAD_SERVICE_ACCOUNTS: account ids left out of every count, separated by spaces or commas; review-* is every one that begins so.
if [ -n "${PARCAD_SERVICE_ACCOUNTS:-}" ]; then
    tr -s ', ' '\n' <<<"$PARCAD_SERVICE_ACCOUNTS" > /tmp/parcad-service-accounts
    edge+=(--service-accounts /tmp/parcad-service-accounts)
fi

# Counts on the volume, with no account id in them (crates/parcad-host/src/stats.rs, people.rs).
stats=(--stats-dir "${PARCAD_STATS_DIR:-/data/stats}")
if [ "${PARCAD_STATS_DIR:-}" = off ]; then
    stats=()
fi

# The link secret goes on the volume: the tokens mount is read-only, and a
# secret that survives a restart is what keeps yesterday's links working.
# PARCAD_BUILDS caps builds in flight across every account; unset, the host
# takes the container's cores, which on a small box is more than its memory
# carries (docs/HOSTING.md, "Sizing").
exec parcad serve --hosted --bind 0.0.0.0 --port 4242 \
    --tokens "$tokens" --tenants-dir /data/tenants --public-host "$PARCAD_PUBLIC_HOST" \
    --link-secret /data/link-secret --link-lifetime "${PARCAD_LINK_LIFETIME:-86400}" \
    ${PARCAD_BUILDS:+--builds "$PARCAD_BUILDS"} ${edge[@]+"${edge[@]}"} ${stats[@]+"${stats[@]}"}
