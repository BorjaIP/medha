# Sync engine: append-only change log

> Demo note. One subject, one file, all of it fictional.

Decision: the sync engine reads an append-only change log instead of polling every
document. A client keeps a cursor; the server keeps changes for 30 days. The old polling
protocol stays readable for one release.

Measured on the demo dataset: 12k documents, first sync 41 s, incremental sync 0.3 s.
