# Kai Desktop — Comprehensive Engineering Roadmap & Task Hub

> **Rust-First · Strict Hexagonal Architecture · Native 120Hz GPU Rendering via Rune Framework**  
> A unified developer platform combining infrastructure orchestration, native terminal & tools, AI workspace with MCP, and full-stack observability.

---

> **Where the UI stands:** the shipped desktop still draws its screens with GPUI and only borrows
> a few Rune types. The move to Rune proper is [Rune Migration](rune-migration/README.md): the
> Rune build runs as `kai-rune` and replaces the GPUI build screen by screen.

## 1. Rune Framework Architecture for Kai Desktop

Kai Desktop adopts the **Rune UI Framework** (`/Users/vinaykumarva/aisi/kiri/rune` — wgpu + winit, Apple Metal 120Hz GPU springs, native text editing via `rune-edit`, and components via `rune-kit`). Rune eliminates the UI bugs, focus quirks, and platform lock-in of traditional UI toolkits.

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                             KAI RUNTIME (RUNE)                              │
│                                                                             │
│   rune-motion        rune-edit          rune-mermaid       rune-kit         │
│   • 120Hz Springs    • TextEdit Model   • 17 Diagram Types • Virtual Rows   │
│   • Decay & Tweens   • Selection (⌘A)   • Flowcharts & ER  • SplitPanels    │
│   • Presence Reveal  • Undo/Redo & IME  • Sequence & State • Modals & Tabs  │
│         │                  │                  │                  │          │
│         └──────────────────┼──────────────────┴──────────────────┘          │
│                            ▼                                                │
│                      crates/rune                                            │
│            (Taffy Layout · Retained Commit · WGPU/Metal Paint)              │
└────────────────────────────────────┬────────────────────────────────────────┘
                                     │ Hexagonal Ports & Async Tasks
                                     ▼
