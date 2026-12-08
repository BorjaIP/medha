---
title: Homelab
project: homelab
status: active
repo: /home/user/projects/homelab
tags:
  - project
---
# Homelab

> The home server: backups, media, monitoring and the network it all sits on.

---

## Tasks

- [x] #task owner::agent status::done priority::high type::chore slug::provision-backup-share
  **Title:** Provision the nightly backup share
  **Description:** NFS share on the NAS mounted at `/srv/backup` on the server, with a nightly job that writes one dated directory per host and prunes after 30 days.
  **Acceptance:** 1. The share mounts on boot. 2. One full backup completes. 3. Pruning keeps 30 days.
  **Run:** started 2026-11-02 19:10 · ended 2026-11-02 20:02 · repo /home/user/projects/homelab · branch main · base 9a1f0b2
  **Baseline:** red · exit 1 · 9a1f0b2 · 2026-11-02 19:10 · `bash tests/run.sh`
  **Trace:** [odd/tasks/provision-backup-share.md](\\wsl.localhost\Arch\home\user\projects\homelab\odd\tasks\provision-backup-share.md) · engram odd/provision-backup-share/tasks · commits 3e7d1a4 · diffstat 6 files changed, 214 insertions(+)

- [x] #task owner::me status::done priority::medium type::chore slug::label-the-patch-panel
  **Title:** Label the patch panel
  **Description:** Every port gets the room and the device on a printed label, and the label list goes into `notes/network.md`.
  **Note:** Done on a Sunday afternoon; the list lives in `notes/network.md`.
  **Baseline:** skipped · no verify.md · 2026-11-01 09:00

- [ ] #task owner::agent status::in-progress priority::medium type::feature slug::alert-on-disk-pressure
  **Title:** Alert when a disk passes 85 percent
  **Description:** A small exporter rule that warns at 85 percent and pages at 92, per mount, with the growth rate in the message so the alert is actionable.
  **Acceptance:** 1. Both thresholds fire in a test. 2. The message names the mount and the growth rate. 3. No alert for removable media.
  **Run:** started 2026-11-19 21:30 · ended · repo /home/user/projects/homelab · branch feat/disk-alerts

- [ ] #task owner::me status::backlog priority::low type::fix slug::replace-hallway-switch
  **Title:** Replace the hallway switch
  **Description:** The 8-port switch drops the link under load. Buy a managed 8-port with VLAN support and move the two camera ports onto their own VLAN.
  **Acceptance:** 1. No link drops for a week. 2. Cameras isolated. 3. Port map updated in `notes/network.md`.
