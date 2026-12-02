//! The window's root view: sidebar, section content and status bar.
//!
//! Every use case runs on a background thread (`background_spawn`); results
//! come back to the UI thread through `Entity::update`. The engine's event
//! stream is followed on its own thread and only *triggers* refreshes, which
//! go through the ListContainers use case like any other.

use std::collections::HashSet;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Div, ElementId, FocusHandle, FontWeight, KeyBinding,
    KeyDownEvent, SharedString, Stateful, Subscription, Task, Window, actions, div, px, rgb,
};
use kai_application::{
    ActivityFeed, AppError, ContainerActionRequest, ContainerList, ContainerService, EngineService,
    EngineStart, EngineStatus, ListContainers, NetworkService, PortCheckService,
    RemoveImageRequest, RemoveNetworkRequest, RemoveVolumeRequest, VolumeService,
};
use kai_domain::{
    Container, ContainerAction, ContainerCreateRequest, ContainerDetails, ContainerId,
    ContainerState, ContainerStatsSummary, SearchCategory,
};

use crate::command_palette::{CommandPalette, CommandPaletteAction};
use crate::components::{Button, ButtonSize, ButtonVariant, status_dot};
use crate::container_detail::DetailTab;
use crate::create_container::{CreateContainerState, FocusedField};
use crate::infra::{self, InfraState, PendingConfirm, PortConflictState};
use crate::model::{self, NAV, NavItem, RowButton, Section};
use crate::theme::{Theme, ThemePreference};

use crate::state_machine::{ActionEffect, ActionEvent, ActionState, step_action};

actions!(
    kai,
    [
        Refresh,
        ShowOverview,
        ShowContainers,
        ShowImages,
        ShowVolumes,
        ShowNetworks,
        ShowSettings,
        ToggleStopped,
        ToggleCommandPalette,
        Dismiss,
        SelectNext,
        SelectPrev,
        ConfirmSelection
    ]
);

const KEY_CONTEXT: &str = "KaiShell";

/// The shell's keyboard shortcuts (`secondary` is ⌘ on macOS, Ctrl elsewhere).
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("secondary-r", Refresh, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-1", ShowOverview, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-2", ShowContainers, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-4", ShowImages, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-5", ShowVolumes, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-6", ShowNetworks, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-3", ShowSettings, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-,", ShowSettings, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-shift-a", ToggleStopped, Some(KEY_CONTEXT)),
        KeyBinding::new("secondary-k", ToggleCommandPalette, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", Dismiss, Some(KEY_CONTEXT)),
        KeyBinding::new("down", SelectNext, Some(KEY_CONTEXT)),
        KeyBinding::new("up", SelectPrev, Some(KEY_CONTEXT)),
        KeyBinding::new("enter", ConfirmSelection, Some(KEY_CONTEXT)),
    ]);
}

/// The use cases the shell drives. Built by a composition root.
#[derive(Clone)]
pub struct Services {
    pub containers: Arc<ContainerService>,
    pub activity: Arc<ActivityFeed>,
    pub engine: Arc<EngineService>,
    pub volumes: Arc<VolumeService>,
    pub networks: Arc<NetworkService>,
    pub ports: Arc<PortCheckService>,
}

impl std::fmt::Debug for Services {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Services").finish_non_exhaustive()
    }
}

/// Background behaviour, switchable so tests stay deterministic.
#[derive(Clone, Copy, Debug)]
pub struct ShellOptions {
    /// Refresh this often regardless of events (status lines like "Up 5
    /// minutes" age, and an engine that comes back is noticed).
    pub poll_every: Option<Duration>,
    /// Follow the engine's event stream for immediate refreshes.
    pub watch_engine: bool,
    /// Dark, light, or follow the operating system.
    pub theme: ThemePreference,
}

impl Default for ShellOptions {
    fn default() -> Self {
        Self {
            poll_every: Some(Duration::from_secs(5)),
            watch_engine: true,
            theme: ThemePreference::System,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Done(String),
    Failed(String),
}

pub struct Shell {
    services: Services,
    focus: FocusHandle,
    section: Section,
    status: Option<EngineStatus>,
    list: ContainerList,
    images: Vec<kai_domain::ContainerImage>,
    infra: InfraState,
    show_stopped: bool,
    busy: HashSet<ContainerId>,
    confirming: Option<(ContainerId, ContainerAction, rune_core::machine::Attempt)>,
    action_seq: rune_core::machine::Seq,
    action_state: ActionState,
    notice: Option<Notice>,
    palette: Option<CommandPalette>,
    selected_container: Option<ContainerDetails>,
    active_detail_tab: DetailTab,
    create_modal: Option<CreateContainerState>,
    refreshing: Option<Task<()>>,
    refresh_again: bool,
    /// Kai is starting the engine it ships with.
    starting_engine: bool,
    theme: ThemePreference,
    _appearance: Subscription,
    _background: Vec<Task<()>>,
}

impl std::fmt::Debug for Shell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shell")
            .field("section", &self.section)
            .finish_non_exhaustive()
    }
}