┌─────────────────────────────────────────────────────────────────────────────┐
│                    KAI APPLICATION & CORE DOMAIN ENGINE                     │
│                                                                             │
│   rune::task::spawn         rune::Latest           rune::machine            │
│   • Async Service Calls     • Debounced Queries    • Explicit State Machine │
│   • Background Docker API   • Real-Time Search ⌘K  • Fenced Action Attempts │
└─────────────────────────────────────────────────────────────────────────────┘
```

### Core Rune Integration Principles

1. **Reactive Async Execution (`rune::task::spawn` & `rune::Latest`)**:
   - Heavy I/O (Docker API calls, VM sockets, Kubernetes queries, LLM token streaming) executes off the UI thread on `rune::task::spawn`.
   - Debounced inputs (Command Palette search, environment filtering, live log filters) use `rune::Latest` to cancel stale in-flight queries and wake the UI thread via `Waker` with only the latest response.
2. **Zero-Quirk Text Inputs (`rune-edit`)**:
   - Every input field uses `rune-edit`'s `TextEdit` model. Selection ranges (`⌘A`), clipboard operations (`⌘C`, `⌘X`, `⌘V`), cursor drawing, undo/redo history, and native IME composition work natively without manual key event hacks.
3. **120Hz Smooth Transitions (`rune-motion`)**:
   - Analytic springs (`motion::SNAPPY`, `motion::SMOOTH`) power modal overlays, tab switches, and live metric dials at native ProMotion refresh rates.
4. **Built-in Visual Diagrams (`rune-mermaid`)**:
   - 17 native Mermaid diagram renderers built directly into `rune-mermaid` power Phase 10 Visual Workflows and Phase 11 Distributed Tracing without Chromium or WebView overhead.
5. **Headless Agent Verification (`rune::tooling`)**:
   - Every view can run headless to render PNG snapshots (`--snap`) and dump element hierarchies (`--tree`), allowing AI coding agents to test and verify UI regressions autonomously.

---

## 2. Workspace Progress Matrix

| Phase | Milestone Name | Category | Status | Rune Framework Capability |
| :---: | :--- | :--- | :---: | :--- |
| **00** | [Architecture & Repository Foundation](phase-00-architecture-foundation/README.md) | Core | `[COMPLETED]` | Hexagonal separation, `kai-domain`, `kai-application` |
| **01** | [Rune GPU Foundation & Design System](phase-01-gpui-design-system/README.md) | Presentation | `[COMPLETED]` | `rune-core` tokens, `rune-kit` components, `rune-motion` |
| **02** | [Overview Dashboard & Global Navigation](phase-02-overview-dashboard-navigation/README.md) | Core | `[COMPLETED]` | `rune::Latest` for ⌘K search, `virtual_rows`, live stat dials |
| **03** | [Container Management (Deep Lifecycle & Inspection)](phase-03-container-management/README.md) | Infrastructure | `[COMPLETED]` | `rune-edit` Env/Port editors, 12-tab inspector, `rune::machine` |
| **04** | [Image Management & Registry Integration](phase-04-image-management/README.md) | Infrastructure | `[COMPLETED]` | `rune-image` content-addressed caching, layer breakdown |
| **05** | [Storage (Volumes) & Network Management](phase-05-volumes-networks/README.md) | Infrastructure | `[COMPLETED]` | `rune-kit` SplitPanel, visual IP/volume graph |
| **06** | [Virtual Machines & Virtualization](phase-06-virtual-machines/README.md) | Infrastructure | `[PLANNED]` | MicroVM lifecycle, CPU/RAM sliders using `rune-motion` |
| **07** | [Developer Tools: Embedded Terminal & Logs](phase-07-terminal-logs/README.md) | Dev Tools | `[PLANNED]` | `rune-text` GPU terminal buffer, virtualized log viewer |
| **08** | [AI Workspace: Models, Providers & Agents](phase-08-ai-models-agents/README.md) | AI Workspace | `[PLANNED]` | Streaming token reveals with `step_growth`, `rune-kit/markdown` |
| **09** | [Model Context Protocol (MCP) Server Hub](phase-09-mcp-server-management/README.md) | AI Workspace | `[PLANNED]` | Real-time MCP tool inspector, stdio/SSE socket connections |
| **10** | [Visual Workflow & Orchestration Engine](phase-10-workflow-engine/README.md) | AI Workspace | `[PLANNED]` | Native visual pipeline graphs via `rune-mermaid` |
| **11** | [Observability Platform: Metrics, Logs & Traces](phase-11-observability-platform/README.md) | Observability | `[PLANNED]` | `procwatch` byte gauges, live time-series charts |
| **12** | [Kubernetes Cluster & Workload Management](phase-12-kubernetes-management/README.md) | Infrastructure | `[PLANNED]` | Cluster topology & rollout status with `rune-mermaid` |
| **13** | [Platform Security, Keychain & Isolation](phase-13-security-permissions/README.md) | System | `[PLANNED]` | Native OS keychain, password masking via `rune-edit` |
| **14** | [Extension Ecosystem & Plugin Runtime](phase-14-extension-ecosystem/README.md) | System | `[PLANNED]` | Sandboxed Luau UI scripting via `rune-luau` |
| **15** | [Application Preferences & Diagnostics](phase-15-settings-diagnostics/README.md) | System | `[PLANNED]` | GPU adapter selection (`rune-gpu`), hardware health |
| **16** | [Production Hardening, Signing & Distribution](phase-16-production-release/README.md) | Release | `[PLANNED]` | Apple Metal codesigning, headless `--snap` testing |

---

## 3. Directory Navigation

Each phase folder contains:
1. **Architectural Specification**: Hexagonal mappings for Domain, Ports, Application, Adapters, and Rune UI.
2. **Granular Tasks & Subtasks Checklist**: Deep-dive items to ensure zero omissions during implementation.
3. **AI Guidance & Implementation Prompt**: Ready-to-execute prompt for autonomous coding agents.
4. **Acceptance Criteria & Verification Commands**: Test suites, headless verification, and Cargo commands.
