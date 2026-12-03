# Phase 07 — Developer Tools: Embedded Terminal & Log Explorer

**Milestone:** Native GPU Terminal Emulator (PTY), Zero-Copy Stream Demuxing & Fast Logs  
**Status:** `[IN PROGRESS]` — logs done, terminal planned

---

## 1. Deep Research: Real-World Docker Terminal & Log Pain Points Solved by Kai

From community developer bug reports and GitHub issues on Docker Desktop and CLI tooling:

### Pain Point 1: Garbled Terminal Text in `docker exec` (Missing `SIGWINCH` Resize Sync)
- **The Issue**: When developers run interactive TUI tools inside containers (`vim`, `htop`, `nano`, `k9s`, `psql`), resizing the desktop window causes text to corrupt, lines to overlap, and cursor positioning to break. This occurs because the GUI terminal fails to send ioctl `TIOCSWINSZ` (`SIGWINCH`) signals to the container PTY.
- **How Kai & Kiri Resolve This**:
  - Kai's native GPUI terminal listens to window layout and font glyph metric changes and immediately dispatches `resize_pty(rows, cols)` over the engine socket, synchronizing the guest PTY window size with zero redraw glitches.

### Pain Point 2: High-Volume Container Logs Freezing the Desktop App
- **The Issue**: Electron-based container GUIs crash or freeze when a container outputs a burst of logs (e.g. Java stack trace or debug logs emitting 10,000 lines/sec). DOM nodes explode to gigabytes of RAM usage.
- **How Kai & Kiri Resolve This**:
  - Kai implements a GPU-rendered **virtualized log list** backed by an in-memory zero-allocation circular buffer. It only renders lines currently visible in the viewport, effortlessly streaming 100,000+ lines at 120 FPS without memory leaks.

### Pain Point 3: Truncated Multibyte UTF-8 Characters Across Stream Chunk Boundaries
- **The Issue**: Docker Engine multiplexes `stdout` and `stderr` using an 8-byte header (`[STREAM_TYPE, 0, 0, 0, SIZE1, SIZE2, SIZE3, SIZE4]`). When a chunk splits in the middle of a 3-byte or 4-byte UTF-8 emoji or non-ASCII character, poorly written clients output replacement characters (``) or garble lines.
- **How Kai & Kiri Resolve This**:
  - Kiri's log decoder maintains a byte-level carry-over buffer, assembling complete UTF-8 code points before emitting text tokens to the UI.

---

## 2. Hexagonal Architecture Specification

- **Domain (`kai-domain::terminal`, `kai-domain::logs`)**:
  - `TerminalSession`: Entity with `id: TerminalId`, `title: String`, `size: PtySize` (rows, cols), `status: SessionStatus`.
  - `LogEntry`: Entity with `timestamp: SystemTime`, `stream: StreamKind` (`Stdout`, `Stderr`), `message: String`, `container_id: ContainerId`.
  - `LogFilter`: Value object with `query: Option<String>`, `regex: bool`, `show_stdout: bool`, `show_stderr: bool`, `since: Option<SystemTime>`.
- **Ports (`kai-domain::ports`)**:
  - `PtyProviderPort`:
    - `spawn_host_shell(&self, size: PtySize) -> Result<(TerminalId, PtyWriter, PtyReaderStream), RuntimeError>`
    - `spawn_container_exec(&self, cid: &ContainerId, cmd: &[String], size: PtySize) -> Result<(TerminalId, PtyWriter, PtyReaderStream), RuntimeError>`
    - `resize_pty(&self, id: &TerminalId, size: PtySize) -> Result<(), RuntimeError>`
  - `LogStreamPort`:
    - `stream_container_logs(&self, id: &ContainerId, follow: bool, tail: usize) -> Result<Box<dyn Stream<Item = LogEntry>>, RuntimeError>`
- **Application (`kai-application`)**:
  - `TerminalService`: Manages PTY process lifecycles, IO channels, and window resize propagation.
  - `LogExplorerService`: Buffers streaming log lines into a fast ring buffer and applies regex search queries.
- **Adapters (`kai-adapter-pty`, `kai-adapter-kiri`)**:
  - PTY adapter using Unix `openpty` / `forkpty`.
  - ANSI terminal escape sequence parser using `vte`.
  - Docker 8-byte multiplexed streaming frame decoder.
