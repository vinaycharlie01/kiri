# Kai Desktop — Complete Product Roadmap

> **Rust-First · Hexagonal Architecture · Native 120Hz GPU Rendering via Rune Framework**  
> **Target:** One unified, high-performance developer platform combining container & infrastructure management, AI agents & MCP ecosystem, native developer tools, and observability.

---

## Table of Contents

1. [Vision & Product Architecture](#1-vision--product-architecture)
2. [Hexagonal Architecture Invariants & Standards](#2-hexagonal-architecture-invariants--standards)
3. [Target Rust Workspace Structure (Rune + Core)](#3-target-rust-workspace-structure)
4. [Phase-by-Phase Roadmap](#4-phase-by-phase-roadmap)
   - [Phase 0 — Architecture & Repository Foundation](#phase-0--architecture--repository-foundation)
   - [Phase 1 — Rune GPU Desktop Foundation & Design System](#phase-1--rune-desktop-foundation--design-system)
   - [Phase 2 — Overview Dashboard & Global Navigation](#phase-2--overview-dashboard--global-navigation)
   - [Phase 3 — Container Management (Production-Ready)](#phase-3--container-management-production-ready)
   - [Phase 4 — Image Management & Registry Integration](#phase-4--image-management--registry-integration)
   - [Phase 5 — Storage (Volumes) & Network Management](#phase-5--storage-volumes--network-management)
   - [Phase 6 — Virtual Machines & Virtualization Management](#phase-6--virtual-machines--virtualization-management)
   - [Phase 7 — Developer Tools: Embedded Terminal & Log Explorer](#phase-7--developer-tools-embedded-terminal--log-explorer)
   - [Phase 8 — AI Workspace: Models, Providers & Agents](#phase-8--ai-workspace-models-providers--agents)
   - [Phase 9 — Model Context Protocol (MCP) Server Management](#phase-9--model-context-protocol-mcp-server-management)
   - [Phase 10 — Visual Workflow & Orchestration Engine (Rune Mermaid)](#phase-10--visual-workflow--orchestration-engine)
   - [Phase 11 — Observability Platform (Metrics, Logs, Traces)](#phase-11--observability-platform-metrics-logs-traces)
   - [Phase 12 — Kubernetes Cluster & Workload Management](#phase-12--kubernetes-cluster--workload-management)
   - [Phase 13 — Platform Security, Credentials & Isolation](#phase-13--platform-security-credentials--isolation)
   - [Phase 14 — Extension Ecosystem & Plugin Runtime](#phase-14--extension-ecosystem--plugin-runtime)
   - [Phase 15 — Application Preferences & System Diagnostics](#phase-15--application-preferences--system-diagnostics)
   - [Phase 16 — Production Hardening, Distribution & Release](#phase-16--production-hardening-distribution--release)
5. [Definition of Done for Every Phase](#5-definition-of-done-for-every-phase)
6. [Sidebar Navigation Alignment Matrix](#6-sidebar-navigation-alignment-matrix)

---

## 1. Vision & Product Architecture

Kai is engineered as a unified native developer platform built from the ground up in Rust using the **Rune Framework** (`/Users/vinaykumarva/aisi/kiri/rune` — wgpu + winit, Apple Metal 120Hz GPU springs, native text editing via `rune-edit`, diagrams via `rune-mermaid`, and components via `rune-kit`). Kai eliminates context-switching across separate web dashboards, slow Electron apps, and CLI wrappers by providing a single desktop workspace.

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                                 KAI DESKTOP                                 │
│                      (Rune Presentation + Domain Core)                      │
│                                                                             │
│   AI Workspace      Infrastructure     Developer Tools     Observability    │
│   • Agents          • Containers       • Native Terminal   • Live Metrics   │
│   • Agent Sessions  • Images           • Multi-stream Logs • OTLP Traces    │
│   • Workflows       • Volumes          • Diagnostics       • Alerts         │
│   • MCP Servers     • Networks                                              │
│   • Models & Tools  • Machines (VMs)   System              Core Navigation  │
│                     • Kubernetes       • Extensions        • Overview       │
│                                        • Security/Keychain • Command Palette│
│                                        • Preferences       • Global Search  │
└──────────────────────────────────────┬──────────────────────────────────────┘
                                       │ Driven via Hexagonal Ports
                                       ▼
┌─────────────────────────────────────────────────────────────────────────────┐
│                          INFRASTRUCTURE & RUNTIMES                          │
│                                                                             │
│  ┌───────────────────────┐  ┌─────────────────────┐  ┌───────────────────┐  │
│  │   Kiri Engine (Local) │  │ External Container  │  │ Kubernetes API    │  │
│  │   • Containers/Images │  │ Engines (Docker/    │  │ • Kubeconfig      │  │
│  │   • MicroVMs/Hyperv.  │  │  Podman socket)     │  │ • Cluster Contexts│  │
│  └───────────────────────┘  └─────────────────────┘  └───────────────────┘  │
│  ┌───────────────────────┐  ┌─────────────────────┐  ┌───────────────────┐  │
│  │ macOS Virtualization  │  │ AI Model Providers  │  │ MCP Servers       │  │
│  │ Framework (Apple VZ)  │  │ (Anthropic, OpenAI, │  │ (Local STDIO /    │  │
│  │                       │  │  Local Llama/Ollama)│  │  Streamable HTTP) │  │
│  └───────────────────────┘  └─────────────────────┘  └───────────────────┘  │
└─────────────────────────────────────────────────────────────────────────────┘
```

### The Rune Advantage for Kai Desktop

Kai leverages the local Rune UI framework (`rune/`) as its presentation foundation:
1. **120Hz GPU-Rendered Motion (`rune-motion` + `rune-gpu`)**: Instant rendering on Apple Metal and Vulkan with zero frame jitter and native springs.
2. **First-Class Text Editing (`rune-edit`)**: Solves text input, cursor navigation, multi-character selection (`⌘A`), clipboard operations (`⌘C`, `⌘X`, `⌘V`), and IME composition out-of-the-box.
3. **Rich Component Suite (`rune-kit`)**: Production-ready Split Views, Virtualized Data Grids, Tabs, Modals, Stat Tiles, and Markdown cards.
4. **Native Diagram Engine (`rune-mermaid`)**: 17 built-in diagram types (Flowcharts, Sequence, State, Git Graph, ER, C4) used for Phase 10 Workflow Orchestration and Phase 11 Topology visualization.
5. **Headless Agent Testing**: Headless rendering to PNG and element tree inspection, enabling autonomous AI coding agents to test and verify desktop UI changes without manual clicking.
```

### Clean Separation of Concerns
1. **Kai Desktop (`apps/desktop`, `crates/kai-*`)**: The native application shell, domain models, orchestration use cases, and Rune visual layer.
2. **Kiri Engine (`crates/kiri*`)**: The autonomous container engine, virtual machine supervisor, and storage/network driver daemon.
3. **Pluggable Providers**: Kai communicates with Kiri or external engines strictly via outbound port abstractions.

---

## 2. Hexagonal Architecture Invariants & Standards

Every module and capability in Kai follows strict Hexagonal Architecture (Ports and Adapters). This ensures business logic, AI orchestration, and container policies remain pure Rust, independently testable with zero I/O or Rune dependencies.

```
                       ┌─────────────────────────┐
                       │    Presentation Layer   │
                       │   Rune Views / Shell    │
                       └────────────┬────────────┘
                                    │ Drives
                                    ▼
                       ┌─────────────────────────┐
                       │    Application Layer    │
                       │  Use Cases / Services   │
                       └─────┬─────────────┬─────┘
                     Calls   │             │ Implements Inbound
                             ▼             ▼
   ┌─────────────────────────────────────────────────────────────────┐
   │                          Domain Layer                           │
   │                                                                 │
   │   Entities · Value Objects · Domain Events · Business Rules     │
   │                                                                 │
   │   Outbound Ports (Traits):                                      │
   │   • ContainerRuntime         • ModelProvider                    │
   │   • ImageRegistry            • McpClientTransport               │
   │   • VirtualMachineRuntime    • SecretStore                      │
   │   • KubernetesClient         • MetricsCollector                 │
   └─────────────────────────────────▲───────────────────────────────┘
                                     │ Implemented by
                                     │
                       ┌─────────────┴───────────┐
                       │     Adapters Layer      │
                       │  Kiri Unix Socket HTTP  │
                       │  macOS Virtualization   │
                       │  Anthropic/OpenAI APIs  │
                       │  macOS Keychain Store   │
                       └─────────────────────────┘
```

### Immutable Architectural Rules (Enforced by `tests/architecture.rs`)

1. **Rule 1: Domain Purity**  
   `kai-domain` depends **only on `std` and `serde`**. It must never import Rune, Tokio, HTTP clients (reqwest/hyper), operating system frameworks, or container daemon internals.
2. **Rule 2: Inward Dependency Flow**  
   - Presentation (`kai-ui`) depends on Application (`kai-application`).
   - Application (`kai-application`) depends only on Domain (`kai-domain`).
   - Adapters (`kai-adapter-*`) depend on Domain (`kai-domain`) to implement its outbound ports.
   - Domain depends on **nothing**.
3. **Rule 3: Adapters Never Touch Application or UI**  
   Adapters implement ports declared in `domain::ports`. Adapters never import `kai-application`, `kai-ui`, or sibling adapters.
4. **Rule 4: UI Never Touches Adapters**  
   `kai-ui` communicates exclusively with `kai-application` use cases and receives pure domain models or view DTOs.
5. **Rule 5: Composition Root Isolation**  
   Only the binary entry point (`apps/desktop` or `kai-desktop`) is permitted to instantiate adapters and inject them into application services.
6. **Rule 6: Upstream Kiri Isolation**  
   Upstream Kiri crates never depend on Kai crates.

---

## 3. Target Rust Workspace Structure

To isolate Rune's large dependency graph from the root workspace, Kai uses a split workspace design:

```
kai/
├── Cargo.toml                     # Root workspace (Headless core + engine)
├── Cargo.lock
│
├── crates/                        # Core Hexagonal Crates (Zero UI dependencies)
│   ├── kai-domain/                # Pure domain entities, value objects, domain events, ports
│   ├── kai-application/           # Application use cases, service orchestration, DTOs
│   ├── kai-testkit/               # Deterministic in-memory fakes & architecture test harness
│   │
│   ├── kai-adapter-kiri/          # Container runtime adapter over Kiri Engine API socket
│   ├── kai-adapter-docker/        # Generic Docker/Podman socket compatibility adapter
│   ├── kai-adapter-vmm/           # macOS Virtualization.framework adapter
│   ├── kai-adapter-llm/           # Anthropic & OpenAI API provider adapters
│   ├── kai-adapter-mcp/           # Model Context Protocol client transport (STDIO & HTTP)
│   ├── kai-adapter-k8s/           # Kubernetes API adapter via kube-rs
│   ├── kai-adapter-otel/          # OpenTelemetry metrics & traces ingestion adapter
│   ├── kai-adapter-keychain/      # macOS Keychain secure credential adapter
│   └── kai-adapter-sqlite/        # Local metadata & history persistence adapter
│
└── desktop/                       # Desktop UI Workspace (Rune & Graphics)
    ├── Cargo.toml                 # Desktop workspace root
    ├── Cargo.lock
    └── crates/
        ├── kai-ui/                # Rune views, design-system components, themes, layouts
        └── kai-desktop/           # Composition root, macOS application bundle & main binary
```

---

## 4. Phase-by-Phase Roadmap

---

### Phase 0 — Architecture & Repository Foundation
**Milestone:** Hexagonal Foundation & Test Governance  
**Status:** `[Completed / Stabilized]`

#### 1. Objective & Scope
Establish a strict hexagonal architecture, split workspace governance, deterministic test harness, and automated CI architecture verifier.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `Container`, `ContainerId`, `ContainerState`, `PortMapping`, `Protocol`.
  - `EngineInfo`, `EngineStatus`, `EngineEvent`.
  - `DomainEvent` enum.
  - Outbound Ports: `ContainerRuntime`, `EngineLauncher`, `EngineEventSource`, `EventPublisher`, `Clock`.
- **Application (`kai-application`)**:
  - Use cases: `ListContainers`, `PerformContainerAction`, `WatchContainerChanges`, `EngineStatus`.
  - Read models: `ActivityFeed`, `ActivityEvent`.
  - Error definitions: `ApplicationError`, `RuntimeError`.
- **Adapters (`kai-adapter-kiri`)**:
  - Custom Unix socket HTTP 1.1 client with streaming chunked transfer decoding.
  - Engine status probing, container lifecycle calls, and engine event streaming parser.
- **Presentation (`kai-ui`)**:
  - Initial pure model tests (`model.rs`) for navigation and row button actions.
- **Composition Root (`kai-desktop`)**:
  - Bootstrap service instantiation and socket resolution (`~/.kiri/kiri.sock`).

#### 3. Tasks Checklist
- [x] Create split Cargo workspace (`/Cargo.toml` and `/desktop/Cargo.toml`).
- [x] Create pure `kai-domain` crate with std-only dependencies.
- [x] Implement validated value object `ContainerId` preventing path traversal.
- [x] Define domain ports: `ContainerRuntime`, `EngineLauncher`, `EngineEventSource`.
- [x] Create `kai-application` use cases (`ListContainers`, `PerformContainerAction`).
- [x] Create `kai-testkit` with deterministic in-memory fakes (`FakeContainerRuntime`, `FakeClock`).
- [x] Implement automated manifest architecture linter in `kai-testkit/tests/architecture.rs`.
- [x] Implement `kai-adapter-kiri` using standard Unix sockets without heavy external HTTP clients.
- [x] Verify CI passes formatting, clippy, and architecture tests.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Verify and extend Phase 0 Hexagonal Foundation
You are working on Phase 0 of the Kai platform.
Architectural constraints:
1. `kai-domain` must strictly depend only on `std` and `serde`. No external async or network crates.
2. Verify all ports are defined as pure Rust traits using standard types and domain entities.
3. Verify `kai-testkit/tests/architecture.rs` passes and enforces:
   - Domain depends on nothing.
   - Application depends on domain only.
   - Adapters depend on domain ports only.
   - UI depends on application only.
Run `cargo test --test architecture` in `crates/kai-testkit` to ensure no architectural violations exist.
```

#### 5. Definition of Done & Verification Criteria
- Architecture test suite passes (`cargo test -p kai-testkit --test architecture`).
- Zero architectural dependency violations.
- Pure domain unit tests pass with 100% determinism.

---

### Phase 1 — Rune Desktop Foundation & Design System
**Milestone:** Native macOS Desktop Shell  
**Status:** `[Completed]`

#### 1. Objective & Scope
Construct a high-performance, GPU-rendered native macOS window using Rune. Deliver a cohesive design system, dark/light theme switching, window appearance listeners, responsive flexbox layout, and keyboard shortcuts.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - Color, Theme, and Layout configuration value objects (independent of Rune types).
- **Application (`kai-application`)**:
  - `ThemePreference` (`System`, `Light`, `Dark`).
  - Window state caching and layout persistence ports.
- **Presentation (`kai-ui`)**:
  - Shell view (`Shell` struct) owning sidebar, content router, status bar, and banner notifications.
  - Design system primitives: `Button`, `IconButton`, `Input`, `Badge`, `Modal`, `NoticeBanner`, `SplitPanel`, `Card`.
  - Theme resolver mapping `ThemePreference` and OS window appearance to RGB tokens.
  - Keyboard navigation bindings (`⌘1`, `⌘2`, `⌘R`, `⌘⇧A`).
- **Composition Root (`kai-desktop`)**:
  - macOS application launch delegate avoiding main-thread lockups.
  - Logging to `~/Library/Logs/Kai/kai.log`.

#### 3. Tasks Checklist
- [x] Configure `gpui-ce 0.3.0` in `desktop/Cargo.toml`. *(Superseded: the desktop now runs on Rune; see `roadmap/rune-migration`.)*
- [x] Build native window bootstrap in `kai-desktop` with safe post-launch window opening.
- [x] Implement theme engine (`kai-ui/src/theme.rs`) supporting light, dark, and auto OS appearance.
- [x] Implement sidebar navigation component (`NAV` definitions in `model.rs`).
- [x] Implement header bar with dynamic section titles and contextual action buttons.
- [x] Implement bottom engine status bar with live status indicator dot.
- [x] Implement dismissable banner notice system (`Notice::Done`, `Notice::Failed`).
- [x] Add reusable Design System primitives to `kai-ui/src/components/`:
  - [x] `button.rs` (Primary, Secondary, Ghost, Danger states, Sm/Md/Lg sizes, busy/disabled)
  - [x] `input.rs` (Text input, search input with clear icon)
  - [x] `modal.rs` (Centered dialog modal with backdrop blur, header, body, footer)
  - [x] `badge.rs` (Color-coded status indicators, dot, pill, subtle styles)
  - [x] `card.rs` (Container card with header title and action slots)
  - [x] `notice.rs` (Notice banners for Done, Failed, Warning, Info)
  - [x] `split_panel.rs` (Horizontal and vertical split pane layouts)
- [x] Add headless UI test suite (now Rune's headless `Runtime`: `desktop/crates/kai-ui/tests/app.rs`).

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement Reusable Rune Design System Components for Kai
Work in `desktop/crates/kai-ui/src/components/`.
Requirements:
1. Use Rune elements (`el()`, `row()`, `col()`, `text()`) and `rune-kit` components.
2. Adhere to `Theme` tokens in `kai-ui/src/theme.rs` for light/dark contrast:
   - `theme.bg`, `theme.surface`, `theme.border`, `theme.text`, `theme.accent`, `theme.danger`.
3. Implement `Input` component with focus tracking, cursor drawing, and change callbacks.
4. Implement `Modal` component with focus trapping and ESC key dismissal.
5. Provide headless tests using Rune's `App::headless_runtime` verifying click actions and theme resolution.
```

#### 5. Definition of Done & Verification Criteria
- `cargo test --manifest-path desktop/Cargo.toml` executes and passes.
- macOS app starts cleanly without terminal requirements and responds dynamically to OS dark/light changes.
- Component library renders consistently across different window dimensions.

---

### Phase 2 — Overview Dashboard & Global Navigation
**Milestone:** Single-Pane Workspace Overview & Search  
**Status:** `[Completed]`

#### 1. Objective & Scope
Provide a comprehensive, high-density overview of the developer's entire environment: container metrics, image cache size, network status, active AI sessions, quick actions, and global command palette (`⌘K`). Follow the modern dark-first Linear / Raycast / Docker Desktop design direction with deep charcoal surfaces and purple accents.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `OverviewSnapshot`, `ContainerStatsSummary`, `ResourceMetrics`, `ImageSummary`, `NetworkSummary`, `AiSessionSummary`, `ModuleStatus`.
  - `SearchItem`, `SearchCategory` (`Navigation`, `Container`, `Action`, `Setting`).
  - `QuickAction` value object (`Refresh`, `ToggleStopped`, `StartEngine`).
- **Application (`kai-application`)**:
  - `OverviewService` query orchestrator aggregating live container stats, engine connection, and event streams.
  - `SearchService` query orchestrator indexing navigation destinations, active containers, and quick actions.
- **Adapters & Core**:
  - Kiri socket engine adapter reporting real version, OS/Arch, and container states.
  - Honest status reporting for future phase modules without fabricated production numbers.
- **Presentation (`kai-ui`)**:
  - `Overview` view:
    - **Header**: Page title, subtitle ("Your development workspace at a glance"), search button (`⌕ Search… ⌘K`), refresh (`⌘R`).
    - **Row 1 (Vital Cards)**: Engine Status card, Container Summary card (with multi-segment proportional distribution bar), Resource Usage card (with stat dials).
    - **Row 2 (Quick Actions Bar)**: Horizontal action bar for Refresh (`⌘R`), Start Engine, Toggle Stopped (`⌘⇧A`), Command Palette (`⌘K`), Containers (`⌘2`).
    - **Row 3 (Workloads & Activity)**: Running Workloads compact table (live containers, exposed ports, Stop/Restart actions) + Recent Activity feed (color-coded event icons, timestamps).
    - **Row 4 (Infra & AI Previews)**: Image Cache card (Phase 4), Network Topology card (Phase 5), Active AI Sessions card (Phase 8).
    - **Persistent Status Bar**: Engine health dot, container counts, network state, system active.
  - Global `CommandPalette` modal (`⌘K` shortcut & header button) with sliding window auto-scrolling across all 21 items past the fold, `Enter` execution, and `Escape`/`ESC` dismissal.

#### 3. Tasks Checklist
- [x] Basic overview cards for Engine status and Container counts.
- [x] Recent activity feed rendering with relative time formatting (`ago()`).
- [x] Define `OverviewSnapshot`, `ContainerStatsSummary`, `ResourceMetrics` in `kai-domain::overview`.
- [x] Define `SearchItem` and `QuickAction` domain models in `kai-domain`.
- [x] Implement `OverviewService` in `kai-application::overview` aggregating live container states.
- [x] Implement `SearchService` in `kai-application::search` with fuzzy search over navigation, containers, and actions.
- [x] Build Row 1 Vital Cards (`engine_card.rs`, `container_card.rs`, `resource_card.rs`).
- [x] Build Row 2 Quick Actions bar (`quick_actions.rs`) with direct keyboard shortcuts.
- [x] Build Row 3 Running Workloads compact table (`running_containers.rs`) with inline Stop/Restart buttons.
- [x] Build Row 3 Recent Activity feed (`recent_activity.rs`) with color-coded event icons.
- [x] Build Row 4 Infrastructure & AI platform preview cards (`infra_ai_cards.rs`).
- [x] Build Persistent Infrastructure Status Bar at the bottom of the window.
- [x] Build `CommandPalette` component (`⌘K`) with auto-scrolling sliding window past Machines to Terminal/Logs/etc.
- [x] Wire keyboard shortcuts (`⌘K`, `Escape`, `Enter`, `↑`, `↓`) and header search button.
- [x] Unit and headless Rune test coverage (`cargo test --manifest-path desktop/Cargo.toml`).

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement Global Command Palette and Resource Overview Cards
Work in `desktop/crates/kai-ui/src/` and `crates/kai-application/`.
Hexagonal boundaries:
1. Define `SearchIndexPort` in `kai-domain/src/ports.rs` for searching workspace entities.
2. Implement search query orchestration in `kai-application/src/search.rs`.
3. In `kai-ui/src/command_palette.rs`:
   - Render centered modal when `⌘K` action is received.
   - Include auto-focused search text input.
   - List matching results grouped by category (Containers, Images, AI, Actions).
   - Route selection to the corresponding Section router.
4. Verify tests pass with `cargo test --manifest-path desktop/Cargo.toml`.
```

#### 5. Definition of Done & Verification Criteria
- `⌘K` triggers command palette instantly from any screen.
- Overview cards update reactively when container or engine states change.
- No artificial/mock data in production views; graceful loading and empty states when engine is unreachable.

---

### Phase 3 — Container Management (Production-Ready)
**Milestone:** Complete Container Lifecycle, 12-Tab Inspection & In-Place Configuration Editor  
**Status:** `[Completed]`

#### 1. Objective & Scope
Upgrade basic container management to production-grade: comprehensive listing, lifecycle controls with in-place safe confirmation, detailed 12-tab container inspection view, environment editor, port mapping manager, and in-place container reconfiguration with automatic Docker recreation.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `Container`: Core entity with `id`, `name`, `image`, `state`, `status`, `ports`, `created_unix`.
  - `ContainerAction`: `Start`, `Stop`, `Restart`, `Pause`, `Unpause`, `Kill`, `Remove`.
  - `ContainerDetails`: Detailed inspection aggregate:
    - `env_vars: Vec<(String, String)>`
    - `mounts: Vec<ContainerMount>` (source, destination, mode, rw)
    - `ports: Vec<PortMapping>` (container_port, host_port, host_ip, protocol)
    - `ip_address: Option<String>`
    - `restart_policy: String`
    - `exit_diagnostics: Option<ExitDiagnostics>` (OOMKilled, exit code, explanation)
    - `raw_json: String`
  - `ContainerCreateRequest`: Image, name, port mappings, env vars, sysctls, init flag.
- **Ports (`kai-domain::ports`)**:
  - `ContainerRuntime` additions: `inspect_container`, `create_container`, `perform`.
- **Application (`kai-application`)**:
  - Use cases: `InspectContainer`, `CreateContainer`, `PerformAction`.
  - Guarded actions requiring two-step confirmation for destructive requests (`Remove`, `Kill`).
- **Adapters (`kai-adapter-kiri`)**:
  - Kiri Engine REST client endpoints:
    - `GET /containers/{id}/json` (Inspect)
    - `POST /containers/create` (Create container)
    - `POST /images/create?fromImage={image}` (Automatic registry pull on 404 image cache miss)
    - `POST /containers/{id}/start` (Launch)
    - `POST /containers/{id}/kill` (Signal termination)
    - `DELETE /containers/{id}` (Remove)
- **Presentation (`kai-ui` via Rune Framework)**:
  - `ContainersView`:
    - Responsive table with Name, Image, State, Ports, and Context Actions.
    - Context actions on every row: `[ Stop ]`, `[ Restart ]`, `[ Pause ]`, `[ Kill ]`, `[ Edit ]`, `[ Inspect ]`.
    - In-place destructive action confirmation ("Confirm remove" / "Confirm kill" / "Cancel").
  - `ContainerDetailView` with **12 Comprehensive Tabs**:
    1. `Overview`: Runtime config, command, entrypoint, working dir, IP, uptime, 64-hex ID.
    2. `Environment`: Table with `+ Add Variable`, `Copy All (.env)`, row `Edit`, `Delete`, `Copy`, `Copy Value`, and secret masking.
    3. `Mounts & Volumes`: Host source, container destination, volume type, read/write mode.
    4. `Port Mappings`: Host port, container port, protocol, clickable localhost hyperlink, row `Edit`, `Delete`.
    5. `Network`: Driver mode, IPv4 address with copy, default gateway, subnet mask, MAC address.
    6. `Resource Limits`: CPU shares/quota, memory limit, swap limit, kernel OOM watchdog status.
    7. `Restart Policy`: Policy name (always, unless-stopped, on-failure), retry count, throttling.
    8. `Logs`: Standard output / error log console with copy logs action.
    9. `Terminal`: Interactive container exec console with quick command shortcuts.
    10. `Statistics`: Live performance telemetry: CPU %, Memory footprint, Network I/O, Block I/O.
    11. `Processes`: Container process table (`docker top`): PID, USER, TIME, COMMAND.
    12. `Raw Inspect JSON`: Complete formatted JSON inspector with search and Copy JSON action.
  - `CreateContainerModal` / `EditContainerModal`:
    - Full keyboard typing with focus tracking, cursor drawing, and `Tab`/`Shift+Tab` cycling.
    - Full clipboard copy (`⌘C`), cut (`⌘X`), paste (`⌘V`), and select all (`⌘A`).
    - Works for both "Create New Container" and "Edit Container Configuration".

#### 3. Tasks Checklist
- [x] Container listing table with reactive state updates.
- [x] Lifecycle action buttons: `Start`, `Stop`, `Restart`, `Pause`, `Resume`, `Kill`, `Edit`.
- [x] In-place destructive confirmation pattern for `Remove` and `Kill`.
- [x] Toggle filter for stopped containers (`⌘⇧A`).
- [x] Real-time engine event polling and change streaming trigger.
- [x] Implement `InspectContainer` and `CreateContainer` use cases and ports.
- [x] Build Container Detail page with 12 Inspect tabs:
  - [x] Exit 137 (OOMKilled) diagnostics detection banner.
  - [x] Overview tab: command, entrypoint, working dir, IP, restart policy.
  - [x] Environment variable viewer with `+ Add Variable`, `Copy All (.env)`, `Edit`, `Delete`, and secret masking.
  - [x] Port mappings and bind mount explorer with quick localhost links and edit actions.
  - [x] Network, Resource Limits, Restart Policy, Logs, Terminal, Statistics, and Processes tabs.
  - [x] Raw JSON inspection viewer with clipboard copy button.
- [x] Implement Container Creation & In-Place Editing modal dialog:
  - [x] Image name input, container name, host port mapping, environment flags.
  - [x] Workload presets (Redis sysctl overcommit, Node.js PID 1 init).
  - [x] Dynamic Edit mode pre-populating existing container settings and safely applying changes via Docker recreate.
- [x] Real system clipboard integration via `cx.write_to_clipboard` across all inspect tabs and notice banners.
- [x] Automatic image pulling from registry on 404 image cache miss.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement Container Inspection and Detail Page
Work across `crates/kai-domain`, `crates/kai-application`, `crates/kai-adapter-kiri`, and `desktop/crates/kai-ui`.
1. Domain:
   - Add `ContainerDetails` entity with `id`, `name`, `env: Vec<String>`, `mounts: Vec<Mount>`, `created_at`.
   - Add `inspect_container` method to `ContainerRuntime` port.
2. Application:
   - Create `InspectContainer` use case in `kai-application/src/containers.rs`.
3. Adapter:
   - Implement `GET /containers/{id}/json` in `kai-adapter-kiri/src/lib.rs`.
4. UI:
   - Create `ContainerDetailView` in `kai-ui/src/container_detail.rs`.
   - Render metadata tabs: Configuration, Environment, Network, Raw Inspect.
   - Wire row click on container name to navigate to detail view.
5. Verify with unit tests in `kai-application` and `kai-ui`.
```

#### 5. Definition of Done & Verification Criteria
- Clicking a container row opens its comprehensive detail view.
- Real container inspection data matches `docker inspect` output.
- All actions execute asynchronously without freezing the Rune render loop.

---

### Phase 4 — Image Management & Registry Integration
**Milestone:** Container Images, Local Cache, Registry Pulls & Run Shortcuts  
**Status:** `[Completed]`

#### 1. Objective & Scope
Full lifecycle management of container images: listing local image cache, layer storage consumption, pulling from registries with progress tracking, tagging, removing images, and immediate one-click container execution.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `ContainerImage`: `id`, `repository`, `tag`, `size_bytes`, `created_unix`, `short_id()`, `formatted_size()`.
  - Invariant: SHA-256 digest format normalization and image ID validation.
- **Ports (`kai-domain::ports`)**:
  - `ContainerRuntime` additions: `list_images(&self) -> Result<Vec<ContainerImage>, RuntimeError>`, `remove_image(&self, id: &str) -> Result<(), RuntimeError>`.
- **Application (`kai-application`)**:
  - Use cases: `list_images()`, `remove_image(id)`.
- **Adapters (`kai-adapter-kiri`)**:
  - Engine HTTP endpoints over Unix socket:
    - `GET /images/json` (List local image cache)
    - `POST /images/create?fromImage=...` (Automatic registry image pull on cache miss)
    - `DELETE /images/{id}` (Remove image)
- **Presentation (`kai-ui` via Rune Framework)**:
  - `ImagesView`:
    - Responsive image cache table: Repository, Tag (pill badge), Image ID (monospace short hex), Formatted Size (MB/GB), Actions (`[ Run Container ]`, `[ Remove ]`).
    - Direct Run Container shortcut: Pre-populates the Create Container modal with the image and default ports.
    - Header action: `+ Pull Image` button opening pull dialog.
    - Spotlight command palette (`⌘K`) indexing images and navigation shortcut (`⌘4`).

#### 3. Tasks Checklist
- [x] Define `ContainerImage` entity in `kai-domain/src/image.rs`.
- [x] Add `list_images` and `remove_image` methods to `ContainerRuntime` port in `kai-domain/src/ports.rs`.
- [x] Implement `list_images` and `remove_image` in `kai-application/src/containers.rs`.
- [x] Implement `/images/json` and `DELETE /images/{id}` in `kai-adapter-kiri/src/lib.rs`.
- [x] Implement automatic background image pull on container creation 404 cache miss.
- [x] Promote `Images` sidebar navigation from `Planned` to `Live(Section::Images)` (`⌘4`).
- [x] Create `ImagesView` in `kai-ui/src/images_view.rs` with responsive table and action buttons.
- [x] Connect Overview dashboard Image Cache card to navigate to `Section::Images`.
- [x] Add headless test suite verification in `kai-ui/tests/shell.rs`.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement Image Management in Kai Desktop
Follow Hexagonal Architecture:
1. In `crates/kai-domain/src/image.rs`:
   - Create `Image` struct (`id: ImageId`, `repo_tags: Vec<String>`, `size_bytes: u64`, `created: SystemTime`).
   - Define `ImageRegistryPort` in `crates/kai-domain/src/ports.rs`.
2. In `crates/kai-application/src/images.rs`:
   - Implement `ImageService` with `list_images()` and `pull_image(name, progress_tx)`.
3. In `crates/kai-adapter-kiri/src/images.rs`:
   - Implement `ImageRegistryPort` over Kiri's Docker Engine API.
4. In `desktop/crates/kai-ui/src/images_view.rs`:
   - Render Images list table with search bar and Pull button.
   - Connect "Run" button to open Container Creation dialog pre-filled with this image.
```

#### 5. Definition of Done & Verification Criteria
- Users can pull an image from Docker Hub, observe real download progress, and see the image appear in the list.
- Dangling images can be pruned with a single click.
- Architecture test passes with no direct adapter dependencies in the UI.

---

### Phase 5 — Storage (Volumes) & Network Management
**Milestone:** Persistent Volumes & Software-Defined Networks  
**Status:** `[Planned]`

#### 1. Objective & Scope
Manage persistent storage volumes and virtual container networks: volume inspection, storage consumption tracking, container network topology visualization, network creation (Bridge, Host, Overlay), IPAM configuration, and connecting/disconnecting containers.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `Volume`, `VolumeName`, `VolumeDriver`, `VolumeUsage`.
  - `Network`, `NetworkId`, `NetworkDriver` (Bridge, Host, Macvlan), `IpamConfig`, `Subnet`.
- **Ports (`kai-domain::ports`)**:
  - `VolumePort`: `list_volumes`, `create_volume`, `remove_volume`, `prune_volumes`.
  - `NetworkPort`: `list_networks`, `create_network`, `remove_network`, `connect_container`, `disconnect_container`.
- **Application (`kai-application`)**:
  - Use cases: `ListVolumes`, `InspectVolumeAttachedContainers`, `CreateNetwork`, `ConnectContainerToNetwork`.
- **Adapters (`kai-adapter-kiri`)**:
  - Endpoints: `/volumes`, `/volumes/create`, `/volumes/{name}`, `/networks`, `/networks/create`, `/networks/{id}/connect`.
- **Presentation (`kai-ui`)**:
  - `VolumesView`: Volume list, disk size calculation, attached container badges, Create Volume modal.
  - `NetworksView`: Network list, driver badges, IP subnets, connected container graph/table.

#### 3. Tasks Checklist
- [ ] Define `Volume` and `Network` domain entities in `kai-domain`.
- [ ] Add `VolumePort` and `NetworkPort` traits to `kai-domain::ports`.
- [ ] Implement use cases in `kai-application::volumes` and `kai-application::networks`.
- [ ] Implement endpoints in `kai-adapter-kiri`.
- [ ] Build `VolumesView` in `kai-ui` with disk usage indicators.
- [ ] Build `NetworksView` in `kai-ui` displaying IP allocations and gateways.
- [ ] Build "Connect Container" dropdown dialog for networks.
- [ ] Implement Volume and Network prune actions with confirmation.
- [ ] Add unit tests in `kai-testkit` for volume and network use cases.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement Volume and Network Management
1. Add `Volume` entity (`name: String`, `driver: String`, `mountpoint: String`, `created_at: SystemTime`, `size_bytes: Option<u64>`).
2. Add `Network` entity (`id: String`, `name: String`, `driver: String`, `subnet: Option<String>`, `containers: Vec<ContainerSummary>`).
3. Define ports in `kai-domain/src/ports.rs`.
4. Implement application use cases in `kai-application`.
5. Implement Kiri engine adapter calls in `kai-adapter-kiri`.
6. Add `VolumesView` and `NetworksView` in `kai-ui`.
7. Ensure all operations are responsive and handle errors cleanly with banner notifications.
```

#### 5. Definition of Done & Verification Criteria
- Volumes can be created, inspected, and deleted.
- Containers can be connected to or disconnected from networks dynamically with instant UI feedback.

---

### Phase 6 — Virtual Machines & Virtualization Management
**Milestone:** Native macOS Virtualization Engine  
**Status:** `[Planned]`

#### 1. Objective & Scope
Manage native microVMs and developer virtual machines directly within Kai using Apple's `Virtualization.framework` (via safe Rust bindings) and Kiri VM runtime. Configure CPU cores, memory limits, virtual disks, shared Rosetta translation, and shared folder mounts.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `VirtualMachine`, `VmId`, `VmState` (`Stopped`, `Starting`, `Running`, `Paused`, `Error`).
  - `VmHardwareConfig` (vCPU count, RAM in GiB, disk size, shared directory mounts, Rosetta 2 enabled).
- **Ports (`kai-domain::ports`)**:
  - `VirtualMachineRuntime`: `list_vms`, `create_vm`, `start_vm`, `stop_vm`, `pause_vm`, `delete_vm`, `vm_metrics_stream`.
- **Application (`kai-application`)**:
  - Use cases: `ListVirtualMachines`, `ProvisionVm`, `ControlVmLifecycle`, `ConfigureVmHardware`.
- **Adapters (`kai-adapter-vmm`)**:
  - Rust adapter calling macOS `Virtualization.framework` Objective-C APIs or Kiri VMM RPC protocol (`crates/kiri-vmm`).
- **Presentation (`kai-ui`)**:
  - `MachinesView`: VM cards showing status, CPU/Memory gauges, IP address, and controls.
  - `VmConfigModal`: Sliders for vCPU, RAM, disk allocation, and toggle for VirtioFS folder sharing.

#### 3. Tasks Checklist
- [ ] Define `VirtualMachine` entity and lifecycle state machine in `kai-domain/src/machine.rs`.
- [ ] Define `VirtualMachineRuntime` port in `kai-domain::ports`.
- [ ] Implement `VmService` in `kai-application/src/machines.rs`.
- [ ] Create `crates/kai-adapter-vmm` interfacing with `kiri-vmm` or macOS `Virtualization.framework`.
- [ ] Add `MachinesView` to `kai-ui` with live hardware status dials.
- [ ] Implement VM creation wizard (Ubuntu, Debian, Alpine Linux images).
- [ ] Add Shared Folders (VirtioFS) configuration panel.
- [ ] Add architecture test rule for `kai-adapter-vmm` in `kai-testkit`.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement Virtual Machine Management Workspace
1. In `crates/kai-domain/src/machine.rs`, define `VirtualMachine` with hardware configs:
   - `vcpus: u32`, `memory_bytes: u64`, `state: VmState`, `shared_folders: Vec<SharedFolder>`.
2. Define `VirtualMachineRuntime` port.
3. In `crates/kai-adapter-vmm`, wire communication with Kiri's internal VMM supervisor.
4. In `desktop/crates/kai-ui/src/machines_view.rs`, render VM cards with Start/Stop/Pause controls.
5. Guarantee all VMM operations execute on background threads and stream status back to Rune.
```

#### 5. Definition of Done & Verification Criteria
- User can create a virtual machine, configure hardware allocations, boot it, and observe running status in Kai.
- VM crashes or guest panics are captured and surfaced as descriptive errors.

---

### Phase 7 — Developer Tools: Embedded Terminal & Log Explorer
**Milestone:** Native GPU Terminal Emulator & High-Throughput Log Streamer  
**Status:** `[Planned]`

#### 1. Objective & Scope
Integrate a lightning-fast, native Rune terminal emulator and multi-container log explorer into Kai. Support interactive container exec (`kiri exec -it`), host shell sessions, PTY allocation, split panes, ANSI color parsing, regex log filtering, and log export.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `TerminalSession`, `TerminalId`, `PtySize` (rows, cols).
  - `LogEntry`, `LogLevel`, `LogStreamFilter` (timestamp range, regex, severity).
- **Ports (`kai-domain::ports`)**:
  - `PtyProviderPort`: `spawn_pty`, `write_pty`, `resize_pty`, `read_pty_stream`.
  - `LogStreamPort`: `stream_container_logs`, `fetch_historical_logs`.
- **Application (`kai-application`)**:
  - Use cases: `OpenTerminalSession`, `AttachContainerExec`, `FilterLogStream`.
- **Adapters (`kai-adapter-kiri`, local PTY)**:
  - Portable PTY adapter using Unix `openpty` / `forkpty`.
  - Streaming multiplexed container log adapter over Docker engine socket (`stdout` stream vs `stderr` stream).
- **Presentation (`kai-ui`)**:
  - `TerminalView`: Rune-rendered text grid using monospace font atlas, cursor blinking, selection support.
  - `LogsView`: Virtualized high-speed log list, search input, auto-scroll toggle, severity filter tags, timestamp toggle.

#### 3. Tasks Checklist
- [ ] Define `LogEntry` and `TerminalSession` in `kai-domain`.
- [ ] Define `PtyProviderPort` and `LogStreamPort` in `kai-domain::ports`.
- [ ] Implement PTY management service in `kai-application`.
- [ ] Implement interactive container exec streaming in `kai-adapter-kiri`.
- [ ] Build Rune `TerminalView` component with ANSI escape code parser (`vte` crate).
- [ ] Build virtualized `LogsView` capable of rendering 100,000+ log lines without lag.
- [ ] Add search, regex filtering, and timestamp formatting to `LogsView`.
- [ ] Add "Open Terminal" button directly on container rows.
- [ ] Write tests verifying log parsing and PTY resizing.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement Native Terminal and Container Log Explorer
1. Domain & Ports:
   - In `kai-domain`, define `PtySize { rows: u16, cols: u16 }` and `PtyProviderPort`.
   - Define `LogStreamPort` providing asynchronous streams of `LogEntry`.
2. Application:
   - Implement `TerminalService` managing active PTY instances and input/output channels.
3. UI:
   - In `kai-ui/src/terminal.rs`, build Rune terminal view using `vte` parser for ANSI styling.
   - In `kai-ui/src/logs.rs`, implement virtual scrolling for log streaming with auto-scroll lock.
4. Verify tests pass and ensure no blocking I/O occurs on the Rune UI thread.
```

#### 5. Definition of Done & Verification Criteria
- User can click "Terminal" on any running container and obtain an interactive shell session.
- Container logs stream in real-time with zero UI stuttering or dropped frames.

---

### Phase 8 — AI Workspace: Models, Providers & Agents
**Milestone:** Native AI Agent Execution Environment  
**Status:** `[Planned]`

#### 1. Objective & Scope
Transform Kai into a native AI agent workstation. Manage LLM providers (Anthropic Claude, OpenAI, local Ollama / Llama.cpp), model parameters, system prompts, tool assignments, agent sessions, token usage analytics, and streaming responses with tool-call inspection.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `Agent`, `AgentId`, `AgentConfig` (system prompt, temperature, max tokens, tool permissions).
  - `ModelProvider`, `ModelId`, `ModelCapabilities` (context window, tool calling, vision).
  - `AgentSession`, `Message` (`User`, `Assistant`, `ToolCall`, `ToolResult`), `TokenUsage`.
  - `DomainEvent::AgentMessageStreamed`, `DomainEvent::AgentToolInvoked`.
- **Ports (`kai-domain::ports`)**:
  - `LlmProviderPort`: `stream_chat_completion(messages, tools, config) -> Stream<AgentChunk>`.
  - `AgentRepository`: `save_agent`, `get_agent`, `list_agents`, `save_session`, `load_session`.
- **Application (`kai-application`)**:
  - Use cases: `CreateAgent`, `ExecuteAgentSession`, `ResumeSession`, `TrackTokenUsage`.
- **Adapters (`kai-adapter-llm`, `kai-adapter-sqlite`)**:
  - Anthropic Messages API client (SSE streaming, tool use block parsing).
  - OpenAI Chat Completions client.
  - Local Ollama API client.
  - SQLite adapter for persisting conversation histories.
- **Presentation (`kai-ui`)**:
  - `AgentsView`: List of configured agents, model badges, active sessions counter.
  - `AgentChatView`: Markdown rendering, streaming response blocks, collapsible tool-call execution cards, token counter.
  - `ModelsView`: Provider configuration (API keys, default parameters, connection test).

#### 3. Tasks Checklist
- [ ] Define Agent, Model, and Session entities in `kai-domain/src/agent.rs`.
- [ ] Define `LlmProviderPort` and `AgentRepository` in `kai-domain::ports`.
- [ ] Implement `AgentExecutionService` in `kai-application/src/agents.rs`.
- [ ] Create `crates/kai-adapter-llm` with Anthropic and OpenAI streaming adapters.
- [ ] Create `crates/kai-adapter-sqlite` for conversation and session storage.
- [ ] Build `AgentsView` and `AgentChatView` in `kai-ui`.
- [ ] Implement live streaming Markdown renderer in Rune.
- [ ] Render interactive tool call visualization cards in the conversation stream.
- [ ] Add unit tests with `FakeLlmProvider` verifying the agent conversation state machine.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement AI Workspace Models and Agents Architecture
1. Domain:
   - Define `Agent`, `AgentSession`, `Message`, `ToolDefinition` in `kai-domain/src/agent.rs`.
   - Define `LlmProviderPort` handling asynchronous streaming chunks (`TextChunk`, `ToolCallChunk`).
2. Application:
   - Build `AgentSessionService` in `kai-application/src/agents.rs` orchestrating turns between user prompt, LLM response, and tool execution.
3. Adapter:
   - In `crates/kai-adapter-llm`, implement `LlmProviderPort` for Anthropic's Claude API.
4. Presentation:
   - Build `AgentChatView` in `kai-ui/src/agent_chat.rs` supporting real-time streaming tokens and tool status badges.
```

#### 5. Definition of Done & Verification Criteria
- User can configure an API key, select a model, chat with an agent, and see real-time streaming tokens.
- Tool requests from the agent are surfaced clearly for review or automatic execution.

---

### Phase 9 — Model Context Protocol (MCP) Server Management
**Milestone:** First-Class MCP Client & Server Hub  
**Status:** `[Planned]`

#### 1. Objective & Scope
Integrate Model Context Protocol (MCP) as a core capability. Enable Kai to register, manage, and connect to MCP servers over STDIO (child processes) and Streamable HTTP (SSE). Discover server tools, resources, and prompts, enforce granular permissions, and expose approved tools to AI agents.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `McpServer`, `McpServerId`, `McpTransportType` (`Stdio`, `HttpSse`).
  - `McpTool`, `McpResource`, `McpPrompt`, `McpPermissionPolicy`.
- **Ports (`kai-domain::ports`)**:
  - `McpClientPort`: `connect_server`, `list_tools`, `call_tool`, `list_resources`, `read_resource`, `disconnect`.
  - `McpServerRegistry`: `save_server_config`, `get_all_servers`.
- **Application (`kai-application`)**:
  - Use cases: `RegisterMcpServer`, `DiscoverServerCapabilities`, `ExecuteToolWithApproval`, `MonitorMcpHealth`.
- **Adapters (`kai-adapter-mcp`)**:
  - STDIO transport client: Spawns child process, handles JSON-RPC 2.0 framing over stdin/stdout.
  - HTTP/SSE transport client: Handles SSE stream connection and POST requests for JSON-RPC messages.
- **Presentation (`kai-ui`)**:
  - `McpServersView`: List of servers, connection status indicators, latency, discovered tools counter.
  - `McpServerDetailView`: Tool list with parameter JSON schemas, test execution console, permission rules.
  - `ToolApprovalDialog`: Modal asking user approval before an agent runs a sensitive MCP tool.

#### 3. Tasks Checklist
- [ ] Define MCP domain entities in `kai-domain/src/mcp.rs`.
- [ ] Define `McpClientPort` in `kai-domain::ports`.
- [ ] Create `crates/kai-adapter-mcp` with JSON-RPC 2.0 protocol codec.
- [ ] Implement STDIO transport adapter with proper process lifecycle and zombie cleanup.
- [ ] Implement Streamable HTTP (SSE) transport adapter.
- [ ] Implement tool discovery and execution orchestration in `kai-application`.
- [ ] Build `McpServersView` in `kai-ui` showing live connection states.
- [ ] Build interactive Tool Inspection and Schema Explorer in `kai-ui`.
- [ ] Build `ToolApprovalDialog` for security enforcement during agent runs.
- [ ] Add integration tests in `kai-adapter-mcp` with a test STDIO server.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement Model Context Protocol (MCP) Management
1. In `crates/kai-domain/src/mcp.rs`:
   - Define `McpServer` (`id`, `name`, `transport: McpTransportType`, `status: ConnectionStatus`).
   - Define `McpTool` (`name: String`, `description: String`, `input_schema: serde_json::Value`).
2. In `crates/kai-adapter-mcp`:
   - Implement JSON-RPC 2.0 framing and async communication over child process STDIO.
3. In `crates/kai-application`:
   - Implement `McpService` managing connections, tool discovery, and tool dispatch.
4. In `kai-ui/src/mcp_view.rs`:
   - Render server list, connection toggle, and tool testing UI.
```

#### 5. Definition of Done & Verification Criteria
- User can register an MCP server (e.g., SQLite or filesystem MCP), connect successfully, view discovered tools, and execute a tool directly from the UI.
- Process crashes are detected immediately and reflected in the status indicator.

---

### Phase 10 — Visual Workflow & Orchestration Engine
**Milestone:** Multi-Step Agent & Infrastructure Automation  
**Status:** `[Planned]`

#### 1. Objective & Scope
A visual, node-based automation workflow engine connecting triggers, AI agents, MCP tool calls, container lifecycle operations, conditional branch nodes, and human approval checkpoints.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `Workflow`, `WorkflowId`, `WorkflowNode`, `WorkflowEdge`, `ExecutionPlan`.
  - Node types: `TriggerNode`, `AgentNode`, `McpToolNode`, `ContainerOpNode`, `ConditionNode`.
  - `WorkflowRun`, `RunStatus` (`Running`, `PausedWaitingApproval`, `Completed`, `Failed`).
- **Ports (`kai-domain::ports`)**:
  - `WorkflowEnginePort`: `compile_dag`, `execute_workflow`, `pause_run`, `resume_run`, `cancel_run`.
  - `WorkflowStore`: Storage for workflow definitions and historical execution logs.
- **Application (`kai-application`)**:
  - Use cases: `CreateWorkflow`, `RunWorkflow`, `ApproveCheckpoint`, `GetRunHistory`.
- **Adapters (`crates/kai-workflow-engine`)**:
  - Directed Acyclic Graph (DAG) topological sorter and asynchronous step evaluator.
- **Presentation (`kai-ui`)**:
  - `WorkflowsView`: Workflow list, status of recent runs, Create Workflow button.
  - `WorkflowEditorView`: Node canvas with connecting edges, node configuration sidebar.
  - `WorkflowRunView`: Live visual highlighting of active nodes, step output viewer.

#### 3. Tasks Checklist
- [ ] Define Workflow DAG entities in `kai-domain/src/workflow.rs`.
- [ ] Define `WorkflowEnginePort` in `kai-domain::ports`.
- [ ] Implement asynchronous DAG execution engine with topological sorting in application/workflow layer.
- [ ] Implement node executors for:
  - [ ] Container operation (Start/Stop/Run container).
  - [ ] MCP tool invocation.
  - [ ] Agent prompt execution.
  - [ ] Conditional evaluation (JSONPath / boolean comparison).
- [ ] Build node-based canvas view in `kai-ui`.
- [ ] Build execution history and step output inspector.
- [ ] Write tests verifying circular dependency detection and error recovery.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement Workflow Orchestration Engine
1. In `kai-domain/src/workflow.rs`, define DAG data structures:
   - `WorkflowNode { id, kind: NodeKind, config }`, `WorkflowEdge { from, to }`.
2. In `kai-application`, build the workflow execution runner:
   - Validate graph is acyclic.
   - Execute nodes in topological order with support for parallel branch joins.
3. In `kai-ui`, build the workflow run viewer highlighting executed, failed, and pending nodes.
4. Ensure all step outputs are logged and inspectable.
```

#### 5. Definition of Done & Verification Criteria
- A workflow containing a trigger, an MCP tool call, a container action, and a validation step executes end-to-end reliably.

---

### Phase 11 — Observability Platform (Metrics, Logs, Traces)
**Milestone:** Full-Stack Monitoring & Diagnostic Telemetry  
**Status:** `[Planned]`

#### 1. Objective & Scope
Grafana-style observability built directly into Kai. Collect, visualize, and correlate Prometheus-compatible metrics, centralized structured logs, and OpenTelemetry (OTLP) distributed traces across containers, virtual machines, and AI agent executions.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `MetricSeries`, `DataPoint`, `MetricQuery`.
  - `TraceSpan`, `TraceId`, `SpanId`, `TraceWaterfall`.
  - `AlertRule`, `AlertStatus` (`Normal`, `Firing`).
- **Ports (`kai-domain::ports`)**:
  - `MetricsCollectorPort`: `query_timeseries(query, start, end) -> MetricSeries`.
  - `TraceIngestionPort`: `query_traces(filter) -> Vec<TraceSpan>`.
- **Application (`kai-application`)**:
  - Use cases: `GetContainerMetrics`, `GetTraceWaterfall`, `EvaluateAlertRules`.
- **Adapters (`kai-adapter-otel`)**:
  - OTLP receiver (gRPC / HTTP) for spans and metrics.
  - In-memory circular buffer timeseries database for fast desktop query response.
- **Presentation (`kai-ui`)**:
  - `MetricsView`: Time-series line charts, sparklines, CPU/Memory gauges using Rune vector drawing.
  - `TracesView`: Waterfall span breakdown, latency distribution, trace-to-log correlation drill-down.

#### 3. Tasks Checklist
- [ ] Define Metrics and Trace domain models in `kai-domain/src/observability.rs`.
- [ ] Define `MetricsCollectorPort` and `TraceIngestionPort` in `kai-domain::ports`.
- [ ] Create `crates/kai-adapter-otel` with lightweight OTLP ingestion.
- [ ] Implement fast in-memory timeseries ring buffer.
- [ ] Build Rune chart primitives in `kai-ui` (line charts, bar charts, gauges).
- [ ] Build `MetricsView` with container resource historical trends.
- [ ] Build `TracesView` with expandable waterfall tree of spans.
- [ ] Add unit tests for timeseries querying and downsampling.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement Observability Platform (Metrics & Traces)
1. Domain:
   - Define `MetricSeries { name, points: Vec<(SystemTime, f64)> }` and `TraceSpan`.
2. Application:
   - Implement `ObservabilityService` aggregating metrics and correlating spans with container logs.
3. UI:
   - In `kai-ui/src/metrics_view.rs`, implement GPU-rendered vector charts for CPU and memory usage.
   - In `kai-ui/src/traces_view.rs`, render flame-graph / waterfall span tree.
```

#### 5. Definition of Done & Verification Criteria
- Real CPU and memory timeseries charts render smoothly with interactive tooltips.
- Traces can be inspected with sub-millisecond span timing breakdowns.

---

### Phase 12 — Kubernetes Cluster & Workload Management
**Milestone:** Native Kubernetes Control Plane  
**Status:** `[Planned]`

#### 1. Objective & Scope
Manage local and remote Kubernetes clusters directly from Kai without third-party web dashboards. Switch kubeconfig contexts, inspect namespaces, pods, deployments, services, events, port-forward workloads, stream pod logs, and view live YAML definitions.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `K8sCluster`, `K8sContext`, `K8sNamespace`.
  - `K8sPod`, `PodPhase`, `K8sDeployment`, `K8sService`.
- **Ports (`kai-domain::ports`)**:
  - `KubernetesPort`: `list_contexts`, `set_context`, `list_pods`, `stream_pod_logs`, `delete_pod`, `port_forward`.
- **Application (`kai-application`)**:
  - Use cases: `SwitchClusterContext`, `ListPodsByNamespace`, `PortForwardService`.
- **Adapters (`kai-adapter-k8s`)**:
  - Native Rust Kubernetes client implementation using `kube-rs` and `k8s-openapi`.
- **Presentation (`kai-ui`)**:
  - `KubernetesView`:
    - Context switcher dropdown.
    - Resource navigation sidebar: Pods, Deployments, Services, ConfigMaps, Ingress.
    - Pod status table with restarts, age, and quick terminal/log actions.
  - `YamlEditorModal`: Formatted YAML inspector with diff comparison.

#### 3. Tasks Checklist
- [ ] Define Kubernetes domain entities in `kai-domain/src/kubernetes.rs`.
- [ ] Define `KubernetesPort` in `kai-domain::ports`.
- [ ] Create `crates/kai-adapter-k8s` using `kube-rs`.
- [ ] Implement context parsing from `~/.kube/config`.
- [ ] Implement Pod and Deployment use cases in `kai-application`.
- [ ] Build `KubernetesView` in `kai-ui`.
- [ ] Implement Pod log streaming and interactive Pod exec.
- [ ] Add background watch mechanism for real-time cluster event updates.
- [ ] Add architecture test rule for `kai-adapter-k8s`.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement Kubernetes Management Workspace
1. In `crates/kai-domain/src/kubernetes.rs`, define entities:
   - `K8sPod { name, namespace, status: PodStatus, restarts: u32, ip: Option<String> }`.
2. Define `KubernetesPort` in `kai-domain::ports`.
3. In `crates/kai-adapter-k8s`, implement `KubernetesPort` using `kube-rs`.
4. In `desktop/crates/kai-ui/src/k8s_view.rs`, build context picker and pod table.
5. Provide tests in `kai-testkit` with `FakeKubernetesClient`.
```

#### 5. Definition of Done & Verification Criteria
- User can switch between Kubernetes contexts, view running pods across namespaces, and stream logs from any pod.

---

### Phase 13 — Platform Security, Credentials & Isolation
**Milestone:** Zero-Trust Desktop Security & Keychain Integration  
**Status:** `[Planned]`

#### 1. Objective & Scope
Harden the entire Kai platform: secure API key storage in macOS Keychain, sandboxed agent execution policies, tool authorization gates, image vulnerability scanning reporting, sensitive data redaction in logs, and a tamper-evident audit log.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `Secret`, `SecretKey`, `SecurityPolicy`, `PermissionScope`.
  - `AuditLogEntry`, `ActionSeverity` (`Info`, `Warning`, `Critical`).
- **Ports (`kai-domain::ports`)**:
  - `SecretStorePort`: `store_secret`, `retrieve_secret`, `delete_secret`.
  - `AuditLoggerPort`: `record_audit_event`.
  - `SecurityScannerPort`: `scan_image_vulnerabilities`.
- **Application (`kai-application`)**:
  - Use cases: `ManageApiCredentials`, `ValidateToolCallPermission`, `GetAuditLog`.
- **Adapters (`kai-adapter-keychain`, local audit store)**:
  - macOS Keychain Services API adapter (Security.framework).
  - Structured append-only audit log file writer.
- **Presentation (`kai-ui`)**:
  - `SecurityView`: Credential manager, security audit stream, permission policies.
  - Security confirmation modals for high-risk actions.

#### 3. Tasks Checklist
- [ ] Define Security and Audit entities in `kai-domain/src/security.rs`.
- [ ] Define `SecretStorePort` and `AuditLoggerPort` in `kai-domain::ports`.
- [ ] Create `crates/kai-adapter-keychain` interfacing with macOS Keychain.
- [ ] Integrate secret resolution into AI model providers and container registry auth.
- [ ] Implement sensitive data masking/redaction (API keys, passwords) in log views.
- [ ] Build `SecurityView` in `kai-ui`.
- [ ] Implement explicit user authorization flow for destructive agent actions.
- [ ] Write unit tests verifying secrets are never stored in plain text configuration files.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement Platform Security and Keychain Adapter
1. In `crates/kai-domain/src/security.rs`, define `SecretStorePort`.
2. In `crates/kai-adapter-keychain`, implement `SecretStorePort` using Apple's Security framework APIs.
3. In `kai-application`, ensure all LLM provider API keys and registry credentials are read through `SecretStorePort`.
4. Implement redaction logic for logs and audit streams.
5. Add architecture tests verifying that presentation code cannot access raw Keychain APIs directly.
```

#### 5. Definition of Done & Verification Criteria
- API keys are stored exclusively in the macOS Keychain and never written to disk in plain text.
- High-risk operations (e.g., deleting volumes, running privileged containers) trigger explicit approval dialogs.

---

### Phase 14 — Extension Ecosystem & Plugin Runtime
**Milestone:** Sandboxed Plugin Architecture  
**Status:** `[Planned]`

#### 1. Objective & Scope
Provide a secure extension system enabling third-party developers to extend Kai without modifying core code. Support plugin discovery, installation, configuration, and isolated execution for custom AI providers, MCP tools, dashboards, and container runtimes.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `Extension`, `ExtensionManifest`, `ExtensionCapability`, `ExtensionVersion`.
- **Ports (`kai-domain::ports`)**:
  - `ExtensionRegistryPort`: `search_extensions`, `download_extension`.
  - `ExtensionRuntimePort`: `load_extension`, `unload_extension`, `dispatch_extension_call`.
- **Application (`kai-application`)**:
  - Use cases: `InstallExtension`, `UninstallExtension`, `EnableExtension`, `ListInstalledExtensions`.
- **Adapters (`crates/kai-extensions`)**:
  - Out-of-process WebAssembly (Wasmtime) or IPC JSON-RPC plugin runner preventing crashes in the main Rune process.
- **Presentation (`kai-ui`)**:
  - `ExtensionsView`: Marketplace search, installed extensions list, configuration editor, update alerts.

#### 3. Tasks Checklist
- [ ] Define Extension domain model and manifest specification in `kai-domain/src/extension.rs`.
- [ ] Define `ExtensionRuntimePort` in `kai-domain::ports`.
- [ ] Design out-of-process or Wasm-based extension execution harness.
- [ ] Implement extension installation, verification, and sandboxing in `kai-application`.
- [ ] Build `ExtensionsView` in `kai-ui`.
- [ ] Provide sample extension (e.g., custom theme or custom status bar widget).
- [ ] Write tests verifying extension crash isolation from the main UI.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement Extension Ecosystem Foundation
1. Define `ExtensionManifest` in `kai-domain`:
   - `id: String`, `name: String`, `version: String`, `permissions: Vec<String>`, `entrypoint: String`.
2. Define `ExtensionRuntimePort` for communicating with extensions over an isolated boundary.
3. Build `ExtensionsView` in `kai-ui/src/extensions_view.rs` with Install/Uninstall/Configure buttons.
4. Ensure an extension panic or failure cannot crash Kai.
```

#### 5. Definition of Done & Verification Criteria
- Extensions can be loaded and executed in an isolated sandbox.
- An extension failure is gracefully handled without destabilizing the Rune application.

---

### Phase 15 — Settings and Application Management
**Milestone:** Comprehensive System Preferences & Diagnostics  
**Status:** `[Planned]`

#### 1. Objective & Scope
A centralized settings hub: general appearance, container engine connection preferences, resource allocation controls, AI defaults, terminal preferences, log retention policies, update channels, diagnostic bundle export, and preference reset.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `UserSettings`, `EngineConnectionConfig`, `TerminalSettings`, `AiDefaults`.
- **Ports (`kai-domain::ports`)**:
  - `SettingsStorePort`: `load_settings`, `save_settings`, `reset_defaults`.
  - `DiagnosticBundlePort`: `collect_diagnostics -> DiagnosticZip`.
- **Application (`kai-application`)**:
  - Use cases: `UpdateSettings`, `ExportDiagnosticBundle`, `TestEngineConnection`.
- **Adapters (`kai-adapter-sqlite`, file store)**:
  - Settings persistence adapter reading/writing `~/Library/Application Support/Kai/settings.json`.
- **Presentation (`kai-ui`)**:
  - `SettingsView`: Vertical tabbed navigation:
    - **General**: Theme (System/Light/Dark), startup behavior.
    - **Engine**: Socket path selector, auto-start bundled Kiri toggle.
    - **Resources**: CPU and RAM limits for background tasks.
    - **AI & MCP**: Default model selector, system instructions.
    - **Terminal**: Font size, font family, default shell.
    - **Diagnostics**: View recent application logs, "Export Diagnostics Bundle" button.

#### 3. Tasks Checklist
- [ ] Define `UserSettings` aggregate in `kai-domain/src/settings.rs`.
- [ ] Define `SettingsStorePort` in `kai-domain::ports`.
- [ ] Implement settings use cases in `kai-application/src/settings.rs`.
- [ ] Build `SettingsView` in `kai-ui` with tabbed category layout.
- [ ] Connect Theme selection in Settings directly to live Rune window repainting.
- [ ] Implement "Export Diagnostics Bundle" creating a sanitized zip of `kai.log` and engine status.
- [ ] Add unit tests verifying schema migration for user settings.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Implement Comprehensive Settings and Diagnostics
1. In `kai-domain/src/settings.rs`, define `UserSettings` entity with defaults.
2. In `kai-application`, implement `SettingsService` with persistence via `SettingsStorePort`.
3. In `kai-ui/src/settings_view.rs`, build a clean tabbed configuration view.
4. Wire settings updates reactively to active UI components (theme changes, terminal font size).
5. Add automated tests for settings persistence and fallback defaults.
```

#### 5. Definition of Done & Verification Criteria
- User settings persist across app restarts and immediately apply to active views without restarting.

---

### Phase 16 — Production Hardening, Distribution & Release
**Milestone:** Enterprise Quality, Code Signing, Notarization & Auto-Update  
**Status:** `[Planned]`

#### 1. Objective & Scope
Prepare Kai Desktop for global production release: CPU and memory profiling, GPU rendering optimizations, startup time reduction (<500ms), automated Apple code signing and notarization via CI, auto-update mechanism, Homebrew cask maintenance, and release documentation.

#### 2. Hexagonal Architecture Specification
- **Domain (`kai-domain`)**:
  - `AppVersion`, `ReleaseChannel` (`Stable`, `Beta`, `Nightly`), `UpdateCheckResult`.
- **Ports (`kai-domain::ports`)**:
  - `UpdateServicePort`: `check_for_updates`, `download_update`, `apply_update`.
- **Application (`kai-application`)**:
  - Use case: `CheckForUpdatesAutomatically`.
- **Adapters (`kai-desktop`, `xtask`)**:
  - GitHub Releases API update checker.
  - Automated packaging scripts in `xtask/src/kai.rs`.
- **Presentation (`kai-ui`)**:
  - Update available notification banner and release notes modal.

#### 3. Tasks Checklist
- [ ] Profile memory usage and eliminate any Rune view leaks.
- [ ] Ensure startup time to first window paint is under 500ms.
- [ ] Configure Apple Developer certificate signing in CI (`.github/workflows/kai-macos.yml`).
- [ ] Configure Apple Notarization (`xcrun notarytool`) and stapling.
- [ ] Update Homebrew Cask (`Casks/kai.rb`) release automation.
- [ ] Implement non-intrusive auto-update check banner.
- [ ] Create user documentation and onboarding tutorial.
- [ ] Run full end-to-end integration and stress tests on Apple Silicon and Intel macOS.

#### 4. Agent / Developer Implementation Prompt
```markdown
### Goal: Prepare Production Release Pipeline and Hardening
1. Work in `xtask/src/kai.rs` and `.github/workflows/kai-macos.yml`.
2. Ensure `cargo xtask kai-dmg` builds, signs, notarizes, and staples `Kai-<version>-arm64.dmg`.
3. Verify Homebrew cask formula matches latest release artifacts.
4. Profile cold start performance and document findings in `docs/performance.md`.
```

#### 5. Definition of Done & Verification Criteria
- Application is signed, notarized by Apple, and passes Gatekeeper without warnings.
- Homebrew cask install (`brew install --cask kai`) installs and launches cleanly.
- Zero memory leaks during extended operation.

---

## 5. Definition of Done for Every Phase

To maintain software excellence across all phases, no phase is considered complete until it meets the standard Definition of Done:

1. **Domain Model**: Implemented with pure Rust (`std` + `serde` only) and zero external I/O dependencies.
2. **Ports Defined**: Inbound and outbound traits declared in `kai-domain::ports`.
3. **Application Use Case**: Implemented in `kai-application` with comprehensive test coverage.
4. **Adapter Implemented**: Infrastructure integration implemented in `kai-adapter-*` without leaking into domain.
5. **UI Implemented**: Native Rune view implemented in `kai-ui` handling all 4 states:
   - **Loading State** (Progress indicator / skeleton)
   - **Empty State** (Clear instructional callout)
   - **Active State** (Fluid, responsive data presentation)
   - **Error State** (Descriptive message with actionable recovery)
6. **Architecture Tests Pass**: `cargo test -p kai-testkit --test architecture` passes without exceptions.
7. **Unit & Integration Tests**: All unit tests pass; integration tests verify real or fake adapter behavior.
8. **Logging & Diagnostics**: Structured tracing events recorded for debugging.
9. **No Main-Thread Blocking**: All network, filesystem, and runtime calls execute on background thread executors.

---

## 6. Sidebar Navigation Alignment Matrix

The following matrix maps every sidebar navigation destination to its responsible phase, live status, and architectural crate:

| Sidebar Section | Category | Phase | Current Status | Primary Domain Module | Presentation Component |
| :--- | :--- | :---: | :---: | :--- | :--- |
| **Overview** | Core | Phase 2 | **Live** | `kai-domain::engine` | `Overview` (`shell.rs`) |
| **Containers** | Infrastructure | Phase 3 | **Live** | `kai-domain::container` | `ContainersView` (`shell.rs`) |
| **Images** | Infrastructure | Phase 4 | Planned (P4) | `kai-domain::image` | `ImagesView` |
| **Volumes** | Infrastructure | Phase 5 | Planned (P5) | `kai-domain::volume` | `VolumesView` |
| **Networks** | Infrastructure | Phase 5 | Planned (P5) | `kai-domain::network` | `NetworksView` |
| **Machines** | Infrastructure | Phase 6 | Planned (P6) | `kai-domain::machine` | `MachinesView` |
| **Terminal** | Developer Tools| Phase 7 | Planned (P7) | `kai-domain::terminal` | `TerminalView` |
| **Logs** | Developer Tools| Phase 7 | Planned (P7) | `kai-domain::logs` | `LogsView` |
| **Models** | AI Workspace | Phase 8 | Planned (P8) | `kai-domain::agent::model` | `ModelsView` |
| **Agents** | AI Workspace | Phase 8 | Planned (P8) | `kai-domain::agent` | `AgentsView` |
| **Agent Sessions**| AI Workspace | Phase 8 | Planned (P8) | `kai-domain::agent::session` | `AgentChatView` |
| **Tools** | AI Workspace | Phase 8 | Planned (P8) | `kai-domain::agent::tool` | `ToolsView` |
| **MCP Servers** | AI Workspace | Phase 9 | Planned (P9) | `kai-domain::mcp` | `McpServersView` |
| **Workflows** | AI Workspace | Phase 10 | Planned (P10) | `kai-domain::workflow` | `WorkflowsView` |
| **Traces** | Observability | Phase 11 | Planned (P11) | `kai-domain::observability` | `TracesView` |
| **Metrics** | Observability | Phase 11 | Planned (P11) | `kai-domain::observability` | `MetricsView` |
| **Kubernetes** | Infrastructure | Phase 12 | Planned (P12) | `kai-domain::kubernetes` | `KubernetesView` |
| **Security** | System | Phase 13 | Planned (P13) | `kai-domain::security` | `SecurityView` |
| **Extensions** | System | Phase 14 | Planned (P14) | `kai-domain::extension` | `ExtensionsView` |
| **Settings** | System | Phase 15 | Planned (P15) | `kai-domain::settings` | `SettingsView` |
