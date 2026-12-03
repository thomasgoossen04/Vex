//! CLI progress, live TTY status/spinner, verbose logging, and phase timings.
//!
//! All compiler passes (`driver`, `toolchain`, `module_kinds`, `vmm`) accept a [`Progress`] handle.
//! `Progress::silent()` (the `Default`) is a zero-cost no-op used by the LSP and unit tests.
//! Interactive CLIs (`vex`, `vmm`) construct `Progress::cli(opts)`, which renders a compact
//! transient status line with a background spinner/timer on TTYs and degrades cleanly on pipes/CI.

use std::fmt;
use std::io::{self, IsTerminal, Write};
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const TICK_INTERVAL: Duration = Duration::from_millis(100);
const MIN_REDRAW_INTERVAL: Duration = Duration::from_millis(33);
const BAR_WIDTH: usize = 20;
const DEFAULT_TERM_WIDTH: usize = 80;

/// User-selected CLI feedback flags (`-q`, `-v`, `--timings`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProgressOptions {
    pub quiet: bool,
    pub verbose: bool,
    pub timings: bool,
}

struct ActivePhase {
    verb: String,
    detail: String,
    started: Instant,
    unit: Option<(usize, usize, String)>,
}

struct TimingEntry {
    label: String,
    duration: Duration,
    note: Option<String>,
}

struct State {
    phases: Vec<ActivePhase>,
    timings: Vec<TimingEntry>,
    line_drawn: bool,
    last_frame: String,
    last_draw: Option<Instant>,
    spinner_idx: usize,
    stop: bool,
}

struct Shared {
    opts: ProgressOptions,
    is_tty: bool,
    color: bool,
    started: Instant,
    state: Mutex<State>,
    cvar: Condvar,
}

struct ProgressInner {
    shared: Arc<Shared>,
    ticker: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for ProgressInner {
    fn drop(&mut self) {
        {
            let mut st = self.shared.state.lock().unwrap();
            st.stop = true;
            if st.line_drawn {
                clear_line_locked(&mut st);
            }
            self.shared.cvar.notify_all();
        }
        if let Some(handle) = self.ticker.lock().unwrap().take() {
            let _ = handle.join();
        }
    }
}

/// Cloneable handle for reporting compiler/build progress. `Default` is [`Progress::silent`].
#[derive(Clone, Default)]
pub struct Progress(Option<Arc<ProgressInner>>);

impl fmt::Debug for Progress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Some(_) => f.write_str("Progress(cli)"),
            None => f.write_str("Progress(silent)"),
        }
    }
}

impl Progress {
    /// A no-op reporter with no allocations or background threads.
    pub fn silent() -> Self {
        Self(None)
    }

    /// Creates a CLI reporter writing to `stderr` with automatic TTY and `NO_COLOR` detection.
    pub fn cli(opts: ProgressOptions) -> Self {
        if opts.quiet && !opts.timings {
            return Self::silent();
        }
        let is_tty = io::stderr().is_terminal();
        let vt_ok = if is_tty { enable_virtual_terminal() } else { false };
        let color = is_tty && vt_ok && std::env::var_os("NO_COLOR").is_none();
        let shared = Arc::new(Shared {
            opts,
            is_tty,
            color,
            started: Instant::now(),
            state: Mutex::new(State {
                phases: Vec::new(),
                timings: Vec::new(),
                line_drawn: false,
                last_frame: String::new(),
                last_draw: None,
                spinner_idx: 0,
                stop: false,
            }),
            cvar: Condvar::new(),
        });
        let handle = if is_tty && !opts.quiet {
            let s = Arc::clone(&shared);
            Some(thread::spawn(move || ticker_loop(&s)))
        } else {
            None
        };
        Self(Some(Arc::new(ProgressInner {
            shared,
            ticker: Mutex::new(handle),
        })))
    }

    /// Whether `-q` / `--quiet` is active.
    pub fn is_quiet(&self) -> bool {
        self.0.as_ref().is_none_or(|i| i.shared.opts.quiet)
    }

    /// Whether `-v` / `--verbose` is active.
    pub fn is_verbose(&self) -> bool {
        self.0.as_ref().is_some_and(|i| i.shared.opts.verbose && !i.shared.opts.quiet)
    }

