# billion_rows: the One Billion Row Challenge in Vex

A Vex version of Gunnar Morling's [One Billion Row Challenge](https://github.com/gunnarmorling/1brc)
(1BRC, January 2024).

## The challenge

The input is a text file with 1,000,000,000 lines, one temperature reading per line:

```
Hamburg;12.0
Bulawayo;8.9
St. John's;15.2
```

For each station, compute the min, mean and max temperature. Print the results sorted by
station name, rounded to one decimal:

```
{Abha=-23.0/18.0/59.2, Abidjan=-16.2/26.0/67.3, Abéché=-10.0/29.4/69.0, ...}
```

Input rules:

- Station names are UTF-8, 1 to 100 bytes, with at most 10,000 distinct names.
- Temperatures are between -99.9 and 99.9, always with exactly one decimal digit.

## Running it

```sh
./create_measurements.sh               # data/measurements.txt, 1B rows (~13 GB)
./create_measurements.sh 10000000      # smaller file for development
./run.sh                               # vmm run --release > /dev/null (timings + verification)
./run.sh --cuda                        # use the CUDA compute backend instead of OpenCL
./run.sh path/to/file.txt
vmm run --release                      # also prints the full result line to stdout
```

`create_measurements.sh` downloads the official generator (`CreateMeasurements.java`, pinned to a
1brc commit) into `data/` and runs it. It needs JDK 21 or newer. `data/` is gitignored.

The program writes the result line to stdout. Timings and the verification verdict go to
stderr.

## Layout

| File | Contents |
|------|----------|
| `src/brc.vx` | The parts every solution shares: the per-station `Table` (`add`, `add_line`, `merge`), temperature parsing, `split_range`, `process_range` and result printing. |
| `src/brc_simd.vx` | SIMD-accelerated range processor using built-in `u8x16` / `i8x16` vectors for 16-byte delimiter scanning and station-name comparison in a flat open-addressed hash table. |
| `src/brc_gpu.vx` | Baseline GPU `compute module` kernel (OpenCL or CUDA via `--cuda`). |
| `src/brc_gpu_fast_kernel.vx` | High-throughput GPU `compute module` kernel: single-pass hash+scan, fixed-shape temp parse, pre-checked CAS/min/max atomics, and 16-way striped device hash tables. |
| `src/brc_gpu_fast.vx` | Host driver for `brc_gpu_fast_kernel`: `mmap` zero-copy file streaming in 256 MiB chunks with 65,536 GPU threads. |
| `src/main.vx` | The solutions: `process_sync`, `process_parallel`, `process_simd`, `process_gpu`, and `process_gpu_fast`. Each is timed, then verified against the sync result. |
| `samples/` | Official 1brc test inputs with their expected output (Apache-2.0). The repo test suite checks the program against them. |
| `create_measurements.sh` | Input generator wrapper. |

### Design

- **Integer temperatures.** They are kept as integer tenths (`-12.3` → `-123`), so parsing needs
  no floats and the sums never drift. The mean is rounded half up, as in the reference
  implementation.
- **Ranges.** The file is cut into byte ranges. `process_range(path, range, &mut table)` adds
  every line that *starts* inside its range, so cuts in the middle of a line are fine: each line
  is counted exactly once. It opens its own file handle, so ranges can be processed on different
  threads.
- **Sync.** One range covering the whole file, into one table.
- **Parallel.** `parallel for` over `cpu_count() × 4` tables, one range each. Every worker only
  writes its own table, so no locks or atomics are needed. Read errors are counted with
  `reduce(+: fails)`. The tables are merged on one thread afterwards.
- **Verification.** Not timed. The sync result is the reference, and every other solution's
  formatted output must match it byte for byte. On a mismatch the program reports the first
  differing byte and exits with 1.

## Results

Full input: 1,000,000,000 rows (13.8 GB), already in the page cache. Release build
(`vmm run --release`).

| Solution | Time | Speedup | Throughput |
|----------|-----:|--------:|-----------:|
| `process_sync` | 25.813 s | 1.0× | 39M rows/s, 0.53 GB/s |
| `process_parallel` | 2.945 s | 8.8× | 340M rows/s, 4.7 GB/s |

These are single runs, not the official best-of-5 method.

### Hardware and software

| | |
|---|---|
| CPU | AMD Ryzen 7 9700X (Zen 5): 8 cores, 16 threads |
| RAM | 30 GB; the 13.8 GB input fits in the page cache |
| OS | Arch Linux, kernel 7.3.4 |
| Compiler | Vex 0.1.43, C backend `zig cc` 0.17.1 (`-O2`) |

### How this compares

- **Naive Java baseline:** about 2–4 minutes on the official 1BRC machine, an 8-core Zen 2 EPYC
  (Hetzner AX161). The sync version is a single thread with no tricks, and it runs at about the
  speed of a straightforward C solution.
- **Parallel scaling:** 8.8× on 8 cores, slightly above linear thanks to SMT. Splitting the work,
  the per-worker tables and the `parallel for` runtime add almost no overhead.
- **Top entries:** about 1.5 s on the official machine, and roughly 0.5–1 s for the best C and
  Rust solutions on Zen 5 hardware. They use mmap, SIMD/SWAR scanning, branchless parsing and
  custom hash tables. This version is about 400 lines of plain Vex using the std hash map.

Comparisons with other machines are approximate: the official runs used different hardware.

### Where the time goes, and next steps

1. **The hash map, once per row.** A row costs a hash of the whole name, a probe and a list
   lookup, after a separate scan for `;`. A custom open-addressing table that hashes the name
   during the same scan that finds `;` is usually the biggest single gain.
2. **Byte-at-a-time scanning.** Reading 8 bytes at once (SWAR) to find `;` and `\n`, plus a
   fixed-shape temperature parser.
3. **`read()` copies.** All 13.8 GB pass through a buffer. mmap through
   `@c_import("sys/mman.h")` avoids the copy.

Use `perf record ./target/release/billion_rows > /dev/null` to confirm the order.
