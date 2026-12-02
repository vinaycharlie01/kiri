//! Creating a container: the form (Rune `TextEdit`s, so typing, selection,
//! clipboard and IME are `rune-edit`'s) and the flow, as a `rune::machine`.
//!
//! Submit checks the form, then the host ports it publishes (the port probe
//! is a job); a taken port stops the flow at a conflict, with the owning
//! process and a free port to switch to; then the container is created.

use kai_domain::{ContainerCreateRequest, ContainerId, PortConflict};
use rune::TextEdit;
use rune::machine::{Attempt, Effects, Seq};

/// A quick start: an image with the settings it needs to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Nginx,
    Redis,
    Postgres,
    Node,
}

impl Preset {
    pub const ALL: [Preset; 4] = [Self::Nginx, Self::Redis, Self::Postgres, Self::Node];

    pub fn label(self) -> &'static str {
        match self {
            Self::Nginx => "nginx",
            Self::Redis => "Redis",
            Self::Postgres => "Postgres",
            Self::Node => "Node",
        }
    }
}

/// The dialog's fields.
#[derive(Clone, Debug)]
pub struct CreateForm {
    pub image: TextEdit,
    pub name: TextEdit,
    pub host_port: TextEdit,
    pub container_port: TextEdit,
    /// `KEY=value`, one per line.
    pub env: TextEdit,
    /// Run an init process as PID 1 (reaps zombies, forwards signals).
    pub init: bool,
    pub preset: Option<Preset>,
}

impl Default for CreateForm {
    fn default() -> Self {
        Self::for_image("")
    }
}

impl CreateForm {
    /// An empty form with `image` filled in (Run on an image row).
    pub fn for_image(image: &str) -> Self {
        Self {
            image: crate::palette::focused(image),
            name: TextEdit::new(""),
            host_port: TextEdit::new(""),
            container_port: TextEdit::new(""),
            env: TextEdit::new(""),
            init: false,
            preset: None,
        }
    }

    pub fn apply(&mut self, preset: Preset) {
        let (image, name, host, container, env, init) = match preset {
            Preset::Nginx => ("nginx:latest", "web", "8080", "80", "", false),
            Preset::Redis => ("redis:7-alpine", "cache", "6379", "6379", "", false),
            Preset::Postgres => (
                "postgres:16-alpine",
                "db",
                "5432",
                "5432",
                "POSTGRES_PASSWORD=postgres",
                false,
            ),
            Preset::Node => (
                "node:22-alpine",
                "app",
                "3000",
                "3000",
                "NODE_ENV=development",
                true,
            ),
        };
        *self = Self {
            image: TextEdit::new(image),
            name: TextEdit::new(name),
            host_port: TextEdit::new(host),
            container_port: TextEdit::new(container),
            env: TextEdit::new(env),
            init,
            preset: Some(preset),
        };
    }

    /// What the form asks for, or the first thing wrong with it.
    pub fn request(&self) -> Result<ContainerCreateRequest, String> {
        let image = self.image.text.trim();
        if image.is_empty() {
            return Err("Name an image to run, such as nginx:latest".into());
        }
        let name = match self.name.text.trim() {
            "" => None,
            n => Some(ContainerId::new(n).map_err(|_| format!("{n:?} cannot be a container name: use letters, digits, '.', '_' and '-'"))?.as_str().to_owned()),
        };
        let port = |label: &str, v: &str| -> Result<u16, String> {
            v.parse::<u16>()
                .ok()
                .filter(|p| *p > 0)
                .ok_or_else(|| format!("{label} {v:?} is not a port (1–65535)"))
        };
        let port_mappings = match (self.host_port.text.trim(), self.container_port.text.trim()) {
            ("", "") => Vec::new(),
            (h, "") if !h.is_empty() => {
                return Err("Say which container port the host port leads to".into());
            }
            ("", _) => return Err("Say which host port publishes the container port".into()),
            (h, c) => vec![(port("Host port", h)?, port("Container port", c)?)],
        };
        let mut env_vars = Vec::new();
        for (i, line) in self.env.text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            match line.split_once('=') {
                Some((k, v)) if !k.trim().is_empty() && !k.contains(char::is_whitespace) => {
                    env_vars.push((k.trim().to_owned(), v.to_owned()))
                }
                _ => return Err(format!("Environment line {} is not KEY=value", i + 1)),
            }
        }
        let sysctls = if self.preset == Some(Preset::Redis) && image.starts_with("redis") {
            vec![("net.core.somaxconn".to_owned(), "511".to_owned())]
        } else {
            Vec::new()
        };
        Ok(ContainerCreateRequest {
            image: image.to_owned(),
            name,
            port_mappings,
            env_vars,
            sysctls,
            init: self.init,
        })
    }
}

/// Where the dialog is.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Create {
    #[default]
    Closed,
    Editing {
        error: Option<String>,
    },
    /// The host ports are being probed.
    Checking {
        attempt: Attempt,
        request: ContainerCreateRequest,
    },
    /// Some host ports are taken.
    Conflict {
        request: ContainerCreateRequest,
        conflicts: Vec<PortConflict>,
    },
    Creating {
        attempt: Attempt,
    },
}