    /// Elapsed time since this reporter was created.
    pub fn elapsed(&self) -> Duration {
        self.0.as_ref().map_or(Duration::ZERO, |i| i.shared.started.elapsed())
    }

    /// Starts a named phase without recording a `--timings` entry.
    pub fn phase(&self, verb: impl Into<String>, detail: impl Into<String>) -> PhaseGuard {
        self.start_phase(verb.into(), detail.into(), None, false)
    }

    /// Starts a named phase and records its duration under `timing_label` when `--timings` is enabled.
    pub fn timed_phase(
        &self,
        verb: impl Into<String>,
        detail: impl Into<String>,
        timing_label: impl Into<String>,
    ) -> PhaseGuard {
        self.start_phase(verb.into(), detail.into(), Some(timing_label.into()), false)
    }

    /// Starts a phase that also emits a single persistent line on non-TTY stderr (useful for slow
    /// external operations like `git clone`/`fetch` or building a custom module kind emitter).
    pub fn slow_phase(
        &self,
        verb: impl Into<String>,
        detail: impl Into<String>,
        timing_label: Option<&str>,
    ) -> PhaseGuard {
        self.start_phase(verb.into(), detail.into(), timing_label.map(str::to_string), true)
    }

    fn start_phase(
        &self,
        verb: String,
        detail: String,
        timing_label: Option<String>,
        announce_non_tty: bool,
    ) -> PhaseGuard {
        let Some(inner) = &self.0 else {
            return PhaseGuard {
                inner: None,
                timing_label: None,
                note: None,
                started: Instant::now(),
            };
        };
        let started = Instant::now();
        let s = &inner.shared;
        {
            let mut st = s.state.lock().unwrap();
            if !s.opts.quiet {
                if s.opts.verbose {
                    clear_line_locked(&mut st);
                    write_status_line(&verb, &detail, s.color, StatusStyle::Active);
                } else if !s.is_tty && announce_non_tty {
                    write_status_line(&verb, &detail, false, StatusStyle::Active);
                }
            }
            let was_empty = st.phases.is_empty();
            st.phases.push(ActivePhase {
                verb,
                detail,
                started,
                unit: None,
            });
            if s.is_tty && !s.opts.quiet {
                draw_active_locked(s, &mut st, was_empty);
                if was_empty {
                    s.cvar.notify_all();
                }
            }
        }
        PhaseGuard {
            inner: Some(Arc::clone(inner)),
            timing_label,
            note: None,
            started,
        }
    }

    /// Updates determinate unit progress (`done`/`total`) on the current active phase.
    pub fn set_unit(&self, done: usize, total: usize, current: impl Into<String>) {
        let Some(inner) = &self.0 else { return };
        let s = &inner.shared;
        if s.opts.quiet || !s.is_tty {
            return;
        }
        let mut st = s.state.lock().unwrap();
        if let Some(top) = st.phases.last_mut() {
            top.unit = Some((done, total, current.into()));
            draw_active_locked(s, &mut st, done == total && total > 0);
        }
    }

    /// Updates the detail message of the current active phase.
    pub fn set_detail(&self, detail: impl Into<String>) {
        let Some(inner) = &self.0 else { return };
        let s = &inner.shared;
        if s.opts.quiet || !s.is_tty {
            return;
        }
        let mut st = s.state.lock().unwrap();
        if let Some(top) = st.phases.last_mut() {
            top.detail = detail.into();
            draw_active_locked(s, &mut st, false);
        }
    }

    /// Records a standalone timing entry (e.g. for a cached step that didn't open a phase).
    pub fn record_timing(&self, label: impl Into<String>, duration: Duration, note: Option<String>) {
        let Some(inner) = &self.0 else { return };
        if !inner.shared.opts.timings {
            return;
        }
        let mut st = inner.shared.state.lock().unwrap();
        st.timings.push(TimingEntry {
            label: label.into(),
            duration,
            note,
        });
    }

    /// Clears any transient TTY status line so subsequent output (diagnostics, errors, child process
    /// output) starts on a clean line.
    pub fn clear(&self) {
        let Some(inner) = &self.0 else { return };
        let mut st = inner.shared.state.lock().unwrap();
        if st.line_drawn {
            clear_line_locked(&mut st);
        }
    }

