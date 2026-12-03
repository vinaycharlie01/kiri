# Phase 05 — Storage (Volumes) & Network Management

**Milestone:** High-Performance VirtioFS Storage, Permission Translation & VPN-Resilient Networking  
**Status:** `[COMPLETED]`

---

## 1. Deep Research: Real-World Docker Storage & Network Pain Points Solved by Kai

From real-world developer surveys and top issues on [docker/for-mac](https://github.com/docker/for-mac/issues):

### Pain Point 1: macOS Bind Mount Filesystem Slowness (`node_modules`, `target/`)
- **The Issue**: On macOS, mounting a source directory into a container has historically suffered massive performance degradation (up to 10×–20× slower than native Linux). Projects with thousands of files (e.g. `npm install`, Rust `cargo build`, PHP Composer) cause high CPU usage, fan noise, and battery drain due to FUSE context-switching overhead across the hypervisor boundary.
- **How Kai & Kiri Resolve This**:
  - Kiri utilizes Apple's native **VirtioFS** with aggressive dentry caching and direct page-cache sharing.
  - Kai provides an automatic **I/O Optimizer**: when Kai detects high-churn directories like `node_modules`, `target/`, or `.cache` inside bind mounts, it recommends or automatically creates a high-speed in-memory or named volume overlay.

### Pain Point 2: File Permission & Ownership Mismatches (UID 501 vs UID 0 / 1000)
- **The Issue**: Containers writing files to a host-mounted directory create files owned by `root` (UID 0) or container user (UID 1000). Developers on macOS (UID 501) suddenly cannot edit, commit, or delete these files in VS Code / Finder without running `sudo chown -R 501:20 .`.
- **How Kai & Kiri Resolve This**:
  - Kiri's VirtioFS transport transparently maps all container file operations to the host user's UID (501) and GID (20/staff). Files created inside the container are instantly readable and editable by the macOS developer without permissions errors.

### Pain Point 3: Corporate VPN & Tailscale DNS Breakage
- **The Issue**: When developers connect to corporate VPNs (Cisco AnyConnect, Palo Alto GlobalProtect, Cloudflare WARP, or Tailscale), Docker's embedded DNS server (`127.0.0.11`) breaks. Containers fail to resolve internal company domains or public internet with `getaddrinfo EAI_AGAIN`.
- **How Kai & Kiri Resolve This**:
  - Kiri's networking layer reads macOS system configuration (`scutil --dns`) dynamically and routes DNS lookups through active VPN split tunnels and host resolvers without requiring static `/etc/resolv.conf` hacks.

### Pain Point 4: Ghost Port Listeners (`bind: address already in use`)
- **The Issue**: When a container abruptly stops or restarts, Docker's host port proxy occasionally fails to close its listening socket, locking port 8080 or 5432 and failing subsequent runs.
- **How Kai & Kiri Resolve This**:
  - Kai includes real-time **Port Conflict Detection**: scans host TCP listeners before issuing launch commands, identifies the holding process, and provides a one-click socket release or port remap.

---

## 2. Hexagonal Architecture Specification

- **Domain (`kai-domain`)**:
  - `Volume`: Entity with `name: VolumeName`, `driver: String`, `mountpoint: String`, `created_at: SystemTime`, `size_bytes: Option<u64>`, `attached_containers: Vec<ContainerId>`, `is_orphaned: bool`.
  - `Network`: Entity with `id: NetworkId`, `name: String`, `driver: NetworkDriver` (Bridge, Host, Macvlan), `subnet: Option<String>`, `gateway: Option<String>`, `connected_containers: Vec<ContainerSummary>`.
  - `PortBindingInspection`: Entity with `host_port: u16`, `container_port: u16`, `protocol: Protocol`, `conflicting_pid: Option<u32>`, `conflicting_process_name: Option<String>`.
- **Ports (`kai-domain::ports`)**:
  - `VolumePort`:
    - `list_volumes(&self) -> Result<Vec<Volume>, RuntimeError>`
    - `create_volume(&self, name: &str, driver: Option<&str>) -> Result<Volume, RuntimeError>`
    - `remove_volume(&self, name: &str, force: bool) -> Result<(), RuntimeError>`
    - `prune_volumes(&self) -> Result<VolumePruneReport, RuntimeError>`
  - `NetworkPort`:
    - `list_networks(&self) -> Result<Vec<Network>, RuntimeError>`
    - `create_network(&self, req: NetworkCreateRequest) -> Result<Network, RuntimeError>`
    - `remove_network(&self, id: &NetworkId) -> Result<(), RuntimeError>`
    - `connect_container(&self, net_id: &NetworkId, cid: &ContainerId) -> Result<(), RuntimeError>`
    - `disconnect_container(&self, net_id: &NetworkId, cid: &ContainerId) -> Result<(), RuntimeError>`
- **Application (`kai-application`)**:
  - `VolumeService`: Calculates real disk footprint, identifies orphaned volumes, safely prunes unused storage.
  - `NetworkService`: Manages network topology, validates subnet CIDRs, checks host port availability.
- **Adapters (`kai-adapter-kiri`)**:
  - Endpoints: `GET /volumes`, `POST /volumes/create`, `DELETE /volumes/{name}`, `POST /volumes/prune`, `GET /networks`, `POST /networks/create`, `DELETE /networks/{id}`, `POST /networks/{id}/connect`.
- **Presentation (`kai-ui` via Rune Framework)**:
  - `VolumesView`: Volume cards with real disk space consumed, container badge chips, "Prune Orphaned Volumes" button powered by `rune-kit`.
  - `NetworksView`: Visual network topology rendered with **`rune-mermaid`** (graph of bridges, gateways, and attached container nodes with live IP indicators).
  - `PortConflictModal`: Modal powered by `rune-core` state machine and `rune-edit` remapping input, showing conflicting process PID and suggesting alternative available port.

---

## 3. Granular Tasks & Subtasks Checklist

- [x] **3.1 Storage Volumes (`kai-domain::volume`, `kai-application::volumes`)**
  - [x] Define `Volume`, `VolumeName` (Docker's naming rule), `VolumeUser`, `VolumeCreateRequest` and `VolumePruneReport`.
  - [x] Implement `VolumePort` in `kai-domain::ports` (`list_volumes`, `create_volume`, `remove_volume`, `prune_volumes`).
  - [x] Implement `VolumeService`: removal needs confirmation and is refused while any container (running or stopped) mounts the volume; a taken name is refused instead of silently reused; prune shows what it would remove and how much it frees first.
  - [x] Wire `/volumes`, `/volumes/create`, `DELETE /volumes/{name}` and `/volumes/prune` in `kai-adapter-kiri`; sizes come from `/system/df`, users from the container list's mounts.
  - [x] Build the Volumes view with size, driver, users and an "Unused" badge; total size in the header.
  - [x] Build the Create Volume dialog (name optional: empty lets the engine pick one). Driver is `local` only; Kiri has no other.
  - [x] "Prune unused volumes" shows the count and the space it frees, then asks for confirmation in place.
- [x] **3.2 Software-Defined Networks (`kai-domain::network`, `kai-application::networks`)**
  - [x] Define `Network`, `NetworkId`, `NetworkDriver`, `IpamSubnet` (CIDR parsing, host bits refused, `contains`, `overlaps`), `NetworkMember` and `NetworkCreateRequest::validate`.
  - [x] Implement `NetworkPort` in `kai-domain::ports`.
  - [x] Implement `NetworkService`: built-in networks (`bridge`, `host`, `none`) cannot be created or removed; overlapping subnets and taken names are refused; a network with containers is not removed; nothing joins `host` or `none`.
  - [x] Wire `/networks`, `/networks/{id}`, `/networks/create`, `DELETE /networks/{id}`, `/connect` and `/disconnect` in `kai-adapter-kiri`.
  - [x] Build the Networks view as a native GPUI topology card per network: bridge node with subnet and gateway, a rail, one chip per container with its IP and a disconnect control.
  - [x] Build the Create Network dialog: name, optional subnet and gateway (checked before sending), "Internal" toggle. Bridge only: Kiri supports no other driver.
  - [x] Build the Connect Container dialog: lists containers not on the network yet; connecting needs no restart.
- [x] **3.3 Port Conflict Detection & Resolution**
  - [x] `PortProbe` port and new `kai-adapter-host` crate: a port is free when `0.0.0.0:<port>` can be bound; the owner comes from `/proc` on Linux and `lsof` on macOS.
  - [x] `PortCheckService` runs before every container create that publishes ports, and suggests the next free port (never one the same request already asks for).
  - [x] Port Conflict dialog: shows each taken port with its process and PID, "Use free ports" remaps and creates, "Back" returns to the create dialog.
- [x] **3.4 UI Navigation Promotion**
  - [x] `Volumes` (`⌘5`) and `Networks` (`⌘6`) are `Live` in `model.rs`, in the command palette, and as shortcuts.
- [x] **3.5 Testkit & Automated Verification**
  - [x] `FakeVolumes`, `FakeNetworks` and `FakePortProbe` in `kai-testkit`, with `volume(..)` and `network(..)` builders.
  - [x] Unit tests for volume protection and pruning, network validation, subnet overlap, and port collision and remapping.
  - [x] Kiri adapter tests against a scripted socket, and real-engine tests (`KAI_TEST_KIRI_SOCKET`) for volume and network create/list/remove and prune (`KAI_TEST_KIRI_PRUNE=1`).
  - [x] Headless GPUI tests: typing in each dialog, Enter submits, Escape closes or cancels, the confirm flows, connect and disconnect, and port-conflict remapping.

### Deviations from the plan

| Plan | Built | Why |
|---|---|---|
| Topology drawn with `rune-mermaid` | Native GPUI cards | `rune-mermaid` is not a dependency; a fixed bridge → containers layout needs no graph engine. |
| `⌘3` / `⌘4` | `⌘5` / `⌘6` | `⌘3` and `⌘4` were already taken by Settings and Images. |
| Bridge, Host and Macvlan drivers | Bridge only | Kiri's engine creates bridge networks only; `host` and `none` are listed as built-ins. |
| Port scan inside `NetworkService` | `PortCheckService` and a `kai-adapter-host` crate | Probing host sockets is an adapter concern, kept outside the engine adapter so it is testable with a fake. |
| "Release the socket" one-click action | Remap to a free port | Killing another process's listener is too destructive to offer by default. |
| VirtioFS I/O optimiser, UID mapping, VPN DNS (section 1) | Not in this phase | They are engine and VM work in Kiri, not desktop work; not scheduled yet. |
| `created_at: SystemTime` | `String` as the engine reports it | Displayed as-is; nothing sorts by it yet. |

Since this phase, Kiri GET requests carry `X-Kiri-Background: 1`, so the desktop's polling no longer keeps an idle VM awake.

---

## 4. AI Guidance & Implementation Prompt

```markdown
### Goal: Implement Phase 5 Volumes, Networks & Port Management
Work across `crates/kai-domain`, `crates/kai-application`, `crates/kai-adapter-kiri`, and `desktop/crates/kai-ui`.

Requirements:
1. Domain:
   - In `crates/kai-domain/src/volume.rs`, define `Volume` entity with disk usage and attached containers.
   - In `crates/kai-domain/src/network.rs`, define `Network` entity with subnets and drivers.
   - Define `VolumePort` and `NetworkPort` in `kai-domain::ports`.
2. Application:
   - In `crates/kai-application/src/volumes.rs` and `networks.rs`, implement application services.
   - Guard against removing volumes or networks actively in use.
3. Adapter:
   - In `crates/kai-adapter-kiri/src/volumes.rs` and `networks.rs`, implement Kiri REST endpoints.
4. Presentation:
   - In `desktop/crates/kai-ui/src/volumes_view.rs` and `networks_view.rs`, build GPUI views.
   - Update `model.rs` so Sections are Live.
5. Verification:
   cargo test -p kai-application --lib volumes
   cargo test -p kai-application --lib networks
   cargo test --manifest-path desktop/Cargo.toml
```

---

## 5. Verification Commands
```bash
cargo test -p kai-domain --lib volume
cargo test -p kai-application --lib volumes
cargo test -p kai-domain --lib network
cargo test -p kai-application --lib networks
cargo test --manifest-path desktop/Cargo.toml
```
