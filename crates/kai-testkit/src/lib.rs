//! Deterministic fakes of the domain's ports, for tests that must not need a
//! running engine, network access or credentials.
//!
//! The fakes behave like a Docker-compatible engine where it matters to
//! callers: actions change state, "already in that state" succeeds (Docker's
//! 304), removing an active container is a conflict, and unknown containers
//! are not found. Failures can be scripted.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::ops::ControlFlow;
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

use std::sync::Arc;

use kai_domain::{
    Clock, Container, ContainerAction, ContainerCreateRequest, ContainerDetails, ContainerId,
    ContainerMount, ContainerRuntime, ContainerState, DomainEvent, EngineEvent, EngineEventSource,
    EngineInfo, EngineLauncher, EventPublisher, ExitDiagnostics, ImageRef, IpamSubnet, Network,
    NetworkCreateRequest, NetworkDriver, NetworkId, NetworkMember, NetworkPort, PortAvailability,
    PortOwner, PortProbe, Protocol, RuntimeError, Volume, VolumeCreateRequest, VolumeName,
    VolumePort, VolumePruneReport, VolumeUser,
};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A container named `name` (also its ID) in `state`, with plain defaults.
pub fn container(name: &str, state: ContainerState) -> Container {
    Container {
        id: ContainerId::new(name).expect("test container names are valid IDs"),
        name: name.to_owned(),
        image: "alpine:3.21".to_owned(),
        status: state.label().to_owned(),
        state,
        ports: Vec::new(),
        created_unix: 0,
        compose_project: None,
    }
}

#[derive(Debug, Default)]
struct RuntimeState {
    containers: Vec<Container>,
    unreachable: bool,
    fail_next: Option<RuntimeError>,
    calls: Vec<(ContainerId, ContainerAction)>,
    /// Every create request, in order.
    created: Vec<ContainerCreateRequest>,
    /// `None` until set or changed: the two default images.
    images: Option<Vec<kai_domain::ContainerImage>>,
    /// Lines each container (by name) wrote.
    logs: std::collections::HashMap<String, Vec<String>>,
    /// Restart policy and limits set through `update`, by container ID.
    updates: std::collections::HashMap<String, kai_domain::ContainerUpdate>,
}

/// The images a [`FakeRuntime`] has unless told otherwise.
pub fn default_images() -> Vec<kai_domain::ContainerImage> {
    vec![
        kai_domain::ContainerImage {
            id: "sha256:1234567890abcdef1234567890abcdef".into(),
            repository: "nginx".into(),
            tag: "latest".into(),
            size_bytes: 142 * 1024 * 1024,
            created_unix: 1732800000,
        },
        kai_domain::ContainerImage {
            id: "sha256:abcdef1234567890abcdef1234567890".into(),
            repository: "redis".into(),
            tag: "alpine".into(),
            size_bytes: 38 * 1024 * 1024,
            created_unix: 1732800000,
        },
    ]
}

/// An in-memory [`ContainerRuntime`].
#[derive(Debug, Default)]
pub struct FakeRuntime {
    state: Mutex<RuntimeState>,
}

impl FakeRuntime {
    pub fn with(containers: Vec<Container>) -> Self {
        Self {
            state: Mutex::new(RuntimeState {
                containers,
                ..Default::default()
            }),
        }
    }

    pub fn set_reachable(&self, reachable: bool) {
        lock(&self.state).unreachable = !reachable;
    }

    /// The next `perform` fails with `error` instead of acting.
    pub fn fail_next(&self, error: RuntimeError) {
        lock(&self.state).fail_next = Some(error);
    }

    /// Every `perform` the engine received, in order.
    pub fn calls(&self) -> Vec<(ContainerId, ContainerAction)> {
        lock(&self.state).calls.clone()
    }

    /// Every create request the engine received, in order.
    pub fn created_requests(&self) -> Vec<ContainerCreateRequest> {
        lock(&self.state).created.clone()
    }

    /// Replaces the image cache.
    pub fn set_images(&self, images: Vec<kai_domain::ContainerImage>) {
        lock(&self.state).images = Some(images);
    }

    /// Whether an image with this `repository:tag` or ID is cached.
    pub fn has_image(&self, reference: &str) -> bool {
        let s = lock(&self.state);
        s.images
            .clone()
            .unwrap_or_else(default_images)
            .iter()
            .any(|i| i.reference() == reference || i.id == reference)
    }

