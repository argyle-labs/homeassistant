<p align="center">
  <img src="assets/icon-256.png" width="120" alt="homeassistant" />
</p>

# homeassistant

Adapts [Home Assistant](https://www.home-assistant.io/) — the open-source home-automation platform — into [orca](https://github.com/argyle-labs/orca) through core seams.

A first-party orca plugin. It talks to Home Assistant over its REST and WebSocket APIs and registers no `homeassistant.*` operations of its own.

Everything works **two ways**:

- **With orca** — orca reaches Home Assistant through the `service` seam.
- **Without orca (standalone)** — run Home Assistant straight from the shipped [`compose.yml`](compose.yml).

---

## Run it without orca (standalone)

The repo ships a `compose.yml` that runs the upstream image directly.

```sh
docker compose up -d
```

The stack ([`compose.yml`](compose.yml)) runs `ghcr.io/home-assistant/home-assistant:stable` with `network_mode: host` (the web UI is served on port **8123**), persists state in `/opt/homeassistant/config` mapped to the container's `/config`, and mounts `/etc/localtime` and `/run/dbus` (host D-Bus, for Bluetooth integrations). It is `privileged` for USB/Bluetooth (Zigbee/Z-Wave) passthrough — drop that if you don't need local radios.

See [`examples/`](examples/) for `docker-compose.basic.yml`, `docker-compose.bluetooth.yml`, and `docker-compose.zigbee.yml` variants, and [`lxc/`](lxc/) for the Proxmox LXC bootstrap.

### Other runtimes

**Podman**: `podman compose -f compose.yml up -d`. **Proxmox LXC**: use [`lxc/provision.sh`](lxc/provision.sh). **Unraid**: *Docker → Add Container* with the image / port `8123` / `/config` volume from `compose.yml`. Upstream: <https://www.home-assistant.io/>.

### Backup & restore

Back up the `/config` volume — that is the whole service state (stop the container first for a clean copy). Restore by putting it back and starting the container. With orca, `service.backup` / `service.restore` snapshot `/config` through the generic backup. See [`docs/home-assistant.md`](docs/home-assistant.md) for operator notes.

---

## With orca

Register an endpoint through the generated endpoint registry (`#[endpoint_resource]`: `name`, `base_url`, `token` stored as a secret, `enabled`). orca then reaches Home Assistant only through core seams:

| Seam | What homeassistant provides |
| --- | --- |
| `service` | `status`: healthy when `GET /api/config` reports a version. `backup` / `restore`: the generic backup of `/config`, the only persistent state. |

### Capabilities awaiting a core seam

These stay plain Rust functions with no operation registered:

| Capability | Where | Seam it needs |
| --- | --- | --- |
| Entities, entity state, automations | `Client` in `src/lib.rs` | `home` (Entity and Automation verbs) |
| Service calls | `Client::service_call` | `home` typed facet commands |
| Areas and devices | not yet read | `home` (Area and Device verbs) |
| Native backup list and status | `src/backups.rs` | `backup` snapshot and job listing (`BackupKindPlugin` captures into a local payload dir; it cannot list upstream snapshots) |
| Backup freshness check | `src/backups.rs` | `health` Probe |
| Supervisor mount list, repair, heal | `src/supervisor.rs` | `storage` mount listing and update for a remote provider |
| Repair issues | `src/supervisor.rs` | `health` upstream findings |
| Voice-naming audit | `src/voice.rs` | `health` Probe over `home` entities |
| Install and upgrade | `src/lifecycle.rs` | `workload` Deploy and Upgrade (`service.workload_spec` cannot express host networking or the LXC bootstrap) |

---

## Layout

- `src/lib.rs` — the HA REST client (`Config`, `Client`, `ServiceCall`) and error type.
- `src/endpoint.rs` — the `#[endpoint_resource]` registry and client resolution.
- `src/service.rs` — the `service` seam.
- `src/lifecycle.rs` — install, upgrade, and `/config` backup/restore functions.
- `src/main.rs` — plugin entrypoint.
- `compose.yml` — standalone Docker deployment.
- `examples/` — Compose variants (basic / bluetooth / zigbee).
- `lxc/` — Proxmox LXC bootstrap (`provision.sh`, `homeassistant.conf.example`).
- `scripts/` — provisioning / lifecycle helpers (`install.sh`, `backup.sh`, `restore.sh`, `configure.sh`, `entrypoint.sh`).
- `docs/` — operator notes.
- `assets/` — plugin icon.