impl Shell {
    pub fn new(
        services: Services,
        options: ShellOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Repaint at once when the OS switches between dark and light.
        let appearance = cx.observe_window_appearance(window, |_, _, cx| cx.notify());
        let mut background = Vec::new();
        if options.watch_engine {
            background.push(Self::watch(services.containers.clone(), cx));
        }
        if let Some(every) = options.poll_every {
            background.push(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(every).await;
                    if this.update(cx, |s, cx| s.refresh(cx)).is_err() {
                        break;
                    }
                }
            }));
        }
        let mut shell = Self {
            services,
            focus,
            section: Section::Overview,
            status: None,
            list: ContainerList::default(),
            images: Vec::new(),
            infra: InfraState::default(),
            show_stopped: true,
            busy: HashSet::new(),
            confirming: None,
            action_seq: rune_core::machine::Seq::default(),
            action_state: ActionState::default(),
            notice: None,
            palette: None,
            selected_container: None,
            active_detail_tab: DetailTab::Overview,
            create_modal: None,
            refreshing: None,
            refresh_again: false,
            starting_engine: false,
            theme: options.theme,
            _appearance: appearance,
            _background: background,
        };
        if shell.services.engine.can_start() {
            shell.start_engine(cx);
        } else {
            shell.refresh(cx);
        }
        shell
    }

    /// Follows engine events on a thread of its own (the port blocks), and
    /// turns bursts of them into one refresh. Reconnects every 2 s while the
    /// shell is alive; the thread ends at the next event after it is gone.
    fn watch(service: Arc<ContainerService>, cx: &mut Context<Self>) -> Task<()> {
        let (tx, mut rx) = mpsc::unbounded::<()>();
        let spawned = std::thread::Builder::new()
            .name("kai-engine-events".into())
            .spawn(move || {
                loop {
                    let _ = service.watch_changes(&mut |_| {
                        if tx.unbounded_send(()).is_ok() {
                            ControlFlow::Continue(())
                        } else {
                            ControlFlow::Break(())
                        }
                    });
                    if tx.is_closed() {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
            });
        if spawned.is_err() {
            // Polling still refreshes; only the immediacy is lost.
            return Task::ready(());
        }
        cx.spawn(async move |this, cx| {
            while rx.next().await.is_some() {
                // Engines send events in bursts (create, start, attach…).
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                while rx.try_recv().is_ok() {}
                if this.update(cx, |s, cx| s.refresh(cx)).is_err() {
                    break;
                }
            }
        })
    }

    /// Re-reads engine status and containers. At most one refresh runs; a
    /// request during one queues exactly one more.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.refreshing.is_some() {
            self.refresh_again = true;
            return;
        }
        let service = self.services.containers.clone();
        let volumes = self.services.volumes.clone();
        let networks = self.services.networks.clone();
        self.refreshing = Some(cx.spawn(async move |this, cx| {
            let (status, list, images, vols, nets) = cx
                .background_spawn(async move {
                    let status = service.engine_status();
                    let (list, images, vols, nets) = match status {
                        EngineStatus::Connected(_) => {
                            let l = service
                                .list_containers(ListContainers {
                                    include_stopped: true,
                                })
                                .map_err(|e| e.to_string());
                            let img = service.list_images().unwrap_or_default();
                            let v = volumes.list_volumes().unwrap_or_default();
                            let n = networks.list_networks().unwrap_or_default();
                            (l, img, v, n)
                        }
                        EngineStatus::Unreachable(_) => (
                            Ok(ContainerList::default()),
                            Vec::new(),
                            Default::default(),
                            Vec::new(),
                        ),
                    };
                    (status, list, images, vols, nets)
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.refreshing = None;
                s.status = Some(status);
                s.images = images;
                s.infra.volumes = vols;
                s.infra.networks = nets;
                match list {
                    Ok(list) => s.list = list,
                    Err(e) => s.notice = Some(Notice::Failed(e)),
                }
                if s.refresh_again {
                    s.refresh_again = false;
                    s.refresh(cx);
                }
                cx.notify();
            });
        }));
    }

    /// StartEngine: starts the engine Kai ships with if it is not running,
    /// then refreshes. Does nothing while a start is under way.
    pub fn start_engine(&mut self, cx: &mut Context<Self>) {
        if self.starting_engine {
            return;
        }
        self.starting_engine = true;
        cx.notify();
        let engine = self.services.engine.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { engine.ensure_running() })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.starting_engine = false;
                match result {
                    Ok(EngineStart::Started(info)) => {
                        s.notice = Some(Notice::Done(format!(
                            "Started Kiri {}",
                            info.engine_version
                        )))
                    }
                    Ok(EngineStart::AlreadyRunning(_)) => {}
                    Ok(EngineStart::NotRunning(why)) => s.notice = Some(Notice::Failed(why)),
                    Err(e) => {
                        s.notice = Some(Notice::Failed(format!(
                            "Could not start Kiri's engine: {e}"
                        )))
                    }
                }
                s.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn is_starting_engine(&self) -> bool {
        self.starting_engine
    }

    pub fn show(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        cx.notify();
    }

    pub fn section(&self) -> Section {
        self.section
    }

    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    pub fn containers(&self) -> &[Container] {
        &self.list.containers
    }

    pub fn images(&self) -> &[kai_domain::ContainerImage] {
        &self.images
    }

    pub fn run_image(&mut self, image_name: &str, cx: &mut Context<Self>) {
        let mut modal = CreateContainerState::default();
        modal.image = image_name.to_string();
        self.create_modal = Some(modal);
        cx.notify();
    }

    /// Asks to remove an image (by `repository:tag`, or ID when untagged):
    /// it is removed only after Confirm.
    pub fn delete_image(&mut self, image: &str, cx: &mut Context<Self>) {
        match kai_domain::ImageRef::new(image) {
            Ok(r) => self.ask_confirm(PendingConfirm::RemoveImage(r), cx),
            Err(e) => {
                self.notice = Some(Notice::Failed(e.to_string()));
                cx.notify();
            }
        }
    }

    pub fn infra(&self) -> &InfraState {
        &self.infra
    }

    /// Shows a destructive action's Confirm / Cancel in place.
    pub fn ask_confirm(&mut self, c: PendingConfirm, cx: &mut Context<Self>) {
        self.infra.confirm = Some(c);
        cx.notify();
    }

    pub fn cancel_confirm(&mut self, cx: &mut Context<Self>) {
        self.infra.confirm = None;
        cx.notify();
    }

    /// Runs the destructive action that was confirmed.
    pub fn run_confirmed(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.infra.confirm.take() else {
            return;
        };
        let containers = self.services.containers.clone();
        let volumes = self.services.volumes.clone();
        let networks = self.services.networks.clone();
        let net_name = |id: &kai_domain::NetworkId, nets: &[kai_domain::Network]| {
            nets.iter()
                .find(|n| &n.id == id)
                .map_or_else(|| id.short().to_owned(), |n| n.name.clone())
        };
        match c {
            PendingConfirm::RemoveImage(image) => self.run_infra(cx, move || {
                containers
                    .remove_image(RemoveImageRequest {
                        image: image.clone(),
                        confirmed: true,
                    })
                    .map(|()| format!("Removed image {image}"))
            }),
            PendingConfirm::RemoveVolume(name) => self.run_infra(cx, move || {
                volumes
                    .remove_volume(RemoveVolumeRequest {
                        name: name.clone(),
                        confirmed: true,
                    })
                    .map(|()| format!("Removed volume {name}"))
            }),
            PendingConfirm::PruneVolumes => self.run_infra(cx, move || {
                volumes.prune_volumes(true).map(|r| {
                    format!(
                        "Pruned {} unused volumes, freed {}",
                        r.removed.len(),
                        kai_domain::bytes::format_size(r.reclaimed_bytes)
                    )
                })
            }),
            PendingConfirm::RemoveNetwork(id) => {
                let name = net_name(&id, &self.infra.networks);
                self.run_infra(cx, move || {
                    networks
                        .remove_network(RemoveNetworkRequest {
                            id,
                            confirmed: true,
                        })
                        .map(|()| format!("Removed network {name}"))
                })
            }
        }
    }

    /// Runs one infrastructure use case on a background thread. Its outcome
    /// becomes the notice, and the lists refresh.
    fn run_infra(
        &mut self,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> Result<String, AppError> + Send + 'static,
    ) {
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx.background_spawn(async move { job() }).await;
            let _ = this.update(cx, |s, cx| {
                s.notice = Some(match res {
                    Ok(m) => Notice::Done(m),
                    Err(e) => Notice::Failed(e.to_string()),
                });
                s.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_volume_form(&mut self, cx: &mut Context<Self>) {
        self.close_dialogs();
        self.infra.volume_form = Some(infra::volume_form());
        cx.notify();
    }

    pub fn open_network_form(&mut self, cx: &mut Context<Self>) {
        self.close_dialogs();
        self.infra.network_form = Some(infra::network_form());
        cx.notify();
    }

    pub fn open_connect(&mut self, network: kai_domain::NetworkId, cx: &mut Context<Self>) {
        self.close_dialogs();
        self.infra.connect_to = Some(network);
        cx.notify();
    }

    fn close_dialogs(&mut self) {
        self.infra.volume_form = None;
        self.infra.network_form = None;
        self.infra.connect_to = None;
    }

    pub fn close_infra_dialogs(&mut self, cx: &mut Context<Self>) {
        self.close_dialogs();
        cx.notify();
    }

    pub fn focus_form_field(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(f) = self.infra.form_mut() {
            f.focus(i);
        }
        cx.notify();
    }

    pub fn toggle_network_internal(&mut self, cx: &mut Context<Self>) {
        if let Some(f) = &mut self.infra.network_form {
            f.toggle = !f.toggle;
        }
        cx.notify();
    }

    /// CreateVolume from the dialog. The dialog stays open, with the
    /// reason, when the input or the engine refuses.
    pub fn submit_volume_form(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &mut self.infra.volume_form else {
            return;
        };
        let req = match infra::volume_request(form) {
            Ok(r) => r,
            Err(e) => {
                form.error = Some(e);
                cx.notify();
                return;
            }
        };
        let service = self.services.volumes.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { service.create_volume(req) })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(v) => {
                        s.infra.volume_form = None;
                        s.notice = Some(Notice::Done(format!("Created volume {}", v.name)));
                        s.refresh(cx);
                    }
                    Err(e) => {
                        if let Some(f) = &mut s.infra.volume_form {
                            f.error = Some(e.to_string());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// CreateNetwork from the dialog, as CreateVolume.
    pub fn submit_network_form(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &mut self.infra.network_form else {
            return;
        };
        let req = match infra::network_request(form) {
            Ok(r) => r,
            Err(e) => {
                form.error = Some(e);
                cx.notify();
                return;
            }
        };
        let name = req.name.clone();
        let service = self.services.networks.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { service.create_network(req) })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(_) => {
                        s.infra.network_form = None;
                        s.notice = Some(Notice::Done(format!("Created network {name}")));
                        s.refresh(cx);
                    }
                    Err(e) => {
                        if let Some(f) = &mut s.infra.network_form {
                            f.error = Some(e.to_string());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn connect_container(
        &mut self,
        network: kai_domain::NetworkId,
        container: ContainerId,
        name: String,
        cx: &mut Context<Self>,
    ) {
        self.infra.connect_to = None;
        let service = self.services.networks.clone();
        self.run_infra(cx, move || {
            service
                .connect(&network, &container, &name)
                .map(|()| format!("Connected {name}"))
        });
    }

    pub fn disconnect_container(
        &mut self,
        network: kai_domain::NetworkId,
        container: ContainerId,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let service = self.services.networks.clone();
        self.run_infra(cx, move || {
            service
                .disconnect(&network, &container, &name)
                .map(|()| format!("Disconnected {name}"))
        });
    }

    pub fn port_conflict(&self) -> Option<&PortConflictState> {
        self.infra.port_conflict.as_ref()
    }

    /// Back to the create dialog, to choose other ports by hand.
    pub fn dismiss_port_conflict(&mut self, cx: &mut Context<Self>) {
        self.infra.port_conflict = None;
        cx.notify();
    }

    /// Creates the held-back container with each taken port swapped for
    /// the free one suggested.
    pub fn accept_port_remap(&mut self, cx: &mut Context<Self>) {
        let Some(pc) = self.infra.port_conflict.take() else {
            return;
        };
        let req = PortCheckService::remap(&pc.request, &pc.conflicts);
        self.create_container_now(req, cx);
    }

    pub fn is_refreshing(&self) -> bool {
        self.refreshing.is_some()
    }

    pub fn is_command_palette_open(&self) -> bool {
        self.palette.is_some()
    }

    pub fn inspect_container_by_id(&mut self, id: ContainerId, cx: &mut Context<Self>) {
        let service = self.services.containers.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { service.inspect_container(&id) })
                .await;
            let _ = this.update(cx, |s, cx| {
                match res {
                    Ok(details) => {
                        s.selected_container = Some(details);
                        s.active_detail_tab = DetailTab::Overview;
                        s.show(Section::Containers, cx);
                    }
                    Err(e) => {
                        s.notice = Some(Notice::Failed(e.to_string()));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn back_to_container_list(&mut self, cx: &mut Context<Self>) {
        self.selected_container = None;
        cx.notify();
    }

    pub fn open_create_modal(&mut self, cx: &mut Context<Self>) {
        self.create_modal = Some(CreateContainerState::default());
        cx.notify();
    }

    pub fn close_create_modal(&mut self, cx: &mut Context<Self>) {
        self.create_modal = None;
        cx.notify();
    }

    pub fn is_create_modal_open(&self) -> bool {
        self.create_modal.is_some()
    }

    pub fn create_modal(&self) -> Option<&CreateContainerState> {
        self.create_modal.as_ref()
    }

    pub fn open_edit_container_modal(&mut self, container: &Container, cx: &mut Context<Self>) {
        self.create_modal = Some(CreateContainerState::for_edit(container));
        cx.notify();
    }

    /// Create Container: first checks that the host ports it would publish
    /// are free (not when editing: the container being replaced holds its
    /// own ports until it is removed). Taken ports open the port-conflict
    /// dialog instead of a failed start.
    pub fn submit_create_container(&mut self, req: ContainerCreateRequest, cx: &mut Context<Self>) {
        let editing = self
            .create_modal
            .as_ref()
            .is_some_and(|m| m.editing_container_id.is_some());
        if editing || req.port_mappings.is_empty() {
            self.create_container_now(req, cx);
            return;
        }
        let ports = self.services.ports.clone();
        cx.spawn(async move |this, cx| {
            let checked = req.clone();
            let conflicts = cx
                .background_spawn(async move { ports.check_create(&checked) })
                .await;
            let _ = this.update(cx, |s, cx| {
                if conflicts.is_empty() {
                    s.create_container_now(req, cx);
                } else {
                    s.infra.port_conflict = Some(PortConflictState {
                        request: req,
                        conflicts,
                    });
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn create_container_now(&mut self, req: ContainerCreateRequest, cx: &mut Context<Self>) {
        let service = self.services.containers.clone();
        let editing_id = self
            .create_modal
            .as_ref()
            .and_then(|m| m.editing_container_id.clone());
        let to_stop_remove = editing_id.clone();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    if let Some(old_id) = &to_stop_remove {
                        let _ = service.perform_action(kai_application::ContainerActionRequest {
                            id: old_id.clone(),
                            action: ContainerAction::Stop,
                            confirmed: false,
                        });
                        let _ = service.perform_action(kai_application::ContainerActionRequest {
                            id: old_id.clone(),
                            action: ContainerAction::Remove,
                            confirmed: true,
                        });
                    }
                    service.create_container(&req)
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.create_modal = None;
                match res {
                    Ok(id) => {
                        let msg = if editing_id.is_some() {
                            format!("Updated container {} configuration", id.short())
                        } else {
                            format!("Created container {}", id.short())
                        };
                        s.notice = Some(Notice::Done(msg));
                        s.refresh(cx);
                    }
                    Err(e) => {
                        s.notice = Some(Notice::Failed(format!("Failed to save container: {e}")));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_command_palette(&mut self, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.palette = None;
        } else {
            self.palette = Some(CommandPalette::new(&self.list.containers));
        }
        cx.notify();
    }

    pub fn palette_next(&mut self, cx: &mut Context<Self>) {
        if let Some(palette) = &mut self.palette {
            palette.select_next();
            cx.notify();
        }
    }

    pub fn palette_prev(&mut self, cx: &mut Context<Self>) {
        if let Some(palette) = &mut self.palette {
            palette.select_prev();
            cx.notify();
        }
    }

    pub fn palette_confirm(&mut self, cx: &mut Context<Self>) {
        if let Some(palette) = &self.palette {
            if let Some(item) = palette.selected_item().cloned() {
                let action = match item.category {
                    SearchCategory::Navigation => CommandPaletteAction::Navigate(item.id),
                    SearchCategory::Action => CommandPaletteAction::ExecuteQuickAction(item.id),
                    SearchCategory::Container => CommandPaletteAction::SelectContainer(item.id),
                    SearchCategory::Setting => {
                        CommandPaletteAction::Navigate("nav:settings".to_string())
                    }
                };
                self.handle_palette_action(action, cx);
            }
        }
    }

    pub fn handle_palette_action(&mut self, action: CommandPaletteAction, cx: &mut Context<Self>) {
        match action {
            CommandPaletteAction::Navigate(dest) => {
                self.palette = None;
                if dest == "nav:overview" {
                    self.show(Section::Overview, cx);
                } else if dest == "nav:containers" {
                    self.show(Section::Containers, cx);
                } else if dest == "nav:images" {
                    self.show(Section::Images, cx);
                } else if dest == "nav:volumes" {
                    self.show(Section::Volumes, cx);
                } else if dest == "nav:networks" {
                    self.show(Section::Networks, cx);
                } else if dest == "nav:settings" {
                    self.show(Section::Settings, cx);
                } else {
                    let label = dest.strip_prefix("nav:").unwrap_or(&dest);
                    self.notice = Some(Notice::Done(format!("Selected {label}")));
                    cx.notify();
                }
            }
            CommandPaletteAction::ExecuteQuickAction(act) => {
                self.palette = None;
                if act.contains("Refresh") {
                    self.refresh(cx);
                } else if act.contains("ToggleStopped") {
                    self.show_stopped = !self.show_stopped;
                    cx.notify();
                } else if act.contains("StartEngine") {
                    self.start_engine(cx);
                }
            }
            CommandPaletteAction::SelectContainer(_) => {
                self.palette = None;
                self.show(Section::Containers, cx);
            }
            CommandPaletteAction::Close => {
                self.palette = None;
                cx.notify();
            }
        }
    }

    /// A row button was pressed. Driven through Rune Core state machine.
    pub fn press(&mut self, id: ContainerId, button: RowButton, cx: &mut Context<Self>) {
        let event = match button {
            RowButton::CancelConfirm => ActionEvent::Cancel,
            RowButton::Action(a) => ActionEvent::Request(id, a),
            RowButton::Confirm(_) => {
                if let Some((_, _, attempt)) = self.confirming {
                    ActionEvent::Confirm(attempt)
                } else {
                    return;
                }
            }
        };

        let effects = step_action(&mut self.action_seq, &mut self.action_state, event);
        for effect in effects {
            match effect {
                ActionEffect::PromptConfirmation(cid, act) => {
                    if let ActionState::Confirming { attempt, .. } = self.action_state {
                        self.confirming = Some((cid, act, attempt));
                    }
                }
                ActionEffect::Execute(cid, act, attempt) => {
                    self.confirming = None;
                    self.perform_with_attempt(cid, act, attempt, cx);
                }
                ActionEffect::NotifyDone(msg) => {
                    self.notice = Some(Notice::Done(msg));
                }
                ActionEffect::NotifyFailed(err) => {
                    self.notice = Some(Notice::Failed(err));
                }
            }
        }
        cx.notify();
    }

    fn perform(
        &mut self,
        id: ContainerId,
        action: ContainerAction,
        _confirmed: bool,
        cx: &mut Context<Self>,
    ) {
        let attempt = self.action_seq.next();
        self.perform_with_attempt(id, action, attempt, cx);
    }

    fn perform_with_attempt(
        &mut self,
        id: ContainerId,
        action: ContainerAction,
        attempt: rune_core::machine::Attempt,
        cx: &mut Context<Self>,
    ) {
        self.busy.insert(id.clone());
        let service = self.services.containers.clone();
        cx.spawn(async move |this, cx| {
            let req = ContainerActionRequest {
                id: id.clone(),
                action,
                confirmed: true,
            };
            let result = cx
                .background_spawn(async move { service.perform_action(req) })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.busy.remove(&id);
                match result {
                    Ok(out) => {
                        let _ = step_action(
                            &mut s.action_seq,
                            &mut s.action_state,
                            ActionEvent::Finished(attempt),
                        );
                        s.notice = Some(Notice::Done(model::done_notice(out.action, &out.name)));
                    }
                    Err(e) => {
                        let err_msg = e.to_string();
                        let _ = step_action(
                            &mut s.action_seq,
                            &mut s.action_state,
                            ActionEvent::Failed(attempt, err_msg.clone()),
                        );
                        s.notice = Some(Notice::Failed(err_msg));
                    }
                }
                s.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

// ---------------------------------------------------------------- rendering

fn id(parts: &[&str]) -> ElementId {
    ElementId::Name(SharedString::from(parts.join(":")))
}

fn button(theme: &Theme, key: ElementId, label: &'static str, danger: bool) -> Stateful<Div> {
    Button::new(key, label)
        .variant(if danger {
            ButtonVariant::Danger
        } else {
            ButtonVariant::Secondary
        })
        .size(ButtonSize::Sm)
        .render(theme)
}

fn state_colour(theme: &Theme, state: &ContainerState) -> u32 {
    match state {
        ContainerState::Running => theme.ok,
        ContainerState::Paused | ContainerState::Restarting | ContainerState::Removing => {
            theme.warn
        }
        ContainerState::Dead => theme.danger,
        _ => theme.muted,
    }
}

impl Shell {
    fn sidebar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut nav = div()
            .id("nav")
            .flex()
            .flex_col()
            .gap(px(1.))
            .px_2()
            .pb_3()
            .overflow_y_scroll()
            .flex_1();
        for (group, items) in NAV {
            if !group.is_empty() {
                nav = nav.child(
                    div()
                        .pt_3()
                        .pb_1()
                        .px_2()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(theme.faint))
                        .child(group.to_uppercase()),
                );
            }
            for item in *items {
                nav = nav.child(match *item {
                    NavItem::Live(section) => {
                        let active = self.section == section;
                        div()
                            .id(id(&["nav", section.title()]))
                            .px_2()
                            .py(px(5.))
                            .rounded_md()
                            .text_sm()
                            .cursor_pointer()
                            .text_color(rgb(if active { theme.text } else { theme.muted }))
                            .when(active, |d| {
                                d.bg(rgb(theme.surface_hover))
                                    .font_weight(FontWeight::MEDIUM)
                            })
                            .hover(|d| d.bg(rgb(theme.surface_hover)))
                            .on_click(cx.listener(move |s, _, _, cx| s.show(section, cx)))
                            .child(section.title())
                            .into_any_element()
                    }
                    NavItem::Planned { label, phase } => div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .px_2()
                        .py(px(5.))
                        .text_sm()
                        .text_color(rgb(theme.faint))
                        .child(label)
                        .child(div().text_xs().child(format!("P{phase}")))
                        .into_any_element(),
                });
            }
        }
        div()
            .flex()
            .flex_col()
            .w(px(220.))
            .h_full()
            .bg(rgb(theme.sidebar))
            .border_r_1()
            .border_color(rgb(theme.border))
            .child(
                div()
                    .px_4()
                    .pt_4()
                    .pb_2()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(theme.text))
                            .child("Kai"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(theme.muted))
                            .child("AI agents on Kiri"),
                    ),
            )
            .child(nav)
    }

    fn header(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut right = div().flex().gap_2().items_center();
        if self.refreshing.is_some() {
            right = right.child(
                div()
                    .text_xs()
                    .text_color(rgb(theme.faint))
                    .child("Refreshing…"),
            );
        }
        if self.section == Section::Containers {
            right = right.child(
                button(theme, "new-container-btn".into(), "+ New Container", false).on_click(
                    cx.listener(|s, _, _, cx| {
                        s.open_create_modal(cx);
                    }),
                ),
            );
            let label = if self.show_stopped {
                "Hide stopped"
            } else {
                "Show stopped"
            };
            right = right.child(
                button(theme, "toggle-stopped".into(), label, false).on_click(cx.listener(
                    |s, _, _, cx| {
                        s.show_stopped = !s.show_stopped;
                        cx.notify();
                    },
                )),
            );
        } else if self.section == Section::Images {
            right = right.child(
                button(theme, "pull-image-btn".into(), "+ Pull Image", false).on_click(
                    cx.listener(|s, _, _, cx| {
                        s.open_create_modal(cx);
                    }),
                ),
            );
        } else if self.section == Section::Volumes {
            right = right.child(crate::infra_views::volumes_header_actions(
                theme,
                &self.infra,
                cx,
            ));
        } else if self.section == Section::Networks {
            right = right.child(
                Button::new("create-network", "+ Create Network")
                    .size(ButtonSize::Sm)
                    .primary()
                    .render(theme)
                    .on_click(cx.listener(|s, _, _, cx| s.open_network_form(cx))),
            );
        }
        let search_btn = div()
            .id("header-search-btn")
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py(px(3.))
            .rounded_md()
            .border_1()
            .border_color(rgb(theme.border))
            .bg(rgb(theme.surface))
            .text_xs()
            .text_color(rgb(theme.muted))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(theme.surface_hover)))
            .on_click(cx.listener(|s, _, _, cx| s.toggle_command_palette(cx)))
            .child(div().text_color(rgb(theme.faint)).child("⌕"))
            .child(div().child("Search…"))
            .child(
                div()
                    .px(px(4.))
                    .py(px(1.))
                    .rounded_md()
                    .bg(rgb(theme.surface_hover))
                    .text_xs()
                    .text_color(rgb(theme.faint))
                    .child("⌘K"),
            );
        right = right.child(search_btn);
        right = right.child(
            button(theme, "refresh".into(), "Refresh", false)
                .on_click(cx.listener(|s, _, _, cx| s.refresh(cx))),
        );
        let title_block = if self.section == Section::Overview {
            div()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(theme.text))
                        .child(self.section.title()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(theme.muted))
                        .child("Your development workspace at a glance"),
                )
        } else if self.section == Section::Images {
            div()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(theme.text))
                        .child("Images"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(theme.muted))
                        .child("Local container image cache and registry downloads"),
                )
        } else if matches!(self.section, Section::Volumes | Section::Networks) {
            let sub = if self.section == Section::Volumes {
                format!(
                    "{} volumes · {} used on disk · {} unused",
                    self.infra.volumes.volumes.len(),
                    kai_domain::bytes::format_size(self.infra.volumes.total_bytes),
                    self.infra.volumes.orphaned
                )
            } else {
                let attached: usize = self.infra.networks.iter().map(|n| n.members.len()).sum();
                format!(
                    "{} networks · {attached} attachments",
                    self.infra.networks.len()
                )
            };
            div()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(theme.text))
                        .child(self.section.title()),
                )
                .child(div().text_xs().text_color(rgb(theme.muted)).child(sub))
        } else {
            div().flex().flex_col().child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(theme.text))
                    .child(self.section.title()),
            )
        };

        div()
            .flex()
            .justify_between()
            .items_center()
            .px_6()
            .py_3()
            .border_b_1()
            .border_color(rgb(theme.border))
            .child(title_block)
            .child(right)
    }

    fn notice_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (colour, text) = match self.notice.as_ref()? {
            Notice::Done(t) => (theme.ok, t.clone()),
            Notice::Failed(t) => (theme.danger, t.clone()),
        };
        Some(
            div()
                .mx_6()
                .mt_3()
                .px_3()
                .py_2()
                .flex()
                .justify_between()
                .items_center()
                .rounded_md()
                .border_1()
                .border_color(rgb(colour))
                .bg(Theme::tint(colour, 0x1f))
                .text_sm()
                .text_color(rgb(theme.text))
                .child(div().flex_1().min_w(px(0.)).child(text.clone()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .id("copy-notice-btn")
                                .px_1()
                                .cursor_pointer()
                                .text_xs()
                                .text_color(rgb(theme.muted))
                                .hover(|s| s.text_color(rgb(theme.text)))
                                .on_click(cx.listener({
                                    let copy_text = text.clone();
                                    move |_, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy_text.clone(),
                                        ));
                                    }
                                }))
                                .child("Copy"),
                        )
                        .child(
                            div()
                                .id("dismiss")
                                .px_1()
                                .cursor_pointer()
                                .text_color(rgb(theme.muted))
                                .hover(|s| s.text_color(rgb(theme.text)))
                                .child("✕")
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.notice = None;
                                    cx.notify();
                                })),
                        ),
                ),
        )
    }

    fn overview(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let total = self.list.containers.len();
        let running = self.list.running;
        let paused = self
            .list
            .containers
            .iter()
            .filter(|c| c.state == ContainerState::Paused)
            .count();
        let stopped = total.saturating_sub(running + paused);
        let stats = ContainerStatsSummary::new(total, running, stopped, paused);

        crate::overview::render_overview_dashboard(
            theme,
            self.status.as_ref(),
            &stats,
            &self.list.containers,
            &self.busy,
            &self.services.activity,
            self.starting_engine,
            self.services.engine.can_start(),
            self.show_stopped,
            cx,
            |s, cx| s.refresh(cx),
            |s, cx| s.start_engine(cx),
            |s, cx| {
                s.show_stopped = !s.show_stopped;
                cx.notify();
            },
            |s, cx| s.toggle_command_palette(cx),
            |s, sec, cx| s.show(sec, cx),
            |s, id, action, cx| s.perform(id, action, false, cx),
            |s, container, cx| s.open_edit_container_modal(container, cx),
            |s, msg, cx| {
                s.notice = Some(Notice::Done(msg.to_string()));
                cx.notify();
            },
        )
    }

    fn containers_view(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        if let Some(details) = &self.selected_container {
            let busy = self.busy.contains(&details.id);
            let confirming_remove = self
                .confirming
                .as_ref()
                .is_some_and(|(cid, act, _)| cid == &details.id && *act == ContainerAction::Remove);
            return crate::container_detail::render_container_detail(
                theme,
                details,
                self.active_detail_tab,
                busy,
                confirming_remove,
                cx,
                |s, cx| s.back_to_container_list(cx),
                |s, tab, cx| {
                    s.active_detail_tab = tab;
                    cx.notify();
                },
                |s, id, act, cx| s.perform(id, act, false, cx),
                |s, id, cx| s.perform(id, ContainerAction::Remove, true, cx),
                |s, cx| {
                    s.confirming = None;
                    cx.notify();
                },
                |s, msg, cx| {
                    s.notice = Some(Notice::Done(msg.to_string()));
                    cx.notify();
                },
                |s, details, cx| {
                    let c = Container {
                        id: details.id.clone(),
                        name: details.name.clone(),
                        image: details.image.clone(),
                        state: details.state.clone(),
                        status: details.status.clone(),
                        ports: details.ports.clone(),
                        created_unix: 0,
                        compose_project: None,
                    };
                    s.open_edit_container_modal(&c, cx);
                },
            );
        }

        let visible: Vec<&Container> = self
            .list
            .containers
            .iter()
            .filter(|c| self.show_stopped || c.state.is_active())
            .collect();
        if visible.is_empty() {
            let text = match &self.status {
                Some(EngineStatus::Unreachable(_)) => {
                    "Kiri's engine is not reachable. Start Kiri, and containers appear here."
                }
                None => "Connecting to Kiri…",
                Some(EngineStatus::Connected(_)) if self.list.containers.is_empty() => {
                    "No containers yet. Run one, e.g. `kiri run -d --name web nginx`, and it appears here."
                }
                Some(EngineStatus::Connected(_)) => {
                    "No running containers. Show stopped ones with the button above."
                }
            };
            return div()
                .p_6()
                .text_sm()
                .text_color(rgb(theme.muted))
                .child(text)
                .into_any_element();
        }
        let head = |w: Option<f32>, t: &'static str| {
            let d = div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme.faint))
                .child(t.to_uppercase());
            match w {
                Some(w) => d.w(px(w)),
                None => d.flex_1(),
            }
        };
        let mut table = div()
            .id("containers")
            .flex()
            .flex_col()
            .px_6()
            .py_3()
            .overflow_y_scroll()
            .flex_1()
            .child(
                div()
                    .flex()
                    .gap_3()
                    .px_3()
                    .pb_2()
                    .child(head(None, "Name"))
                    .child(head(Some(190.), "Image"))
                    .child(head(Some(90.), "State"))
                    .child(head(Some(150.), "Ports"))
                    .child(head(Some(360.), "Actions")),
            );
        for c in visible {
            let busy = self.busy.contains(&c.id);
            let confirming = self
                .confirming
                .as_ref()
                .filter(|(cid, _, _)| cid == &c.id)
                .map(|(_, a, _)| *a);
            let mut actions = div().w(px(360.)).flex().gap_1();
            if busy {
                actions = actions.child(
                    div()
                        .text_xs()
                        .text_color(rgb(theme.muted))
                        .child("Working…"),
                );
            }
            for b in model::row_buttons(c, busy, confirming) {
                let cid = c.id.clone();
                actions = actions.child(
                    button(
                        theme,
                        id(&["row", c.id.as_str(), b.label()]),
                        b.label(),
                        b.is_danger(),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| s.press(cid.clone(), b, cx))),
                );
            }
            let edit_container = c.clone();
            actions = actions.child(
                button(theme, id(&["row-edit", c.id.as_str()]), "Edit", false).on_click(
                    cx.listener(move |s, _, _, cx| {
                        s.open_edit_container_modal(&edit_container, cx);
                    }),
                ),
            );
            let inspect_cid = c.id.clone();
            actions = actions.child(
                button(theme, id(&["row-inspect", c.id.as_str()]), "Inspect", false).on_click(
                    cx.listener(move |s, _, _, cx| {
                        s.inspect_container_by_id(inspect_cid.clone(), cx);
                    }),
                ),
            );
            let ports = c
                .ports
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            let colour = state_colour(theme, &c.state);
            table = table.child(
                div()
                    .flex()
                    .gap_3()
                    .items_center()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(rgb(theme.border))
                    .text_sm()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(120.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id(id(&["inspect-name", c.id.as_str()]))
                                    .text_color(rgb(theme.text))
                                    .font_weight(FontWeight::MEDIUM)
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(rgb(theme.accent)).underline())
                                    .truncate()
                                    .on_click(cx.listener({
                                        let cid = c.id.clone();
                                        move |s, _, _, cx| {
                                            s.inspect_container_by_id(cid.clone(), cx)
                                        }
                                    }))
                                    .child(c.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(theme.faint))
                                    .truncate()
                                    .child(match &c.compose_project {
                                        Some(p) => format!("{} · {}", c.id.short(), p),
                                        None => c.id.short().to_owned(),
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .w(px(190.))
                            .text_color(rgb(theme.muted))
                            .truncate()
                            .child(c.image.clone()),
                    )
                    .child(
                        div()
                            .w(px(90.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(status_dot(colour))
                                    .child(
                                        div()
                                            .text_color(rgb(colour))
                                            .child(c.state.label().to_owned()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(theme.faint))
                                    .truncate()
                                    .child(c.status.clone()),
                            ),
                    )
                    .child(
                        div()
                            .w(px(150.))
                            .text_xs()
                            .text_color(rgb(theme.muted))
                            .truncate()
                            .child(ports),
                    )
                    .child(actions),
            );
        }
        table.into_any_element()
    }

    fn status_bar(&self, theme: &Theme) -> impl IntoElement {
        let (colour, text) = match &self.status {
            _ if self.starting_engine => (theme.warn, "Starting Kiri's engine…".to_owned()),
            None => (theme.faint, "Connecting to Kiri daemon…".to_owned()),
            Some(EngineStatus::Connected(i)) => {
                let total = self.list.containers.len();
                let running = self.list.running;
                let stopped = total.saturating_sub(running);
                (
                    theme.ok,
                    format!(
                        "Kiri v{} · {} containers ({} running, {} stopped) · Network: Local bridge · System Active",
                        i.engine_version, total, running, stopped
                    ),
                )
            }
            Some(EngineStatus::Unreachable(_)) => (
                theme.danger,
                "Kiri engine unreachable · Start daemon or launch engine to restore services"
                    .to_owned(),
            ),
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .py(px(3.))
            .border_t_1()
            .border_color(rgb(theme.border))
            .bg(rgb(theme.sidebar))
            .text_xs()
            .text_color(rgb(theme.muted))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(status_dot(colour))
                    .child(text),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_color(rgb(theme.faint))
                    .child("Kai Infrastructure Platform")
                    .child("·")
                    .child("GPUI"),
            )
    }

    fn images_view(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let confirming = match &self.infra.confirm {
            Some(PendingConfirm::RemoveImage(r)) => Some(r.to_string()),
            _ => None,
        };
        crate::images_view::render_images_view(
            theme,
            &self.images,
            confirming.as_deref(),
            cx,
            |s, img, cx| s.run_image(img, cx),
            |s, id, cx| s.delete_image(id, cx),
            |s, cx| s.open_create_modal(cx),
            |s, cx| s.run_confirmed(cx),
            |s, cx| s.cancel_confirm(cx),
        )
    }

    fn settings_view(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let engine_desc = self
            .services
            .engine
            .launcher_description()
            .unwrap_or_else(|| "~/.kiri/run/docker.sock".to_string());
        crate::settings_view::render_settings_view(
            theme,
            self.theme,
            &engine_desc,
            self.services.engine.can_start(),
            cx,
            |s, pref, cx| {
                s.theme = pref;
                cx.notify();
            },
        )
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.resolve(window.appearance());
        let content = match self.section {
            Section::Overview => self.overview(&theme, cx),
            Section::Containers => self.containers_view(&theme, cx),
            Section::Images => self.images_view(&theme, cx),
            Section::Volumes => crate::infra_views::volumes_view(&theme, &self.infra, cx),
            Section::Networks => crate::infra_views::networks_view(&theme, &self.infra, cx),
            Section::Settings => self.settings_view(&theme, cx),
        };
        let mut root = div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|s, event: &KeyDownEvent, _, cx| {
                if let Some(modal) = &mut s.create_modal {
                    let is_platform =
                        event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
                    let key = event.keystroke.key.as_str();

                    // Cmd+A / Ctrl+A: Select All and copy current field to clipboard
                    if is_platform && key == "a" {
                        let val = modal.current_field_value().to_string();
                        if !val.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(val));
                        }
                        modal.selected_all = true;
                        cx.notify();
                        return;
                    }

                    // Cmd+C / Ctrl+C: Copy current field to clipboard
                    if is_platform && key == "c" {
                        let val = modal.current_field_value().to_string();
                        if !val.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(val));
                        }
                        cx.notify();
                        return;
                    }

                    // Cmd+X / Ctrl+X: Cut current field to clipboard
                    if is_platform && key == "x" {
                        let val = modal.current_field_value().to_string();
                        if !val.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(val));
                        }
                        modal.clear_current_field();
                        cx.notify();
                        return;
                    }

                    let clipboard = if is_platform && key == "v" {
                        cx.read_from_clipboard().and_then(|item| item.text())
                    } else {
                        None
                    };

                    if modal.handle_key(event, clipboard) {
                        cx.notify();
                    }
                } else if let Some(form) = s.infra.form_mut() {
                    let is_platform =
                        event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
                    let key = event.keystroke.key.as_str();
                    if is_platform && (key == "c" || key == "x") {
                        let val = form.focused_value().to_owned();
                        if !val.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(val));
                        }
                        if key == "x" {
                            form.clear_focused();
                        }
                        cx.notify();
                        return;
                    }
                    let clipboard = if is_platform && key == "v" {
                        cx.read_from_clipboard().and_then(|item| item.text())
                    } else {
                        None
                    };
                    if form.handle_key(event, clipboard) {
                        cx.notify();
                    }
                } else if let Some(palette) = &mut s.palette
                    && palette.handle_key(event, &s.list.containers)
                {
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|s, _: &Refresh, _, cx| s.refresh(cx)))
            .on_action(cx.listener(|s, _: &ShowOverview, _, cx| s.show(Section::Overview, cx)))
            .on_action(cx.listener(|s, _: &ShowContainers, _, cx| s.show(Section::Containers, cx)))
            .on_action(cx.listener(|s, _: &ShowImages, _, cx| s.show(Section::Images, cx)))
            .on_action(cx.listener(|s, _: &ShowVolumes, _, cx| s.show(Section::Volumes, cx)))
            .on_action(cx.listener(|s, _: &ShowNetworks, _, cx| s.show(Section::Networks, cx)))
            .on_action(cx.listener(|s, _: &ShowSettings, _, cx| s.show(Section::Settings, cx)))
            .on_action(cx.listener(|s, _: &ToggleStopped, _, cx| {
                s.show_stopped = !s.show_stopped;
                cx.notify();
            }))
            .on_action(cx.listener(|s, _: &ToggleCommandPalette, _, cx| {
                s.toggle_command_palette(cx);
            }))
            .on_action(cx.listener(|s, _: &Dismiss, _, cx| {
                if s.infra.port_conflict.is_some() {
                    s.dismiss_port_conflict(cx);
                } else if s.infra.volume_form.is_some()
                    || s.infra.network_form.is_some()
                    || s.infra.connect_to.is_some()
                {
                    s.close_infra_dialogs(cx);
                } else if s.infra.confirm.is_some() {
                    s.cancel_confirm(cx);
                } else if s.create_modal.is_some() {
                    s.create_modal = None;
                    cx.notify();
                } else if s.palette.is_some() {
                    s.palette = None;
                    cx.notify();
                } else if s.selected_container.is_some() {
                    s.selected_container = None;
                    cx.notify();
                } else if s.confirming.is_some() {
                    let _ =
                        step_action(&mut s.action_seq, &mut s.action_state, ActionEvent::Cancel);
                    s.confirming = None;
                    cx.notify();
                } else if s.notice.is_some() {
                    s.notice = None;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|s, _: &SelectNext, _, cx| {
                if let Some(modal) = &mut s.create_modal {
                    modal.cycle_focus_next();
                    cx.notify();
                } else {
                    s.palette_next(cx);
                }
            }))
            .on_action(cx.listener(|s, _: &SelectPrev, _, cx| {
                if let Some(modal) = &mut s.create_modal {
                    modal.cycle_focus_prev();
                    cx.notify();
                } else {
                    s.palette_prev(cx);
                }
            }))
            .on_action(cx.listener(|s, _: &ConfirmSelection, _, cx| {
                // Enter acts on what is on top: the port-conflict dialog,
                // then a volume or network dialog, then the create dialog.
                if let Some(pc) = &s.infra.port_conflict {
                    if pc.can_remap() {
                        s.accept_port_remap(cx);
                    }
                } else if s.infra.volume_form.is_some() {
                    s.submit_volume_form(cx);
                } else if s.infra.network_form.is_some() {
                    s.submit_network_form(cx);
                } else if s.create_modal.is_some() {
                    let req = s.create_modal.as_ref().unwrap().to_request();
                    s.submit_create_container(req, cx);
                } else if s.palette.is_some() {
                    s.palette_confirm(cx);
                }
            }))
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(theme.bg))
            .text_color(rgb(theme.text))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.sidebar(&theme, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .child(self.header(&theme, cx))
                            .children(self.notice_bar(&theme, cx))
                            .child(content),
                    ),
            )
            .child(self.status_bar(&theme));

        if let Some(palette) = &self.palette {
            root = root.child(palette.render(&theme, cx, |shell, action, cx| {
                shell.handle_palette_action(action, cx);
            }));
        }

        if let Some(create_state) = &self.create_modal {
            root = root.child(crate::create_container::render_create_container_modal(
                &theme,
                create_state,
                cx,
                |shell, req, cx| shell.submit_create_container(req, cx),
                |shell, cx| shell.close_create_modal(cx),
                |shell, field, cx| {
                    if let Some(st) = &mut shell.create_modal {
                        st.focused_field = field;
                        st.selected_all = false;
                        cx.notify();
                    }
                },
                |shell, field, cx| {
                    if let Some(st) = &mut shell.create_modal {
                        st.focused_field = field;
                        st.selected_all = false;
                        match field {
                            FocusedField::Image => st.image.clear(),
                            FocusedField::Name => st.name.clear(),
                            FocusedField::HostPort => st.host_port.clear(),
                            FocusedField::ContainerPort => st.container_port.clear(),
                        }
                        cx.notify();
                    }
                },
                |shell, img, name, hp, cp, preset, cx| {
                    if let Some(st) = &mut shell.create_modal {
                        st.apply_quick_image(img, name, hp, cp, preset);
                        st.selected_all = false;
                        cx.notify();
                    }
                },
                |shell, preset, cx| {
                    if let Some(st) = &mut shell.create_modal {
                        st.preset = preset;
                        cx.notify();
                    }
                },
                |shell, event, cx| {
                    if let Some(st) = &mut shell.create_modal {
                        let clipboard = if (event.keystroke.modifiers.platform
                            || event.keystroke.modifiers.control)
                            && event.keystroke.key.as_str() == "v"
                        {
                            cx.read_from_clipboard().and_then(|item| item.text())
                        } else {
                            None
                        };
                        if st.handle_key(&event, clipboard) {
                            cx.notify();
                        }
                    }
                },
            ));
        }

        if let Some(form) = &self.infra.volume_form {
            root = root.child(crate::infra_views::volume_dialog(&theme, form, cx));
        }
        if let Some(form) = &self.infra.network_form {
            root = root.child(crate::infra_views::network_dialog(&theme, form, cx));
        }
        if let Some(net) = self
            .infra
            .connect_to
            .as_ref()
            .and_then(|id| self.infra.networks.iter().find(|n| &n.id == id))
        {
            root = root.child(crate::infra_views::connect_dialog(
                &theme,
                net,
                &self.list.containers,
                cx,
            ));
        }
        if let Some(pc) = &self.infra.port_conflict {
            root = root.child(crate::infra_views::port_conflict_dialog(&theme, pc, cx));
        }

        root
    }
}
