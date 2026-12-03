//! Reading a container's logs and changing what the engine lets change
//! while things exist: a container's name, restart policy and limits, and
//! an image's names (tags). Volumes and networks have no such changes: the
//! engine fixes them at creation.

use kai_domain::image::split_repo_tag;
use kai_domain::{
    ContainerId, ContainerUpdate, DomainEvent, ImageRef, LogLine, LogQuery, ResourceKind,
    RuntimeError,
};

use crate::containers::ContainerService;
use crate::error::AppError;

impl ContainerService {
    /// ReadLogs: the latest lines a container wrote.
    pub fn logs(&self, id: &ContainerId, query: LogQuery) -> Result<Vec<LogLine>, AppError> {
        self.runtime.logs(id, query).map_err(|e| not_found(e, id))
    }

    /// RenameContainer. The new name follows the engine's naming rule and
    /// must not be taken by another container.
    pub fn rename_container(&self, id: &ContainerId, new_name: &str) -> Result<(), AppError> {
        let new_name = new_name.trim().trim_start_matches('/');
        ContainerId::new(new_name).map_err(|_| {
            AppError::Invalid(format!(
                "{new_name:?} cannot be a container name: use letters, digits, '.', '_' and '-'"
            ))
        })?;
        let all = self.runtime.list_containers(true)?;
        let me = all
            .iter()
            .find(|c| &c.id == id || c.name == id.as_str())
            .ok_or_else(|| AppError::NotFound(id.clone()))?;
        if me.name == new_name {
            return Ok(());
        }
        if all.iter().any(|c| c.name == new_name) {
            return Err(AppError::Invalid(format!(
                "another container is named {new_name}"
            )));
        }
        let old = me.name.clone();
        let result = self.runtime.rename(id, new_name);
        self.publish(
            ResourceKind::Container,
            &old,
            format!("renamed to {new_name}"),
            &result,
        );
        result.map_err(|e| not_found(e, id))
    }

    /// UpdateContainer: restart policy and limits, live. The engine only
    /// sets limits; it cannot take one away, so asking to is refused rather
    /// than silently ignored.
    pub fn update_container(
        &self,
        id: &ContainerId,
        update: ContainerUpdate,
    ) -> Result<(), AppError> {
        let now = self
            .runtime
            .inspect_container(id)
            .map_err(|e| not_found(e, id))?;
        if now.limits.memory_bytes.is_some() && update.limits.memory_bytes.is_none() {
            return Err(AppError::Invalid(
                "The engine cannot remove a memory limit once set; give a larger one instead"
                    .into(),
            ));
        }
        if now.limits.nano_cpus.is_some() && update.limits.nano_cpus.is_none() {
            return Err(AppError::Invalid(
                "The engine cannot remove a CPU limit once set; give a larger one instead".into(),
            ));
        }
        let name = now.name;
        let result = self.runtime.update(id, &update);
        self.publish(
            ResourceKind::Container,
            &name,
            format!("restart {}, limits changed", update.restart),
            &result,
        );
        result.map_err(|e| not_found(e, id))
    }

    /// TagImage: `target` (`repository[:tag]`) also names `image`. A name
    /// already on another image is refused: the engine would move it
    /// silently, and whatever used it would get a different image.
    pub fn tag_image(&self, image: &ImageRef, target: &str) -> Result<ImageRef, AppError> {
        let target = ImageRef::new(target.trim()).map_err(|e| AppError::Invalid(e.to_string()))?;
        let (repository, tag) = match split_repo_tag(target.as_str()) {
            (r, "") => (r, "latest"),
            (r, t) => (r, t),
        };
        if repository.contains('@') {
            return Err(AppError::Invalid("a new name cannot be a digest".into()));
        }
        let full = format!("{repository}:{tag}");
        let images = self.runtime.list_images()?;
        let source = images
            .iter()
            .find(|i| {
                i.id == image.as_str()
                    || i.reference() == image.as_str()
                    || i.is_used_by(image.as_str())
            })
            .ok_or_else(|| AppError::Missing(format!("image {image}")))?;
        if let Some(other) = images.iter().find(|i| i.reference() == full) {
            return if other.id == source.id {
                Ok(target)
            } else {
                Err(AppError::Invalid(format!(
                    "{full} already names another image"
                )))
            };
        }
        let result = self.runtime.tag_image(image, repository, tag);
        self.publish(
            ResourceKind::Image,
            &image.to_string(),
            format!("tagged {full}"),
            &result,
        );
        result.map_err(AppError::Runtime)?;
        ImageRef::new(full).map_err(|e| AppError::Invalid(e.to_string()))
    }

