---
status: In progress
tags: [homelab, linux]
created: 2026-11-02
---
# Home server setup

Running on the old ThinkPad in the hall cupboard. Backups go to the [[NAS]] every night, and the VLAN layout is in [[Network notes|the network notes]]. #homelab

> [!warning] Static IP
> The router forgets DHCP reservations after a firmware update. Check the reservation after every update.

## To do

- [x] Install **Fedora Server** on the SSD
- [x] Set up Tailscale
- [ ] Move Jellyfin to Podman
- [ ] Configure restic backups #todo

## Services

| Service   | Port | Container |
|-----------|------|-----------|
| Jellyfin  | 8096 | Yes       |
| Syncthing | 8384 | Yes       |
| Pi-hole   | 53   | No        |

Everything else is *ad hoc* for now, which is ~~fine~~ ==not ideal==. See the `podman ps` output below, or the [Podman docs](https://docs.podman.io).

![Network diagram](attachments/network.png)

## Backups

```bash
restic -r sftp:nas:/backups/server backup /srv --exclude-caches
```
