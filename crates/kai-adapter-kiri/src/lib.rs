//! Kai's driven adapter for the Kiri engine.
//!
//! Implements the domain's [`ContainerRuntime`] and [`EngineEventSource`]
//! ports by speaking Docker's Engine API to Kiri's daemon over its Unix
//! socket — the same public interface the docker CLI, Compose and Kiri's own
//! window use. Nothing in Kiri's engine is modified or linked: the platform
//! stays a client, so the engine can be replaced by any Docker-compatible
//! one without touching the application or domain.
//!
//! Unix only for now (macOS, Linux, and Kiri inside WSL2). On Windows the
//! engine is reached through kiri-win's named pipe `\\.\pipe\kiri`; that
//! transport is planned in docs/ai-platform/IMPLEMENTATION_ROADMAP.md.

#![forbid(unsafe_code)]

#[cfg(unix)]
mod http;
#[cfg(unix)]
mod launcher;
#[cfg(unix)]
mod logs;
mod mapping;
mod resources;

#[cfg(unix)]
pub use launcher::KiriLauncher;
#[cfg(unix)]
pub use unix::KiriEngine;

#[cfg(unix)]
mod unix {
    use std::ops::ControlFlow;
    use std::path::{Path, PathBuf};

    use kai_domain::{
        Container, ContainerAction, ContainerCreateRequest, ContainerDetails, ContainerId,
        ContainerRuntime, EngineEvent, EngineEventSource, EngineInfo, ImageRef, Network,
        NetworkCreateRequest, NetworkId, NetworkPort, RuntimeError, Volume, VolumeCreateRequest,
        VolumeName, VolumePort, VolumePruneReport,
    };
    use serde_json::{Value, json};

    use crate::http::{self, Response};
    use crate::logs;
    use crate::mapping;
    use crate::resources;

    /// Where the Linux `kiri` system service listens (contrib/linux/kiri.service).
    const SERVICE_SOCKET: &str = "/run/kiri/docker.sock";

    /// The Kiri engine, at one socket.
    #[derive(Clone, Debug)]
    pub struct KiriEngine {
        socket: PathBuf,
    }

    impl KiriEngine {
        pub fn at(socket: impl Into<PathBuf>) -> Self {
            Self {
                socket: socket.into(),
            }
        }

        /// The socket Kiri's own tools use: `KIRI_SOCKET`, else the Linux
        /// service's socket when it exists, else `~/.kiri/run/docker.sock`.
        pub fn discover() -> Option<Self> {
            Self::discover_with(
                std::env::var_os("KIRI_SOCKET").map(PathBuf::from),
                std::env::var_os("HOME").map(PathBuf::from),
                Path::new(SERVICE_SOCKET).exists(),
            )
        }

        fn discover_with(
            env_socket: Option<PathBuf>,
            home: Option<PathBuf>,
            service_exists: bool,
        ) -> Option<Self> {
            if let Some(s) = env_socket {
                return Some(Self::at(s));
            }
            if cfg!(target_os = "linux") && service_exists {
                return Some(Self::at(SERVICE_SOCKET));
            }
            home.map(|h| Self::at(h.join(".kiri/run/docker.sock")))
        }

        pub fn socket(&self) -> &Path {
            &self.socket
        }

        fn call(&self, method: &str, path: &str) -> Result<Response, RuntimeError> {
            http::request(&self.socket, method, path).map_err(|e| self.io_error(e))
        }

        fn call_json(
            &self,
            method: &str,
            path: &str,
            body: &Value,
        ) -> Result<Response, RuntimeError> {
            http::request_with_body(
                &self.socket,
                method,
                path,
                "application/json",
                body.to_string().as_bytes(),
            )
            .map_err(|e| self.io_error(e))
        }

        fn get_json(&self, path: &str) -> Result<Value, RuntimeError> {
            Ok(Self::ok(self.call("GET", path)?)?.json())
        }

        fn io_error(&self, e: std::io::Error) -> RuntimeError {
            use std::io::ErrorKind::*;
            match e.kind() {
                NotFound | ConnectionRefused | PermissionDenied => {
                    RuntimeError::Unreachable(format!("{} ({e})", self.socket.display()))
                }
                _ => RuntimeError::Engine(format!("talking to the engine: {e}")),
            }
        }

        fn ok(r: Response) -> Result<Response, RuntimeError> {
            if (200..300).contains(&r.status) {
                Ok(r)
            } else {
                Err(mapping::status_error(r.status, r.message()))
            }
        }
    }

