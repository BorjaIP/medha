# Tile cache layer

The map tiles were fetched per view, so every pan paid for the same tiles again.

A keyed cache in front of the tile endpoint cut the origin traffic by 60% and made the first paint
depend on the network only once. Keys include the style version, which is what the stale-tile bug
later proved was missing.
