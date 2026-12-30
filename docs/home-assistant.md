# Home Assistant — operator notes

Operator notes for running the container image this repo ships. For the plugin
tool surface and standalone quick-start, see the [README](../README.md).

## Deployment

Home Assistant runs from [`compose.yml`](../compose.yml):

- **Image:** `ghcr.io/home-assistant/home-assistant:stable`
- **Networking:** `network_mode: host` — the web UI is served on port **8123**.
- **State:** `/opt/homeassistant/config` on the host, mapped to `/config` in the
  container. This directory (config YAML, `.storage/`, the SQLite recorder db) is
  the entire durable state.
- **Privileged:** enabled for USB / Bluetooth (Zigbee / Z-Wave) passthrough. Drop
  `privileged` and the `/run/dbus` mount if you don't attach local radios.

Bring it up:

```sh
docker compose up -d          # or: podman compose -f compose.yml up -d
docker logs -f homeassistant  # watch first-run onboarding
```

Then open `http://<host>:8123` and complete onboarding.

Alternative runtimes: Proxmox LXC via [`lxc/provision.sh`](../lxc/provision.sh);
Compose variants for Bluetooth / Zigbee live in [`examples/`](../examples/).

## Updating

Move to the head of a release channel by re-pulling the image tag and recreating
the container:

```sh
docker compose pull && docker compose up -d
```

Home Assistant publishes `stable`, `beta`, and `dev` tags on
`ghcr.io/home-assistant/home-assistant`. The plugin's `lifecycle::upgrade` function does this for Docker or LXC; it
registers no operation until the core `workload` seam lands.

## Extra mounts

The plugin's `lifecycle::install` (`mounts`: `HOST:CONTAINER[:ro|:rw]`) binds
host paths such as a media share or a backup target into the container.
Host paths must sit under `/mnt/`, `/media/`, `/srv/` or `/data/`; paths may
only use `A-Z a-z 0-9 . _ / -`. `/config`, `/etc/localtime`, and `/run/dbus` are
reserved targets, and two mounts may not share a target.A dry run
validates the mounts and returns the planned steps.

- **Docker:** mounts are written to `compose.mounts.yml` beside `compose.yml`
  and passed as a second `-f`. `upgrade` includes that override
  whenever it exists, so upgrades keep the mounts.
- **LXC:** `provision.sh --mount` adds `mp1`, `mp2`, … to the CT (`mp0` is
  `/config`). Each host path appears at the same container path inside both the
  CT and the HA container. Invalid mounts are rejected before `pct create`.

## Backup & restore

The `/config` volume is the whole service state. For a clean copy, stop the
container first:

```sh
docker compose stop
f=ha-config-$(date +%Y%m%d).tar.gz
tar -czf "$f" \
  --exclude=./deps --exclude=./tts --exclude=./home-assistant.log \
  -C /opt/homeassistant/config .
sha256sum "$f" > "$f.sha256"
docker compose start
```

`deps/`, `tts/`, and `home-assistant.log` are regenerable and excluded. Restore
by extracting the archive back over `/config` (with the container stopped) and
starting it again; run `sha256sum -c "$f.sha256"` first and do not restore an
archive that fails it.

With orca, `service.backup` / `service.restore` snapshot `/config` through the
generic backup. The plugin's `lifecycle::backup_config` / `restore_config`
functions perform the steps above: `backup_config` writes a
`<archive>.sha256` sidecar and re-verifies it; `restore` verifies the archive
against that sidecar (on dry runs too) and refuses a missing, malformed, or
mismatched checksum. Restore copies the archive into a private 0700
directory, verifies that copy, and extracts the copy, so the file checked is
the file restored. The sidecar detects corruption and truncation; it does not
authenticate, because anyone who can rewrite the archive can rewrite the
sidecar beside it. Home Assistant's own **Settings → System → Backups** UI is
also available for in-app snapshots.

## Configuring an orca endpoint

Register a running instance with a long-lived access token (HA profile →
Security → Long-lived access tokens) through the generated endpoint registry:
`name`, `base_url` (`http://<host>:8123`), `token`, `enabled`. The token is
stored as a secret. `service.status` then reports the instance's version.

## Voice naming audit

The plugin's `voice::audit` reads `/api/states` and reports controllable
entities (lights, switches, locks, media players, scenes, …) whose names voice
assistants handle badly. It is read-only and calls no service.

| Issue | Meaning |
|---|---|
| `missing_name` | No friendly name; voice falls back to the entity id. |
| `ambiguous` | A bare device word such as "Speaker" or "Overhead". |
| `duplicate` | Same name (case-insensitive) as another controllable entity. |
| `leaked_slug` | Underscore or serial number in the name ("googlehome7284"). |
| `power_critical` | A controllable entity whose name or entity id marks servers, network gear, or the media center; keep it out of `conversation` exposure. |

Aliases and voice exposure live in the entity registry (WebSocket API), which
this REST-based audit does not read; it flags names only.
