//! The inspector's Edit tab: what the engine can change on a container that
//! exists (its name, restart policy, memory and CPU limits), and a plain
//! word on what it cannot (image, ports, environment, mounts).

use kai_domain::{ContainerDetails, ContainerId, ContainerUpdate, ResourceLimits, RestartPolicy};
use rune::{El, TextEdit, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Field, Kit, SegmentedControl, TextInput};

use crate::app::Kai;
use crate::inspector::Inspector;
use crate::jobs::Apply;

#[derive(Clone, Debug, Default)]
pub struct EditForm {
    pub name: TextEdit,
    pub restart: RestartPolicy,
    pub retries: TextEdit,
    pub memory: TextEdit,
    pub cpus: TextEdit,
    pub error: Option<String>,
    pub saving: bool,
}

impl EditForm {
    /// The form as the container is now.
    pub fn of(d: &ContainerDetails) -> Self {
        let (name, retries) = match d.restart_policy.split_once(':') {
            Some((n, r)) => (n, r.parse().unwrap_or(0)),
            None => (d.restart_policy.as_str(), 0),
        };
        Self {
            name: TextEdit::new(&d.name),
            restart: RestartPolicy::parse(name, retries).unwrap_or_default(),
            retries: TextEdit::new(if retries > 0 {
                retries.to_string()
            } else {
                String::new()
            }),
            memory: TextEdit::new(
                d.limits
                    .memory_bytes
                    .map(ResourceLimits::memory_text)
                    .unwrap_or_default(),
            ),
            cpus: TextEdit::new(
                d.limits
                    .nano_cpus
                    .map(ResourceLimits::cpus_text)
                    .unwrap_or_default(),
            ),
            error: None,
            saving: false,
        }
    }

    /// The restart policy and limits the form asks for, or what is wrong.
    pub fn update(&self) -> Result<ContainerUpdate, String> {
        let restart = match self.restart {
            RestartPolicy::OnFailure { .. } => {
                let t = self.retries.text.trim();
                let max_retries = if t.is_empty() {
                    0
                } else {
                    t.parse()
                        .map_err(|_| format!("{t:?} is not a number of retries"))?
                };
                RestartPolicy::OnFailure { max_retries }
            }
            p => p,
        };
        Ok(ContainerUpdate {
            restart,
            limits: ResourceLimits {
                memory_bytes: ResourceLimits::parse_memory(&self.memory.text)?,
                nano_cpus: ResourceLimits::parse_cpus(&self.cpus.text)?,
            },
        })
    }
}

impl Kai {
    fn inspected(&self) -> Option<ContainerId> {
        match &self.inspector {
            Inspector::Open { details, .. } => Some(details.id.clone()),
            _ => None,
        }
    }

    pub fn pick_restart(&mut self, policy: RestartPolicy) {
        self.edit.restart = policy;
    }

    pub fn rename_inspected(&mut self) {
        let Some(id) = self.inspected() else { return };
        let name = self.edit.name.text.trim().to_owned();
        let service = self.services.containers.clone();
        self.edit_job(move || {
            service
                .rename_container(&id, &name)
                .map(|()| format!("Renamed to {name}"))
        });
    }

    pub fn apply_update(&mut self) {
        let Some(id) = self.inspected() else { return };
        let update = match self.edit.update() {
            Ok(u) => u,
            Err(e) => {
                self.edit.error = Some(e);
                return;
            }
        };
        let service = self.services.containers.clone();
        self.edit_job(move || {
            service
                .update_container(&id, update)
                .map(|()| "Saved restart policy and limits".to_owned())
        });
    }

    /// Runs an edit; success refreshes the list and the inspector, a refusal
    /// stays on the form.
    fn edit_job(
        &mut self,
        work: impl FnOnce() -> Result<String, kai_application::AppError> + Send + 'static,
    ) {
        if self.edit.saving {
            return;
        }
        self.edit.saving = true;
        self.edit.error = None;
        self.jobs.run("kai-edit", move || {
            let result = work().map_err(|e| e.to_string());
            Box::new(move |k: &mut Kai, _: &mut Tx| {
                k.edit.saving = false;
                match result {
                    Ok(done) => {
                        k.done(done);
                        k.refresh();
                        k.reinspect();
                    }
                    Err(e) => k.edit.error = Some(e),
                }
            }) as Apply
        });
    }
}

