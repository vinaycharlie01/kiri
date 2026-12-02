//! CheckPorts: before a container is created, whether the host ports it
//! would publish are free, who holds the ones that are not, and a free port
//! to use instead. A port taken by a dead container's leftover listener, or
//! by a local database, is found here rather than as "address already in
//! use" after the container failed to start.

use std::sync::Arc;

use kai_domain::{ContainerCreateRequest, PortAvailability, PortConflict, PortProbe, Protocol};

/// How far above a taken port to look for a free one.
const SEARCH_SPAN: u16 = 100;

pub struct PortCheckService {
    probe: Arc<dyn PortProbe>,
}

impl std::fmt::Debug for PortCheckService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PortCheckService").finish_non_exhaustive()
    }
}

impl PortCheckService {
    pub fn new(probe: Arc<dyn PortProbe>) -> Self {
        Self { probe }
    }

    /// CheckPorts for a create request (its ports are TCP). Port 0 means
    /// "any free port" and is never a conflict. A host port asked for twice
    /// in the same request conflicts with itself.
    pub fn check_create(&self, req: &ContainerCreateRequest) -> Vec<PortConflict> {
        let wanted: Vec<(u16, u16, Protocol)> = req
            .port_mappings
            .iter()
            .map(|&(h, c)| (h, c, Protocol::Tcp))
            .collect();
        self.check(&wanted)
    }

    /// CheckPorts for `(host_port, container_port, protocol)` triples.
    pub fn check(&self, wanted: &[(u16, u16, Protocol)]) -> Vec<PortConflict> {
        // Every port this request asks for, and every suggestion made: a
        // suggestion must collide with neither, including ports asked for by
        // mappings further down the list.
        let mut excluded: Vec<(u16, Protocol)> = wanted
            .iter()
            .filter(|w| w.0 != 0)
            .map(|&(h, _, p)| (h, p))
            .collect();
        let mut seen: Vec<(u16, Protocol)> = Vec::new();
        let mut conflicts = Vec::new();
        for &(host, container, protocol) in wanted {
            if host == 0 {
                continue;
            }
            let duplicate = seen.contains(&(host, protocol));
            seen.push((host, protocol));
            let owner = match self.probe.probe(host, protocol) {
                PortAvailability::Free if !duplicate => continue,
                PortAvailability::Free => None,
                PortAvailability::InUse(owner) => owner,
            };
            let suggestion = self.next_free(host, protocol, &excluded);
            if let Some(s) = suggestion {
                excluded.push((s, protocol));
            }
            conflicts.push(PortConflict {
                host_port: host,
                container_port: container,
                protocol,
                owner,
                suggestion,
            });
        }
        conflicts
    }

    /// The first free port above `from` (within [`SEARCH_SPAN`]) that is not
    /// in `exclude`.
    pub fn next_free(
        &self,
        from: u16,
        protocol: Protocol,
        exclude: &[(u16, Protocol)],
    ) -> Option<u16> {
        (1..=SEARCH_SPAN)
            .filter_map(|d| from.checked_add(d))
            .filter(|p| !exclude.contains(&(*p, protocol)))
            .find(|&p| self.probe.probe(p, protocol) == PortAvailability::Free)
    }

    /// The request with each conflicting host port replaced by its suggestion.
    pub fn remap(
        req: &ContainerCreateRequest,
        conflicts: &[PortConflict],
    ) -> ContainerCreateRequest {
        let mut out = req.clone();
        let mut used = vec![false; conflicts.len()];
        for (host, container) in &mut out.port_mappings {
            if let Some((i, c)) = conflicts
                .iter()
                .enumerate()
                .find(|(i, c)| !used[*i] && c.host_port == *host && c.container_port == *container)
                && let Some(s) = c.suggestion
            {
                *host = s;
                used[i] = true;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kai_domain::PortOwner;
    use kai_testkit::FakePortProbe;

    fn req(ports: &[(u16, u16)]) -> ContainerCreateRequest {
        ContainerCreateRequest {
            image: "nginx".into(),
            name: None,
            port_mappings: ports.to_vec(),
            env_vars: vec![],
            sysctls: vec![],
            init: false,
        }
    }

    fn service(probe: &Arc<FakePortProbe>) -> PortCheckService {
        PortCheckService::new(probe.clone())
    }

    #[test]
    fn free_ports_and_port_zero_are_no_conflict() {
        let probe = Arc::new(FakePortProbe::default());
        assert!(
            service(&probe)
                .check_create(&req(&[(8080, 80), (0, 443)]))
                .is_empty()
        );
    }

    #[test]
    fn a_taken_port_names_its_owner_and_the_next_free_port() {
        let probe = Arc::new(FakePortProbe::default());
        probe.take(
            5432,
            Some(PortOwner {
                pid: 812,
                process: "postgres".into(),
            }),
        );
        probe.take(5433, None);
        let c = service(&probe).check_create(&req(&[(5432, 5432)]));
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].owner.as_ref().unwrap().process, "postgres");
        assert_eq!(c[0].suggestion, Some(5434), "5433 is taken too");
    }

    #[test]
    fn the_same_host_port_twice_in_one_request_conflicts() {
        let probe = Arc::new(FakePortProbe::default());
        let c = service(&probe).check_create(&req(&[(8080, 80), (8080, 8000)]));
        assert_eq!(c.len(), 1);
        assert_eq!(
            (c[0].container_port, c[0].owner.clone(), c[0].suggestion),
            (8000, None, Some(8081))
        );
    }

    #[test]
    fn suggestions_never_collide_with_each_other_or_requested_ports() {
        let probe = Arc::new(FakePortProbe::default());
        probe.take(3000, None);
        probe.take(3001, None);
        let c = service(&probe).check_create(&req(&[(3000, 3000), (3001, 3001), (3002, 9229)]));
        let s: Vec<_> = c.iter().map(|c| c.suggestion).collect();
        assert_eq!(
            s,
            [Some(3003), Some(3004)],
            "3002 is claimed by the request itself"
        );
    }

    #[test]
    fn no_suggestion_past_the_last_port() {
        let probe = Arc::new(FakePortProbe::default());
        probe.take(65535, None);
        let c = service(&probe).check_create(&req(&[(65535, 80)]));
        assert_eq!(c[0].suggestion, None);
    }

    #[test]
    fn remapping_swaps_in_the_suggestions() {
        let probe = Arc::new(FakePortProbe::default());
        probe.take(8080, None);
        let r = req(&[(8080, 80), (9000, 9000)]);
        let c = service(&probe).check_create(&r);
        let fixed = PortCheckService::remap(&r, &c);
        assert_eq!(fixed.port_mappings, [(8081, 80), (9000, 9000)]);
        assert!(service(&probe).check_create(&fixed).is_empty());
    }
}
