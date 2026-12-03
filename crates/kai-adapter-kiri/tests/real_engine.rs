//! The adapter against a real Kiri daemon. Opt-in, so ordinary `cargo test`
//! needs no engine:
//!
//!   KAI_TEST_KIRI_SOCKET=$HOME/.kiri/run/docker.sock cargo test -p kai-adapter-kiri --test real_engine
//!
//! The lifecycle test also needs an image already present in the engine, and
//! a host that can run containers (on Linux: cgroup v2):
//!
//!   KAI_TEST_KIRI_IMAGE=alpine:3.21 …
//!
//! Every test cleans up what it creates. Without the variables each test
//! returns early and passes vacuously; the README of this crate says so.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::ops::ControlFlow;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use kai_adapter_kiri::KiriEngine;
use kai_application::{AppError, ContainerActionRequest, ContainerService};
use kai_domain::{
    Clock, ContainerAction, ContainerId, ContainerRuntime, ContainerState, DomainEvent,
    EngineEvent, EngineEventSource, EventPublisher, RuntimeError,
};

fn socket() -> Option<PathBuf> {
    std::env::var_os("KAI_TEST_KIRI_SOCKET").map(PathBuf::from)
}

/// A raw API call, for test setup the ports deliberately do not offer.
fn raw(sock: &PathBuf, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = UnixStream::connect(sock).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    write!(s, "{method} {path} HTTP/1.1\r\nHost: kiri\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut r = BufReader::new(s);
    let mut line = String::new();
    r.read_line(&mut line).unwrap();
    let status = line.split_whitespace().nth(1).unwrap().parse().unwrap();
    let mut rest = String::new();
    let _ = r.read_to_string(&mut rest);
    (status, rest)
}

#[test]
fn reports_the_engine() {
    let Some(sock) = socket() else { return };
    let info = KiriEngine::at(sock).engine_info().unwrap();
    assert!(!info.api_version.is_empty(), "{info:?}");
}

#[test]
fn lists_containers() {
    let Some(sock) = socket() else { return };
    KiriEngine::at(sock).list_containers(true).unwrap();
}

#[test]
fn an_unknown_container_is_none_and_acting_on_it_is_not_found() {
    let Some(sock) = socket() else { return };
    let e = KiriEngine::at(sock);
    let ghost = ContainerId::new("kai-test-no-such-container").unwrap();
    assert_eq!(e.container(&ghost).unwrap(), None);
    assert!(matches!(
        e.perform(&ghost, ContainerAction::Start),
        Err(RuntimeError::NotFound(_))
    ));
}

#[test]
fn follows_the_engines_event_stream() {
    let Some(sock) = socket() else { return };
    let _turn = VOLUMES.lock().unwrap_or_else(|e| e.into_inner());
    let name = format!("kai-test-vol-{}", std::process::id());
    let (s2, n2) = (sock.clone(), name.clone());
    // Make something happen once the stream is open.
    let poke = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        let (status, body) = raw(
            &s2,
            "POST",
            "/volumes/create",
            &format!(r#"{{"Name":"{n2}"}}"#),
        );
        assert_eq!(status, 201, "{body}");
    });
    let mut seen = None;
    KiriEngine::at(&sock)
        .follow(&mut |e| match e {
            EngineEvent::Other { kind, action } if kind == "volume" => {
                seen = Some(action);
                ControlFlow::Break(())
            }
            _ => ControlFlow::Continue(()),
        })
        .unwrap();
    poke.join().unwrap();
    raw(&sock, "DELETE", &format!("/volumes/{name}"), "");
    assert_eq!(seen.as_deref(), Some("create"));
}