pub fn tab(s: &Kai, k: &Kit) -> El {
    let f = &s.edit;
    let field = |key: &str,
                 label: &str,
                 hint: &str,
                 placeholder: &str,
                 edit: &TextEdit,
                 access: fn(&mut Kai) -> &mut TextEdit| {
        let field = Field::new().label(label.to_owned());
        // A hint line only when there is a hint: an empty one would push the
        // field up from the button beside it.
        let field = if hint.is_empty() {
            field
        } else {
            field.suffix(hint.to_owned())
        };
        field
            .control(
                TextInput::new(edit)
                    .label(label.to_owned())
                    .placeholder(placeholder.to_owned())
                    .width(None)
                    .disabled(f.saving)
                    .on_edit(access)
                    .build(k)
                    .key(key.to_owned()),
            )
            .build(k)
            .grow(1.0)
    };
    let name = row()
        .w_full()
        .gap(8.0)
        .items_end()
        .child(field("edit-name", "Name", "", "web", &f.name, |s| {
            &mut s.edit.name
        }))
        .child(
            Button::new("Rename")
                .disabled(f.saving)
                .on_press(|s: &mut Kai| s.rename_inspected())
                .build(k)
                .key("edit-rename"),
        );
    let labels: Vec<&str> = RestartPolicy::CHOICES.iter().map(|p| p.label()).collect();
    let picked = RestartPolicy::CHOICES
        .iter()
        .position(|p| p.same_kind(f.restart));
    let mut restart = col()
        .w_full()
        .gap(6.0)
        .child(text("Restart").font(k.ty.ui_medium).color(k.c.text_base))
        .child(
            SegmentedControl::new(&labels, picked)
                .width(None)
                .label("Restart policy")
                .on_pick(|s: &mut Kai, i: usize, _: &mut Tx| {
                    s.pick_restart(RestartPolicy::CHOICES[i])
                })
                .build(k)
                .key("edit-restart"),
        );
    if matches!(f.restart, RestartPolicy::OnFailure { .. }) {
        restart = restart.child(field(
            "edit-retries",
            "Most retries",
            "Empty: no limit",
            "5",
            &f.retries,
            |s| &mut s.edit.retries,
        ));
    }
    let limits = row()
        .w_full()
        .gap(12.0)
        .child(field(
            "edit-memory",
            "Memory limit",
            "Such as 512m or 2g; empty: none",
            "512m",
            &f.memory,
            |s| &mut s.edit.memory,
        ))
        .child(field(
            "edit-cpus",
            "CPUs",
            "Such as 1.5; empty: none",
            "1.5",
            &f.cpus,
            |s| &mut s.edit.cpus,
        ));
    let mut out = col()
        .key("edit")
        .w_full()
        .gap(16.0)
        .child(name)
        .child(restart)
        .child(limits)
        .child(
            row().w_full().justify_end().child(
                Button::new(if f.saving { "Saving…" } else { "Apply" })
                    .variant(ButtonVariant::Contrast)
                    .disabled(f.saving)
                    .on_press(|s: &mut Kai| s.apply_update())
                    .build(k)
                    .key("edit-apply"),
            ),
        );
    if let Some(e) = &f.error {
        out = out.child(
            text(e.clone())
                .key("edit-error")
                .font(k.ty.small)
                .color(k.c.danger.fg)
                .wrap()
                .w_full(),
        );
    }
    out.child(
        text("Changes apply at once, without a restart. The image, ports, environment and mounts are fixed when a container is created: to change them, create a new container.")
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(restart: RestartPolicy, retries: &str, memory: &str, cpus: &str) -> EditForm {
        EditForm {
            restart,
            retries: TextEdit::new(retries),
            memory: TextEdit::new(memory),
            cpus: TextEdit::new(cpus),
            ..EditForm::default()
        }
    }

    #[test]
    fn the_form_becomes_an_update() {
        let u = form(
            RestartPolicy::OnFailure { max_retries: 0 },
            "3",
            "512m",
            "1.5",
        )
        .update()
        .unwrap();
        assert_eq!(u.restart, RestartPolicy::OnFailure { max_retries: 3 });
        assert_eq!(
            u.limits,
            ResourceLimits {
                memory_bytes: Some(512 << 20),
                nano_cpus: Some(1_500_000_000)
            }
        );
        assert_eq!(
            form(RestartPolicy::Always, "", "", "")
                .update()
                .unwrap()
                .limits,
            ResourceLimits::default()
        );
    }

    #[test]
    fn the_form_says_what_is_wrong() {
        assert!(
            form(RestartPolicy::No, "", "lots", "")
                .update()
                .unwrap_err()
                .contains("memory size")
        );
        assert!(form(RestartPolicy::No, "", "", "-1").update().is_err());
        assert!(
            form(RestartPolicy::OnFailure { max_retries: 0 }, "x", "", "")
                .update()
                .unwrap_err()
                .contains("retries")
        );
    }
}