    /// What `name` wrote, for `logs`.
    pub fn set_logs(&self, name: &str, lines: &[&str]) {
        lock(&self.state).logs.insert(
            name.to_owned(),
            lines.iter().map(|l| (*l).to_owned()).collect(),
        );
    }

    pub fn state_of(&self, name: &str) -> Option<ContainerState> {
        lock(&self.state)
            .containers
            .iter()
            .find(|c| c.name == name)
            .map(|c| c.state.clone())
    }

    fn reachable(s: &RuntimeState) -> Result<(), RuntimeError> {
        if s.unreachable {
            Err(RuntimeError::Unreachable("fake engine is down".into()))
        } else {
            Ok(())
        }
    }
}

impl ContainerRuntime for FakeRuntime {
    fn engine_info(&self) -> Result<EngineInfo, RuntimeError> {
        Self::reachable(&lock(&self.state))?;
        Ok(EngineInfo {
            engine_version: "fake".into(),
            api_version: "1.47".into(),
            os: "linux".into(),
            arch: "amd64".into(),
        })
    }

    fn list_containers(&self, include_stopped: bool) -> Result<Vec<Container>, RuntimeError> {
        let s = lock(&self.state);
        Self::reachable(&s)?;
        Ok(s.containers
            .iter()
            .filter(|c| include_stopped || c.state.is_active())
            .cloned()
            .collect())
    }

    fn container(&self, id: &ContainerId) -> Result<Option<Container>, RuntimeError> {
        let s = lock(&self.state);
        Self::reachable(&s)?;
        Ok(s.containers
            .iter()
            .find(|c| &c.id == id || c.name == id.as_str())
            .cloned())
    }

    fn perform(&self, id: &ContainerId, action: ContainerAction) -> Result<(), RuntimeError> {
        let mut s = lock(&self.state);
        Self::reachable(&s)?;
        s.calls.push((id.clone(), action));
        if let Some(e) = s.fail_next.take() {
            return Err(e);
        }
        let i = s
            .containers
            .iter()
            .position(|c| &c.id == id)
            .ok_or_else(|| RuntimeError::NotFound(format!("No such container: {id}")))?;
        let current = s.containers[i].state.clone();
        let next = match (action, &current) {
            (ContainerAction::Remove, st) if st.is_active() => {
                return Err(RuntimeError::Conflict(format!(
                    "container {id} is {st}: stop it first"
                )));
            }
            (ContainerAction::Remove, _) => {
                s.containers.remove(i);
                return Ok(());
            }
            (ContainerAction::Start | ContainerAction::Restart | ContainerAction::Unpause, _) => {
                ContainerState::Running
            }
            (ContainerAction::Stop | ContainerAction::Kill, _) => ContainerState::Exited,
            (ContainerAction::Pause, _) => ContainerState::Paused,
        };
        let c = &mut s.containers[i];
        c.status = next.label().to_owned();
        c.state = next;
        Ok(())
    }