    /// Prints a persistent Cargo-style status line (`{:>12} {}`) to `stderr`, unless `--quiet`.
    pub fn status(&self, verb: &str, msg: &str) {
        let Some(inner) = &self.0 else { return };
        let s = &inner.shared;
        if s.opts.quiet {
            return;
        }
        let mut st = s.state.lock().unwrap();
        if st.line_drawn {
            clear_line_locked(&mut st);
        }
        write_status_line(verb, msg, s.color, StatusStyle::Done);
        if s.is_tty && !st.phases.is_empty() {
            draw_active_locked(s, &mut st, true);
        }
    }

    /// Prints a verbose detail line to `stderr` when `-v` / `--verbose` is enabled.
    pub fn verbose(&self, msg: &str) {
        let Some(inner) = &self.0 else { return };
        let s = &inner.shared;
        if s.opts.quiet || !s.opts.verbose {
            return;
        }
        let mut st = s.state.lock().unwrap();
        if st.line_drawn {
            clear_line_locked(&mut st);
        }
        let mut err = io::stderr().lock();
        if s.color {
            let _ = writeln!(err, "\x1b[2m     {msg}\x1b[0m");
        } else {
            let _ = writeln!(err, "     {msg}");
        }
        let _ = err.flush();
        if s.is_tty && !st.phases.is_empty() {
            draw_active_locked(s, &mut st, true);
        }
    }

    /// Logs a subprocess command line when `-v` / `--verbose` is enabled.
    pub fn verbose_cmd(&self, cmd: &Command) {
        if self.is_verbose() {
            self.verbose(&format!("+ {}", format_command(cmd)));
        }
    }

    /// Writes captured subprocess `stdout` and `stderr` without colliding with the active TTY
    /// status line. Clears any transient line first and, when `redraw` is `true`, redraws it
    /// afterwards if a phase is still active.
    pub fn emit_command_output(&self, stdout: &[u8], stderr: &[u8], redraw: bool) {
        if stdout.is_empty() && stderr.is_empty() {
            return;
        }
        let Some(inner) = &self.0 else {
            write_stream_bytes(io::stdout().lock(), stdout);
            write_stream_bytes(io::stderr().lock(), stderr);
            return;
        };
        let s = &inner.shared;
        let mut st = s.state.lock().unwrap();
        if st.line_drawn {
            clear_line_locked(&mut st);
        }
        write_stream_bytes(io::stdout().lock(), stdout);
        write_stream_bytes(io::stderr().lock(), stderr);
        if redraw && s.is_tty && !s.opts.quiet && !st.phases.is_empty() {
            draw_active_locked(s, &mut st, true);
        }
    }

    /// Prints the `--timings` breakdown table to `stderr` when `--timings` was requested.
    pub fn print_timings(&self) {
        let Some(inner) = &self.0 else { return };
        let s = &inner.shared;
        if !s.opts.timings {
            return;
        }
        let mut st = s.state.lock().unwrap();
        if st.line_drawn {
            clear_line_locked(&mut st);
        }
        let total = s.started.elapsed();
        let mut err = io::stderr().lock();
        if s.color {
            let _ = writeln!(err, "\x1b[1mtimings:\x1b[0m");
        } else {
            let _ = writeln!(err, "timings:");
        }
        let label_w = st
            .timings
            .iter()
            .map(|t| t.label.len())
            .max()
            .unwrap_or(5)
            .max(5);
        for t in &st.timings {
            let dur = format_duration_ms(t.duration);
            match &t.note {
                Some(note) if !note.is_empty() => {
                    if s.color {
                        let _ = writeln!(err, "  {:<label_w$}  {:>8}  \x1b[2m({note})\x1b[0m", t.label, dur);
                    } else {
                        let _ = writeln!(err, "  {:<label_w$}  {:>8}  ({note})", t.label, dur);
                    }
                }
                _ => {
                    let _ = writeln!(err, "  {:<label_w$}  {:>8}", t.label, dur);
                }
            }
        }
        let total_s = format_duration_ms(total);
        if s.color {
            let _ = writeln!(err, "  \x1b[1m{:<label_w$}  {:>8}\x1b[0m", "total", total_s);
        } else {
            let _ = writeln!(err, "  {:<label_w$}  {:>8}", "total", total_s);
        }
        let _ = err.flush();
    }
}