impl Create {
    pub fn is_open(&self) -> bool {
        *self != Self::Closed
    }

    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Checking { .. } | Self::Creating { .. })
    }

    pub fn can_remap(&self) -> bool {
        matches!(self, Self::Conflict { conflicts, .. } if conflicts.iter().all(|c| c.suggestion.is_some()))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CreateEvent {
    Open,
    /// Submit, with the form's verdict.
    Submit(Result<ContainerCreateRequest, String>),
    Checked {
        attempt: Attempt,
        conflicts: Vec<PortConflict>,
    },
    /// Use the suggested free ports.
    Remap,
    /// Back to the form from a conflict.
    Back,
    Created {
        attempt: Attempt,
        result: Result<String, String>,
    },
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CreateEffect {
    Check(Attempt, ContainerCreateRequest),
    Create(Attempt, ContainerCreateRequest),
    Done(String),
    /// Closes the form's data too: the next Create starts fresh.
    Reset,
}

pub fn step(seq: &mut Seq, flow: &mut Create, event: CreateEvent) -> Effects<CreateEffect> {
    match (std::mem::take(flow), event) {
        (Create::Closed, CreateEvent::Open) => {
            *flow = Create::Editing { error: None };
            Effects::none()
        }
        (Create::Editing { .. }, CreateEvent::Submit(Err(error))) => {
            *flow = Create::Editing { error: Some(error) };
            Effects::none()
        }
        (Create::Editing { .. }, CreateEvent::Submit(Ok(request))) => {
            let attempt = seq.next();
            if request.port_mappings.is_empty() {
                *flow = Create::Creating { attempt };
                Effects::one(CreateEffect::Create(attempt, request))
            } else {
                *flow = Create::Checking {
                    attempt,
                    request: request.clone(),
                };
                Effects::one(CreateEffect::Check(attempt, request))
            }
        }
        (
            Create::Checking { attempt, request },
            CreateEvent::Checked {
                attempt: a,
                conflicts,
            },
        ) if a == attempt => {
            if conflicts.is_empty() {
                let attempt = seq.next();
                *flow = Create::Creating { attempt };
                Effects::one(CreateEffect::Create(attempt, request))
            } else {
                *flow = Create::Conflict { request, conflicts };
                Effects::none()
            }
        }
        (Create::Conflict { request, conflicts }, CreateEvent::Remap)
            if conflicts.iter().all(|c| c.suggestion.is_some()) =>
        {
            let request = kai_application::PortCheckService::remap(&request, &conflicts);
            let attempt = seq.next();
            *flow = Create::Creating { attempt };
            Effects::one(CreateEffect::Create(attempt, request))
        }
        (Create::Conflict { .. }, CreateEvent::Back) => {
            *flow = Create::Editing { error: None };
            Effects::none()
        }
        (Create::Creating { attempt }, CreateEvent::Created { attempt: a, result })
            if a == attempt =>
        {
            match result {
                Ok(done) => {
                    *flow = Create::Closed;
                    let mut e = Effects::one(CreateEffect::Done(done));
                    e.push(CreateEffect::Reset);
                    e
                }
                Err(error) => {
                    *flow = Create::Editing { error: Some(error) };
                    Effects::none()
                }
            }
        }
        // Closing is refused while the engine works: its answer still lands.
        (busy @ (Create::Checking { .. } | Create::Creating { .. }), CreateEvent::Close) => {
            *flow = busy;
            Effects::none()
        }
        (_, CreateEvent::Close) => {
            *flow = Create::Closed;
            Effects::none()
        }
        // Anything else (a stale answer, a double submit) changes nothing.
        (state, _) => {
            *flow = state;
            Effects::none()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kai_domain::{PortOwner, Protocol};

    fn form(image: &str, host: &str, container: &str, env: &str) -> CreateForm {
        let mut f = CreateForm::for_image(image);
        f.host_port = TextEdit::new(host);
        f.container_port = TextEdit::new(container);
        f.env = TextEdit::new(env);
        f
    }

    fn all(e: Effects<CreateEffect>) -> Vec<CreateEffect> {
        e.into_iter().collect()
    }

    fn conflict(port: u16, suggestion: Option<u16>) -> PortConflict {
        PortConflict {
            host_port: port,
            container_port: 80,
            protocol: Protocol::Tcp,
            owner: Some(PortOwner {
                pid: 7,
                process: "nginx".into(),
            }),
            suggestion,
        }
    }

    #[test]
    fn the_form_becomes_a_request() {
        let r = form("nginx", "8080", "80", "A=1\n\n# note\nB=two words")
            .request()
            .unwrap();
        assert_eq!(r.image, "nginx");
        assert_eq!(r.port_mappings, [(8080, 80)]);
        assert_eq!(
            r.env_vars,
            [("A".into(), "1".into()), ("B".into(), "two words".into())]
        );
        assert_eq!(r.name, None);
    }

    #[test]
    fn the_form_says_what_is_wrong() {
        assert!(
            form("", "", "", "")
                .request()
                .unwrap_err()
                .contains("image")
        );
        assert!(
            form("nginx", "8080", "", "")
                .request()
                .unwrap_err()
                .contains("container port")
        );
        assert!(
            form("nginx", "", "80", "")
                .request()
                .unwrap_err()
                .contains("host port")
        );
        assert!(
            form("nginx", "99999", "80", "")
                .request()
                .unwrap_err()
                .contains("not a port")
        );
        assert!(
            form("nginx", "", "", "no equals")
                .request()
                .unwrap_err()
                .contains("line 1")
        );
        let mut bad = form("nginx", "", "", "");
        bad.name = TextEdit::new("a/b");
        assert!(bad.request().unwrap_err().contains("container name"));
    }

    #[test]
    fn presets_fill_the_form() {
        let mut f = CreateForm::default();
        f.apply(Preset::Node);
        let r = f.request().unwrap();
        assert_eq!(
            (r.image.as_str(), r.init, r.port_mappings.as_slice()),
            ("node:22-alpine", true, &[(3000, 3000)][..])
        );
        f.apply(Preset::Redis);
        assert!(!f.request().unwrap().sysctls.is_empty());
    }

    #[test]
    fn without_ports_it_creates_at_once() {
        let (mut seq, mut flow) = (Seq::default(), Create::default());
        step(&mut seq, &mut flow, CreateEvent::Open);
        let e = all(step(
            &mut seq,
            &mut flow,
            CreateEvent::Submit(form("nginx", "", "", "").request()),
        ));
        assert!(matches!(e[..], [CreateEffect::Create(..)]), "{e:?}");
    }

    #[test]
    fn taken_ports_stop_at_a_conflict_and_remap_to_free_ones() {
        let (mut seq, mut flow) = (Seq::default(), Create::default());
        step(&mut seq, &mut flow, CreateEvent::Open);
        let e = all(step(
            &mut seq,
            &mut flow,
            CreateEvent::Submit(form("nginx", "8080", "80", "").request()),
        ));
        let [CreateEffect::Check(a, _)] = e[..] else {
            panic!("{e:?}")
        };
        step(
            &mut seq,
            &mut flow,
            CreateEvent::Checked {
                attempt: a,
                conflicts: vec![conflict(8080, Some(8081))],
            },
        );
        assert!(flow.can_remap());
        let e = all(step(&mut seq, &mut flow, CreateEvent::Remap));
        let [CreateEffect::Create(_, ref r)] = e[..] else {
            panic!("{e:?}")
        };
        assert_eq!(r.port_mappings, [(8081, 80)]);
    }

    #[test]
    fn a_conflict_without_a_free_port_can_only_go_back() {
        let (mut seq, mut flow) = (Seq::default(), Create::default());
        step(&mut seq, &mut flow, CreateEvent::Open);
        let e = all(step(
            &mut seq,
            &mut flow,
            CreateEvent::Submit(form("nginx", "8080", "80", "").request()),
        ));
        let [CreateEffect::Check(a, _)] = e[..] else {
            panic!()
        };
        step(
            &mut seq,
            &mut flow,
            CreateEvent::Checked {
                attempt: a,
                conflicts: vec![conflict(8080, None)],
            },
        );
        assert!(all(step(&mut seq, &mut flow, CreateEvent::Remap)).is_empty());
        step(&mut seq, &mut flow, CreateEvent::Back);
        assert_eq!(flow, Create::Editing { error: None });
    }

    #[test]
    fn a_failed_create_returns_to_the_form_with_the_reason() {
        let (mut seq, mut flow) = (Seq::default(), Create::default());
        step(&mut seq, &mut flow, CreateEvent::Open);
        let e = all(step(
            &mut seq,
            &mut flow,
            CreateEvent::Submit(form("nginx", "", "", "").request()),
        ));
        let [CreateEffect::Create(a, _)] = e[..] else {
            panic!()
        };
        assert!(all(step(&mut seq, &mut flow, CreateEvent::Close)).is_empty());
        assert!(flow.is_busy(), "closing waits for the engine");
        step(
            &mut seq,
            &mut flow,
            CreateEvent::Created {
                attempt: a,
                result: Err("no such image".into()),
            },
        );
        assert_eq!(
            flow,
            Create::Editing {
                error: Some("no such image".into())
            }
        );
    }

    #[test]
    fn a_stale_answer_changes_nothing() {
        let (mut seq, mut flow) = (Seq::default(), Create::default());
        step(&mut seq, &mut flow, CreateEvent::Open);
        step(
            &mut seq,
            &mut flow,
            CreateEvent::Submit(form("nginx", "", "", "").request()),
        );
        let before = flow.clone();
        step(
            &mut seq,
            &mut flow,
            CreateEvent::Created {
                attempt: Attempt(999),
                result: Ok("x".into()),
            },
        );
        assert_eq!(flow, before);
    }
}
