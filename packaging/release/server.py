#!/usr/bin/env python3
"""Wait until the hosted server runs a version and has kept it.

    packaging/release/server.py --version 0.0.79

Nothing here reaches the server: it takes a new image by itself, checks it and
goes back if the check fails (packaging/hetzner/parcad-upgrade). So this reads
its public /api/health until the version has been there for longer than that
check can take, and fails if an older one returns or none comes.

`--rehearse` watches for the version that is running now, for a few seconds.
"""

from __future__ import annotations

import argparse
import json
import sys
import time
import urllib.request

EVERY_S = 5


def parts(version: str) -> tuple[int, ...]:
    return tuple(int(part) for part in version.split("."))


class Watch:
    """Fed one reading at a time; None is a reading that failed, as during a restart."""

    def __init__(self, wanted: str, kept_for: float, within: float):
        self.wanted = wanted
        self.kept_for = kept_for
        self.within = within
        self.since: float | None = None

    def read(self, now: float, version: str | None) -> tuple[bool, str] | None:
        if version is not None and parts(version) > parts(self.wanted):
            return True, f"the server is past {self.wanted} already: it runs {version}"
        if version == self.wanted:
            self.since = now if self.since is None else self.since
            if now - self.since >= self.kept_for:
                return True, f"the server runs {version} and kept it"
        elif version is not None and self.since is not None:
            return False, (
                f"the server took {self.wanted} and went back to {version}: on it, "
                "`journalctl -u parcad-upgrade` says why and /srv/parcad/upgrades/refused.log has the log"
            )
        if now > self.within:
            return False, (
                f"the server still runs {version or 'nothing that answers'} after {self.within / 60:.0f} minutes: "
                "is it following releases? `systemctl status parcad-upgrade.timer` on it"
            )
        return None


def health(url: str) -> str | None:
    request = urllib.request.Request(f"{url}/api/health", headers={"User-Agent": "parcad-release", "Cache-Control": "no-cache"})
    try:
        with urllib.request.urlopen(request, timeout=10) as reply:
            return json.load(reply)["version"]
    except (OSError, ValueError, KeyError):
        return None


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--url", default="https://mcp.parcad.dev")
    parser.add_argument("--version")
    parser.add_argument("--kept-for", type=float, default=120, help="seconds; the server's own check takes 65 at most once it answers")
    parser.add_argument("--within", type=float, default=900, help="seconds")
    parser.add_argument("--rehearse", action="store_true")
    args = parser.parse_args()

    if args.rehearse:
        args.version, args.kept_for, args.within = health(args.url), 15, 60
    if not args.version:
        sys.exit(f"{args.url}/api/health names no version")

    watch = Watch(args.version, args.kept_for, args.within)
    started = time.monotonic()
    said = ""
    while True:
        now = time.monotonic() - started
        version = health(args.url)
        if version != said:
            print(f"{now:5.0f} s  {version or 'no answer'}", flush=True)
            said = version
        settled = watch.read(now, version)
        if settled:
            print(settled[1])
            return 0 if settled[0] else 1
        time.sleep(EVERY_S)


if __name__ == "__main__":
    sys.exit(main())
