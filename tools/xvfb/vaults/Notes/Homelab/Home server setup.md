---
status: In progress
tags: [homelab, server]
due: 2026-11-14
done: false
owner: Ben
---
Running on the old ThinkPad in the hall cupboard. Backups go to the [[NAS]] every night, and the VLAN layout is in [[Network notes|the network notes]]. #homelab

> [!warning] Static IP
> The router forgets DHCP reservations after a firmware update. Check the reservation after every update.

## To do

- [x] Install **Fedora Server** on the SSD
- [x] Set up Tailscale
- [ ] Move Jellyfin to Podman
- [ ] Configure restic backups #todo

## Services

| Service | Port |
| --- | --- |
| Jellyfin | 8096 |
| Syncthing | 8384 |
