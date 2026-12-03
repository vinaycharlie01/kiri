# Rune Migration — Kai's desktop moves from GPUI to Rune

**Status:** `[COMPLETED]` — R1 to R4 done; GPUI is gone
**Rune revision:** `f82a87d29a229fb16dfc5796f72f375bf372e442` (pinned in `desktop/Cargo.toml`)

---

## 1. Why this migration exists

The roadmap describes Kai's desktop as built on Rune. Until this migration, it was not:
`kai-ui` drew every screen with GPUI (`gpui-ce`). From Rune it borrowed only a few
enums (`rune_kit::ButtonVariant`, `BadgeVariant`), motion timing constants, `TableState`
and the `rune_core::machine` types. Rune is a complete UI framework of its own (element
tree, layout, renderer, text, windows), so its components cannot be drawn inside a GPUI
window. Using Rune properly means replacing GPUI in the views.

The domain, application and adapter crates do not change: the UI is a driving adapter,
and only it moves.

## 2. How Kai uses Rune

| Need | Rune |
|---|---|
| State and views | One `Kai` state; `fn view(&Kai, &mut Cx<Kai>) -> El`; handlers mutate the state and the view re-runs |
| Shell | `rune_kit::SplitView` with `Sidebar`, `SidebarSection`, `SidebarRow`, `Toolbar` |
| Components | `rune-kit`: `Button`, `Badge`, `Card`, `Table`, `Switch`, `Toast`, `Dialog`, `TextInput`/`Field` (R3), `Combobox` (R4) |
| Theme | `Kit::from_palette` from one seed per appearance (`theme.rs`) |
| Blocking use cases | `rune::task::spawn` on Rune's task pool; the answer returns over a channel, the window's `Waker` wakes `poll`, which applies it (`jobs.rs`) |
| Engine events | A service thread follows the event stream and asks for refreshes through the same channel |
| Modes and timers | `rune::machine` (`sync.rs`: one load at a time, a burst of events costs two loads, the periodic refresh is a timer event fed back by `poll`) |
| Shortcuts | `rune::Chord` (`mod+1` is ⌘1 on macOS, Ctrl+1 elsewhere) |
| Network map (R3) | `rune-mermaid` through `rune-kit`'s `mermaid` feature |
| Tests | `App::headless_runtime`: real layout and input, jobs inline, deterministic |
| Screenshots | `kai -- --snap out.png --scene NAME --at 1.5 --settle` (scenes: overview, containers, create, images, volumes, networks, settings, palette) |

## 3. Phases

During R1 to R3 the new UI lived in `desktop/crates/kai-ui-rune` and ran as a `kai-rune`
binary beside the GPUI `kai`, sharing the composition root (`kai_desktop::wire`). R4 made it
`kai-ui`, the only UI, and `kai` runs it.

- [x] **R1 — Foundation**
  - [x] `kai-ui-rune` crate, classified as a UI crate by the architecture tests (no adapter dependencies).
  - [x] Kai theme as a `rune-kit` kit, light and dark.
  - [x] Job runner on `rune::task` with `Waker` and `poll`; inline in tests.
  - [x] Refresh state machine with periodic refresh and engine-event refreshes.
  - [x] Shell: split view, grouped sidebar with counts, planned entries shown with their phase and inert, toolbar with engine status and Refresh.
  - [x] Shortcuts: ⌘1 Overview, ⌘2 Containers, ⌘3/⌘, Settings, ⌘4 Images, ⌘5 Volumes, ⌘6 Networks, ⌘R Refresh, Escape cancels a confirmation.
  - [x] Notices as `rune-kit` toasts: done notices fade after 4 s (a timer, so an idle window wakes for it), failures stay until closed.
  - [x] `kai-rune` binary over the real engine; composition root shared as `kai_desktop::wire`.
- [x] **R2 — Overview and Containers**
  - [x] Overview: engine card (with Start engine when it is not running), stat tiles that open their section, running containers with Stop, recent activity. Real numbers only; the GPUI Overview's estimated figures are not carried over.
  - [x] Containers: `rune-kit` table with state badge, ports, status and the actions each state allows; Kill and Remove ask again in place; Show stopped.
  - [x] Container inspector in the `SplitView` inspector pane: Overview (with exit diagnostics), Env, Ports, Mounts and raw JSON tabs (`SegmentedControl` as tabs). Clicking the row again closes it; a removed container closes it.
  - [x] Create Container dialog (`Dialog`, `Field`, `TextInput`, `TextArea`, `Switch`): presets, validation that says what is wrong, ⌘N. The flow is a `rune::machine` (editing → checking ports → conflict → creating); a taken port shows its process and PID and offers the next free port.
  - Not ported: the GPUI dialog's "edit" mode, which stopped and removed the running container and created a new one without asking. Re-creating a container will come back with an explicit confirmation.
- [x] **R3 — Images, Volumes, Networks**
  - [x] Images table with Run (opens Create prefilled; off for untagged images) and Remove, confirmed in place and refused while a container uses the image.
  - [x] Volumes table with size, users and an Unused badge; New volume dialog; Remove (off while used) and Prune unused, both confirmed. The prune button names how many volumes go and, when the engine measured them, how much space frees.
  - [x] Networks as cards: a `rune-mermaid` flowchart of the bridge and its containers (`rune-kit`'s `mermaid` feature, themed from the kit), member chips with address and Disconnect, Connect dialog, New network dialog (subnet, gateway, internal) checked before sending, Remove (user networks without containers).
  - [x] One in-place Confirm / Cancel for every destructive infrastructure action; Escape cancels; switching sections drops it.
  - Not ported: Pull as a separate action. There is no pull use case yet; creating a container pulls its image.
- [x] **R4 — Settings, palette, switch-over**
  - [x] Settings: appearance (`SegmentedControl`; colours move on `Tx::color_motion`), the engine as it reports itself (no assumed versions), the shortcuts.
  - [x] Command palette (⌘K): a `Dialog` with a `TextInput` and `rune-kit`'s `PopupList`; arrows and Return; sections, actions and containers from `SearchService`. Planned sections are not offered. Search is in memory and instant, so `rune::Latest` (for slow, cancellable requests) is not needed. Fields take focus through their model (`TextEdit::focused`).
  - [x] `kai` runs the Rune UI. Kai's own flags stay strict; Rune's tooling flags go after `--` (`kai -- --snap out.png`). `cargo xtask kai-app` builds `--bin kai` as before.
  - [x] The GPUI `kai-ui` is deleted and `kai-ui-rune` is now `kai-ui`; `gpui`, `gpui_platform`, `futures`, the unused `rune-core`/`rune-motion` entries and the Linux `fontique` alignment are gone (one `fontique` in the lockfile).
  - [x] Checked: 61 desktop tests, architecture tests, clippy without warnings, `cargo check --target aarch64-apple-darwin -p kai-desktop`.

## 4. Verification

```bash
cd desktop
cargo test -p kai-ui                       # unit tests and headless Runtime tests
cargo test -p kai-testkit --test architecture --manifest-path ../Cargo.toml
cargo run -p kai-desktop --bin kai -- --socket /path/to/docker.sock --theme dark
cargo run -p kai-desktop --bin kai -- --socket /path/to/docker.sock -- --snap overview.png --scene networks --at 1.5 --settle
```