    fn inspect_container(&self, id: &ContainerId) -> Result<ContainerDetails, RuntimeError> {
        let s = lock(&self.state);
        Self::reachable(&s)?;
        let c = s
            .containers
            .iter()
            .find(|c| &c.id == id || c.name == id.as_str())
            .ok_or_else(|| RuntimeError::NotFound(format!("No such container: {id}")))?;
        Ok(ContainerDetails {
            id: c.id.clone(),
            name: c.name.clone(),
            image: c.image.clone(),
            state: c.state.clone(),
            status: c.status.clone(),
            command: "nginx -g 'daemon off;'".into(),
            entrypoint: Some("/docker-entrypoint.sh".into()),
            working_dir: Some("/app".into()),
            env_vars: vec![
                (
                    "PATH".into(),
                    "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".into(),
                ),
                ("NGINX_VERSION".into(), "1.27.0".into()),
            ],
            mounts: vec![ContainerMount {
                mount_type: "volume".into(),
                source: "/var/lib/docker/volumes/html/_data".into(),
                destination: "/usr/share/nginx/html".into(),
                mode: "rw".into(),
                rw: true,
            }],
            ports: c.ports.clone(),
            ip_address: Some("172.17.0.2".into()),
            restart_policy: s
                .updates
                .get(c.id.as_str())
                .map_or_else(|| "unless-stopped".into(), |u| u.restart.to_string()),
            limits: s
                .updates
                .get(c.id.as_str())
                .map(|u| u.limits)
                .unwrap_or_default(),
            exit_diagnostics: if c.state == ContainerState::Exited {
                Some(ExitDiagnostics {
                    exit_code: 0,
                    oom_killed: false,
                    error_message: None,
                })
            } else {
                None
            },
            created_at: "2026-11-28T12:00:00Z".into(),
            raw_json: format!(r#"{{"Id": "{}", "Name": "/{}"}}"#, c.id.as_str(), c.name),
        })
    }

    fn create_container(&self, req: &ContainerCreateRequest) -> Result<ContainerId, RuntimeError> {
        let mut s = lock(&self.state);
        Self::reachable(&s)?;
        s.created.push(req.clone());
        let name = req.name.clone().unwrap_or_else(|| "new-container".into());
        let id_str = format!("cont_{}", s.containers.len() + 1);
        let id = ContainerId::new(id_str).unwrap();
        s.containers.push(Container {
            id: id.clone(),
            name,
            image: req.image.clone(),
            state: ContainerState::Created,
            status: "Created".into(),
            ports: Vec::new(),
            created_unix: 1732800000,
            compose_project: None,
        });
        Ok(id)
    }

    fn list_images(&self) -> Result<Vec<kai_domain::ContainerImage>, RuntimeError> {
        let s = lock(&self.state);
        Self::reachable(&s)?;
        Ok(s.images.clone().unwrap_or_else(default_images))
    }

    fn remove_image(&self, image: &ImageRef) -> Result<(), RuntimeError> {
        let mut s = lock(&self.state);
        Self::reachable(&s)?;
        if let Some(e) = s.fail_next.take() {
            return Err(e);
        }
        let mut images = s.images.take().unwrap_or_else(default_images);
        let before = images.len();
        images.retain(|i| {
            !(i.reference() == image.as_str()
                || i.id == image.as_str()
                || i.is_used_by(image.as_str()))
        });
        let gone = images.len() < before;
        s.images = Some(images);
        if gone {
            Ok(())
        } else {
            Err(RuntimeError::NotFound(format!("No such image: {image}")))
        }
    }

    fn logs(
        &self,
        id: &ContainerId,
        query: kai_domain::LogQuery,
    ) -> Result<Vec<kai_domain::LogLine>, RuntimeError> {
        let s = lock(&self.state);
        Self::reachable(&s)?;
        let c = s
            .containers
            .iter()
            .find(|c| &c.id == id || c.name == id.as_str())
            .ok_or_else(|| RuntimeError::NotFound(format!("No such container: {id}")))?;
        let lines = s.logs.get(&c.name).cloned().unwrap_or_default();
        let skip = lines.len().saturating_sub(query.tail);
        Ok(lines
            .into_iter()
            .skip(skip)
            .map(|text| kai_domain::LogLine {
                stream: if text.starts_with("error") {
                    kai_domain::LogStream::Stderr
                } else {
                    kai_domain::LogStream::Stdout
                },
                time: None,
                text,
            })
            .collect())
    }

    fn rename(&self, id: &ContainerId, name: &str) -> Result<(), RuntimeError> {
        let mut s = lock(&self.state);
        Self::reachable(&s)?;
        if let Some(e) = s.fail_next.take() {
            return Err(e);
        }
        if s.containers.iter().any(|c| c.name == name) {
            return Err(RuntimeError::Conflict(format!(
                "name {name} is already in use"
            )));
        }
        let c = s
            .containers
            .iter_mut()
            .find(|c| &c.id == id || c.name == id.as_str())
            .ok_or_else(|| RuntimeError::NotFound(format!("No such container: {id}")))?;
        let old = std::mem::replace(&mut c.name, name.to_owned());
        if let Some(lines) = s.logs.remove(&old) {
            s.logs.insert(name.to_owned(), lines);
        }
        Ok(())
    }

    fn update(
        &self,
        id: &ContainerId,
        update: &kai_domain::ContainerUpdate,
    ) -> Result<(), RuntimeError> {
        let mut s = lock(&self.state);
        Self::reachable(&s)?;
        if let Some(e) = s.fail_next.take() {
            return Err(e);
        }
        let key = s
            .containers
            .iter()
            .find(|c| &c.id == id || c.name == id.as_str())
            .map(|c| c.id.as_str().to_owned())
            .ok_or_else(|| RuntimeError::NotFound(format!("No such container: {id}")))?;
        s.updates.insert(key, *update);
        Ok(())
    }

    fn tag_image(&self, image: &ImageRef, repository: &str, tag: &str) -> Result<(), RuntimeError> {
        let mut s = lock(&self.state);
        Self::reachable(&s)?;
        if let Some(e) = s.fail_next.take() {
            return Err(e);
        }
        let mut images = s.images.take().unwrap_or_else(default_images);
        let source = images
            .iter()
            .find(|i| i.reference() == image.as_str() || i.id == image.as_str())
            .cloned();
        let Some(mut copy) = source else {
            s.images = Some(images);
            return Err(RuntimeError::NotFound(format!("No such image: {image}")));
        };
        copy.repository = repository.to_owned();
        copy.tag = tag.to_owned();
        images.push(copy);
        s.images = Some(images);
        Ok(())
    }
}

/// A volume named `name`, measured at `size` bytes, mounted by the
/// containers named in `users` (stopped ones).
pub fn volume(name: &str, size: Option<u64>, users: &[&str]) -> Volume {
    Volume {
        name: VolumeName::new(name).expect("test volume names are valid"),
        driver: "local".into(),
        mountpoint: format!("/var/lib/kiri/volumes/{name}"),
        created_at: "2026-11-01T00:00:00Z".into(),
        size_bytes: size,
        users: users
            .iter()
            .map(|u| VolumeUser {
                id: ContainerId::new(*u).expect("valid"),
                name: (*u).into(),
                running: false,
            })
            .collect(),
    }
}

#[derive(Debug, Default)]
struct VolumesState {
    volumes: Vec<Volume>,
    unreachable: bool,
    fail_next: Option<RuntimeError>,
}

/// An in-memory [`VolumePort`]. Removing a used volume is a conflict, as on
/// an engine; pruning removes the unused ones.
#[derive(Debug, Default)]
pub struct FakeVolumes {
    state: Mutex<VolumesState>,
}

impl FakeVolumes {
    pub fn with(volumes: Vec<Volume>) -> Self {
        Self {
            state: Mutex::new(VolumesState {
                volumes,
                ..Default::default()
            }),
        }
    }

