---
title: Atlas API
project: atlas-api
status: active
repo: /home/user/projects/atlas-api
tags:
  - project
---
# Atlas API

> Tile server for the hiking map: serves raster and vector tiles from object storage.

---

## Tasks

- [x] #task owner::agent status::done priority::high type::feature slug::add-tile-cache-layer
  **Title:** Add a read-through tile cache in front of object storage
  **Description:** Small LRU in front of the bucket, keyed by layer, zoom, x, y and style version. Hit ratio and evictions go to the existing metrics endpoint.
  **Acceptance:** 1. A repeat request for the same tile does not touch the bucket. 2. Cache hits are counted in `/metrics`. 3. The cache size is a config value.
  **Run:** started 2026-11-05 10:12 · ended 2026-11-05 12:47 · repo /home/user/projects/atlas-api · branch feat/tile-cache · base 4f2a1c9
  **Baseline:** red · exit 1 · 4f2a1c9 · 2026-11-05 10:12 · `bash tests/run.sh`
  **Trace:** [odd/tasks/add-tile-cache-layer.md](\\wsl.localhost\Arch\home\user\projects\atlas-api\odd\tasks\add-tile-cache-layer.md) · engram odd/add-tile-cache-layer/tasks · commits 8c31d02, 1b7e4aa · PR #41

- [ ] #task owner::agent status::review priority::high type::fix slug::fix-stale-tiles-after-style-bump
  **Title:** Stop serving stale tiles after a style bump
  **Description:** Bumping the style version changed the render but not the cache key, so clients kept the old tiles. The key now includes the style version and old entries expire on deploy.
  **Acceptance:** 1. A style bump invalidates every cached tile of that layer. 2. The smoke test covers the bump. 3. No manual flush needed.
  **Run:** started 2026-11-12 09:05 · ended 2026-11-12 10:18 · repo /home/user/projects/atlas-api · branch fix/style-version-key · base 8c31d02
  **Baseline:** red · exit 1 · 8c31d02 · 2026-11-12 09:05 · `bash tests/run.sh`
  **Trace:** [odd/tasks/fix-stale-tiles-after-style-bump.md](\\wsl.localhost\Arch\home\user\projects\atlas-api\odd\tasks\fix-stale-tiles-after-style-bump.md) · engram odd/fix-stale-tiles-after-style-bump/tasks · commits 5d9c1e3 · PR #44

- [ ] #task owner::agent status::in-progress priority::medium type::feature slug::add-elevation-endpoint
  **Title:** Add an elevation lookup endpoint
  **Description:** `GET /elevation?lat=&lon=` reads the terrain raster and returns meters plus the source dataset. Batch of up to 50 points per call.
  **Acceptance:** 1. Single point and batch both answer. 2. Answers match the reference raster within one meter. 3. A missing point returns `null`, not an error.
  **Run:** started 2026-11-18 08:40 · ended · repo /home/user/projects/atlas-api · branch feat/elevation-endpoint · base 5d9c1e3

- [ ] #task owner::me status::backlog priority::low type::research slug::compare-tile-storage-engines
  **Title:** Compare PMTiles and a plain bucket layout
  **Description:** Read both specs, measure one week of access logs against each layout and write a one-page recommendation with the numbers. No decision until the numbers exist.
  **Acceptance:** 1. Latency and cost per 1k requests for both. 2. Migration effort noted. 3. One page, linked from the notes folder.

- [ ] #task owner::agent status::backlog priority::high type::fix slug::fix-404-on-missing-layer
  **Title:** Return 404 instead of 500 for an unknown layer
  **Description:** An unknown `layer` path segment reaches the renderer and raises. Validate the layer against the style manifest first and answer 404 with the list of valid layers.
  **Acceptance:** 1. Unknown layer returns 404. 2. The response names the valid layers. 3. Covered by a handler test.

- [ ] #task owner::agent status::backlog priority::medium type::chore slug::document-deploy-runbook
  **Title:** Write the deploy runbook
  **Description:** One page: how a release is cut, how to roll back, which dashboards to watch for ten minutes, and who to page. Linked from the project note.
  **Acceptance:** 1. Steps are copyable commands. 2. Rollback is exercised once. 3. Linked from the project note.