    impl ContainerRuntime for KiriEngine {
        fn engine_info(&self) -> Result<EngineInfo, RuntimeError> {
            mapping::engine_info(&Self::ok(self.call("GET", "/version")?)?.json())
        }

        fn list_containers(&self, include_stopped: bool) -> Result<Vec<Container>, RuntimeError> {
            let path = if include_stopped {
                "/containers/json?all=1"
            } else {
                "/containers/json"
            };
            mapping::containers(&Self::ok(self.call("GET", path)?)?.json())
        }

        fn container(&self, id: &ContainerId) -> Result<Option<Container>, RuntimeError> {
            // Inspect resolves a name or short ID to the full ID exactly
            // (the list's `name` filter is a regex, its `id` filter a prefix).
            let inspected = self.call("GET", &format!("/containers/{id}/json"))?;
            if inspected.status == 404 {
                return Ok(None);
            }
            let full = Self::ok(inspected)?.json()["Id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| RuntimeError::Engine("inspect answer has no Id".into()))?;
            let full = ContainerId::new(full).map_err(|e| RuntimeError::Engine(e.to_string()))?;
            // Hex only, so it needs no escaping inside the filter.
            let filter = format!("%7B%22id%22%3A%5B%22{full}%22%5D%7D");
            let listed = mapping::containers(
                &Self::ok(self.call("GET", &format!("/containers/json?all=1&filters={filter}"))?)?
                    .json(),
            )?;
            Ok(listed.into_iter().find(|c| c.id == full))
        }

        fn perform(&self, id: &ContainerId, action: ContainerAction) -> Result<(), RuntimeError> {
            let (method, path) = match action {
                // Never `force`: the application only removes stopped containers.
                ContainerAction::Remove => ("DELETE", format!("/containers/{id}")),
                a => ("POST", format!("/containers/{id}/{}", a.verb())),
            };
            let r = self.call(method, &path)?;
            // 304: already in the requested state, which is what was asked for.
            if r.status == 304 {
                Ok(())
            } else {
                Self::ok(r).map(|_| ())
            }
        }

        fn inspect_container(&self, id: &ContainerId) -> Result<ContainerDetails, RuntimeError> {
            let res = Self::ok(self.call("GET", &format!("/containers/{id}/json"))?)?;
            mapping::container_details(&res.json())
        }

        fn create_container(
            &self,
            req: &ContainerCreateRequest,
        ) -> Result<ContainerId, RuntimeError> {
            let mut body_map = serde_json::Map::new();
            body_map.insert("Image".into(), serde_json::Value::String(req.image.clone()));

            let env_vec: Vec<serde_json::Value> = req
                .env_vars
                .iter()
                .map(|(k, v)| serde_json::Value::String(format!("{k}={v}")))
                .collect();
            body_map.insert("Env".into(), serde_json::Value::Array(env_vec));

            let mut host_config = serde_json::Map::new();
            if req.init {
                host_config.insert("Init".into(), serde_json::Value::Bool(true));
            }
            if !req.sysctls.is_empty() {
                let mut sysctl_map = serde_json::Map::new();
                for (k, v) in &req.sysctls {
                    sysctl_map.insert(k.clone(), serde_json::Value::String(v.clone()));
                }
                host_config.insert("Sysctls".into(), serde_json::Value::Object(sysctl_map));
            }

            if !req.port_mappings.is_empty() {
                let mut port_bindings = serde_json::Map::new();
                for (host_port, container_port) in &req.port_mappings {
                    let container_key = format!("{container_port}/tcp");
                    let mut host_port_binding = serde_json::Map::new();
                    host_port_binding.insert(
                        "HostPort".into(),
                        serde_json::Value::String(host_port.to_string()),
                    );
                    port_bindings.insert(
                        container_key,
                        serde_json::Value::Array(vec![serde_json::Value::Object(
                            host_port_binding,
                        )]),
                    );
                }
                host_config.insert(
                    "PortBindings".into(),
                    serde_json::Value::Object(port_bindings),
                );
            }

            body_map.insert("HostConfig".into(), serde_json::Value::Object(host_config));

            let path = if let Some(name) = &req.name {
                format!("/containers/create?name={name}")
            } else {
                "/containers/create".to_string()
            };

            let body_bytes = serde_json::to_vec(&serde_json::Value::Object(body_map))
                .map_err(|e| RuntimeError::Engine(e.to_string()))?;

            let mut resp = http::request_with_body(
                &self.socket,
                "POST",
                &path,
                "application/json",
                &body_bytes,
            )
            .map_err(|e| self.io_error(e))?;

            // If the image is not found locally (404), pull the image from registry and retry create!
            if resp.status == 404 {
                let pull_path = format!("/images/create?fromImage={}", req.image);
                if let Ok(pull_resp) = self.call("POST", &pull_path) {
                    if pull_resp.status == 200 {
                        resp = http::request_with_body(
                            &self.socket,
                            "POST",
                            &path,
                            "application/json",
                            &body_bytes,
                        )
                        .map_err(|e| self.io_error(e))?;
                    }
                }
            }

            let res_json = Self::ok(resp)?.json();
            let id_str = res_json["Id"].as_str().ok_or_else(|| {
                RuntimeError::Engine("create container response missing Id".into())
            })?;
            let cid = ContainerId::new(id_str).map_err(|e| RuntimeError::Engine(e.to_string()))?;

            // Auto-start container on launch
            let _ = self.call("POST", &format!("/containers/{cid}/start"));

            Ok(cid)
        }

        fn list_images(&self) -> Result<Vec<kai_domain::ContainerImage>, RuntimeError> {
            resources::images(&self.get_json("/images/json")?)
        }

        fn remove_image(&self, image: &ImageRef) -> Result<(), RuntimeError> {
            // ImageRef's characters need no escaping in a path. Never `force`.
            Self::ok(self.call("DELETE", &format!("/images/{image}"))?).map(|_| ())
        }

        fn logs(
            &self,
            id: &ContainerId,
            query: kai_domain::LogQuery,
        ) -> Result<Vec<kai_domain::LogLine>, RuntimeError> {
            // ContainerId's characters need no escaping in a path.
            let path = format!(
                "/containers/{id}/logs?stdout=1&stderr=1&tail={}&timestamps={}",
                query.tail,
                u8::from(query.timestamps)
            );
            let r = Self::ok(self.call("GET", &path)?)?;
            let multiplexed = !r.content_type.contains("raw-stream");
            Ok(logs::lines(&r.body, multiplexed, query.timestamps))
        }

        fn rename(&self, id: &ContainerId, name: &str) -> Result<(), RuntimeError> {
            // The application checked `name` against the container-name rule:
            // nothing in it needs escaping in a query.
            Self::ok(self.call("POST", &format!("/containers/{id}/rename?name={name}"))?)
                .map(|_| ())
        }

        fn update(
            &self,
            id: &ContainerId,
            update: &kai_domain::ContainerUpdate,
        ) -> Result<(), RuntimeError> {
            let body = resources::update_body(update);
            Self::ok(self.call_json("POST", &format!("/containers/{id}/update"), &body)?)
                .map(|_| ())
        }

        fn tag_image(
            &self,
            image: &ImageRef,
            repository: &str,
            tag: &str,
        ) -> Result<(), RuntimeError> {
            // Both parts come from a checked ImageRef: path- and query-safe.
            Self::ok(self.call(
                "POST",
                &format!("/images/{image}/tag?repo={repository}&tag={tag}"),
            )?)
            .map(|_| ())
        }
    }