    pub fn exists(&self, name: &str) -> bool {
        lock(&self.state)
            .volumes
            .iter()
            .any(|v| v.name.as_str() == name)
    }

    pub fn set_reachable(&self, reachable: bool) {
        lock(&self.state).unreachable = !reachable;
    }

    pub fn fail_next(&self, error: RuntimeError) {
        lock(&self.state).fail_next = Some(error);
    }

    fn guard(s: &mut VolumesState) -> Result<(), RuntimeError> {
        if s.unreachable {
            return Err(RuntimeError::Unreachable("fake engine is down".into()));
        }
        s.fail_next.take().map_or(Ok(()), Err)
    }
}

impl VolumePort for FakeVolumes {
    fn list_volumes(&self) -> Result<Vec<Volume>, RuntimeError> {
        let s = lock(&self.state);
        if s.unreachable {
            return Err(RuntimeError::Unreachable("fake engine is down".into()));
        }
        Ok(s.volumes.clone())
    }

    fn create_volume(&self, req: &VolumeCreateRequest) -> Result<Volume, RuntimeError> {
        let mut s = lock(&self.state);
        Self::guard(&mut s)?;
        let name = req.name.clone().map_or_else(
            || format!("{:0>64}", s.volumes.len() + 1),
            |n| n.to_string(),
        );
        let v = volume(&name, Some(0), &[]);
        s.volumes.push(v.clone());
        Ok(v)
    }

    fn remove_volume(&self, name: &VolumeName) -> Result<(), RuntimeError> {
        let mut s = lock(&self.state);
        Self::guard(&mut s)?;
        let i = s
            .volumes
            .iter()
            .position(|v| &v.name == name)
            .ok_or_else(|| RuntimeError::NotFound(format!("get {name}: no such volume")))?;
        if !s.volumes[i].users.is_empty() {
            return Err(RuntimeError::Conflict(format!(
                "remove {name}: volume is in use"
            )));
        }
        s.volumes.remove(i);
        Ok(())
    }