/// RAII guard for an active build phase; clears the status line and records timing on drop.
pub struct PhaseGuard {
    inner: Option<Arc<ProgressInner>>,
    timing_label: Option<String>,
    note: Option<String>,
    started: Instant,
}

impl PhaseGuard {
    /// Attaches a short note shown next to this phase in `--timings` output.
    pub fn set_note(&mut self, note: impl Into<String>) {
        self.note = Some(note.into());
    }
}

impl Drop for PhaseGuard {
    fn drop(&mut self) {
        let Some(inner) = self.inner.take() else { return };
        let s = &inner.shared;
        let elapsed = self.started.elapsed();
        let mut st = s.state.lock().unwrap();
        st.phases.pop();
        if s.opts.timings
            && let Some(label) = self.timing_label.take()
        {
            st.timings.push(TimingEntry {
                label,
                duration: elapsed,
                note: self.note.take(),
            });
        }
        if s.is_tty && !s.opts.quiet {
            if st.phases.is_empty() {
                if st.line_drawn {
                    clear_line_locked(&mut st);
                }
            } else {
                draw_active_locked(s, &mut st, false);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum StatusStyle {
    Active,
    Done,
}

fn write_status_line(verb: &str, msg: &str, color: bool, style: StatusStyle) {
    let mut err = io::stderr().lock();
    if color {
        let code = match style {
            StatusStyle::Active => "1;36", // bold cyan
            StatusStyle::Done => "1;32",   // bold green
        };
        let _ = writeln!(err, "\x1b[{code}m{verb:>12}\x1b[0m {msg}");
    } else {
        let _ = writeln!(err, "{verb:>12} {msg}");
    }
    let _ = err.flush();
}

fn clear_line_locked(st: &mut State) {
    let mut err = io::stderr().lock();
    let _ = err.write_all(b"\r\x1b[K");
    let _ = err.flush();
    st.line_drawn = false;
    st.last_frame.clear();
}

fn write_stream_bytes(mut w: impl Write, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    let _ = w.write_all(bytes);
    if !bytes.ends_with(b"\n") {
        let _ = w.write_all(b"\n");
    }
    let _ = w.flush();
}

fn draw_active_locked(s: &Shared, st: &mut State, force: bool) {
    let Some(top) = st.phases.last() else {
        if st.line_drawn {
            clear_line_locked(st);
        }
        return;
    };
    let now = Instant::now();
    if !force
        && st.line_drawn
        && let Some(last) = st.last_draw
        && now.saturating_duration_since(last) < MIN_REDRAW_INTERVAL
    {
        return;
    }
    let spin = SPINNER[st.spinner_idx % SPINNER.len()];
    let elapsed = top.started.elapsed();
    let frame = render_active_frame(
        spin,
        &top.verb,
        &top.detail,
        top.unit.as_ref(),
        elapsed,
        terminal_width(),
        s.color,
    );
    if st.line_drawn && frame == st.last_frame {
        return;
    }
    let mut err = io::stderr().lock();
    let _ = err.write_all(frame.as_bytes());
    let _ = err.flush();
    st.line_drawn = true;
    st.last_frame = frame;
    st.last_draw = Some(now);
}

fn render_active_frame(
    spin: &str,
    verb: &str,
    detail: &str,
    unit: Option<&(usize, usize, String)>,
    elapsed: Duration,
    term_width: usize,
    color: bool,
) -> String {
    // Keep strictly below terminal width so the cursor never hits the right margin and wraps.
    let max_cols = term_width.saturating_sub(1).max(1);
    let verb_clean = sanitize_single_line(verb);
    let verb_padded = format!("{verb_clean:>9}");
    let prefix_plain = format!("  {spin} {verb_padded} ");
    let prefix_cols = prefix_plain.chars().count();

    if max_cols <= prefix_cols {
        let short = truncate_chars(prefix_plain.trim_end(), max_cols);
        return if color {
            format!("\x1b[?2026h\r\x1b[1;36m{short}\x1b[0m\x1b[K\x1b[?2026l")
        } else {
            format!("\x1b[?2026h\r{short}\x1b[K\x1b[?2026l")
        };
    }

    let timer = if elapsed >= Duration::from_millis(200) {
        format!(" ({:.1}s)", elapsed.as_secs_f64())
    } else {
        String::new()
    };
    let body = format_body(detail, unit, &timer, max_cols - prefix_cols);
    if color {
        format!("\x1b[?2026h\r\x1b[1;36m  {spin} {verb_padded}\x1b[0m {body}\x1b[K\x1b[?2026l")
    } else {
        format!("\x1b[?2026h\r  {spin} {verb_padded} {body}\x1b[K\x1b[?2026l")
    }
}

fn format_body(
    detail: &str,
    unit: Option<&(usize, usize, String)>,
    timer: &str,
    max_cols: usize,
) -> String {
    if max_cols == 0 {
        return String::new();
    }
    let timer_cols = timer.chars().count();
    if let Some((done, total, current)) = unit
        && *total > 0
    {
        let counts = format!("{done}/{total}");
        let counts_cols = counts.chars().count();
        let label = sanitize_single_line(if current.is_empty() { "units" } else { current.as_str() });
        // "[<bar>] <done>/<total><timer>"
        let bar_overhead = 2 + 1 + counts_cols + timer_cols;
        if max_cols >= BAR_WIDTH + bar_overhead + 1 + 4 {
            let label_avail = max_cols - (BAR_WIDTH + bar_overhead + 1);
            let bar = render_bar(*done, *total, BAR_WIDTH);
            let label_fit = truncate_chars(&label, label_avail);
            return format!("[{bar}] {counts} {label_fit}{timer}");
        }
        if max_cols >= 6 + bar_overhead {
            let bar_w = (max_cols - bar_overhead).min(BAR_WIDTH);
            let bar = render_bar(*done, *total, bar_w);
            let rem = max_cols - (bar_w + bar_overhead);
            if rem >= 5 {
                let label_fit = truncate_chars(&label, rem - 1);
                return format!("[{bar}] {counts} {label_fit}{timer}");
            }
            return format!("[{bar}] {counts}{timer}");
        }
        if max_cols >= counts_cols + timer_cols {
            return format!("{counts}{timer}");
        }
        return truncate_chars(&counts, max_cols);
    }

    let clean = sanitize_single_line(detail);
    if clean.chars().count() + timer_cols <= max_cols {
        format!("{clean}{timer}")
    } else if timer_cols > 0 && max_cols > timer_cols + 3 {
        let detail_fit = truncate_chars(&clean, max_cols - timer_cols);
        format!("{detail_fit}{timer}")
    } else {
        truncate_chars(&clean, max_cols)
    }
}

fn render_bar(done: usize, total: usize, width: usize) -> String {
    let filled = (done.min(total) * width) / total;
    if filled >= width {
        "=".repeat(width)
    } else if filled > 0 {
        format!("{}>{}", "=".repeat(filled - 1), " ".repeat(width - filled))
    } else {
        " ".repeat(width)
    }
}

fn sanitize_single_line(s: &str) -> String {
    if !s.contains(['\n', '\r', '\t']) {
        return s.to_string();
    }
    s.chars()
        .map(|c| match c {
            '\n' | '\r' | '\t' => ' ',
            other => other,
        })
        .collect()
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    if max_chars == 1 {
        return "…".to_string();
    }
    let mut out: String = s.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

fn terminal_width() -> usize {
    if let Some(cols) = platform_terminal_width()
        && cols > 0
    {
        return cols;
    }
    if let Ok(cols) = std::env::var("COLUMNS")
        && let Ok(n) = cols.parse::<usize>()
        && n > 0
    {
        return n;
    }
    DEFAULT_TERM_WIDTH
}

#[cfg(unix)]
fn enable_virtual_terminal() -> bool {
    true
}

#[cfg(unix)]
fn platform_terminal_width() -> Option<usize> {
    #[repr(C)]
    struct Winsize {
        ws_row: u16,
        ws_col: u16,
        ws_xpixel: u16,
        ws_ypixel: u16,
    }

    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly"))]
    const TIOCGWINSZ: std::ffi::c_ulong = 0x4008_7468;
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly")))]
    const TIOCGWINSZ: std::ffi::c_ulong = 0x5413;

    unsafe extern "C" {
        fn ioctl(fd: std::ffi::c_int, request: std::ffi::c_ulong, ...) -> std::ffi::c_int;
    }

    for fd in [2, 1] {
        let mut ws = Winsize {
            ws_row: 0,
            ws_col: 0,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let rc = unsafe { ioctl(fd, TIOCGWINSZ, &mut ws) };
        if rc == 0 && ws.ws_col > 0 {
            return Some(ws.ws_col as usize);
        }
    }
    None
}

#[cfg(windows)]
fn enable_virtual_terminal() -> bool {
    const STD_ERROR_HANDLE: u32 = (-12i32) as u32;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
    const INVALID_HANDLE_VALUE: *mut std::ffi::c_void = (-1isize) as *mut std::ffi::c_void;

    unsafe extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> *mut std::ffi::c_void;
        fn GetConsoleMode(h_console_handle: *mut std::ffi::c_void, lp_mode: *mut u32) -> i32;
        fn SetConsoleMode(h_console_handle: *mut std::ffi::c_void, dw_mode: u32) -> i32;
    }

    unsafe {
        let handle = GetStdHandle(STD_ERROR_HANDLE);
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut mode: u32 = 0;
        if GetConsoleMode(handle, &mut mode) == 0 {
            return false;
        }
        if mode & ENABLE_VIRTUAL_TERMINAL_PROCESSING != 0 {
            return true;
        }
        SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0
    }
}

#[cfg(windows)]
fn platform_terminal_width() -> Option<usize> {
    const STD_ERROR_HANDLE: u32 = (-12i32) as u32;
    const STD_OUTPUT_HANDLE: u32 = (-11i32) as u32;
    const INVALID_HANDLE_VALUE: *mut std::ffi::c_void = (-1isize) as *mut std::ffi::c_void;

    #[repr(C)]
    struct Coord {
        x: i16,
        y: i16,
    }
    #[repr(C)]
    struct SmallRect {
        left: i16,
        top: i16,
        right: i16,
        bottom: i16,
    }
    #[repr(C)]
    struct ConsoleScreenBufferInfo {
        dw_size: Coord,
        dw_cursor_position: Coord,
        w_attributes: u16,
        sr_window: SmallRect,
        dw_maximum_window_size: Coord,
    }

    unsafe extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> *mut std::ffi::c_void;
        fn GetConsoleScreenBufferInfo(
            h_console_output: *mut std::ffi::c_void,
            lp_console_screen_buffer_info: *mut ConsoleScreenBufferInfo,
        ) -> i32;
    }

    for std_handle in [STD_ERROR_HANDLE, STD_OUTPUT_HANDLE] {
        unsafe {
            let handle = GetStdHandle(std_handle);
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                continue;
            }
            let mut info = std::mem::zeroed::<ConsoleScreenBufferInfo>();
            if GetConsoleScreenBufferInfo(handle, &mut info) != 0 {
                let cols = info.sr_window.right - info.sr_window.left + 1;
                if cols > 0 {
                    return Some(cols as usize);
                }
            }
        }
    }
    None
}

#[cfg(not(any(unix, windows)))]
fn enable_virtual_terminal() -> bool {
    true
}

#[cfg(not(any(unix, windows)))]
fn platform_terminal_width() -> Option<usize> {
    None
}

fn ticker_loop(s: &Shared) {
    let mut st = s.state.lock().unwrap();
    loop {
        if st.stop {
            break;
        }
        if st.phases.is_empty() {
            st = s.cvar.wait(st).unwrap();
            continue;
        }
        let (next, res) = s.cvar.wait_timeout(st, TICK_INTERVAL).unwrap();
        st = next;
        if st.stop {
            break;
        }
        if res.timed_out() && !st.phases.is_empty() {
            st.spinner_idx = st.spinner_idx.wrapping_add(1);
            draw_active_locked(s, &mut st, true);
        }
    }
}

/// Formats a duration compactly for `Finished ... in Xs` lines.
pub fn format_duration(d: Duration) -> String {
    format!("{:.2}s", d.as_secs_f64())
}

/// Formats a duration for the `--timings` breakdown (`14ms`, `1.42s`).
pub fn format_duration_ms(d: Duration) -> String {
    if d < Duration::from_millis(1) {
        format!("{}µs", d.as_micros())
    } else if d < Duration::from_secs(1) {
        format!("{}ms", d.as_millis())
    } else {
        format!("{:.2}s", d.as_secs_f64())
    }
}

/// Renders a `Command`'s program and arguments as a readable shell-like string for `-v`.
pub fn format_command(cmd: &Command) -> String {
    let mut out = quote_arg(&cmd.get_program().to_string_lossy());
    for a in cmd.get_args() {
        out.push(' ');
        out.push_str(&quote_arg(&a.to_string_lossy()));
    }
    out
}

fn quote_arg(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:=+,@".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_progress_is_noop() {
        let p = Progress::silent();
        assert!(p.is_quiet());
        assert!(!p.is_verbose());
        let mut g = p.timed_phase("Compiling", "foo.vx", "compile");
        g.set_note("note");
        p.set_unit(1, 2, "a.c");
        p.status("Finished", "ok");
        p.verbose("detail");
        p.emit_command_output(b"", b"", true);
        p.print_timings();
    }

    #[test]
    fn duration_formatting() {
        assert_eq!(format_duration(Duration::from_millis(1420)), "1.42s");
        assert_eq!(format_duration_ms(Duration::from_micros(450)), "450µs");
        assert_eq!(format_duration_ms(Duration::from_millis(42)), "42ms");
        assert_eq!(format_duration_ms(Duration::from_millis(1800)), "1.80s");
    }

    #[test]
    fn command_formatting_quotes_spaces() {
        let mut cmd = Command::new("zig");
        cmd.args(["cc", "-I", "/tmp/my dir", "main.c"]);
        assert_eq!(format_command(&cmd), "zig cc -I '/tmp/my dir' main.c");
    }

    fn strip_ansi(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\x1b' && chars.peek() == Some(&'[') {
                chars.next();
                for ch in chars.by_ref() {
                    if ch.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else if c != '\r' {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn render_frame_never_exceeds_terminal_width() {
        let unit = Some((2, 8, "std_mem_heap_allocator.c".to_string()));
        for width in [8, 12, 16, 24, 32, 40, 60, 80, 120] {
            for color in [false, true] {
                for elapsed in [Duration::from_millis(50), Duration::from_millis(1500)] {
                    let frame_detail = render_active_frame(
                        "⠋",
                        "Importing",
                        "C header `string.h` from `/usr/include/string.h`",
                        None,
                        elapsed,
                        width,
                        color,
                    );
                    assert!(frame_detail.starts_with("\x1b[?2026h\r"));
                    assert!(frame_detail.ends_with("\x1b[K\x1b[?2026l"));
                    assert!(!frame_detail.contains("\x1b[2K"));
                    let plain = strip_ansi(&frame_detail);
                    assert!(!plain.contains('\n'));
                    assert!(
                        plain.chars().count() < width,
                        "width={width} color={color} plain={plain:?} len={}",
                        plain.chars().count()
                    );

                    let frame_unit = render_active_frame(
                        "⠦",
                        "Compiling",
                        "main.vx",
                        unit.as_ref(),
                        elapsed,
                        width,
                        color,
                    );
                    let plain_unit = strip_ansi(&frame_unit);
                    assert!(!plain_unit.contains('\n'));
                    assert!(
                        plain_unit.chars().count() < width,
                        "width={width} color={color} plain_unit={plain_unit:?} len={}",
                        plain_unit.chars().count()
                    );
                }
            }
        }
    }

    #[test]
    fn render_frame_preserves_full_bar_on_wide_terminal() {
        let unit = Some((4, 8, "main.c".to_string()));
        let frame = render_active_frame("⠦", "Compiling", "", unit.as_ref(), Duration::ZERO, 100, false);
        let plain = strip_ansi(&frame);
        assert_eq!(plain, "  ⠦ Compiling [=========>          ] 4/8 main.c");
    }

    #[test]
    fn render_frame_sanitizes_newlines_and_utf8() {
        let frame = render_active_frame(
            "⠋",
            "Loading",
            "line1\nline2\t—日本語テスト",
            None,
            Duration::ZERO,
            24,
            false,
        );
        let plain = strip_ansi(&frame);
        assert!(!plain.contains('\n'));
        assert!(!plain.contains('\t'));
        assert!(plain.chars().count() <= 23);
    }
}