- **Presentation (`kai-ui` via Rune Framework)**:
  - `TerminalView`: Hardware-accelerated monospace font grid powered by **`rune-text`** (Parley text layout, CoreGraphics-matched font smoothing) and **`rune-edit`** for seamless text selection, clipboard copying (`⌘C`), and pasting (`⌘V`).
  - `LogsView`: Powered by **`rune-kit` `virtual_rows`** (renders only visible lines, streaming 100,000+ lines at 120 FPS with zero memory leaks), `rune::Latest` regex search filter, severity chips, and auto-scroll bottom lock (`ScrollSpec::stick_bottom()`).

---

## 3. Granular Tasks & Subtasks Checklist

- [ ] **3.1 PTY Engine & Terminal Domain (`kai-domain::terminal`)**
  - [ ] Define `PtySize` (rows, cols) and `TerminalSession`.
  - [ ] Define `PtyProviderPort` in `kai-domain::ports`.
  - [ ] Implement `TerminalService` in `kai-application`.
  - [ ] Implement Unix PTY fork and spawn adapter.
- [ ] **3.2 Rune Terminal View (`kai-ui::terminal`)**
  - [ ] Integrate `vte` parser to convert ANSI escape sequences into Rune styled text runs.
  - [ ] Implement monospace font glyph drawing with crisp subpixel rendering via `rune-text`.
  - [ ] Implement keyboard keystroke forwarding to PTY writer stdin with native `rune-edit` clipboard hooks.
  - [ ] Implement `SIGWINCH` resize event handling on window dimension changes.
  - [ ] Add "Terminal" quick action button on running container rows in Containers and Overview views.
- [x] **3.3 Log Explorer & Streamer (`kai-domain::logs`, `kai-ui::logs`)**
  - [x] `LogLine`, `LogStream`, `LogQuery` (tail bounded to 5,000) and `ContainerRuntime::logs`; `ContainerService::logs`.
  - [x] Docker's 8-byte multiplex framing read in `kai-adapter-kiri::logs`, raw TTY streams by content type; a cut frame is read as far as it goes. Lines are decoded per frame (lossy UTF-8), not across frames.
  - [x] Logs screen (⌘7) and a Logs tab in the container inspector, on `virtual_rows` (only visible rows are built).
  - [x] Filter as you type (case-insensitive substring; in memory, so no `rune::Latest`). Regex filtering is not built.
  - [x] Follow: re-reads every 2 s through the same `rune::machine` as the refresh, only while the lines are on screen; the view sticks to the bottom (`ScrollSpec { stick_bottom: true }`). Stderr lines in the danger colour; optional timestamps.
  - [ ] "Export Logs to File".
- [ ] **3.4 UI Navigation Promotion**
  - [x] `Logs` is Live (`⌘7`; ⌘5 and ⌘6 are Volumes and Networks). `Terminal` stays Planned.
- [ ] **3.5 Testkit & Mock Verification**
  - [ ] Build `FakePtyProvider` generating scripted shell output in `kai-testkit`.
  - [x] Headless tests: the Logs screen, filtering, following while shown and not while hidden, the inspector's Logs tab. ANSI colours are not parsed yet.

---

## 4. AI Guidance & Implementation Prompt

```markdown
### Goal: Implement Phase 7 Embedded Terminal and Log Explorer
Work across `crates/kai-domain`, `crates/kai-application`, `crates/kai-adapter-kiri`, and `desktop/crates/kai-ui`.

Requirements:
1. Domain:
   - Define `PtySize { rows: u16, cols: u16 }` and `LogEntry` in `kai-domain`.
   - Define `PtyProviderPort` and `LogStreamPort` in `kai-domain::ports`.
2. Application:
   - In `crates/kai-application/src/`, implement `TerminalService` and `LogExplorerService`.
3. UI:
   - In `desktop/crates/kai-ui/src/terminal.rs`, build GPUI terminal view with `vte` parser and `SIGWINCH` resize handler.
   - In `desktop/crates/kai-ui/src/logs.rs`, build virtualized log viewer with search filter.
   - Update `model.rs` so Sections are Live.
4. Verification:
   cargo test -p kai-application --lib terminal
   cargo test -p kai-application --lib logs
   cargo test --manifest-path desktop/Cargo.toml
```

---

## 5. Verification Commands
```bash
cargo test -p kai-domain --lib terminal
cargo test -p kai-application --lib terminal
cargo test --manifest-path desktop/Cargo.toml
```