    fn prune_volumes(&self) -> Result<VolumePruneReport, RuntimeError> {
        let mut s = lock(&self.state);
        Self::guard(&mut s)?;
        let (gone, kept): (Vec<Volume>, Vec<Volume>) =
            s.volumes.drain(..).partition(Volume::is_orphaned);
        s.volumes = kept;
        Ok(VolumePruneReport {
            reclaimed_bytes: gone.iter().filter_map(|v| v.size_bytes).sum(),
            removed: gone.into_iter().map(|v| v.name.to_string()).collect(),
        })
    }
}

/// A network named `name` (also its ID), on `subnet`, with the containers
/// named in `members` attached.
pub fn network(name: &str, subnet: Option<&str>, members: &[&str]) -> Network {
    let subnet = subnet.map(|s| IpamSubnet::parse(s).expect("test subnets are valid"));
    Network {
        id: NetworkId::new(name).expect("test network names are valid"),
        name: name.into(),
        driver: NetworkDriver::parse(match name {
            "host" => "host",
            "none" => "null",
            _ => "bridge",
        }),
        gateway: None,
        subnet,
        internal: false,
        ipv6: false,
        members: members
            .iter()
            .map(|m| NetworkMember {
                container: ContainerId::new(*m).expect("valid"),
                name: (*m).into(),
                ipv4: None,
            })
            .collect(),
    }
}

#[derive(Debug, Default)]
struct NetworksState {
    networks: Vec<Network>,
    fail_next: Option<RuntimeError>,
}

/// An in-memory [`NetworkPort`].
#[derive(Debug, Default)]
pub struct FakeNetworks {
    state: Mutex<NetworksState>,
}

impl FakeNetworks {
    pub fn with(networks: Vec<Network>) -> Self {
        Self {
            state: Mutex::new(NetworksState {
                networks,
                fail_next: None,
            }),
        }
    }

    pub fn exists(&self, id_or_name: &str) -> bool {
        lock(&self.state)
            .networks
            .iter()
            .any(|n| n.id.as_str() == id_or_name || n.name == id_or_name)
    }

    pub fn member(&self, network: &str, container: &str) -> bool {
        lock(&self.state)
            .networks
            .iter()
            .any(|n| n.name == network && n.members.iter().any(|m| m.name == container))
    }

    pub fn fail_next(&self, error: RuntimeError) {
        lock(&self.state).fail_next = Some(error);
    }

    fn index(s: &NetworksState, id: &NetworkId) -> Result<usize, RuntimeError> {
        s.networks
            .iter()
            .position(|n| &n.id == id || n.name == id.as_str())
            .ok_or_else(|| RuntimeError::NotFound(format!("network {id} not found")))
    }
}

impl NetworkPort for FakeNetworks {
    fn list_networks(&self) -> Result<Vec<Network>, RuntimeError> {
        Ok(lock(&self.state).networks.clone())
    }

    fn create_network(&self, req: &NetworkCreateRequest) -> Result<NetworkId, RuntimeError> {
        let mut s = lock(&self.state);
        if let Some(e) = s.fail_next.take() {
            return Err(e);
        }
        let mut n = network(&req.name, None, &[]);
        n.subnet = req.subnet;
        n.gateway = req.gateway;
        n.internal = req.internal;
        s.networks.push(n);
        Ok(NetworkId::new(req.name.clone()).expect("validated"))
    }

    fn remove_network(&self, id: &NetworkId) -> Result<(), RuntimeError> {
        let mut s = lock(&self.state);
        if let Some(e) = s.fail_next.take() {
            return Err(e);
        }
        let i = Self::index(&s, id)?;
        s.networks.remove(i);
        Ok(())
    }

    fn connect_container(
        &self,
        network: &NetworkId,
        container: &ContainerId,
    ) -> Result<(), RuntimeError> {
        let mut s = lock(&self.state);
        if let Some(e) = s.fail_next.take() {
            return Err(e);
        }
        let i = Self::index(&s, network)?;
        s.networks[i].members.push(NetworkMember {
            container: container.clone(),
            name: container.to_string(),
            ipv4: None,
        });
        Ok(())
    }

    fn disconnect_container(
        &self,
        network: &NetworkId,
        container: &ContainerId,
    ) -> Result<(), RuntimeError> {
        let mut s = lock(&self.state);
        if let Some(e) = s.fail_next.take() {
            return Err(e);
        }
        let i = Self::index(&s, network)?;
        s.networks[i]
            .members
            .retain(|m| &m.container != container && m.name != container.as_str());
        Ok(())
    }
}

/// A [`PortProbe`] over a set of taken ports; everything else is free.
#[derive(Debug, Default)]
pub struct FakePortProbe {
    taken: Mutex<Vec<(u16, Option<PortOwner>)>>,
}

impl FakePortProbe {
    /// Marks `port` (TCP and UDP) as held by `owner`.
    pub fn take(&self, port: u16, owner: Option<PortOwner>) {
        lock(&self.taken).push((port, owner));
    }
}

impl PortProbe for FakePortProbe {
    fn probe(&self, port: u16, _protocol: Protocol) -> PortAvailability {
        match lock(&self.taken).iter().find(|(p, _)| *p == port) {
            Some((_, owner)) => PortAvailability::InUse(owner.clone()),
            None => PortAvailability::Free,
        }
    }
}

/// A scripted [`EngineEventSource`]: delivers the queued events, then ends
/// the stream (or fails it, when told to).
#[derive(Debug, Default)]
pub struct FakeEvents {
    queue: Mutex<VecDeque<EngineEvent>>,
    end_with: Mutex<Option<RuntimeError>>,
}

impl FakeEvents {
    pub fn push(&self, event: EngineEvent) {
        lock(&self.queue).push_back(event);
    }

