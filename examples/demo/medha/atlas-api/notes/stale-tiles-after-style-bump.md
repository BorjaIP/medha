# Stale tiles after a style bump

Bumping the style version changed the pixels but not the cache key, so clients kept serving the old
tiles for a week.

The key now includes the style version from the manifest, and a bump invalidates the layer without a
deploy. Decided after the incident; the alternative was a manual purge, which nobody would remember.