    fn publish(
        &self,
        kind: ResourceKind,
        name: &str,
        change: String,
        result: &Result<(), RuntimeError>,
    ) {
        let at = self.clock.now();
        self.publisher.publish(match result {
            Ok(()) => DomainEvent::ResourceChanged {
                kind,
                name: name.to_owned(),
                change,
                at,
            },
            Err(e) => DomainEvent::ResourceChangeFailed {
                kind,
                name: name.to_owned(),
                change,
                reason: e.to_string(),
                at,
            },
        });
    }
}

fn not_found(e: RuntimeError, id: &ContainerId) -> AppError {
    match e {
        RuntimeError::NotFound(_) => AppError::NotFound(id.clone()),
        e => AppError::Runtime(e),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kai_domain::{ContainerRuntime, ContainerState, ResourceLimits, RestartPolicy};
    use kai_testkit::{FakeEvents, FakeRuntime, FixedClock, RecordingPublisher, container};

    use super::*;

    fn service(runtime: &Arc<FakeRuntime>) -> (ContainerService, Arc<RecordingPublisher>) {
        let published = Arc::new(RecordingPublisher::default());
        let s = ContainerService::new(
            runtime.clone(),
            Arc::new(FakeEvents::default()),
            published.clone(),
            Arc::new(FixedClock::epoch()),
        );
        (s, published)
    }

    fn fixture() -> (Arc<FakeRuntime>, ContainerId) {
        let rt = Arc::new(FakeRuntime::with(vec![
            container("web", ContainerState::Running),
            container("db", ContainerState::Exited),
        ]));
        let id = rt.list_containers(true).unwrap()[0].id.clone();
        (rt, id)
    }

    #[test]
    fn a_container_is_renamed_and_it_is_said() {
        let (rt, id) = fixture();
        let (s, published) = service(&rt);
        s.rename_container(&id, "frontend").unwrap();
        assert!(rt.state_of("frontend").is_some() && rt.state_of("web").is_none());
        assert!(
            published
                .events()
                .iter()
                .any(|e| e.summary().contains("renamed to frontend"))
        );
    }

    #[test]
    fn a_rename_to_a_taken_or_bad_name_is_refused() {
        let (rt, id) = fixture();
        let (s, _) = service(&rt);
        assert!(
            s.rename_container(&id, "db")
                .unwrap_err()
                .to_string()
                .contains("another container")
        );
        assert!(
            s.rename_container(&id, "a/b")
                .unwrap_err()
                .to_string()
                .contains("cannot be a container name")
        );
        assert!(rt.state_of("web").is_some());
    }

    #[test]
    fn restart_policy_and_limits_change_live() {
        let (rt, id) = fixture();
        let (s, _) = service(&rt);
        let update = ContainerUpdate {
            restart: RestartPolicy::UnlessStopped,
            limits: ResourceLimits {
                memory_bytes: Some(512 << 20),
                nano_cpus: Some(1_500_000_000),
            },
        };
        s.update_container(&id, update).unwrap();
        let d = rt.inspect_container(&id).unwrap();
        assert_eq!(d.restart_policy, "unless-stopped");
        assert_eq!(d.limits, update.limits);
    }

    #[test]
    fn a_limit_once_set_cannot_be_taken_away() {
        let (rt, id) = fixture();
        let (s, _) = service(&rt);
        let limited = ContainerUpdate {
            restart: RestartPolicy::No,
            limits: ResourceLimits {
                memory_bytes: Some(256 << 20),
                nano_cpus: None,
            },
        };
        s.update_container(&id, limited).unwrap();
        let cleared = ContainerUpdate {
            restart: RestartPolicy::No,
            limits: ResourceLimits::default(),
        };
        assert!(
            s.update_container(&id, cleared)
                .unwrap_err()
                .to_string()
                .contains("cannot remove a memory limit")
        );
    }

    #[test]
    fn logs_come_back_in_order() {
        let (rt, id) = fixture();
        rt.set_logs("web", &["listening on :80", "GET / 200"]);
        let (s, _) = service(&rt);
        let lines = s.logs(&id, LogQuery::default()).unwrap();
        assert_eq!(
            lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            ["listening on :80", "GET / 200"]
        );
    }

    #[test]
    fn an_image_gets_another_name_but_never_steals_one() {
        let rt = Arc::new(FakeRuntime::with(vec![]));
        let (s, _) = service(&rt);
        let nginx = ImageRef::new("nginx:latest").unwrap();
        assert_eq!(s.tag_image(&nginx, "web").unwrap().as_str(), "web:latest");
        assert!(rt.has_image("web:latest"));
        assert!(
            s.tag_image(&nginx, "redis:alpine")
                .unwrap_err()
                .to_string()
                .contains("another image")
        );
        assert!(s.tag_image(&nginx, "bad name").is_err());
        assert!(
            s.tag_image(&ImageRef::new("ghost:1").unwrap(), "x:1")
                .unwrap_err()
                .to_string()
                .contains("no image")
        );
    }
}
