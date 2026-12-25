#!/usr/bin/env bash
# parcad-upgrade on a machine that is thrown away afterwards: real systemd, a
# registry of its own, two published images and four broken ones. It writes
# /srv/parcad and /usr/local/bin, so it refuses a machine that has a parcad.
# .github/workflows/kit.yml runs it on GitHub's runners; test-upgrade.Dockerfile is the same
# on a Mac.
#
#     sudo packaging/hetzner/test-upgrade.sh 0.0.76 0.0.77           # one part after another
#     sudo packaging/hetzner/test-upgrade.sh 0.0.76 0.0.77 follow    # one: follow, broken, silent, by-hand or faulty-box
#
# The parts share nothing, so five machines run them at once.
set -euo pipefail

before=${1:?a published version to start from}
after=${2:?a later published version to upgrade to}
parts=("${@:3}")
[ ${#parts[@]} -gt 0 ] || parts=(follow broken silent by-hand faulty-box)
kit=$(cd "$(dirname "$0")/.." && pwd)
source=ghcr.io/ierehon1905/parcad
repository=localhost:5000/parcad
health=http://127.0.0.1:4242/api/health
export DOCKER_DEFAULT_PLATFORM=linux/amd64

[ "$(id -u)" = 0 ] || { echo "test-upgrade.sh: run as root" >&2; exit 2; }
[ ! -e /srv/parcad ] || { echo "test-upgrade.sh: this machine has a /srv/parcad; run it on one that has not" >&2; exit 2; }
# The timer's service gets systemd's environment, not this shell's.
systemctl set-environment DOCKER_DEFAULT_PLATFORM=linux/amd64

failures=0
note() { printf '\n== %s\n' "$*"; }
ok() { printf '  ok    %s\n' "$*"; }
bad() { printf '  FAIL  %s\n' "$*"; failures=$((failures + 1)); }
expect() { local what=$1; shift; if "$@"; then ok "$what"; else bad "$what"; fi; }
serves() { curl -fs -m 3 "$health" 2>/dev/null | jq -r .version 2>/dev/null || true; }
is() { [ "$1" = "$2" ] || { echo "        got '$1', wanted '$2'"; return 1; }; }
started() { docker inspect --format '{{.Id}}' parcad; }
offer() { docker tag "$repository:$1" "$repository:hosted" && docker push -q "$repository:hosted" >/dev/null; }
upgrade() { local code=0; parcad-upgrade "$@" 2>&1 | sed 's/^/        /' || code=$?; return "$code"; }

note "a registry with $before, $after and four broken versions"
docker run -d --name registry --platform "linux/$(dpkg --print-architecture)" -p 127.0.0.1:5000:5000 registry:2 >/dev/null 2>&1
docker pull -q "$source:$before" & docker pull -q "$source:$after" & wait
for v in "$before" "$after"; do docker tag "$source:$v" "$repository:$v"; done
broken=$(mktemp -d)
# A host whose health is right and whose tools are not: they answer 500, or never.
cat > "$broken/pretend.pl" <<'PERL'
use IO::Socket::INET;
my ($version, $hangs) = @ARGV;
$SIG{CHLD} = 'IGNORE';
my $listen = IO::Socket::INET->new(LocalPort => 4242, Listen => 16, ReuseAddr => 1) or die $!;
while (my $client = $listen->accept) {
    next if fork;
    my $first = <$client>;
    my $healthy = $first =~ m{^GET /api/health};
    sleep 600 if !$healthy && $hangs;
    my $body = $healthy ? qq({"app":"parcad","version":"$version","hosted":true,"features":["signed-links"]}) : "broken";
    printf $client "HTTP/1.1 %s\r\nContent-Type: application/json\r\nContent-Length: %d\r\nConnection: close\r\n\r\n%s",
        $healthy ? "200 OK" : "500 Internal Server Error", length $body, $body;
    exit;
}
PERL
image() {
    printf 'FROM %s\nLABEL org.opencontainers.image.version=%s\nCOPY pretend.pl /pretend.pl\n%s\n' "$source:$after" "$1" "$2" \
        | docker build -q -t "$repository:$1" -f - "$broken" >/dev/null
}
image 9.0.1 'ENTRYPOINT ["/bin/false"]'
image 9.0.2 'ENTRYPOINT ["perl", "/pretend.pl", "9.0.2", "0"]'
image 9.0.3 ''
image 9.0.4 'ENTRYPOINT ["perl", "/pretend.pl", "9.0.4", "1"]'
for v in "$before" "$after" 9.0.1 9.0.2 9.0.3 9.0.4; do docker push -q "$repository:$v" >/dev/null; done

box() {
    note "a box running $1"
    systemctl disable -q --now parcad-upgrade.timer 2>/dev/null || true
    [ ! -e /srv/parcad ] || (cd /srv/parcad && docker compose down -v 2>/dev/null)
    rm -rf /srv/parcad /etc/parcad
    install -d /srv/parcad
    # As on the box that serves mcp.parcad.dev: other files of root's are there, and a sign-in edge is in front.
    install -d -m 0700 /etc/parcad
    local edge_key
    edge_key=$(openssl genpkey -algorithm ed25519 | openssl pkey -pubout -outform DER | tail -c 32 | base64)
    install -m 0600 -o 10001 -g 10001 /dev/null /srv/parcad/tokens
    install -m 0755 "$kit/hetzner/parcad-upgrade" /usr/local/bin/parcad-upgrade
    install -m 0755 "$kit/docker/smoke.sh" /usr/local/bin/parcad-smoke
    cp "$kit/docker/compose.yaml" /srv/parcad/compose.yaml
    cat > /srv/parcad/.env <<ENV
PARCAD_PUBLIC_HOST=cad.example.com
PARCAD_VERSION=$1
PARCAD_REPOSITORY=$repository
PARCAD_TOKENS=/srv/parcad/tokens
PARCAD_BUILDS=1
PARCAD_EDGE_KEY=$edge_key
PARCAD_EDGE_ORIGIN=origin.example.com
ENV
    (cd /srv/parcad && docker compose up -d --quiet-pull 2>/dev/null)
    for _ in $(seq 60); do [ "$(serves)" = "$1" ] && break; sleep 1; done
    expect "$1 answers" is "$(serves)" "$1"
    docker exec parcad bash -c 'mkdir -p /data/tenants/somebody && echo kept > /data/tenants/somebody/part.js'
}

left() {
    note "what is left"
    expect "the accounts' files are there" is "$(docker exec parcad cat /data/tenants/somebody/part.js)" kept
    expect "the check's token is root's alone" is "$(stat -c '%U %a' /etc/parcad/check-token)" "root 600"
    expect "its folder is no more open than it was" is "$(stat -c '%U %a' /etc/parcad)" "root 700"
    expect "it is one account, made once" is "$(grep -c '^smoke ' /srv/parcad/tokens)" 1
    expect "the token is in no log" is "$(journalctl -u parcad-upgrade --no-pager | grep -cF -- "$(cat /etc/parcad/check-token)" || true)" 0
}

refuse() {
    note "$1, which $2"
    offer "$1"
    local began=$SECONDS here
    if upgrade; then bad "it exits with a failure"; else ok "it exits with a failure"; fi
    expect "$after is back, $((SECONDS - began)) s later" is "$(serves)" "$after"
    expect "and named in .env" grep -qx "PARCAD_VERSION=$after" /srv/parcad/.env
    here=$(started)
    expect "the next look passes" upgrade
    expect "and leaves the box alone" is "$(started)" "$here"
}

# What Docker has answered to a pull that failed, word for word.
pull_says() {
    local fake
    fake=$(mktemp -d)
    # shellcheck disable=SC2016
    printf '#!/bin/sh\n[ "$1" = pull ] || exec %s "$@"\necho "Error response from daemon: %s" >&2\nexit 1\n' "$(command -v docker)" "$1" > "$fake/docker"
    chmod +x "$fake/docker"
    PATH="$fake:$PATH" upgrade
}

part_follow() {
    offer "$before"
    box "$before"
    note "a look that cannot pull"
    hosted=localhost:5000/parcad:hosted
    expect "no release offered yet is no failure" pull_says "failed to resolve reference \\\"$hosted\\\": $hosted: not found"
    expect "nor in the words of an older Docker" pull_says "manifest for $hosted not found: manifest unknown: manifest unknown"
    if pull_says "no matching manifest for linux/arm64 in the manifest list entries: no match for platform in manifest: not found"; then bad "an image for another machine is"; else ok "an image for another machine is"; fi
    if pull_says "failed to do request: dial tcp [::1]:5999: connect: connection refused"; then bad "a registry that is away is"; else ok "a registry that is away is"; fi
    note "following: the timer takes $after by itself"
    first=$(started)
    upgrade --follow
    sleep 5
    expect "the version it runs is left alone" is "$(started)" "$first"
    offer "$after"
    offered=$SECONDS
    down=0
    until [ "$(serves)" = "$after" ] || [ $((SECONDS - offered)) -gt 150 ]; do [ -n "$(serves)" ] || down=$((down + 1)); sleep 0.5; done
    expect "$after is up $((SECONDS - offered)) s after it was offered, unreachable for about $((down / 2)) s" is "$(serves)" "$after"
    for _ in $(seq 60); do journalctl -u parcad-upgrade --no-pager -o cat | grep -q "$after is up and builds a part" && break; sleep 1; done
    expect "and kept, having built a part" grep -q "$after is up and builds a part" <(journalctl -u parcad-upgrade --no-pager -o cat)
    expect "a minute's look writes nothing to the journal" is "$(journalctl -u parcad-upgrade --no-pager -o cat | grep -c -E 'Starting|Finished|Deactivated' || true)" 0
    systemctl stop parcad-upgrade.timer

    left
}

part_broken() {
    offer "$after"
    box "$after"
    refuse 9.0.1 "does not start"
    refuse 9.0.2 "answers 500 to a tool call"
    refuse 9.0.3 "says it is another version"
    note "an older version offered"
    offer "$before"
    here=$(started)
    expect "the look passes" upgrade
    expect "and leaves the box alone" is "$(started)" "$here"

    left
}

part_silent() {
    offer "$after"
    box "$after"
    note "9.0.4, which never answers a tool call, cut short in the middle of the check"
    offer 9.0.4
    setsid parcad-upgrade 2>/dev/null & cut=$!
    for _ in $(seq 60); do [ "$(serves)" = 9.0.4 ] && break; sleep 0.5; done
    expect "the bad version was running" is "$(serves)" 9.0.4
    # Its children too, as a reboot would.
    kill -9 -- "-$cut"; wait "$cut" 2>/dev/null || true
    expect "the switch is still open" test -s /srv/parcad/upgrades/unfinished
    if upgrade; then bad "the next look settles it, as a failure"; else ok "the next look settles it, as a failure"; fi
    expect "$after is back" is "$(serves)" "$after"
    expect "nothing is left open" test ! -e /srv/parcad/upgrades/unfinished
    left
}

part_by-hand() {
    offer "$after"
    box "$after"
    upgrade --follow
    note "back to $before by hand"
    expect "it works" upgrade "$before"
    expect "$before answers" is "$(serves)" "$before"
    if systemctl -q is-active parcad-upgrade.timer; then bad "the timer is stopped, or it would undo this"; else ok "the timer is stopped, or it would undo this"; fi
    expect "and forward again by hand" upgrade "$after"
    expect "$after answers" is "$(serves)" "$after"

    left
}

part_faulty-box() {
    offer "$before"
    box "$before"
    upgrade --follow
    systemctl stop parcad-upgrade.timer
    until systemctl start parcad-upgrade.service; do sleep 1; done
    systemctl start parcad-upgrade.timer
    note "$after offered to a box whose token opens nothing"
    cp -p /etc/parcad/check-token /root/check-token
    echo wrong > /etc/parcad/check-token
    offer "$after"
    if upgrade "$after"; then bad "it exits with a failure"; else ok "it exits with a failure"; fi
    expect "$before is back" is "$(serves)" "$before"
    expect "the version is not blamed" test ! -s /srv/parcad/upgrades/refused
    expect "nothing is left open" test ! -e /srv/parcad/upgrades/unfinished
    if systemctl -q is-active parcad-upgrade.timer; then bad "the box stops trying"; else ok "the box stops trying"; fi
    note "the box repaired"
    mv /root/check-token /etc/parcad/check-token
    expect "the next look takes $after" upgrade
    expect "$after answers" is "$(serves)" "$after"

    left
}

for part in "${parts[@]}"; do "part_$part"; done
if [ "$failures" = 0 ]; then printf '\nall passed in %s s\n' "$SECONDS"; else printf '\n%s FAILED\n' "$failures"; exit 1; fi
