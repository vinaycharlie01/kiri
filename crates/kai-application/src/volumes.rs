//! Volume use cases: ListVolumes, CreateVolume, RemoveVolume, PreviewPrune
//! and PruneVolumes.

use std::sync::Arc;

use kai_domain::{
    Clock, DomainEvent, EventPublisher, ResourceKind, RuntimeError, Volume, VolumeCreateRequest,
    VolumeName, VolumePort, VolumePruneReport,
};

use crate::AppError;

/// Output of ListVolumes: volumes in use first, then by name, with totals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VolumeList {
    pub volumes: Vec<Volume>,
    /// Bytes measured across all volumes (unmeasured ones count as 0).
    pub total_bytes: u64,
    /// How many volumes no container uses.
    pub orphaned: usize,
}

/// What pruning would do, before doing it: shown on the Prune button.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrunePreview {
    pub volumes: Vec<VolumeName>,
    /// Bytes measured across those volumes; unmeasured ones are not counted.
    pub reclaimable_bytes: u64,
}

impl VolumeList {
    /// What pruning would remove, from this list (no engine call).
    pub fn prune_preview(&self) -> PrunePreview {
        let orphans = self.volumes.iter().filter(|v| v.is_orphaned());
        PrunePreview {
            reclaimable_bytes: orphans.clone().filter_map(|v| v.size_bytes).sum(),
            volumes: orphans.map(|v| v.name.clone()).collect(),
        }
    }
}

/// Input of RemoveVolume.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoveVolumeRequest {
    pub name: VolumeName,
    /// Removing a volume deletes its data: it needs explicit confirmation.
    pub confirmed: bool,
}

pub struct VolumeService {
    volumes: Arc<dyn VolumePort>,
    publisher: Arc<dyn EventPublisher>,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for VolumeService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VolumeService").finish_non_exhaustive()
    }
}

