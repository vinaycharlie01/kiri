//! Images, volumes and networks: what awaits confirmation, the create
//! dialogs' fields and what they turn into, and the use cases behind the
//! buttons (as `impl Kai`, so the screens only call methods).

use kai_application::{RemoveImageRequest, RemoveNetworkRequest, RemoveVolumeRequest};
use kai_domain::bytes::format_size;
use kai_domain::{
    Container, ContainerId, ImageRef, IpamSubnet, Network, NetworkCreateRequest, NetworkId,
    VolumeCreateRequest, VolumeName,
};
use rune::{TextEdit, Tx};

use crate::app::Kai;
use crate::jobs::Apply;

/// A destructive action shown in place as Confirm / Cancel, never run on the
/// first click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pending {
    RemoveImage(ImageRef),
    RemoveVolume(VolumeName),
    PruneVolumes,
    RemoveNetwork(NetworkId),
}

/// Which infrastructure dialog is open, with the reason a submit was refused.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum InfraDialog {
    #[default]
    Closed,
    Volume {
        error: Option<String>,
    },
    Network {
        error: Option<String>,
    },
    /// "Connect a container" for this network.
    Connect {
        network: NetworkId,
        error: Option<String>,
    },
    /// "Add a name" (a tag) for this image.
    Tag {
        image: ImageRef,
        error: Option<String>,
    },
}

/// The fields of the volume and network dialogs.
#[derive(Clone, Debug)]
pub struct InfraForms {
    pub volume_name: TextEdit,
    pub network_name: TextEdit,
    pub subnet: TextEdit,
    pub gateway: TextEdit,
    pub internal: bool,
    /// The Tag dialog's new name.
    pub tag: TextEdit,
}

impl Default for InfraForms {
    fn default() -> Self {
        Self {
            volume_name: TextEdit::new(""),
            tag: TextEdit::new(""),
            network_name: TextEdit::new(""),
            subnet: TextEdit::new(""),
            gateway: TextEdit::new(""),
            internal: false,
        }
    }
}

impl InfraForms {
    /// What the volume dialog asks for: the name is optional (the engine
    /// picks one) but must be valid.
    pub fn volume_request(&self) -> Result<VolumeCreateRequest, String> {
        let name = match self.volume_name.text.trim() {
            "" => None,
            n => Some(VolumeName::new(n).map_err(|e| e.to_string())?),
        };
        Ok(VolumeCreateRequest { name, driver: None })
    }

    /// What the network dialog asks for, checked by the domain's own rules
    /// (built-in names, gateway inside the subnet) before anything is sent.
    pub fn network_request(&self) -> Result<NetworkCreateRequest, String> {
        let name = self.network_name.text.trim();
        if name.is_empty() {
            return Err("Give the network a name".into());
        }
        let subnet = match self.subnet.text.trim() {
            "" => None,
            s => Some(IpamSubnet::parse(s)?),
        };
        let gateway = match self.gateway.text.trim() {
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
            internal: self.internal,
        };
        req.validate()?;
        Ok(req)
    }
}

/// The containers that can join `network`: those not on it already. A
/// stopped one joins too and gets its address when it starts.
pub fn connectable<'a>(containers: &'a [Container], network: &Network) -> Vec<&'a Container> {
    containers
        .iter()
        .filter(|c| !network.has_member(&c.id) && !network.members.iter().any(|m| m.name == c.name))
        .collect()
}

/// The network as a Mermaid flowchart: the bridge, and each container on it
/// with its address. Labels are quoted, and quotes in names are dropped.
pub fn topology(n: &Network) -> String {
    let clean = |s: &str| s.replace(['"', '`'], "");
    let mut head = clean(&n.name);
    if let Some(subnet) = n.subnet {
        head.push_str(&format!("<br/>{subnet}"));
    }
    if let Some(gw) = n.gateway {
        head.push_str(&format!(" · gw {gw}"));
    }
    let mut src = format!("flowchart LR\n  net[\"{head}\"]\n");
    for (i, m) in n.members.iter().enumerate() {
        let ip = m
            .ipv4
            .as_deref()
            .map(|ip| format!("<br/>{ip}"))
            .unwrap_or_default();
        src.push_str(&format!(
            "  c{i}([\"{}{ip}\"])\n  net --- c{i}\n",
            clean(&m.name)
        ));
    }
    src
}