    pub fn end_with_error(&self, error: RuntimeError) {
        *lock(&self.end_with) = Some(error);
    }
}

impl EngineEventSource for FakeEvents {
    fn follow(
        &self,
        on_event: &mut dyn FnMut(EngineEvent) -> ControlFlow<()>,
    ) -> Result<(), RuntimeError> {
        loop {
            let Some(event) = lock(&self.queue).pop_front() else {
                break;
            };
            if on_event(event).is_break() {
                return Ok(());
            }
        }
        lock(&self.end_with).take().map_or(Ok(()), Err)
    }
}

/// An [`EventPublisher`] that keeps what it is given.
#[derive(Debug, Default)]
pub struct RecordingPublisher {
    events: Mutex<Vec<DomainEvent>>,
}

impl RecordingPublisher {
    pub fn events(&self) -> Vec<DomainEvent> {
        lock(&self.events).clone()
    }
}

impl EventPublisher for RecordingPublisher {
    fn publish(&self, event: DomainEvent) {
        lock(&self.events).push(event);
    }
}

/// A [`Clock`] that always says the same time.
#[derive(Debug, Clone, Copy)]
pub struct FixedClock(pub SystemTime);

impl FixedClock {
    pub fn epoch() -> Self {
        Self(SystemTime::UNIX_EPOCH)
    }
}

impl Clock for FixedClock {
    fn now(&self) -> SystemTime {
        self.0
    }
}

/// An [`EngineLauncher`] that "starts" a [`FakeRuntime`] by making it
/// reachable, or fails as told. Counts its launches.
#[derive(Debug)]
pub struct FakeLauncher {
    starts: Option<Arc<FakeRuntime>>,
    failure: Option<String>,
    launches: Mutex<usize>,
}

impl FakeLauncher {
    pub fn starting(runtime: Arc<FakeRuntime>) -> Self {
        Self {
            starts: Some(runtime),
            failure: None,
            launches: Mutex::new(0),
        }
    }

    pub fn failing(reason: &str) -> Self {
        Self {
            starts: None,
            failure: Some(reason.to_owned()),
            launches: Mutex::new(0),
        }
    }

    pub fn launches(&self) -> usize {
        *lock(&self.launches)
    }
}

impl EngineLauncher for FakeLauncher {
    fn launch(&self) -> Result<(), RuntimeError> {
        *lock(&self.launches) += 1;
        if let Some(reason) = &self.failure {
            return Err(RuntimeError::Engine(reason.clone()));
        }
        if let Some(rt) = &self.starts {
            rt.set_reachable(true);
        }
        Ok(())
    }

    fn describe(&self) -> String {
        "fake engine".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> ContainerId {
        ContainerId::new(s).unwrap()
    }

    #[test]
    fn the_fake_engine_treats_repeat_actions_as_done_and_refuses_removing_active_ones() {
        let rt = FakeRuntime::with(vec![container("web", ContainerState::Running)]);
        rt.perform(&id("web"), ContainerAction::Start).unwrap();
        assert!(matches!(
            rt.perform(&id("web"), ContainerAction::Remove),
            Err(RuntimeError::Conflict(_))
        ));
        rt.perform(&id("web"), ContainerAction::Stop).unwrap();
        rt.perform(&id("web"), ContainerAction::Remove).unwrap();
        assert!(matches!(
            rt.perform(&id("web"), ContainerAction::Stop),
            Err(RuntimeError::NotFound(_))
        ));
    }

    #[test]
    fn scripted_event_streams_can_fail_at_the_end() {
        let ev = FakeEvents::default();
        ev.push(EngineEvent::Other {
            kind: "image".into(),
            action: "pull".into(),
        });
        ev.end_with_error(RuntimeError::Unreachable("gone".into()));
        let mut n = 0;
        assert!(
            ev.follow(&mut |_| {
                n += 1;
                ControlFlow::Continue(())
            })
            .is_err()
        );
        assert_eq!(n, 1);
    }
}