    impl VolumePort for KiriEngine {
        fn list_volumes(&self) -> Result<Vec<Volume>, RuntimeError> {
            let list = self.get_json("/volumes")?;
            // Sizes are measured in the VM: an engine that cannot say yet
            // answers -1, or fails, and the volumes are listed unsized.
            let df = self.get_json("/system/df").unwrap_or(Value::Null);
            let containers = self.get_json("/containers/json?all=1")?;
            resources::volumes(&list, &df, &containers)
        }

        fn create_volume(&self, req: &VolumeCreateRequest) -> Result<Volume, RuntimeError> {
            let mut body = json!({"Driver": req.driver.as_deref().unwrap_or("local")});
            if let Some(name) = &req.name {
                body["Name"] = name.as_str().into();
            }
            resources::volume(&Self::ok(self.call_json("POST", "/volumes/create", &body)?)?.json())
        }

        fn remove_volume(&self, name: &VolumeName) -> Result<(), RuntimeError> {
            Self::ok(self.call("DELETE", &format!("/volumes/{name}"))?).map(|_| ())
        }

        fn prune_volumes(&self) -> Result<VolumePruneReport, RuntimeError> {
            // `all`: named volumes too, not only anonymous ones (Docker API
            // 1.42 and later prune only anonymous volumes without it).
            let r = self.call(
                "POST",
                "/volumes/prune?filters=%7B%22all%22%3A%5B%22true%22%5D%7D",
            )?;
            Ok(resources::prune_report(&Self::ok(r)?.json()))
        }
    }