impl Kai {
    /// Asks before a destructive action; a second ask replaces the first.
    pub fn ask(&mut self, pending: Pending) {
        self.pending = Some(pending);
    }

    pub fn cancel_pending(&mut self) {
        self.pending = None;
    }

    /// Runs the action awaiting confirmation.
    pub fn confirm_pending(&mut self) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        let s = self.services.clone();
        self.infra_job(move || match pending {
            Pending::RemoveImage(image) => {
                let what = image.to_string();
                s.containers
                    .remove_image(RemoveImageRequest {
                        image,
                        confirmed: true,
                    })
                    .map(|()| format!("Removed {what}"))
            }
            Pending::RemoveVolume(name) => {
                let what = name.to_string();
                s.volumes
                    .remove_volume(RemoveVolumeRequest {
                        name,
                        confirmed: true,
                    })
                    .map(|()| format!("Removed volume {what}"))
            }
            Pending::PruneVolumes => s.volumes.prune_volumes(true).map(|r| {
                format!(
                    "Removed {} unused volume{}, freed {}",
                    r.removed.len(),
                    if r.removed.len() == 1 { "" } else { "s" },
                    format_size(r.reclaimed_bytes)
                )
            }),
            Pending::RemoveNetwork(id) => s
                .networks
                .remove_network(RemoveNetworkRequest {
                    id,
                    confirmed: true,
                })
                .map(|()| "Removed network".to_owned()),
        });
    }

    /// Run on an image row: the Create dialog with the image filled in.
    pub fn run_image(&mut self, reference: &str) {
        self.show(crate::model::Section::Containers);
        self.open_create(Some(reference));
    }

    pub fn open_infra(&mut self, dialog: InfraDialog) {
        self.forms = InfraForms::default();
        // The dialog's first field takes the keyboard.
        match dialog {
            InfraDialog::Volume { .. } => self.forms.volume_name = crate::palette::focused(""),
            InfraDialog::Network { .. } => self.forms.network_name = crate::palette::focused(""),
            InfraDialog::Tag { .. } => self.forms.tag = crate::palette::focused(""),
            _ => {}
        }
        self.dialog = dialog;
    }

    pub fn close_infra(&mut self) {
        self.dialog = InfraDialog::Closed;
    }

    pub fn toggle_internal(&mut self) {
        self.forms.internal = !self.forms.internal;
    }

    /// Submit in the open volume or network dialog. A refusal (from the form
    /// or from the use case) keeps it open with the reason.
    pub fn submit_infra(&mut self) {
        let s = self.services.clone();
        match &self.dialog {
            InfraDialog::Volume { .. } => match self.forms.volume_request() {
                Err(e) => self.dialog = InfraDialog::Volume { error: Some(e) },
                Ok(req) => self.dialog_job(move || {
                    s.volumes
                        .create_volume(req)
                        .map(|v| format!("Created volume {}", v.name))
                }),
            },
            InfraDialog::Network { .. } => match self.forms.network_request() {
                Err(e) => self.dialog = InfraDialog::Network { error: Some(e) },
                Ok(req) => {
                    let name = req.name.clone();
                    self.dialog_job(move || {
                        s.networks
                            .create_network(req)
                            .map(|_| format!("Created network {name}"))
                    })
                }
            },
            InfraDialog::Tag { image, .. } => {
                let (image, target) = (image.clone(), self.forms.tag.text.trim().to_owned());
                if target.is_empty() {
                    self.dialog = InfraDialog::Tag {
                        image,
                        error: Some("Give the new name, such as my-app:1.0".into()),
                    };
                } else {
                    self.dialog_job(move || {
                        s.containers
                            .tag_image(&image, &target)
                            .map(|r| format!("Tagged {r}"))
                    });
                }
            }
            InfraDialog::Connect { .. } | InfraDialog::Closed => {}
        }
    }

    /// Connect dialog: puts `container` on the dialog's network.
    pub fn connect(&mut self, container: ContainerId, name: String) {
        let InfraDialog::Connect { network, .. } = &self.dialog else {
            return;
        };
        let (network, s) = (network.clone(), self.services.clone());
        self.dialog_job(move || {
            s.networks
                .connect(&network, &container, &name)
                .map(|()| format!("Connected {name}"))
        });
    }

    pub fn disconnect(&mut self, network: NetworkId, container: ContainerId, name: String) {
        let s = self.services.clone();
        self.infra_job(move || {
            s.networks
                .disconnect(&network, &container, &name)
                .map(|()| format!("Disconnected {name}"))
        });
    }

    /// A use case behind a row button: its outcome is a notice.
    fn infra_job(
        &mut self,
        work: impl FnOnce() -> Result<String, kai_application::AppError> + Send + 'static,
    ) {
        self.infra_running += 1;
        self.jobs.run("kai-infra", move || {
            let result = work().map_err(|e| e.to_string());
            Box::new(move |k: &mut Kai, _: &mut Tx| {
                k.infra_running -= 1;
                match result {
                    Ok(done) => k.done(done),
                    Err(e) => k.fail(e),
                }
                k.refresh();
            }) as Apply
        });
    }

    /// A use case behind a dialog: success closes it, a refusal stays in it.
    fn dialog_job(
        &mut self,
        work: impl FnOnce() -> Result<String, kai_application::AppError> + Send + 'static,
    ) {
        self.infra_running += 1;
        self.jobs.run("kai-infra-dialog", move || {
            let result = work().map_err(|e| e.to_string());
            Box::new(move |k: &mut Kai, _: &mut Tx| {
                k.infra_running -= 1;
                match result {
                    Ok(done) => {
                        k.dialog = InfraDialog::Closed;
                        k.done(done);
                        k.refresh();
                    }
                    Err(e) => match &mut k.dialog {
                        InfraDialog::Volume { error }
                        | InfraDialog::Network { error }
                        | InfraDialog::Connect { error, .. }
                        | InfraDialog::Tag { error, .. } => *error = Some(e),
                        InfraDialog::Closed => k.fail(e),
                    },
                }
            }) as Apply
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kai_domain::ContainerState;
    use kai_testkit::{container, network};

    fn forms(name: &str, subnet: &str, gateway: &str) -> InfraForms {
        InfraForms {
            network_name: TextEdit::new(name),
            subnet: TextEdit::new(subnet),
            gateway: TextEdit::new(gateway),
            ..InfraForms::default()
        }
    }

    #[test]
    fn a_volume_name_is_optional_but_must_be_valid() {
        assert_eq!(InfraForms::default().volume_request().unwrap().name, None);
        let named = InfraForms {
            volume_name: TextEdit::new("pg-data"),
            ..InfraForms::default()
        };
        assert_eq!(
            named.volume_request().unwrap().name.unwrap().as_str(),
            "pg-data"
        );
        let bad = InfraForms {
            volume_name: TextEdit::new("x"),
            ..InfraForms::default()
        };
        assert!(bad.volume_request().is_err());
    }

    #[test]
    fn network_fields_become_a_checked_request() {
        let ok = forms("app", "10.30.0.0/24", "10.30.0.1")
            .network_request()
            .unwrap();
        assert_eq!(ok.subnet.unwrap().to_string(), "10.30.0.0/24");
        assert!(
            forms("", "", "")
                .network_request()
                .unwrap_err()
                .contains("name")
        );
        assert!(
            forms("bridge", "", "")
                .network_request()
                .unwrap_err()
                .contains("built-in")
        );
        assert!(
            forms("app", "10.30.0.5/24", "")
                .network_request()
                .unwrap_err()
                .contains("host bits")
        );
        assert!(
            forms("app", "10.30.0.0/24", "10.31.0.1")
                .network_request()
                .unwrap_err()
                .contains("not inside")
        );
        assert!(
            forms("app", "", "10.30.0.1")
                .network_request()
                .unwrap_err()
                .contains("needs a subnet")
        );
    }

    #[test]
    fn only_containers_not_on_the_network_can_join() {
        let cs = vec![
            container("web", ContainerState::Running),
            container("db", ContainerState::Exited),
        ];
        let names: Vec<_> = connectable(&cs, &network("app", None, &["web"]))
            .into_iter()
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(names, ["db"]);
    }

    #[test]
    fn the_topology_is_a_flowchart_with_each_member() {
        let src = topology(&network("app", Some("10.30.0.0/24"), &["web", "db"]));
        assert!(src.starts_with("flowchart LR"));
        assert!(src.contains("10.30.0.0/24") && src.contains("web") && src.contains("net --- c1"));
        let mut odd = network("ab", None, &[]);
        odd.name = "a\"b".into();
        assert!(
            !topology(&odd).contains("a\"b"),
            "quotes cannot break the label"
        );
    }
}
