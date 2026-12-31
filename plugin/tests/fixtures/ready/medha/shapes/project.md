---
title: Shapes
project: shapes
status: active
repo: example/shapes
---

# Shapes

## Tasks

- [ ] #task owner::agent status::backlog priority::medium type::chore slug::plain
  **Title:** Task plain

- [ ] #task owner::agent status::backlog priority::medium type::chore slug::outside blocked_by::external:vendor
  **Title:** Task outside

- [ ] #task owner::agent status::review priority::medium type::chore slug::gate-passed
  **Title:** Task gate-passed
  **Run:** started 2026-12-20 10:00 · ended 2026-12-20 10:30
  **Note:** The suite is green, outcome passed

- [ ] #task owner::agent status::backlog priority::medium type::chore slug::after-passed blocked_by::gate-passed
  **Title:** Task after-passed

- [ ] #task owner::agent status::review priority::medium type::chore slug::gate-failed
  **Title:** Task gate-failed
  **Run:** started 2026-12-20 10:00 · ended 2026-12-20 10:30
  **Note:** The suite is red, outcome failed

- [ ] #task owner::agent status::backlog priority::medium type::chore slug::after-failed blocked_by::gate-failed
  **Title:** Task after-failed

- [ ] #task owner::agent status::backlog priority::medium type::chore slug::both blocked_by::gate-passed,external:vendor
  **Title:** Task both
