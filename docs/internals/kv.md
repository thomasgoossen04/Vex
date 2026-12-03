# std.kv internals (std/src/kv.vx, kv/page.vx, kv/store.vx)

Single-file copy-on-write B+ tree (redb/bbolt family). Design decisions: txn-centric API
(`tx.put(table, k, v)`), separate `ReadTxn` / `WriteTxn`, `get` returns views valid until txn end (+ `get_copy`),
typed `Table<K, V>` with fn-pointer `Codec`s (bytes is just a codec), single process (exclusive `flock` /
`LockFileEx` at open → `KvError.Locked`), pread/pwrite + page cache (no mmap), CRC-32C in the parent pointer,
one fsync per commit + verify on open, `keep_commits` (default 2) for rollback.

## Modules
- `std.kv.page`: pure on-disk format (header, slot arrays, leaf/branch cells, overflow + list chains, meta encode/decode).
  Format is documented in its module doc. Max cell = (P-16)/4-2 so a page always holds ≥ 4 cells (split never needs
  more than 2 parts); max key = max cell − 19.
- `std.kv.store`: file (fs.File + `vx_file_pread/pwrite/fsync_only` in vx_sys.h; F_FULLFSYNC on macOS) or memory.
- `std.kv`: everything else. Not split further because `KvError` must be in the public module and imports are not
  re-exported.

## State
- `DbState` (heap; `Db { mut DbState? st }`): store, `lock` (meta, free list, cache, readers), `writer` lock, current
  `Meta`, committed free list `List<FreeEntry{page, txn freed}>`, `chain_pages` (pages of the committed free-list and
  dirty-list chains, freed by the next commit), cache (`slots` + `Map<u64,u32>` index + clock hand), reader table.
- Every transaction has a heap `Core` (values can be moved): snapshot `Commit`, `pins` map (slot → count, all released at
  end), arena for copies, `Scratch` for codecs (reset at the start of every public call). `WriteTxn` adds `WState`:
  dirty node pool `List<DNode>`, `List<TState>` (slot 0 = catalog of table name → 24-byte record root/crc/count),
  `freed` committed pages, `epoch` (cursors re-seek when it changes).
- Internal lists are read through module-private `all()` / `all_mut()` (plain slices) instead of `List.items()`: the
  `@view` checker treats any mutation of the owner struct as invalidating, which is too coarse for these pools.
  Invariant: re-fetch after anything that can grow the list. `dnode(c, i)` returns a pointer into the pool.

## Write path
- `make_dirty` copies a committed node into a `DNode` (keys/values into the arena; overflow values stay as chain refs)
  and frees its page. `dirty_path` dirties root→leaf; `tree_put` splits upward (`fix_overflow`, by size), `tree_delete`
  merges with a sibling when < P/4 and the pair fits (`fix_underflow`), `shrink_root` collapses single-child roots.
- Page ids are assigned only at commit: `write_tree` is a post-order walk with a fixed stack, so each parent records
  its children's page + CRC. Large values (cell > max cell) get an overflow chain written last page first.
- Commit (`do_commit` / `finish_commit`): partition the free list (reusable iff freed-txn ≤ min(oldest reader
  snapshot, new_txn + 1 − keep_commits)), write tables → catalog → dirty list (pages + CRCs written by this commit) →
  free list (allocation loop until the chain fits) → meta into slot `txn % 2` → one fsync → `publish` (invalidate
  reused page ids in the cache, install meta / free list). Writer lock held throughout; readers never see partial state.

## Read path / cache
- `fetch` verifies a page's CRC once when it is loaded (under the db lock, I/O included). Pins keep a slot from
  eviction; `get` copies inline values into the arena and unpins at once (pinning every read leaf made long read
  txns thrash: 9 µs → 0.19 µs per get). Cursors pin only their current path.

## Open / recovery
- `recover`: both metas, newest valid first; `verify_commit` re-reads every page in its dirty list and the free-list
  chain (CRCs); first that verifies wins, so a torn last commit (single fsync, unordered writes) falls back to the
  previous one, whose meta slot the next commit then overwrites.
- `open_rollback` → `rollback_recover`: candidates = cur + history of both metas, restricted to the newest
  `keep_commits` txns (otherwise the empty txn-0 commit "verifies" and wipes the data); `verify_full` walks the whole
  tree; `restore` rebuilds the free list from reachability and commits an empty write txn as `newest + 1`.
- `check`: full walk (layout, key order, per-table counts vs catalog, overflow chains) + free/used disjointness.

## Numbers (2026-11-23, x86-64, release, ext4/btrfs dev disk)
200k random inserts in one txn ≈ 1.9 M/s; cached point reads ≈ 4.8 M/s; scan ≈ 70 M entries/s; durable single-put
commit ≈ 1.2 ms (one fsync); without fsync ≈ 57 k commits/s; CRC32C uses SSE4.2 / ARMv8 CRC when present.

## Not done
`compact()` (shrink the file), a `salvage` tool (copy out what still verifies), listing table names, multi-process
access, mmap.
