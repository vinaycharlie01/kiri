# Kai Hexagonal Architecture & Design Records

## Architecture Decision Record 1: Strict Hexagonal Architecture (Ports & Adapters)

### Context & Problem
Kai is a native developer platform combining container management, AI agents, MCP tooling, virtualization, and developer tools. Coupling UI (Rune), third-party HTTP clients, operating system frameworks, or container daemon protocols directly to business logic would make the codebase fragile, untestable without live daemons, and difficult to scale across 16 development phases.

### Decision
We structure Kai strictly using **Hexagonal Architecture (Ports and Adapters)**:

1. **Domain Core (`crates/kai-domain`)**:
   - Holds pure business entities, value objects, lifecycle state machines, and domain events.
   - Declares **Outbound Ports** (traits) for all external interactions (`ContainerRuntime`, `ModelProvider`, `McpClientPort`, `SecretStorePort`, etc.).
   - **Zero external dependencies**: Depends exclusively on `std` and `serde`. No async runtimes (Tokio), no HTTP libraries, and no Rune.
2. **Application Layer (`crates/kai-application`)**:
   - Implements use case orchestration, application workflows, commands, and queries.
   - Depends **only on `kai-domain`**. Does not know about specific adapters or Rune views.
3. **Adapters (`crates/kai-adapter-*`)**:
   - Implement the outbound ports declared by the domain.
   - Each adapter encapsulates a concrete external dependency (e.g., Kiri Engine REST API, Docker Socket, Apple Virtualization.framework, Anthropic API, macOS Keychain).
   - Adapters never depend on the application layer or UI.
4. **Presentation Layer (`desktop/crates/kai-ui`)**:
   - Native desktop interface written with the Rune UI framework (`rune`, `rune-kit`, `rune-mermaid`); see roadmap/rune-migration.
   - Drives use cases exposed by the application layer.
   - Receives domain models and DTOs; never touches adapters or daemons directly.
5. **Composition Root (`desktop/crates/kai-desktop`)**:
   - The application entry point (`main.rs`). Wires concrete adapters to application services and launches the Rune window.

### Automated Enforcement
This dependency rule is verified on every build by `crates/kai-testkit/tests/architecture.rs`:
- Domain depends on nothing.
- Application depends on Domain only.
- Adapters depend on Domain only.
- UI depends on Application only.
- Upstream Kiri code never depends on Kai crates.

---

## Architecture Decision Record 2: Separate Desktop Cargo Workspace

### Context & Problem
The desktop UI framework (Rune) brings many transitive crates, graphics libraries (Metal, Vulkan, Wayland), and build dependencies. Including it in the root Cargo workspace would:
- Dramatically slow down build times for the headless Kiri daemon and CLI.
- Complicate static musl builds for Linux container engine components.
- Disrupt upstream license checking (`cargo deny`).

### Decision
We maintain two isolated Cargo workspaces:
1. **Root Workspace (`/Cargo.toml`)**:
   - Contains the Kiri container daemon, CLI, and core Kai headless crates (`kai-domain`, `kai-application`, `kai-adapter-kiri`, `kai-testkit`).
2. **Desktop Workspace (`/desktop/Cargo.toml`)**:
   - Contains Rune desktop presentation crates (`kai-ui`, `kai-desktop`).
   - Links to the core Kai crates in `../crates` via path dependencies.

---

## Architectural Rules Matrix

| Component | May Depend On | Must NEVER Depend On |
| :--- | :--- | :--- |
| `kai-domain` | `std`, `serde` | Any external crate, network, filesystem, Rune |
| `kai-application` | `kai-domain` | Adapters, UI, external runtimes |
| `kai-adapter-*` | `kai-domain`, specific transport libs | `kai-application`, `kai-ui`, other adapters |
| `kai-ui` | `kai-application`, `gpui` | Adapters, container engines, HTTP clients |
| `kai-desktop` | All Kai crates (Composition Root) | Upstream internal binaries directly |
