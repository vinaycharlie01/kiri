//! State of the infrastructure screens (images, volumes, networks) and the
//! decisions behind them, without GPUI: which destructive action awaits
//! confirmation, what a dialog's fields turn into, which containers can join
//! a network. Pure, so it is unit-tested directly.

use kai_application::VolumeList;
use kai_domain::{
    Container, ContainerCreateRequest, ImageRef, IpamSubnet, Network, NetworkCreateRequest,
    NetworkId, PortConflict, VolumeCreateRequest, VolumeName,
};

use crate::form::{FieldKind, FormState};

/// A destructive action shown in place as Confirm / Cancel, never run on the
/// first click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingConfirm {
    RemoveImage(ImageRef),
    RemoveVolume(VolumeName),
    PruneVolumes,
    RemoveNetwork(NetworkId),
}

/// A create request held back because host ports it publishes are taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortConflictState {
    pub request: ContainerCreateRequest,
    pub conflicts: Vec<PortConflict>,
}

impl PortConflictState {
    /// Whether every conflict has a free port to switch to.
    pub fn can_remap(&self) -> bool {
        self.conflicts.iter().all(|c| c.suggestion.is_some())
    }
}

/// Everything the Volumes and Networks screens show and edit.
#[derive(Clone, Debug, Default)]
pub struct InfraState {
    pub volumes: VolumeList,
    pub networks: Vec<Network>,
    pub confirm: Option<PendingConfirm>,
    pub volume_form: Option<FormState>,
    pub network_form: Option<FormState>,
    /// The network whose "Connect container" dialog is open.
    pub connect_to: Option<NetworkId>,
    pub port_conflict: Option<PortConflictState>,
}

impl InfraState {
    /// The open form, if any: keys go there.
    pub fn form_mut(&mut self) -> Option<&mut FormState> {
        self.volume_form.as_mut().or(self.network_form.as_mut())
    }
}

/// The Create Volume dialog: one field.
pub fn volume_form() -> FormState {
    FormState::new(&[(
        "Name",
        "pg-data (empty: the engine picks one)",
        FieldKind::Name,
    )])
}

/// The Create Network dialog: name, optional subnet and gateway; the toggle
/// is "Internal".
pub fn network_form() -> FormState {
    FormState::new(&[
        ("Name", "app-net", FieldKind::Name),
        ("Subnet (optional)", "172.28.0.0/16", FieldKind::Address),
        ("Gateway (optional)", "172.28.0.1", FieldKind::Address),
    ])
}

/// What the Create Volume dialog asks for, or why it cannot.
pub fn volume_request(form: &FormState) -> Result<VolumeCreateRequest, String> {
    let name = form.value(0).trim();
    let name = if name.is_empty() {
        None
    } else {
        Some(VolumeName::new(name).map_err(|e| e.to_string())?)
    };
    Ok(VolumeCreateRequest { name, driver: None })
}

/// What the Create Network dialog asks for, or why it cannot. The domain's
/// own rules (built-in names, gateway inside the subnet) are checked here too,
/// so the dialog says so before anything is sent.
pub fn network_request(form: &FormState) -> Result<NetworkCreateRequest, String> {
    let name = form.value(0).trim();
    if name.is_empty() {
        return Err("Give the network a name".into());
    }
    let subnet = match form.value(1).trim() {
        "" => None,
        s => Some(IpamSubnet::parse(s)?),
    };
    let gateway = match form.value(2).trim() {
        "" => None,
        g => Some(
            g.parse()
                .map_err(|_| format!("{g:?} is not an IP address"))?,
        ),
    };
    let req = NetworkCreateRequest {
        name: name.to_owned(),
        subnet,
        gateway,
        internal: form.toggle,
    };
    req.validate()?;
    Ok(req)
}

/// The containers that can join `network`: not on it already. Any state:
/// a stopped container joins and gets its address when it starts.
pub fn connectable<'a>(containers: &'a [Container], network: &Network) -> Vec<&'a Container> {
    containers
        .iter()
        .filter(|c| !network.has_member(&c.id) && !network.members.iter().any(|m| m.name == c.name))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kai_domain::{ContainerState, PortOwner, Protocol};
    use kai_testkit::{container, network};

    fn filled(mut form: FormState, values: &[&str]) -> FormState {
        for (i, v) in values.iter().enumerate() {
            form.fields[i].value = (*v).into();
        }
        form
    }

    #[test]
    fn a_volume_name_is_optional_but_must_be_valid() {
        assert_eq!(volume_request(&volume_form()).unwrap().name, None);
        assert_eq!(
            volume_request(&filled(volume_form(), &["pg-data"]))
                .unwrap()
                .name
                .unwrap()
                .as_str(),
            "pg-data"
        );
        assert!(volume_request(&filled(volume_form(), &["x"])).is_err());
    }

    #[test]
    fn network_dialog_fields_become_a_checked_request() {
        let ok = network_request(&filled(
            network_form(),
            &["app", "10.30.0.0/24", "10.30.0.1"],
        ))
        .unwrap();
        assert_eq!(ok.subnet.unwrap().to_string(), "10.30.0.0/24");
        assert_eq!(ok.gateway.unwrap().to_string(), "10.30.0.1");
        assert!(
            network_request(&network_form())
                .unwrap_err()
                .contains("name")
        );
        assert!(
            network_request(&filled(network_form(), &["bridge"]))
                .unwrap_err()
                .contains("built-in")
        );
        assert!(
            network_request(&filled(network_form(), &["app", "10.30.0.5/24"]))
                .unwrap_err()
                .contains("host bits")
        );
        assert!(
            network_request(&filled(
                network_form(),
                &["app", "10.30.0.0/24", "10.31.0.1"]
            ))
            .unwrap_err()
            .contains("not inside")
        );
        assert!(
            network_request(&filled(network_form(), &["app", "", "10.30.0.1"]))
                .unwrap_err()
                .contains("needs a subnet")
        );
        let mut internal = filled(network_form(), &["app"]);
        internal.toggle = true;
        assert!(network_request(&internal).unwrap().internal);
    }

    #[test]
    fn only_containers_not_on_the_network_can_join() {
        let cs = vec![
            container("web", ContainerState::Running),
            container("db", ContainerState::Exited),
        ];
        let net = network("app", None, &["web"]);
        let names: Vec<_> = connectable(&cs, &net)
            .into_iter()
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(names, ["db"]);
    }

    #[test]
    fn a_conflict_can_be_remapped_only_when_every_port_has_a_suggestion() {
        let req = ContainerCreateRequest {
            image: "postgres".into(),
            name: None,
            port_mappings: vec![(5432, 5432)],
            env_vars: vec![],
            sysctls: vec![],
            init: false,
        };
        let conflict = |s| PortConflict {
            host_port: 5432,
            container_port: 5432,
            protocol: Protocol::Tcp,
            owner: Some(PortOwner {
                pid: 1,
                process: "postgres".into(),
            }),
            suggestion: s,
        };
        assert!(
            PortConflictState {
                request: req.clone(),
                conflicts: vec![conflict(Some(5433))]
            }
            .can_remap()
        );
        assert!(
            !PortConflictState {
                request: req,
                conflicts: vec![conflict(None)]
            }
            .can_remap()
        );
    }
}
