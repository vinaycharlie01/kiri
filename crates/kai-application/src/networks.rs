//! Network use cases: ListNetworks, CreateNetwork, RemoveNetwork,
//! ConnectContainer and DisconnectContainer.

use std::sync::Arc;

use kai_domain::{
    Clock, ContainerId, DomainEvent, EventPublisher, Network, NetworkCreateRequest, NetworkId,
    NetworkPort, ResourceKind, RuntimeError,
};

use crate::AppError;

/// Input of RemoveNetwork.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoveNetworkRequest {
    pub id: NetworkId,
    /// Removing a network is destructive: it needs explicit confirmation.
    pub confirmed: bool,
}

pub struct NetworkService {
    networks: Arc<dyn NetworkPort>,
    publisher: Arc<dyn EventPublisher>,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for NetworkService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetworkService").finish_non_exhaustive()
    }
}

impl NetworkService {
    pub fn new(
        networks: Arc<dyn NetworkPort>,
        publisher: Arc<dyn EventPublisher>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            networks,
            publisher,
            clock,
        }
    }

    /// ListNetworks: user networks first (by name), then the built-in ones.
    pub fn list_networks(&self) -> Result<Vec<Network>, AppError> {
        let mut nets = self.networks.list_networks()?;
        nets.sort_by(|a, b| {
            a.is_builtin()
                .cmp(&b.is_builtin())
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(nets)
    }

    /// CreateNetwork. Rules: the request's own (name, built-in names,
    /// gateway inside subnet); the name is not taken; the subnet overlaps
    /// no existing network's, which would make routing ambiguous.
    pub fn create_network(&self, req: NetworkCreateRequest) -> Result<NetworkId, AppError> {
        req.validate().map_err(AppError::Invalid)?;
        let existing = self.networks.list_networks()?;
        if existing.iter().any(|n| n.name == req.name) {
            return Err(AppError::Invalid(format!(
                "a network named {} exists already",
                req.name
            )));
        }
        if let Some(sn) = req.subnet
            && let Some(n) = existing
                .iter()
                .find(|n| n.subnet.is_some_and(|o| o.overlaps(&sn)))
        {
            return Err(AppError::Invalid(format!(
                "{sn} overlaps {} ({})",
                n.name,
                n.subnet.map(|s| s.to_string()).unwrap_or_default()
            )));
        }
        match self.networks.create_network(&req) {
            Ok(id) => {
                self.event_done(&req.name, "created".into());
                Ok(id)
            }
            Err(e) => {
                self.event_failed(&req.name, "create".into(), &e);
                Err(AppError::Runtime(e))
            }
        }
    }

    /// RemoveNetwork. Rules, in order: confirmation; it exists; it is not
    /// built in; no container is attached (disconnect them first).
    pub fn remove_network(&self, req: RemoveNetworkRequest) -> Result<(), AppError> {
        let net = self.find(&req.id)?;
        let what = format!("network {}", net.name);
        if !req.confirmed {
            return Err(AppError::ConfirmRequired {
                what: format!("remove {what}"),
            });
        }
        if net.is_builtin() {
            return Err(AppError::Invalid(format!(
                "{} is a built-in network and cannot be removed",
                net.name
            )));
        }
        if !net.members.is_empty() {
            return Err(AppError::InUse {
                what,
                by: net.members.into_iter().map(|m| m.name).collect(),
            });
        }
        match self.networks.remove_network(&net.id) {
            Ok(()) => {
                self.event_done(&net.name, "removed".into());
                Ok(())
            }
            Err(e) => {
                self.event_failed(&net.name, "remove".into(), &e);
                Err(AppError::Runtime(e))
            }
        }
    }

    /// ConnectContainer: attaches a container (running or not) without
    /// restarting it. Not to `host` or `none`, and not twice.
    pub fn connect(
        &self,
        network: &NetworkId,
        container: &ContainerId,
        container_name: &str,
    ) -> Result<(), AppError> {
        let net = self.find(network)?;
        if matches!(net.name.as_str(), "host" | "none") {
            return Err(AppError::Invalid(format!(
                "containers join {} only when they are created",
                net.name
            )));
        }
        if net.has_member(container) {
            return Err(AppError::Invalid(format!(
                "{container_name} is already on {}",
                net.name
            )));
        }
        let change = format!("connected {container_name}");
        match self.networks.connect_container(&net.id, container) {
            Ok(()) => {
                self.event_done(&net.name, change);
                Ok(())
            }
            Err(e) => {
                self.event_failed(&net.name, format!("connect {container_name}"), &e);
                Err(AppError::Runtime(e))
            }
        }
    }

    /// DisconnectContainer.
    pub fn disconnect(
        &self,
        network: &NetworkId,
        container: &ContainerId,
        container_name: &str,
    ) -> Result<(), AppError> {
        let net = self.find(network)?;
        if !net.has_member(container) {
            return Err(AppError::Invalid(format!(
                "{container_name} is not on {}",
                net.name
            )));
        }
        match self.networks.disconnect_container(&net.id, container) {
            Ok(()) => {
                self.event_done(&net.name, format!("disconnected {container_name}"));
                Ok(())
            }
            Err(e) => {
                self.event_failed(&net.name, format!("disconnect {container_name}"), &e);
                Err(AppError::Runtime(e))
            }
        }
    }

    fn find(&self, id: &NetworkId) -> Result<Network, AppError> {
        self.networks
            .list_networks()?
            .into_iter()
            .find(|n| &n.id == id || n.name == id.as_str())
            .ok_or_else(|| AppError::Missing(format!("network {id}")))
    }

    fn event_done(&self, name: &str, change: String) {
        self.publisher.publish(DomainEvent::ResourceChanged {
            kind: ResourceKind::Network,
            name: name.to_owned(),
            change,
            at: self.clock.now(),
        });
    }

    fn event_failed(&self, name: &str, change: String, e: &RuntimeError) {
        self.publisher.publish(DomainEvent::ResourceChangeFailed {
            kind: ResourceKind::Network,
            name: name.to_owned(),
            change,
            reason: e.to_string(),
            at: self.clock.now(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kai_domain::IpamSubnet;
    use kai_testkit::{FakeNetworks, FixedClock, RecordingPublisher, network};

    struct Fixture {
        port: Arc<FakeNetworks>,
        published: Arc<RecordingPublisher>,
        service: NetworkService,
    }

    fn fixture(nets: Vec<Network>) -> Fixture {
        let port = Arc::new(FakeNetworks::with(nets));
        let published = Arc::new(RecordingPublisher::default());
        let service = NetworkService::new(
            port.clone(),
            published.clone(),
            Arc::new(FixedClock::epoch()),
        );
        Fixture {
            port,
            published,
            service,
        }
    }

    fn nid(s: &str) -> NetworkId {
        NetworkId::new(s).unwrap()
    }

    fn cid(s: &str) -> ContainerId {
        ContainerId::new(s).unwrap()
    }

    fn create(name: &str, subnet: Option<&str>) -> NetworkCreateRequest {
        NetworkCreateRequest {
            name: name.into(),
            subnet: subnet.map(|s| IpamSubnet::parse(s).unwrap()),
            gateway: None,
            internal: false,
        }
    }

    #[test]
    fn lists_user_networks_before_builtin_ones() {
        let f = fixture(vec![
            network("bridge", Some("172.17.0.0/16"), &[]),
            network("zeta", None, &[]),
            network("app", None, &[]),
        ]);
        let names: Vec<_> = f
            .service
            .list_networks()
            .unwrap()
            .into_iter()
            .map(|n| n.name)
            .collect();
        assert_eq!(names, ["app", "zeta", "bridge"]);
    }

    #[test]
    fn creating_checks_rules_names_and_overlaps() {
        let f = fixture(vec![
            network("bridge", Some("172.17.0.0/16"), &[]),
            network("app", Some("10.10.0.0/24"), &[]),
        ]);
        assert!(
            matches!(f.service.create_network(create("host", None)), Err(AppError::Invalid(m)) if m.contains("built-in"))
        );
        assert!(
            matches!(f.service.create_network(create("app", None)), Err(AppError::Invalid(m)) if m.contains("exists"))
        );
        assert!(
            matches!(f.service.create_network(create("x1", Some("10.10.0.0/16"))), Err(AppError::Invalid(m)) if m.contains("overlaps app"))
        );
        let id = f
            .service
            .create_network(create("data", Some("10.20.0.0/24")))
            .unwrap();
        assert!(f.port.exists(id.as_str()));
        assert_eq!(f.published.events()[0].summary(), "Network data: created");
    }

    #[test]
    fn removing_needs_confirmation_and_refuses_builtin_or_used_networks() {
        let f = fixture(vec![
            network("bridge", None, &[]),
            network("app", None, &["web"]),
            network("old", None, &[]),
        ]);
        let rm = |n: &str, confirmed| {
            f.service.remove_network(RemoveNetworkRequest {
                id: nid(n),
                confirmed,
            })
        };
        assert!(matches!(
            rm("old", false),
            Err(AppError::ConfirmRequired { .. })
        ));
        assert!(matches!(rm("bridge", true), Err(AppError::Invalid(m)) if m.contains("built-in")));
        assert_eq!(
            rm("app", true),
            Err(AppError::InUse {
                what: "network app".into(),
                by: vec!["web".into()]
            })
        );
        assert_eq!(
            rm("ghost", true),
            Err(AppError::Missing("network ghost".into()))
        );
        rm("old", true).unwrap();
        assert!(!f.port.exists("old"));
    }

    #[test]
    fn connecting_and_disconnecting_follow_membership() {
        let f = fixture(vec![network("app", None, &[]), network("host", None, &[])]);
        assert!(matches!(
            f.service.connect(&nid("host"), &cid("web"), "web"),
            Err(AppError::Invalid(_))
        ));
        f.service.connect(&nid("app"), &cid("web"), "web").unwrap();
        assert!(f.port.member("app", "web"));
        assert!(
            matches!(f.service.connect(&nid("app"), &cid("web"), "web"), Err(AppError::Invalid(m)) if m.contains("already"))
        );
        f.service
            .disconnect(&nid("app"), &cid("web"), "web")
            .unwrap();
        assert!(!f.port.member("app", "web"));
        assert!(
            matches!(f.service.disconnect(&nid("app"), &cid("web"), "web"), Err(AppError::Invalid(m)) if m.contains("not on"))
        );
        let lines: Vec<_> = f.published.events().iter().map(|e| e.summary()).collect();
        assert_eq!(
            lines,
            [
                "Network app: connected web",
                "Network app: disconnected web"
            ]
        );
    }

    #[test]
    fn engine_refusals_are_published() {
        let f = fixture(vec![network("app", None, &[])]);
        f.port
            .fail_next(RuntimeError::Engine("no such container: web".into()));
        assert!(f.service.connect(&nid("app"), &cid("web"), "web").is_err());
        assert_eq!(
            f.published.events()[0].summary(),
            "Network app: connect web failed: no such container: web"
        );
    }
}
