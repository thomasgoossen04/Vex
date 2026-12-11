# Standard library layout (std/)

`std` is an ordinary vmm package (`std/vmm.toml`, entry `src/lib.vx`) that every compile sees implicitly.

## Implicit std & C shim header (`vx_sys.h`)
- `driver::with_implicit_std` (applied in `run_pipeline` and `analyze_for_lsp`) inserts `package_roots["std"]`
  unless `CompileConfig::no_std`, an explicit `std` root (a `std` dependency wins), or `package_name == "std"`.
- `driver::Output::package_roots` exposes all active package roots (including `std/src`), and both `vex` (`main.rs`)
  and `vmm` (`vmm.rs`) pass them as `-I` include directories to the C compiler (not just to `@c_import`).
- `std/src/vx_sys.h` is the portable C shim header imported by low-level std modules (`@c_import("vx_sys.h") as sys;`).
  It wraps `errno`, `vx_argc`/`vx_argv`, float bit-casts/classification/`snprintf`/`strtod`, `stdio` streams and 64-bit
  `fseeko`/`_fseeki64`, `isatty`, `clock_gettime`/`nanosleep`/`gmtime_r`/`gmtime_s`, OS CSPRNG (`rand_s`, `arc4random_buf`,
  `/dev/urandom`), `stat`/`_stat64`, `mkdir`/`_mkdir`, `rmdir`, `unlink`, `getcwd`, `chdir`, `opendir`/`readdir`/`closedir`,
  `setenv`/`_putenv_s`, `vx_cpu_count`, durable file ops (`vx_file_sync`, `vx_file_truncate`, `vx_file_lock` via
  `fsync`/`ftruncate`/`flock` or `FlushFileBuffers`/`_chsize_s`/`LockFileEx`), `vx_os_random` (`getrandom` →
  `/dev/urandom`, `arc4random_buf`, `rand_s`), `vx_secure_zero`, and socket errno constants (`vx_err_econnrefused`, ...).
- `vx_sys.h` also has positional I/O for `std.kv` (`vx_file_pread`, `vx_file_pwrite`, `vx_file_fsync_only`).
- `std/src/vx_crc32c.h` (`hash.crc32c`): CRC-32C with runtime-detected SSE4.2 (`target("sse4.2,crc32")` on clang ≥ 14 /
  gcc ≥ 11, since newer compilers split out the `crc32` feature) / ARMv8 CRC (`getauxval`, always on Apple, `IsProcessorFeaturePresent`
  on Windows) and a 256-entry table fallback.
- `std/src/vx_thread.h` (`std.thread`, `std.sync`): opaque OS mutex / condvar / rwlock (pthreads, or Win32 SRWLOCK +
  CONDITION_VARIABLE) and threads (`vx_thread` block: entry, arg, `started` flag, handle). Storage is allocated by the
  Vex side from an `Allocator` (`vx_*_size()` bytes as `u64` words for 8-byte alignment) and must not move after
  `vx_*_init`. `vx_thread_detach` waits for the `started` flag so the block can be freed right away.
- Sockets are inheritable by child processes on Unix (the default; `update.apply.handoff` relies on it) but not
  on Windows: `vx_net_socket` / `vx_net_accept` clear `HANDLE_FLAG_INHERIT`, otherwise every child would hold open
  connections the parent closed. `TcpListener.raw_handle` / `from_raw_handle` exist to pass a listener on.