    impl NetworkPort for KiriEngine {
        fn list_networks(&self) -> Result<Vec<Network>, RuntimeError> {
            let list = self.get_json("/networks")?;
            let rows = list.as_array().ok_or_else(|| {
                RuntimeError::Engine("the engine answered an unreadable network list".into())
            })?;
            let mut out = Vec::with_capacity(rows.len());
            for row in rows {
                // The list carries no members; each network's inspect does.
                let id = NetworkId::new(row["Id"].as_str().unwrap_or_default()).map_err(|e| {
                    RuntimeError::Engine(format!("the engine listed a network with {e}"))
                })?;
                match self.get_json(&format!("/networks/{id}")) {
                    Ok(full) => out.push(resources::network(&full)?),
                    // Removed between the list and the inspect.
                    Err(RuntimeError::NotFound(_)) => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(out)
        }

        fn create_network(&self, req: &NetworkCreateRequest) -> Result<NetworkId, RuntimeError> {
            let r = Self::ok(self.call_json(
                "POST",
                "/networks/create",
                &resources::network_create_body(req),
            )?)?;
            NetworkId::new(r.json()["Id"].as_str().unwrap_or_default())
                .map_err(|e| RuntimeError::Engine(format!("the engine created a network with {e}")))
        }

        fn remove_network(&self, id: &NetworkId) -> Result<(), RuntimeError> {
            Self::ok(self.call("DELETE", &format!("/networks/{id}"))?).map(|_| ())
        }

        fn connect_container(
            &self,
            network: &NetworkId,
            container: &ContainerId,
        ) -> Result<(), RuntimeError> {
            let body = json!({"Container": container.as_str()});
            Self::ok(self.call_json("POST", &format!("/networks/{network}/connect"), &body)?)
                .map(|_| ())
        }

        fn disconnect_container(
            &self,
            network: &NetworkId,
            container: &ContainerId,
        ) -> Result<(), RuntimeError> {
            let body = json!({"Container": container.as_str(), "Force": false});
            Self::ok(self.call_json("POST", &format!("/networks/{network}/disconnect"), &body)?)
                .map(|_| ())
        }
    }

    impl EngineEventSource for KiriEngine {
        fn follow(
            &self,
            on_event: &mut dyn FnMut(EngineEvent) -> ControlFlow<()>,
        ) -> Result<(), RuntimeError> {
            let mut on_line = |line: &[u8]| match mapping::event(line) {
                Some(e) => on_event(e),
                None => ControlFlow::Continue(()),
            };
            match http::stream_lines(&self.socket, "/events", &mut on_line)
                .map_err(|e| self.io_error(e))?
            {
                None => Ok(()),
                Some(r) => Err(mapping::status_error(r.status, r.message())),
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixListener;
        use std::sync::{Arc, Mutex};
        use std::thread::JoinHandle;

        const ID: &str = "4f1c0a5e2b3d4c5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6";

        /// A fake engine on a real Unix socket: answers each connection with
        /// the next scripted response and records the request lines.
        struct Scripted {
            dir: PathBuf,
            seen: Arc<Mutex<Vec<String>>>,
            /// Each request's headers and body, in order.
            heads: Arc<Mutex<Vec<(String, String)>>>,
            server: Option<JoinHandle<()>>,
        }

        impl Scripted {
            fn new(responses: Vec<String>) -> Self {
                static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
                let dir = std::env::temp_dir().join(format!(
                    "kai-kiri-{}-{}",
                    std::process::id(),
                    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                ));
                std::fs::create_dir_all(&dir).unwrap();
                let listener = UnixListener::bind(dir.join("docker.sock")).unwrap();
                let seen = Arc::new(Mutex::new(Vec::new()));
                let heads = Arc::new(Mutex::new(Vec::new()));
                let log = seen.clone();
                let head_log = heads.clone();
                let server = std::thread::spawn(move || {
                    for response in responses {
                        let (conn, _) = listener.accept().unwrap();
                        let mut r = BufReader::new(conn.try_clone().unwrap());
                        let mut line = String::new();
                        r.read_line(&mut line).unwrap();
                        log.lock().unwrap().push(line.trim_end().to_owned());
                        let mut headers = String::new();
                        let mut len = 0usize;
                        loop {
                            let mut h = String::new();
                            if r.read_line(&mut h).unwrap() == 0 || h == "\r\n" {
                                break;
                            }
                            if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:")
                            {
                                len = v.trim().parse().unwrap_or(0);
                            }
                            headers.push_str(&h);
                        }
                        let mut body = vec![0; len];
                        std::io::Read::read_exact(&mut r, &mut body).unwrap();
                        head_log
                            .lock()
                            .unwrap()
                            .push((headers, String::from_utf8_lossy(&body).into_owned()));
                        let mut conn = conn;
                        conn.write_all(response.as_bytes()).unwrap();
                    }
                });
                Self {
                    dir,
                    seen,
                    heads,
                    server: Some(server),
                }
            }

            fn engine(&self) -> KiriEngine {
                KiriEngine::at(self.dir.join("docker.sock"))
            }

            fn requests(mut self) -> Vec<String> {
                self.server.take().unwrap().join().unwrap();
                self.seen.lock().unwrap().clone()
            }
        }

        impl Drop for Scripted {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.dir);
            }
        }

        fn json(status: &str, body: &str) -> String {
            format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
        }

        fn chunked(status: &str, chunks: &[&str]) -> String {
            let mut s = format!("HTTP/1.1 {status}\r\nTransfer-Encoding: chunked\r\n\r\n");
            for c in chunks {
                s.push_str(&format!("{:x}\r\n{c}\r\n", c.len()));
            }
            s + "0\r\n\r\n"
        }

        fn id(s: &str) -> ContainerId {
            ContainerId::new(s).unwrap()
        }

        #[test]
        fn lists_containers_including_stopped_ones() {
            let body = format!(
                r#"[{{"Id":"{ID}","Names":["/web"],"Image":"nginx","State":"exited","Status":"Exited (0)"}}]"#
            );
            let s = Scripted::new(vec![json("200 OK", &body)]);
            let list = s.engine().list_containers(true).unwrap();
            assert_eq!(list[0].name, "web");
            assert_eq!(s.requests(), ["GET /containers/json?all=1 HTTP/1.1"]);
        }

        #[test]
        fn reads_chunked_bodies() {
            let s = Scripted::new(vec![chunked(
                "200 OK",
                &[
                    r#"{"KiriVersion":"0.2.3","#,
                    r#""ApiVersion":"1.47","Os":"linux","Arch":"amd64"}"#,
                ],
            )]);
            assert_eq!(s.engine().engine_info().unwrap().engine_version, "0.2.3");
        }

        #[test]
        fn looks_a_container_up_by_name_through_inspect_then_the_exact_id() {
            let listed = format!(r#"[{{"Id":"{ID}","Names":["/web"],"State":"running"}}]"#);
            let s = Scripted::new(vec![
                json("200 OK", &format!(r#"{{"Id":"{ID}"}}"#)),
                json("200 OK", &listed),
            ]);
            let c = s.engine().container(&id("web")).unwrap().unwrap();
            assert_eq!(c.id.as_str(), ID);
            let reqs = s.requests();
            assert_eq!(reqs[0], "GET /containers/web/json HTTP/1.1");
            assert_eq!(
                reqs[1],
                format!(
                    "GET /containers/json?all=1&filters=%7B%22id%22%3A%5B%22{ID}%22%5D%7D HTTP/1.1"
                )
            );
        }

        #[test]
        fn a_missing_container_is_none_not_an_error() {
            let s = Scripted::new(vec![json(
                "404 Not Found",
                r#"{"message":"No such container: ghost"}"#,
            )]);
            assert_eq!(s.engine().container(&id("ghost")).unwrap(), None);
        }

        #[test]
        fn actions_use_dockers_endpoints_and_remove_never_forces() {
            let s = Scripted::new(vec![
                "HTTP/1.1 204 No Content\r\n\r\n".into(),
                "HTTP/1.1 204 No Content\r\n\r\n".into(),
                "HTTP/1.1 204 No Content\r\n\r\n".into(),
            ]);
            let e = s.engine();
            e.perform(&id("web"), ContainerAction::Stop).unwrap();
            e.perform(&id("web"), ContainerAction::Unpause).unwrap();
            e.perform(&id("web"), ContainerAction::Remove).unwrap();
            assert_eq!(
                s.requests(),
                [
                    "POST /containers/web/stop HTTP/1.1",
                    "POST /containers/web/unpause HTTP/1.1",
                    "DELETE /containers/web HTTP/1.1"
                ]
            );
        }

        #[test]
        fn already_in_that_state_is_success() {
            let s = Scripted::new(vec!["HTTP/1.1 304 Not Modified\r\n\r\n".into()]);
            s.engine()
                .perform(&id("web"), ContainerAction::Start)
                .unwrap();
        }

        #[test]
        fn engine_refusals_keep_the_engines_message() {
            let s = Scripted::new(vec![
                json(
                    "409 Conflict",
                    r#"{"message":"You cannot remove a running container"}"#,
                ),
                json(
                    "500 Internal Server Error",
                    r#"{"message":"port 80 is already in use"}"#,
                ),
            ]);
            let e = s.engine();
            assert_eq!(
                e.perform(&id("web"), ContainerAction::Remove),
                Err(RuntimeError::Conflict(
                    "You cannot remove a running container".into()
                ))
            );
            assert_eq!(
                e.perform(&id("web"), ContainerAction::Start),
                Err(RuntimeError::Engine("port 80 is already in use".into()))
            );
        }

        #[test]
        fn a_missing_socket_is_unreachable() {
            let e = KiriEngine::at("/nonexistent/kai-test/docker.sock");
            assert!(matches!(e.engine_info(), Err(RuntimeError::Unreachable(_))));
        }

        #[test]
        fn follows_events_across_chunk_boundaries_until_told_to_stop() {
            let a = format!(r#"{{"Type":"container","Action":"start","Actor":{{"ID":"{ID}"}}}}"#);
            let (first, second) = a.split_at(20);
            let s = Scripted::new(vec![chunked(
                "200 OK",
                &[
                    first,
                    &format!("{second}\n")[..],
                    "{\"Type\":\"image\",\"Action\":\"pull\"}\n",
                    "{\"Type\":\"volume\",\"Action\":\"create\"}\n",
                ],
            )]);
            let mut seen = Vec::new();
            s.engine()
                .follow(&mut |e| {
                    seen.push(e);
                    if seen.len() == 2 {
                        ControlFlow::Break(())
                    } else {
                        ControlFlow::Continue(())
                    }
                })
                .unwrap();
            assert_eq!(
                seen,
                [
                    EngineEvent::ContainerChanged {
                        id: id(ID),
                        action: "start".into()
                    },
                    EngineEvent::Other {
                        kind: "image".into(),
                        action: "pull".into()
                    }
                ]
            );
        }

        #[test]
        fn discovery_follows_kiris_own_order() {
            let home = Some(PathBuf::from("/home/me"));
            assert_eq!(
                KiriEngine::discover_with(Some("/tmp/x.sock".into()), home.clone(), true)
                    .unwrap()
                    .socket(),
                Path::new("/tmp/x.sock")
            );
            let expected = if cfg!(target_os = "linux") {
                SERVICE_SOCKET
            } else {
                "/home/me/.kiri/run/docker.sock"
            };
            assert_eq!(
                KiriEngine::discover_with(None, home.clone(), true)
                    .unwrap()
                    .socket(),
                Path::new(expected)
            );
            assert_eq!(
                KiriEngine::discover_with(None, home, false)
                    .unwrap()
                    .socket(),
                Path::new("/home/me/.kiri/run/docker.sock")
            );
            assert!(KiriEngine::discover_with(None, None, false).is_none());
        }

        const NO_CONTENT: &str = "HTTP/1.1 204 No Content\r\n\r\n";

        #[test]
        fn edits_send_what_the_engine_expects() {
            let s = Scripted::new(vec![
                NO_CONTENT.into(),
                json("200 OK", r#"{"Warnings":[]}"#),
                json("201 Created", ""),
            ]);
            let e = s.engine();
            let web = ContainerId::new("web").unwrap();
            e.rename(&web, "frontend").unwrap();
            let update = kai_domain::ContainerUpdate {
                restart: kai_domain::RestartPolicy::OnFailure { max_retries: 3 },
                limits: kai_domain::ResourceLimits {
                    memory_bytes: Some(512 << 20),
                    nano_cpus: None,
                },
            };
            e.update(&web, &update).unwrap();
            e.tag_image(&ImageRef::new("nginx:latest").unwrap(), "my/web", "v2")
                .unwrap();
            let bodies: Vec<String> = s
                .heads
                .lock()
                .unwrap()
                .iter()
                .map(|(_, b)| b.clone())
                .collect();
            assert_eq!(
                s.requests(),
                [
                    "POST /containers/web/rename?name=frontend HTTP/1.1",
                    "POST /containers/web/update HTTP/1.1",
                    "POST /images/nginx:latest/tag?repo=my/web&tag=v2 HTTP/1.1"
                ]
            );
            let body: Value = serde_json::from_str(&bodies[1]).unwrap();
            assert_eq!(body["RestartPolicy"]["Name"], "on-failure");
            assert_eq!(body["RestartPolicy"]["MaximumRetryCount"], 3);
            assert_eq!(body["Memory"], 512 << 20);
            assert!(
                body.get("NanoCpus").is_none(),
                "a limit not given stays as it is"
            );
        }

        #[test]
        fn logs_are_read_from_the_multiplexed_stream() {
            // Header: stream, three zero bytes, big-endian length (short texts: one byte).
            let frame = |stream: char, text: &str| {
                format!("{stream}\0\0\0\0\0\0{}{text}", text.len() as u8 as char)
            };
            let body = format!(
                "{}{}",
                frame('\u{1}', "2026-12-03T10:00:00.000000001Z up\n"),
                frame('\u{2}', "2026-12-03T10:00:01.000000001Z error: db\n")
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.docker.multiplexed-stream\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
                body.len()
            );
            let s = Scripted::new(vec![resp]);
            let lines = s
                .engine()
                .logs(
                    &ContainerId::new("web").unwrap(),
                    kai_domain::LogQuery::last(100),
                )
                .unwrap();
            assert_eq!(
                lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
                ["up", "error: db"]
            );
            assert_eq!(lines[1].stream, kai_domain::LogStream::Stderr);
            assert_eq!(
                s.requests(),
                ["GET /containers/web/logs?stdout=1&stderr=1&tail=100&timestamps=1 HTTP/1.1"]
            );
        }

        #[test]
        fn reads_are_background_requests_and_writes_are_not() {
            let s = Scripted::new(vec![json("200 OK", "[]"), NO_CONTENT.into()]);
            let e = s.engine();
            e.list_images().unwrap();
            e.remove_image(&ImageRef::new("redis:alpine").unwrap())
                .unwrap();
            let reqs_heads = {
                let heads = s.heads.clone();
                let _ = s.requests();
                heads.lock().unwrap().clone()
            };
            assert!(
                reqs_heads[0].0.contains("X-Kiri-Background: 1"),
                "{:?}",
                reqs_heads[0].0
            );
            assert!(
                !reqs_heads[1].0.contains("X-Kiri-Background"),
                "a removal is someone using the engine"
            );
        }

        #[test]
        fn images_are_removed_by_reference_without_force() {
            let s = Scripted::new(vec![NO_CONTENT.into()]);
            s.engine()
                .remove_image(&ImageRef::new("localhost:5000/app:1").unwrap())
                .unwrap();
            assert_eq!(
                s.requests(),
                ["DELETE /images/localhost:5000/app:1 HTTP/1.1"]
            );
        }

        #[test]
        fn volumes_are_listed_with_sizes_and_users() {
            let s = Scripted::new(vec![
                json(
                    "200 OK",
                    r#"{"Volumes":[{"Name":"pg-data","Driver":"local","Mountpoint":"/v"}]}"#,
                ),
                json(
                    "200 OK",
                    r#"{"Volumes":[{"Name":"pg-data","UsageData":{"Size":2048,"RefCount":1}}]}"#,
                ),
                json(
                    "200 OK",
                    &format!(
                        r#"[{{"Id":"{ID}","Names":["/db"],"State":"running","Mounts":[{{"Type":"volume","Name":"pg-data"}}]}}]"#
                    ),
                ),
            ]);
            let vols = s.engine().list_volumes().unwrap();
            assert_eq!(vols[0].size_bytes, Some(2048));
            assert_eq!(vols[0].users[0].name, "db");
            assert_eq!(
                s.requests(),
                [
                    "GET /volumes HTTP/1.1",
                    "GET /system/df HTTP/1.1",
                    "GET /containers/json?all=1 HTTP/1.1"
                ]
            );
        }

        #[test]
        fn a_failing_disk_usage_still_lists_volumes_unsized() {
            let s = Scripted::new(vec![
                json(
                    "200 OK",
                    r#"{"Volumes":[{"Name":"cache","Driver":"local"}]}"#,
                ),
                json("500 Internal Server Error", r#"{"message":"guest asleep"}"#),
                json("200 OK", "[]"),
            ]);
            let vols = s.engine().list_volumes().unwrap();
            assert_eq!(vols[0].size_bytes, None);
        }

        #[test]
        fn volumes_are_created_removed_and_pruned_through_dockers_endpoints() {
            let s = Scripted::new(vec![
                json(
                    "201 Created",
                    r#"{"Name":"cache","Driver":"local","Mountpoint":"/v/cache"}"#,
                ),
                NO_CONTENT.into(),
                json(
                    "200 OK",
                    r#"{"VolumesDeleted":["old"],"SpaceReclaimed":100}"#,
                ),
            ]);
            let e = s.engine();
            let req = VolumeCreateRequest {
                name: Some(VolumeName::new("cache").unwrap()),
                driver: None,
            };
            assert_eq!(e.create_volume(&req).unwrap().name.as_str(), "cache");
            e.remove_volume(&VolumeName::new("cache").unwrap()).unwrap();
            assert_eq!(e.prune_volumes().unwrap().removed, ["old"]);
            let heads = s.heads.clone();
            assert_eq!(
                s.requests(),
                [
                    "POST /volumes/create HTTP/1.1",
                    "DELETE /volumes/cache HTTP/1.1",
                    "POST /volumes/prune?filters=%7B%22all%22%3A%5B%22true%22%5D%7D HTTP/1.1"
                ]
            );
            let body: Value = serde_json::from_str(&heads.lock().unwrap()[0].1).unwrap();
            assert_eq!(body, json!({"Name": "cache", "Driver": "local"}));
        }

        #[test]
        fn networks_are_listed_by_inspecting_each_one() {
            let s = Scripted::new(vec![
                json(
                    "200 OK",
                    r#"[{"Id":"n1","Name":"app"},{"Id":"n2","Name":"gone"}]"#,
                ),
                json(
                    "200 OK",
                    &format!(
                        r#"{{"Id":"n1","Name":"app","Driver":"bridge","Containers":{{"{ID}":{{"Name":"web","IPv4Address":"172.22.1.2/24"}}}}}}"#
                    ),
                ),
                json("404 Not Found", r#"{"message":"network n2 not found"}"#),
            ]);
            let nets = s.engine().list_networks().unwrap();
            assert_eq!(
                nets.len(),
                1,
                "a network removed between list and inspect is skipped"
            );
            assert_eq!(nets[0].members[0].ipv4.as_deref(), Some("172.22.1.2/24"));
            assert_eq!(
                s.requests(),
                [
                    "GET /networks HTTP/1.1",
                    "GET /networks/n1 HTTP/1.1",
                    "GET /networks/n2 HTTP/1.1"
                ]
            );
        }

        #[test]
        fn networks_are_created_connected_and_removed() {
            let s = Scripted::new(vec![
                json("201 Created", r#"{"Id":"n9","Warning":""}"#),
                json("200 OK", ""),
                json("200 OK", ""),
                NO_CONTENT.into(),
            ]);
            let e = s.engine();
            let id = e
                .create_network(&NetworkCreateRequest {
                    name: "data".into(),
                    subnet: None,
                    gateway: None,
                    internal: false,
                })
                .unwrap();
            assert_eq!(id.as_str(), "n9");
            e.connect_container(&id, &ContainerId::new("web").unwrap())
                .unwrap();
            e.disconnect_container(&id, &ContainerId::new("web").unwrap())
                .unwrap();
            e.remove_network(&id).unwrap();
            let heads = s.heads.clone();
            assert_eq!(
                s.requests(),
                [
                    "POST /networks/create HTTP/1.1",
                    "POST /networks/n9/connect HTTP/1.1",
                    "POST /networks/n9/disconnect HTTP/1.1",
                    "DELETE /networks/n9 HTTP/1.1"
                ]
            );
            let connect: Value = serde_json::from_str(&heads.lock().unwrap()[1].1).unwrap();
            assert_eq!(connect, json!({"Container": "web"}));
        }

        #[test]
        fn a_refused_network_create_keeps_the_engines_message() {
            let s = Scripted::new(vec![json(
                "400 Bad Request",
                r#"{"message":"Kiri supports only bridge networks, not macvlan"}"#,
            )]);
            let err = s
                .engine()
                .create_network(&NetworkCreateRequest {
                    name: "x1".into(),
                    subnet: None,
                    gateway: None,
                    internal: false,
                })
                .unwrap_err();
            assert_eq!(
                err,
                RuntimeError::Rejected("Kiri supports only bridge networks, not macvlan".into())
            );
        }
    }
}