struct Collect(std::sync::Mutex<Vec<DomainEvent>>);
impl EventPublisher for Collect {
    fn publish(&self, e: DomainEvent) {
        self.0.lock().unwrap().push(e);
    }
}
struct Now;
impl Clock for Now {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

#[test]
fn drives_a_containers_whole_lifecycle_through_the_application() {
    let (Some(sock), Some(image)) = (socket(), std::env::var("KAI_TEST_KIRI_IMAGE").ok()) else {
        return;
    };
    let name = format!("kai-test-life-{}", std::process::id());
    let (status, body) = raw(
        &sock,
        "POST",
        &format!("/containers/create?name={name}"),
        &format!(r#"{{"Image":"{image}","Cmd":["sleep","300"]}}"#),
    );
    assert_eq!(status, 201, "create: {body}");

    let engine = Arc::new(KiriEngine::at(&sock));
    let published = Arc::new(Collect(Default::default()));
    let service = ContainerService::new(
        engine.clone(),
        engine.clone(),
        published.clone(),
        Arc::new(Now),
    );
    let id = ContainerId::new(name.clone()).unwrap();
    let act = |action, confirmed| {
        service.perform_action(ContainerActionRequest {
            id: id.clone(),
            action,
            confirmed,
        })
    };
    let state = || engine.container(&id).unwrap().map(|c| c.state);

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        assert_eq!(state(), Some(ContainerState::Created));
        act(ContainerAction::Start, false).unwrap();
        assert_eq!(state(), Some(ContainerState::Running));
        assert!(
            matches!(
                act(ContainerAction::Remove, true),
                Err(AppError::NotAllowed(_))
            ),
            "a running container must not be removed"
        );
        act(ContainerAction::Pause, false).unwrap();
        assert_eq!(state(), Some(ContainerState::Paused));
        act(ContainerAction::Unpause, false).unwrap();
        act(ContainerAction::Restart, false).unwrap();
        assert_eq!(state(), Some(ContainerState::Running));
        act(ContainerAction::Stop, false).unwrap();
        assert_eq!(state(), Some(ContainerState::Exited));
        assert!(matches!(
            act(ContainerAction::Remove, false),
            Err(AppError::ConfirmationRequired { .. })
        ));
        act(ContainerAction::Remove, true).unwrap();
        assert_eq!(state(), None);
        assert_eq!(
            published
                .0
                .lock()
                .unwrap()
                .iter()
                .filter(|e| matches!(e, DomainEvent::ContainerActionPerformed { .. }))
                .count(),
            7
        );
    }));
    raw(&sock, "DELETE", &format!("/containers/{name}?force=1"), "");
    if let Err(p) = result {
        std::panic::resume_unwind(p);
    }
}

/// Volume tests take turns: pruning removes every unused volume, including
/// one another test has just created.
static VOLUMES: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A name for this test run's own objects, cleaned up at the end.
fn unique(prefix: &str) -> String {
    format!("kai-test-{prefix}-{}", std::process::id())
}

#[test]
fn creates_lists_and_removes_a_volume() {
    use kai_domain::{VolumeCreateRequest, VolumeName, VolumePort};
    let Some(sock) = socket() else { return };
    let _turn = VOLUMES.lock().unwrap_or_else(|e| e.into_inner());
    let e = KiriEngine::at(&sock);
    let name = VolumeName::new(unique("volume")).unwrap();
    let created = e
        .create_volume(&VolumeCreateRequest {
            name: Some(name.clone()),
            driver: None,
        })
        .unwrap();
    assert_eq!(created.name, name);
    let listed = e.list_volumes().unwrap();
    let mine = listed
        .iter()
        .find(|v| v.name == name)
        .expect("the new volume is listed");
    assert!(mine.is_orphaned());
    e.remove_volume(&name).unwrap();
    assert!(!e.list_volumes().unwrap().iter().any(|v| v.name == name));
}

#[test]
fn prune_reports_what_it_removed() {
    use kai_domain::{VolumeCreateRequest, VolumeName, VolumePort};
    let Some(sock) = socket() else { return };
    // Only on an engine with no other unused volumes: pruning is global.
    if std::env::var_os("KAI_TEST_KIRI_PRUNE").is_none() {
        return;
    }
    let _turn = VOLUMES.lock().unwrap_or_else(|e| e.into_inner());
    let e = KiriEngine::at(&sock);
    let name = VolumeName::new(unique("prune")).unwrap();
    e.create_volume(&VolumeCreateRequest {
        name: Some(name.clone()),
        driver: None,
    })
    .unwrap();
    let report = e.prune_volumes().unwrap();
    assert!(
        report.removed.iter().any(|r| r == name.as_str()),
        "{report:?}"
    );
}

#[test]
fn creates_lists_and_removes_a_network() {
    use kai_domain::{IpamSubnet, NetworkCreateRequest, NetworkPort};
    let Some(sock) = socket() else { return };
    let e = KiriEngine::at(&sock);
    let name = unique("net");
    let req = NetworkCreateRequest {
        name: name.clone(),
        subnet: Some(IpamSubnet::parse("10.231.7.0/24").unwrap()),
        gateway: Some("10.231.7.1".parse().unwrap()),
        internal: false,
    };
    let id = e.create_network(&req).unwrap();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let nets = e.list_networks().unwrap();
        let mine = nets
            .iter()
            .find(|n| n.name == name)
            .expect("the new network is listed");
        assert_eq!(
            mine.subnet.map(|s| s.to_string()).as_deref(),
            Some("10.231.7.0/24")
        );
        assert_eq!(
            mine.gateway.map(|g| g.to_string()).as_deref(),
            Some("10.231.7.1")
        );
        assert!(
            nets.iter().any(|n| n.name == "bridge"),
            "the built-in bridge is listed"
        );
    }));
    e.remove_network(&id).unwrap();
    if let Err(p) = result {
        std::panic::resume_unwind(p);
    }
    assert!(!e.list_networks().unwrap().iter().any(|n| n.name == name));
}