- `std/src/vx_net.h` (`std.net`): BSD sockets as `int64_t` handles; addresses passed flat (family 4/6, 16 bytes, port,
  scope). Includes `vx_sys.h` FIRST (so `_CRT_RAND_S` precedes every system header), then `winsock2.h`. Winsock errors
  are translated to errno; `WSAStartup` runs lazily in `vx_net_init`. Listeners use `SO_REUSEADDR` on POSIX but
  `SO_EXCLUSIVEADDRUSE` on Windows (REUSEADDR there allows port stealing; a conflicting bind's WSAEACCES maps to EADDRINUSE).
  `MSG_NOSIGNAL` / `SO_NOSIGPIPE` avoid SIGPIPE.
- `toolchain.rs` `system_libs()` links `ws2_32` on Windows targets (zig's MinGW ignores `#pragma comment(lib)`) and
  `libm` on Linux with clang/gcc.
- Generated C prologues emit `#define _POSIX_C_SOURCE 200809L`, `#define _DEFAULT_SOURCE`, `#define _DARWIN_C_SOURCE`,
  and `#define _CRT_RAND_S` before system headers, and `int main(int argc, char** argv)` stores `vx_argc` / `vx_argv` at startup.
- On Linux targets when `cc != zig`, `toolchain.rs` links `-lm` automatically.

## Module layout & dependency DAG (no import cycles)
- One file per module (`std.core` → `src/core.vx`); submodules go in a folder next to the parent file
  (`std.collections.list` → `src/collections/list.vx`, `std.math.vec` → `src/math/vec.vx`).
- Strict dependency order:
  `core` → `math` (+ `backend.scalar`, `vec`, `mat`, `quat`, `geom`, `ease`, `noise`) → `gc` (only `vx_gc.h`; imported by `mem.heap_allocator` under `@if(define("VEX_GC"))`) → `mem` (+ `heap_allocator`, `fixed_buffer_allocator`, `arena_allocator`) → `string` → `io` → `string.builder` → `fmt` → `hash` → `sort` → `collections.*` (`list`, `fixed_list`, `raw_index`, `map`, `set`, `deque`, `ring`, `priority_queue`, `bit_set`, `sparse_set`) → `rand` → `time` → `path` → `fs` → `os` → `log`; then `thread`, `sync`, `encoding` (+ `hex`, `base64`, `url`), `crypto` (+ `sha256`, `sha1`, `hmac`), `pack` (+ `pack.text`, `pack.wire`; uses `bytes`, `mem`, `string`, `fmt`, `math`), `json` and `toml` (both use `pack` for `@schema` helpers), `net`, `http` (+ `http.client`: `net`, `tls`, `fs`, `encoding.url`), `compress`, `archive` (+ `archive.tar`, `archive.zip`: `fs`, `path`, `compress`, `hash`), `kv` (+ `kv.page`, `kv.store`; uses `bytes`, `sync`, `fs`); `emit` (module kind API: io, os, string, list, builder) and `clib` (just the `c_name` attribute) sit on top.
- `std/emitters/<kind>/main.vx` are module kind emitter programs (`clib`, `gc`), not importable modules; installers and release packaging copy `std/emitters` and `std/third_party` (vendored Monocypher and BearSSL) next to `std/src`. See [`docs/internals/module-kinds.md`](module-kinds.md).
- `std/src/lib.vx` imports every module so `vmm check` / `vmm test` in `std/` type-checks all of them.
- Tests live in `std/tests/<module>_test.vx` (net tests use loopback only; the IPv6 one skips without `::1`) plus `std/tests/math/backend_test.vx` and `std/tests/mem/*_allocator_test.vx` (362 tests as of 2026-12-11, incl. `gc_test.vx`, `emit_test.vx`, `http_client_test.vx` (loopback HTTP + HTTPS servers) and `archive_test.vx`).
  `test.sh` and CI also run `vmm test -D VEX_MATH_BACKEND=scalar math` to test the scalar math backend explicitly.

## Module responsibilities
- `std.core`: `Option<T>`, `Result<T, E>`, `Status<E>` (with `.is_ok()`, `.is_err()`, `.unwrap()`, `.expect()`, `.unwrap_err()`), `Ordering`, `cmp/min/max/clamp/abs/swap/exchange`, integer limits (`I8_MIN..U64_MAX`, `USIZE_MAX`).
- `std.math`: constants (`PI`, `TAU`, `E`, `DEG_TO_RAD`, `RAD_TO_DEG`, `F32_EPSILON`, `F64_EPSILON`), float bit casts & classification (`is_nan`, `is_inf`, `is_finite`), checked `usize` arithmetic (`checked_add/sub/mul`), power-of-two helpers, `f32`/`f64` transcendentals, `lerp/inv_lerp/remap/smoothstep/approx_eq/wrap_angle`.
  - `std.math.backend.scalar`: swappable backend seam for `Vec4`, `Mat4`, `Quat`, and batch slice transforms, selected via `@if(define("VEX_MATH_BACKEND") == "scalar" || ...)`.
  - `std.math.vec`: `Vec2`, `Vec3`, `Vec4`, `IVec2`, `IVec3` + batch slice helpers.
  - `std.math.mat`: column-major `Mat3`, `Mat4` (`perspective`, `orthographic`, `look_at`, transforms, `mul`, `transpose`, `determinant`, `inverse`).
  - `std.math.quat`: `Quat` (`from_axis_angle`, `from_euler`, `mul`, `norm`, `inverse`, `rotate_vec3`, `slerp`, `to_mat4`, `from_mat4`).
  - `std.math.geom`: `Rect`, `AABB`, `Sphere`, `Plane`, `Ray`, `RayHit`, `Frustum` and intersection tests.
  - `std.math.ease`: Penner easing curves (`linear`, `quad_*`, `cubic_*`, `quart_*`, `quint_*`, `sine_*`, `expo_*`, `circ_*`, `back_*`, `elastic_*`, `bounce_*`).
  - `std.math.noise`: deterministic `hash2d`, `hash3d`, `value2d`, `perlin2d`, `perlin3d`, `fbm2d`.
- `std.mem`: `Allocator` interface, `AllocError`, `ctx.allocator` (defaults to global `HeapAllocator`), `create/destroy`, `alloc_slice/realloc_slice/free_slice`, alignment math, raw byte ops (`copy`, `move`, `set`, `zero`, `equals`, `compare`, `copy_slice`, `fill_slice`), plus `HeapAllocator`, `FixedBufferAllocator`, and `ArenaAllocator`.
- `std.string` & `std.string.builder`: non-allocating string views/search/splitting (`find`, `rfind`, `contains`, `starts_with`, `ends_with`, `strip_prefix`, `strip_suffix`, `trim`, `split`, `split_once`, `lines`, `eq_ignore_ascii_case`), number parsing (`parse_u64`, `parse_i64`, `parse_f64`, `parse_bool`), UTF-8 decoding/encoding (`Utf8Iter`, `utf8_valid`, `utf8_len`, `encode_utf8`), and growable `StringBuilder : io.Writer`.
- `std.io`: `IoError` (`from_errno`, `last_os_error`, `error_name`), `Reader` & `Writer` interfaces, `write_all`, `write_str`, `write_byte`, `read_exact`, `read_all`, `copy`, `CFile` (`stdout`, `stderr`, `stdin`), `BufferWriter`, `BufferReader`, `BufferedWriter`, `BufferedReader` (`read_line_buffered`), `LineReader` (`read_line`, `read_stdin_line`), `NullWriter`, `CountingWriter`, and console helpers (`print`, `println`, `eprint`, `eprintln`, `flush_stdout`, `flush_stderr`).
- `std.fmt`: varargs-free `{}` / `{:spec}` formatting over `Arg[]` (`i`, `u`, `f`, `s`, `b`, `c`, `p`, `any`), `Formattable` interface, `write`, `format` (into an `Allocator`), `bufprint`, `print`, `println`, `eprint`, `eprintln`.
- `std.hash`: `fnv1a_32`, `fnv1a_64`, `wyhash`, `crc32` (16-entry nibble table), `mix64`, `combine`, `hash_string`, `hash_u64`, `hash_i64`, `bytes_of<T>`, streaming `Hasher`.
- `std.sort`: iterative introsort (`sort<T: ord>`, `sort_by`, `sort_by_ctx`), iterative bottom-up merge sort (`stable_sort_by`), `is_sorted`, `binary_search`, `lower_bound`, `upper_bound`, `reverse`, `rotate`, and concrete primitive comparators (`less_i8..less_string`).
- `std.collections.*`: `list.List<T>`, `fixed_list.FixedList<T>`, `raw_index.RawIndex` (open-addressed hash index with backward-shift deletion), `map.Map<K, V>`, `set.Set<T>`, `deque.Deque<T>`, `ring.RingBuffer<T>`, `priority_queue.PriorityQueue<T>`, `bit_set.BitSet` & `FixedBitSet`, `sparse_set.SparseSet<T>`.
- `std.rand`: `Rng` interface, `SplitMix64`, `Pcg32`, `Xoshiro256pp`, `os_seed`, uniform ranges, floats, `shuffle`, `pick`, `weighted_index`, normal distribution, unit circle/sphere sampling.
- `std.time`: `Duration`, monotonic `Instant`, `Stopwatch`, `sleep`, wall-clock `unix_time`, `DateTime` (`from_unix_utc`, ISO 8601 `Formattable`).
- `std.path`: cross-platform path queries (`file_name`, `stem`, `extension`, `parent`, `is_absolute`, `components`) and `StringBuilder`-backed `join` & `normalize`.
- `std.fs`: `File : io.Reader, io.Writer` (`open`, `close`, `seek`, `tell`, `size`, `flush`), whole-file `read_all`, `read_string`, `write_file`, `append_file`, `metadata`, `exists`, `is_file`, `is_dir`, `make_dir`, `make_dir_all`, `remove_dir`, `remove`, `rename` (replaces the target), `write_file_atomic`, `permissions` / `set_permissions` / `set_executable`, `open_dir`, `list_dir`, `cwd`, `set_cwd`, `temp_dir`.
- `std.os`: `args` (from `vx_argc`/`vx_argv`), `env`, `set_env`, `unset_env`, `exit`, `OS`, `ARCH`, `cpu_count`, `home_dir`, `current_exe`, `is_terminal(StdStream)` (`vx_isatty`), `machine_id` (`/etc/machine-id` or `/var/lib/dbus/machine-id` on Linux, `gethostuuid` on macOS, `MachineGuid` registry key via `advapi32.dll` on Windows), `hostname`, `user_name`.
- `std.gc`: conservative mark-and-sweep heap (`std/src/vx_gc.h`): `new<T>`, `new_slice<T>`, `alloc_bytes`, `collect`, `set_enabled`, `stats`. Under `VEX_GC` (set by the `gc` module kind) `HeapAllocator` allocates from it and `free` is a no-op.
- Checked heap (added 2026-12-11): under the opt-in define `VEX_CHECKED_HEAP` (and not `VEX_GC`)
  `HeapAllocator` uses `std/src/vx_checked_heap.h`: a 16-byte header (magic + size) before each block, `0xCD` fill
  on alloc, and `free` checks the header (double free / foreign pointer / wrong size panic in Vex), fills `0xDE`
  and never calls `free`. Stateless C (no globals), so it needs no locking and works in split builds. Opt-in, not
  tied to `build.debug`, because it never reuses memory. Its first run found that `StringBuilder.finish()`
  handed out a prefix of a larger buffer that callers then freed with the string's length; `finish` now shrinks
  the buffer (`realloc_slice`) first.
- `std.emit`: API for module kind emitters (`KindInfo`, `SubsetPolicy`, `ModuleIR`, `EmitCtx`, `ModuleEmitter`, `run`) and the protocol reader/writer. `std.clib`: `attribute c_name`.
- `std.thread`: `Thread` (`spawn(alloc, fn(mut void*) -> void, mut void*)`, `join`, `detach`), `yield_now`, `current_id`, `sleep`; threads start with the default ctx.
- `std.sync`: `Lock`, `CondVar`, `RwLock<T>` (`@view` read/write pointers), `WaitGroup`, bounded MPMC `Channel<T>`
  (ring buffer + one Lock + two CondVars in a heap `ChanState`); all methods take read-only `self` (state behind pointers).
- `std.encoding`: `EncodingError`; `hex`, `base64` (`Variant`), `url` (`parse` → `Url` views, percent-encoding, `QueryIter`).
- `std.crypto`: `fill_random`, `random_u64`, `constant_time_eq`, `secure_zero`; `sha256`, `sha1` (`Digest` with constant-time
  `eq`, streaming, non-consuming `finish`), `hmac` (HMAC-SHA256).
- `std.json`: iterative parser (explicit value / key / frame stacks, `MAX_DEPTH` 256) → `Value` tree in the caller's
  allocator (strings without escapes are views of the input); `get`/`at` return a shared null for missing entries so
  lookups chain; streaming `Writer` (sticky I/O error, asserts on misuse); `write_struct` / `decode_struct` over
  `@fields(T)` (dispatch on `FieldInfo.type_name`: `int` for i32, `u8` for byte, `u32` for uint, `f32` for float, ...).
- `std.kv`: embedded transactional key-value database; see [`docs/internals/kv.md`](kv.md).
- `std.net`: `IpAddr`, `SocketAddr` (Formattable via `inet_ntop`), `parse_ip` (`inet_pton`), `resolve` (`getaddrinfo`
  into a caller slice), `TcpStream : Reader, Writer`, `TcpListener`, `UdpSocket`. `WouldBlock` on a blocking socket
  is reported as `TimedOut` (SO_RCVTIMEO expiry).
- `std.io.IoError` has network variants (`ConnectionRefused` … `HostUnreachable`), mapped in `from_net_errno`.
- `std.http`: wire types and parser/serializer. `read_response` = `read_response_head` (status line + headers, body
  empty) + `read_body`. `BodyDecoder` (`body_decoder(&resp, request_method)`: framing `Empty` / `Length` / `Chunked` /
  `UntilClose` per RFC 9112 6.3) streams a body and holds no pointer to the connection (it is passed to every `read`, and a
  temporary `ChunkedReader` is rebuilt from the saved chunk state), so it can sit in the same struct as the stream.
- `std.http.client` (`src/http/client.vx`, a submodule so `std.http` alone never pulls in BearSSL): blocking HTTP/1.1
  client, one connection per request (`Connection: close`, no pooling). `Conn` is a `TcpStream` plus `Option<TlsStream>`
  (an `io.Reader`/`Writer`). `open` loops over redirects (`301 302 303 307 308`, relative `Location` resolved by
  `resolve_location` without dot-segment removal; 303 and POST on 301/302 become GET without body; `https` -> `http` is
  `InsecureRedirect`; a host or port change drops `Authorization` / `Cookie` / `Proxy-Authorization`) and returns a
  `Stream` (`http.Response` head + `BodyDecoder` + conn). `send` buffers through `open`. The OS trust store is loaded once
  per `Client` (`tls.system_roots_pem`) unless `Options.ca_pem` is set. `download` adds `Range: bytes=<size>-` when
  resuming: `206` must echo the start in `Content-Range`, `200` restarts, `416` with `bytes */<size>` means already
  complete (any other `416` retries once from zero). `web.fetch.get` is a thin wrapper over it.
- `std.archive` (`src/archive.vx`): `ArchiveError`, `EntryKind`, `Limits` (zero = 1 GiB per entry, 4 GiB total, 100k
  entries), `is_safe_path` (relative, no `..`, no drive letter, no backslash/NUL), `entry_path`, MS-DOS time conversion
  (Hinnant's civil-date algorithms, UTC).
  - `std.archive.tar`: streaming ustar. Reader: checksum-verified headers, octal or GNU base-256 numbers, PAX `x`
    records (`path`, `linkpath`, `size`, `mtime`; `g` is skipped), GNU `L`/`K` long names, ustar `prefix`; entry strings
    come from the allocator passed to `next`. Writer: ustar prefix/name split when possible, else a PAX header (also for
    long link targets, sizes >= 8 GiB and negative/huge mtimes); `begin_file` + `write` streams with the size declared
    up front. `extract` refuses links (they could escape the destination).
  - `std.archive.zip`: in-memory. `open` reads the central directory (EOCD scan over the comment, zip64 locator/record and
    extra field id 1); data offsets come from the local header (its extra length may differ from the central one).
    `read` checks size and CRC-32 (`hash.crc32`), deflate output limited to the declared size + 1. Writer: no data
    descriptors (sizes known), deflate falls back to store when not smaller, UTF-8 flag, `made by` Unix with the mode in
    the high 16 bits of the external attributes; no zip64 output (`TooLarge` past 4 GiB / 65 535 entries).
- `std.log`: built on `std.io.Writer` and `std.fs.File`; `Level`, `Sink` interface, `ConsoleSink`, `FileSink`, `BufferSink`, `TeeSink`, `FilterSink`, `CallbackSink`, `ctx.level`, `ctx.log_sink`, `ctx.tag`.

- `std.pack` (`src/pack.vx`, `src/pack/text.vx`, `src/pack/wire.vx`): `@schema`-driven serialization. Attribute slots are fixed by
  `pack.schema_of<T>()` = `@schema(T, Pack, Skip, Was, Quant)` (`A_PACK..A_QUANT`); every codec (binary, text, wire, json/toml typed
  APIs) goes through it. Binary = header (`VXPK`, format version, flags schema/big-endian, pointer size, `@Pack` version, run-time
  `layout_hash`) + optional embedded writer schema (u32 length; `@Skip` fields omitted, field `@Was` alias stored) + body. Body =
  memory image of the root, then "tails" in DFS field order (string: varint len + bytes; slice: varint count, flat elements as one
  aligned block (relative to the file start), otherwise per element image + tail). Image slots of strings/slices/`@Skip` fields and
  inactive union payload bytes are zeroed. "flat" = `pod` and no `@Skip` inside (`FlatCache`, first 256 types memoized).
  Decode: hash + byte order + pointer size equal → fast path (`Dec.get_into`, memcpy of flat parts; strings and aligned read-only
  flat slices are views of the input); else slow path `Dec.convert` walks the writer schema and converts into the reader's
  (field match by name / reader `@Was` / writer alias, cached per writer struct in `fmap`; numeric conversions; `T` <-> `Option<T>`;
  variants by name). Embedded schemas are untrusted: `read_schema` + `valid_schema` (ranges, scalar sizes, ordered non-overlapping
  fields, `pod` flags consistent with structure), and `decode_dynamic` also requires native string/slice header sizes; all
  recursion is depth-limited (`MAX_DEPTH`). `pack_test.vx` fuzzes truncation/corruption; a 4.8M-input fuzz found two crashes
  (fixed by the pod and field-order checks).