impl VolumeService {
    pub fn new(
        volumes: Arc<dyn VolumePort>,
        publisher: Arc<dyn EventPublisher>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            volumes,
            publisher,
            clock,
        }
    }

    /// ListVolumes.
    pub fn list_volumes(&self) -> Result<VolumeList, AppError> {
        let mut volumes = self.volumes.list_volumes()?;
        volumes.sort_by(|a, b| {
            a.is_orphaned()
                .cmp(&b.is_orphaned())
                .then_with(|| a.name.cmp(&b.name))
        });
        let total_bytes = volumes.iter().filter_map(|v| v.size_bytes).sum();
        let orphaned = volumes.iter().filter(|v| v.is_orphaned()).count();
        Ok(VolumeList {
            volumes,
            total_bytes,
            orphaned,
        })
    }

    /// CreateVolume. A name that exists already is refused rather than
    /// silently reused (the engine would return the existing volume).
    pub fn create_volume(&self, req: VolumeCreateRequest) -> Result<Volume, AppError> {
        if let Some(name) = &req.name
            && self.volumes.list_volumes()?.iter().any(|v| &v.name == name)
        {
            return Err(AppError::Invalid(format!(
                "a volume named {name} exists already"
            )));
        }
        if let Some(driver) = req.driver.as_deref().filter(|d| *d != "local") {
            return Err(AppError::Invalid(format!(
                "driver {driver} is not available: Kiri has the local driver"
            )));
        }
        let shown = req
            .name
            .as_ref()
            .map_or_else(|| "(unnamed)".to_owned(), ToString::to_string);
        match self.volumes.create_volume(&req) {
            Ok(v) => {
                self.event_done(v.name.as_str(), "created");
                Ok(v)
            }
            Err(e) => {
                self.event_failed(&shown, "create", &e);
                Err(AppError::Runtime(e))
            }
        }
    }

    /// RemoveVolume. Rules, in order: confirmation; the volume must exist
    /// now; no container may use it, running or stopped (the stopped one
    /// would lose its data on next start). Never forces.
    pub fn remove_volume(&self, req: RemoveVolumeRequest) -> Result<(), AppError> {
        let what = format!("volume {}", req.name);
        if !req.confirmed {
            return Err(AppError::ConfirmRequired {
                what: format!("remove {what}"),
            });
        }
        let volume = self
            .volumes
            .list_volumes()?
            .into_iter()
            .find(|v| v.name == req.name)
            .ok_or_else(|| AppError::Missing(what.clone()))?;
        if !volume.users.is_empty() {
            return Err(AppError::InUse {
                what,
                by: volume.users.into_iter().map(|u| u.name).collect(),
            });
        }
        match self.volumes.remove_volume(&req.name) {
            Ok(()) => {
                self.event_done(req.name.as_str(), "removed");
                Ok(())
            }
            Err(e) => {
                self.event_failed(req.name.as_str(), "remove", &e);
                Err(match e {
                    RuntimeError::NotFound(_) => AppError::Missing(what),
                    RuntimeError::Conflict(m) => AppError::InUse { what, by: vec![m] },
                    e => AppError::Runtime(e),
                })
            }
        }
    }

    /// PreviewPrune: the volumes no container uses, and the bytes they hold.
    pub fn preview_prune(&self) -> Result<PrunePreview, AppError> {
        Ok(self.list_volumes()?.prune_preview())
    }

    /// PruneVolumes: removes every volume no container uses. Destructive:
    /// it needs confirmation, and with nothing to prune it does nothing.
    pub fn prune_volumes(&self, confirmed: bool) -> Result<VolumePruneReport, AppError> {
        if !confirmed {
            return Err(AppError::ConfirmRequired {
                what: "remove all unused volumes".into(),
            });
        }
        if self.preview_prune()?.volumes.is_empty() {
            return Ok(VolumePruneReport::default());
        }
        match self.volumes.prune_volumes() {
            Ok(report) => {
                self.event_done(
                    &format!("{} unused", report.removed.len()),
                    &format!(
                        "pruned, {} freed",
                        kai_domain::bytes::format_size(report.reclaimed_bytes)
                    ),
                );
                Ok(report)
            }
            Err(e) => {
                self.event_failed("unused", "prune", &e);
                Err(AppError::Runtime(e))
            }
        }
    }

    fn event_done(&self, name: &str, change: &str) {
        self.publisher.publish(DomainEvent::ResourceChanged {
            kind: ResourceKind::Volume,
            name: name.to_owned(),
            change: change.to_owned(),
            at: self.clock.now(),
        });
    }

    fn event_failed(&self, name: &str, change: &str, e: &RuntimeError) {
        self.publisher.publish(DomainEvent::ResourceChangeFailed {
            kind: ResourceKind::Volume,
            name: name.to_owned(),
            change: change.to_owned(),
            reason: e.to_string(),
            at: self.clock.now(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kai_testkit::{FakeVolumes, FixedClock, RecordingPublisher, volume};

    struct Fixture {
        port: Arc<FakeVolumes>,
        published: Arc<RecordingPublisher>,
        service: VolumeService,
    }

    fn fixture(volumes: Vec<Volume>) -> Fixture {
        let port = Arc::new(FakeVolumes::with(volumes));
        let published = Arc::new(RecordingPublisher::default());
        let service = VolumeService::new(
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

    fn name(s: &str) -> VolumeName {
        VolumeName::new(s).unwrap()
    }

    #[test]
    fn lists_volumes_in_use_first_with_totals() {
        let f = fixture(vec![
            volume("zz-cache", Some(100), &[]),
            volume("db", Some(400), &["pg"]),
            volume("aa-tmp", None, &[]),
        ]);
        let list = f.service.list_volumes().unwrap();
        let names: Vec<_> = list.volumes.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["db", "aa-tmp", "zz-cache"]);
        assert_eq!(list.total_bytes, 500);
        assert_eq!(list.orphaned, 2);
    }

    #[test]
    fn removing_needs_confirmation_before_anything_else() {
        let f = fixture(vec![volume("old", Some(10), &[])]);
        let err = f
            .service
            .remove_volume(RemoveVolumeRequest {
                name: name("old"),
                confirmed: false,
            })
            .unwrap_err();
        assert_eq!(
            err,
            AppError::ConfirmRequired {
                what: "remove volume old".into()
            }
        );
        assert!(f.port.exists("old"));
    }

    #[test]
    fn a_volume_a_container_uses_is_never_removed() {
        let f = fixture(vec![volume("pg-data", Some(10), &["db"])]);
        let err = f
            .service
            .remove_volume(RemoveVolumeRequest {
                name: name("pg-data"),
                confirmed: true,
            })
            .unwrap_err();
        assert_eq!(
            err,
            AppError::InUse {
                what: "volume pg-data".into(),
                by: vec!["db".into()]
            }
        );
        assert!(f.port.exists("pg-data"));
    }

    #[test]
    fn a_confirmed_unused_volume_is_removed_and_published() {
        let f = fixture(vec![volume("old", Some(10), &[])]);
        f.service
            .remove_volume(RemoveVolumeRequest {
                name: name("old"),
                confirmed: true,
            })
            .unwrap();
        assert!(!f.port.exists("old"));
        assert_eq!(f.published.events()[0].summary(), "Volume old: removed");
    }

    #[test]
    fn removing_a_missing_volume_says_so() {
        let f = fixture(vec![]);
        assert_eq!(
            f.service.remove_volume(RemoveVolumeRequest {
                name: name("ghost"),
                confirmed: true
            }),
            Err(AppError::Missing("volume ghost".into()))
        );
    }

    #[test]
    fn prune_preview_counts_only_orphans_and_measured_bytes() {
        let f = fixture(vec![
            volume("aa", Some(300), &[]),
            volume("bb", None, &[]),
            volume("cc", Some(999), &["web"]),
        ]);
        let p = f.service.preview_prune().unwrap();
        assert_eq!(p.volumes, [name("aa"), name("bb")]);
        assert_eq!(p.reclaimable_bytes, 300);
    }

    #[test]
    fn pruning_needs_confirmation_and_keeps_used_volumes() {
        let f = fixture(vec![
            volume("aa", Some(300), &[]),
            volume("cc", Some(999), &["web"]),
        ]);
        assert!(matches!(
            f.service.prune_volumes(false),
            Err(AppError::ConfirmRequired { .. })
        ));
        assert!(f.port.exists("aa"));
        let report = f.service.prune_volumes(true).unwrap();
        assert_eq!(report.removed, ["aa"]);
        assert_eq!(report.reclaimed_bytes, 300);
        assert!(!f.port.exists("aa") && f.port.exists("cc"));
        assert_eq!(
            f.published.events()[0].summary(),
            "Volume 1 unused: pruned, 300 B freed"
        );
    }

    #[test]
    fn nothing_to_prune_is_a_quiet_no_op() {
        let f = fixture(vec![volume("cc", Some(9), &["web"])]);
        assert_eq!(
            f.service.prune_volumes(true).unwrap(),
            VolumePruneReport::default()
        );
        assert!(f.published.events().is_empty());
    }

    #[test]
    fn creating_refuses_a_taken_name_and_unknown_drivers() {
        let f = fixture(vec![volume("db", None, &[])]);
        let taken = VolumeCreateRequest {
            name: Some(name("db")),
            driver: None,
        };
        assert!(
            matches!(f.service.create_volume(taken), Err(AppError::Invalid(m)) if m.contains("exists"))
        );
        let nfs = VolumeCreateRequest {
            name: Some(name("x1")),
            driver: Some("nfs".into()),
        };
        assert!(
            matches!(f.service.create_volume(nfs), Err(AppError::Invalid(m)) if m.contains("local"))
        );
        let v = f
            .service
            .create_volume(VolumeCreateRequest {
                name: Some(name("cache")),
                driver: None,
            })
            .unwrap();
        assert_eq!(v.name, name("cache"));
        assert!(f.port.exists("cache"));
        assert_eq!(f.published.events()[0].summary(), "Volume cache: created");
    }

    #[test]
    fn an_unreachable_engine_is_a_runtime_error() {
        let f = fixture(vec![]);
        f.port.set_reachable(false);
        assert!(matches!(
            f.service.list_volumes(),
            Err(AppError::Runtime(RuntimeError::Unreachable(_)))
        ));
    }
}
