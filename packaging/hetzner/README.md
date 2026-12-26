# One box behind a Cloudflare Tunnel

The hosted parcad (`packaging/docker/`) on one Hetzner Cloud server — a CX23,
2 vCPU and 4 GB, Ubuntu, x86_64 — with no port open to the internet: a
Cloudflare Tunnel on the box carries `https://<hostname>` to the container's
loopback port. docs/HOSTING.md, "Deploying", is the walk-through, with what
has to be clicked and where each secret goes; this folder is the kit it uses.

| file | what |
|---|---|
| `cloud-init.yaml` | pasted into the server's *Cloud config* on creation; it fetches `install.sh` from the release tag it names and runs it |
| `user-data.py` | fills `cloud-init.yaml` with the hostname, the tunnel token and the release |
| `install.sh` | the box, idempotently: Docker and cloudflared from their own repositories, a 2 GB swapfile, ufw with ssh only, `/srv/parcad` with the release's `compose.yaml`, the tunnel as a systemd service, a nightly backup, `parcad-token` and `parcad-upgrade` |
| `parcad-upgrade` | moves the box to another version and back if it does not work, by hand or following the releases |
| `test-upgrade.sh`, `test-upgrade.Dockerfile` | the same on a machine that is thrown away; `.github/workflows/kit.yml` runs it |

```bash
packaging/hetzner/user-data.py --host cad.example.com --tunnel-token "$TUNNEL_TOKEN" --version 0.0.14 | pbcopy
```

On the box afterwards, as root:

```
parcad-token <account-id>        # one bearer token, printed once; the host restarts to read it
parcad-upgrade 0.0.79            # that version, checked, and back if it does not work
parcad-upgrade --follow          # each release from now on, by itself; --hold stops
parcad-backup                    # what the timer runs at 03:30 UTC: /srv/parcad/backups, 14 kept
journalctl -u cloudflared        # the tunnel; `docker logs parcad` is the host
```

What lives where on the box:

| path | what |
|---|---|
| `/srv/parcad/compose.yaml`, `.env` | the container as it runs; `docker compose` from that folder |
| `/srv/parcad/tokens` | the accounts: one `<id> <sha256>` per line, owned by the container's user |
| `/srv/parcad/backups/` | nightly `parcad-<date>.tar.gz` of every account's parts and the link secret |
| the `parcad_parcad-data` volume | `/data` inside: `tenants/<id>/`, `link-secret` |
| `/etc/cloudflared/tunnel.env` | the tunnel token, root only; the hostname and origin are set in Cloudflare, not here |
| `/etc/parcad/install.env` | what cloud-init was given; `/var/log/parcad-install.log` is what install.sh did |

## Upgrading

`parcad-upgrade <version>` changes `PARCAD_VERSION` in `/srv/parcad/.env` and
starts that image. The version stays once `/api/health` names it and one part
has been built through a real tool call and measured as recorded; otherwise the
version before it is put back. The call is the account `smoke`'s, made on the
first upgrade, its token in `/etc/parcad/check-token`: name `smoke` in
`PARCAD_SERVICE_ACCOUNTS` to keep it out of the counts.

`parcad-upgrade --follow` looks every ten seconds at the image tag `hosted`, which
ParCAD's release moves once an image has passed its smoke test, and takes what
is newer. It is off until you ask: following means running each release within
minutes of its tag. A refused image is remembered in `/srv/parcad/upgrades/` and
not tried again; an older one is never taken by itself, and going back by hand
stops the following. `journalctl -u parcad-upgrade` says what it did.

A build running at the switch is lost, and the server answers nothing for some
ten seconds. The parts stay on the volume, and going back does not touch them: a
version that changed how data is kept says so in its notes.

Rotating the tunnel token is a new token in `tunnel.env` and
`systemctl restart cloudflared`.