/// A one-file tar (ustar): just enough to import a tiny image, so the edit
/// tests need no registry.
fn tiny_rootfs() -> Vec<u8> {
    let data = b"hello from kai\n";
    let mut h = [0u8; 512];
    h[..5].copy_from_slice(b"hello");
    h[100..108].copy_from_slice(b"0000644\0");
    h[108..116].copy_from_slice(b"0000000\0");
    h[116..124].copy_from_slice(b"0000000\0");
    h[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
    h[136..148].copy_from_slice(b"00000000000\0");
    h[148..156].copy_from_slice(b"        ");
    h[156] = b'0';
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    let sum: u32 = h.iter().map(|b| u32::from(*b)).sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut tar = h.to_vec();
    tar.extend_from_slice(data);
    tar.resize(512 + 512, 0);
    tar.extend_from_slice(&[0u8; 1024]);
    tar
}

fn import(sock: &PathBuf, repo: &str) {
    let tar = tiny_rootfs();
    let mut s = UnixStream::connect(sock).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    write!(s, "POST /images/create?fromSrc=-&repo={repo}&tag=1 HTTP/1.1\r\nHost: kiri\r\nConnection: close\r\nContent-Type: application/x-tar\r\nContent-Length: {}\r\n\r\n", tar.len()).unwrap();
    s.write_all(&tar).unwrap();
    let mut out = String::new();
    let _ = BufReader::new(s).read_to_string(&mut out);
    assert!(out.starts_with("HTTP/1.1 200"), "import failed: {out}");
}

/// Container rename, restart policy and limits, image tag and logs, through
/// the application, on a container that is created but never started (so
/// any host can run it).
#[test]
fn renames_updates_tags_and_reads_logs() {
    let Some(sock) = socket() else { return };
    let repo = unique("kai-edit");
    import(&sock, &repo);
    let engine = Arc::new(KiriEngine::at(sock.clone()));
    let service = ContainerService::new(
        engine.clone(),
        engine.clone(),
        Arc::new(Collect(Default::default())),
        Arc::new(Now),
    );
    let name = unique("edit");
    let body = format!(r#"{{"Image":"{repo}:1","Cmd":["/hello"]}}"#);
    let (status, _) = raw(
        &sock,
        "POST",
        &format!("/containers/create?name={name}"),
        &body,
    );
    assert_eq!(status, 201);
    let id = ContainerId::new(name.clone()).unwrap();

    let renamed = format!("{name}-2");
    service.rename_container(&id, &renamed).unwrap();
    let id = ContainerId::new(renamed.clone()).unwrap();
    assert_eq!(engine.container(&id).unwrap().unwrap().name, renamed);

    let update = kai_domain::ContainerUpdate {
        restart: kai_domain::RestartPolicy::OnFailure { max_retries: 2 },
        limits: kai_domain::ResourceLimits {
            memory_bytes: Some(256 << 20),
            nano_cpus: Some(500_000_000),
        },
    };
    service.update_container(&id, update).unwrap();
    let d = engine.inspect_container(&id).unwrap();
    assert_eq!(d.restart_policy, "on-failure:2");
    assert_eq!(d.limits, update.limits);

    assert!(
        service
            .logs(&id, kai_domain::LogQuery::default())
            .unwrap()
            .is_empty(),
        "never started: no lines"
    );

    let image = kai_domain::ImageRef::new(format!("{repo}:1")).unwrap();
    let tagged = service
        .tag_image(&image, &format!("{repo}-copy:v2"))
        .unwrap();
    assert!(
        engine
            .list_images()
            .unwrap()
            .iter()
            .any(|i| i.reference() == tagged.as_str())
    );

    raw(&sock, "DELETE", &format!("/containers/{renamed}"), "");
    raw(&sock, "DELETE", &format!("/images/{tagged}"), "");
    raw(&sock, "DELETE", &format!("/images/{repo}:1"), "");
}
