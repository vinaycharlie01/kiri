//! The desktop's state and what changes it.
//!
//! Everything the screens show lives in [`Kai`]; handlers change it and the
//! view re-runs. Work that blocks (every application use case: they talk to
//! the engine's socket) runs as a [`Jobs`] job and lands in `poll`.

use std::collections::HashSet;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;

use kai_application::{
    ActivityFeed, ContainerActionRequest, ContainerList, ContainerService, EngineService,
    EngineStart, EngineStatus, ListContainers, NetworkService, PortCheckService, VolumeList,
    VolumeService,
};
use kai_domain::{Container, ContainerAction, ContainerId, ContainerImage, DomainEvent, Network};
use rune::machine::{Attempt, Seq};
use rune::{Tx, Waker};
use rune_kit::{PaneState, TableState};

use crate::create::{self, Create, CreateEffect, CreateEvent, CreateForm};
use crate::infra::{InfraDialog, InfraForms, Pending};
use crate::inspector::{Inspector, Tab};
use crate::jobs::{Apply, Jobs};
use crate::model::{Section, done_notice};
use crate::palette::Palette;
use crate::sync::{self, Sync, SyncEffect, SyncEvent};
use crate::theme::{Kits, ThemePreference};

/// The application services the desktop drives, built by the composition
/// root (`kai-desktop`) or by tests over fakes.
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
pub struct Options {
    /// Refresh this often regardless of events.
    pub refresh_every: Option<Duration>,
    /// Follow the engine's event stream for immediate refreshes.
    pub watch_engine: bool,
    /// Run jobs on the calling thread (tests).
    pub inline_jobs: bool,
    pub theme: ThemePreference,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            refresh_every: Some(Duration::from_secs(5)),
            watch_engine: true,
            inline_jobs: false,
            theme: ThemePreference::System,
        }
    }
}

/// A message in the corner: done (fades by itself) or failed (stays until
/// closed, so it can be read).
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub id: u64,
    pub failed: bool,
    pub text: String,
    /// When a done notice goes away; set at the first frame that shows it.
    pub until: Option<f64>,
}

/// How many recent events the Overview shows.
const ACTIVITY: usize = 8;

/// How long a done notice stays, in seconds.
pub const NOTICE_SECONDS: f64 = 4.0;

pub struct Kai {
    pub(crate) services: Services,
    pub(crate) options: Options,
    pub(crate) jobs: Jobs,
    pub(crate) kits: Kits,
    pub section: Section,
    pub sidebar: PaneState,
    pub status: Option<EngineStatus>,
    pub list: ContainerList,
    pub images: Vec<ContainerImage>,
    pub volumes: VolumeList,
    pub networks: Vec<Network>,
    pub show_stopped: bool,
    /// The containers the table shows: all, or the active ones.
    pub rows: Vec<Container>,
    pub table: TableState,
    pub images_table: TableState,
    pub volumes_table: TableState,
    /// The latest events, newest first.
    pub activity: Vec<DomainEvent>,
    /// Containers with an action under way: their rows offer nothing.
    pub busy: HashSet<ContainerId>,
    /// A destructive action awaiting its second click.
    pub confirm: Option<(ContainerId, ContainerAction)>,
    pub starting_engine: bool,
    /// The Create Container dialog: its fields, and where its flow is.
    pub create_form: CreateForm,
    pub create: Create,
    /// The selected container's details, in the pane beside the table.
    pub inspector: Inspector,
    pub inspector_pane: PaneState,
    /// The container logs shown (Logs screen or the inspector's Logs tab).
    pub logs: crate::logs::LogView,
    /// The inspector's Edit tab.
    pub edit: crate::edit::EditForm,
    /// An image, volume or network action awaiting its second click.
    pub pending: Option<Pending>,
    pub dialog: InfraDialog,
    pub forms: InfraForms,
    /// The command palette, when open.
    pub palette: Option<Palette>,
    /// Image, volume and network jobs out.
    pub(crate) infra_running: u32,
    pub notices: Vec<Notice>,
    next_notice: u64,
    seq: Seq,
    sync: Sync,
}

impl std::fmt::Debug for Kai {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Kai")
            .field("section", &self.section)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl Kai {
    pub fn new(services: Services, options: Options) -> Self {
        Self {
            services,
            options,
            jobs: Jobs::new(options.inline_jobs),
            kits: Kits::default(),
            section: Section::Overview,
            sidebar: PaneState::new(232.0).range(200.0, 320.0),
            status: None,
            list: ContainerList::default(),
            images: Vec::new(),
            volumes: VolumeList::default(),
            networks: Vec::new(),
            show_stopped: true,
            rows: Vec::new(),
            activity: Vec::new(),
            table: TableState::new().key("containers"),
            images_table: TableState::new().key("images"),
            volumes_table: TableState::new().key("volumes"),
            busy: HashSet::new(),
            confirm: None,
            starting_engine: false,
            create_form: CreateForm::default(),
            create: Create::default(),
            inspector: Inspector::default(),
            inspector_pane: PaneState::new(480.0).range(380.0, 680.0).collapsed(),
            logs: crate::logs::LogView::default(),
            edit: crate::edit::EditForm::default(),
            pending: None,
            dialog: InfraDialog::default(),
            forms: InfraForms::default(),
            palette: None,
            infra_running: 0,
            notices: Vec::new(),
            next_notice: 0,
            seq: Seq::default(),
            sync: Sync::default(),
        }
    }

    /// `AppSpec::setup`: the window's waker arrives; start loading and, when
    /// asked to, follow the engine's events.
    pub fn setup(&mut self, waker: Waker) {
        self.jobs.set_waker(waker);
        if self.options.watch_engine {
            self.watch_engine();
        }
        self.refresh();
    }

    /// `AppSpec::poll`: apply finished jobs, run due timers. True when
    /// something the screens show changed.
    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let answers = self.jobs.drain();
        let mut changed = !answers.is_empty();
        for apply in answers {
            apply(self, tx);
        }
        let effects = self.step_sync(SyncEvent::Tick { now });
        self.carry(effects, tx);
        self.tick_logs(now, tx);
        changed |= self.age_notices(now, tx);
        changed
    }

    pub fn kit(&self, system_dark: bool) -> &rune_kit::Kit {
        self.kits.get(self.options.theme.is_dark(system_dark))
    }

    pub fn is_loading(&self) -> bool {
        self.sync.is_loading()
    }

    pub fn is_connected(&self) -> bool {
        matches!(self.status, Some(EngineStatus::Connected(_)))
    }

    pub fn can_start_engine(&self) -> bool {
        self.services.engine.can_start()
    }

    pub fn show(&mut self, section: Section) {
        if self.section != section {
            self.section = section;
            self.confirm = None;
            self.pending = None;
        }
    }

    // ── Loading ────────────────────────────────────────────────────────

    /// Asks for fresh data; a load already out absorbs it.
    pub fn refresh(&mut self) {
        let effects = self.step_sync(SyncEvent::Request);
        for e in effects {
            if let SyncEffect::Load(attempt) = e {
                self.load(attempt);
            }
        }
    }

    fn step_sync(&mut self, event: SyncEvent) -> rune::machine::Effects<SyncEffect> {
        let every = self.every();
        sync::step(&mut self.seq, &mut self.sync, event, every)
    }

    fn every(&self) -> Option<f64> {
        self.options.refresh_every.map(|d| d.as_secs_f64())
    }

    fn carry(&mut self, effects: rune::machine::Effects<SyncEffect>, tx: &mut Tx) {
        for e in effects {
            match e {
                SyncEffect::Load(attempt) => self.load(attempt),
                SyncEffect::WakeAt(due) => tx.wake_at(due),
            }
        }
    }

    fn load(&self, attempt: Attempt) {
        let s = self.services.clone();
        self.jobs.run("kai-refresh", move || {
            let status = s.containers.engine_status();
            let snapshot = match &status {
                EngineStatus::Connected(_) => Some((
                    s.containers
                        .list_containers(ListContainers {
                            include_stopped: true,
                        })
                        .map_err(|e| e.to_string()),
                    s.containers.list_images().unwrap_or_default(),
                    s.volumes.list_volumes().unwrap_or_default(),
                    s.networks.list_networks().unwrap_or_default(),
                )),
                EngineStatus::Unreachable(_) => None,
            };
            Box::new(move |k: &mut Kai, tx: &mut Tx| {
                k.status = Some(status);
                match snapshot {
                    Some((list, images, volumes, networks)) => {
                        match list {
                            Ok(list) => k.list = list,
                            Err(e) => k.fail(e),
                        }
                        k.images = images;
                        k.volumes = volumes;
                        k.networks = networks;
                    }
                    None => {
                        k.list = ContainerList::default();
                        k.images.clear();
                        k.volumes = VolumeList::default();
                        k.networks.clear();
                    }
                }
                k.relist();
                k.activity = k.services.activity.recent(ACTIVITY);
                if let Some(id) = k.inspector.id()
                    && !k.list.containers.iter().any(|c| &c.id == id)
                {
                    k.close_inspector();
                }
                // A volume or network gone since Confirm was shown takes it along.
                let gone = match &k.pending {
                    Some(Pending::RemoveVolume(n)) => {
                        !k.volumes.volumes.iter().any(|v| &v.name == n)
                    }
                    Some(Pending::RemoveNetwork(id)) => !k.networks.iter().any(|n| &n.id == id),
                    _ => false,
                };
                if gone {
                    k.pending = None;
                }
                // A row gone since Confirm was shown takes its confirmation with it.
                if let Some((id, _)) = &k.confirm
                    && !k.list.containers.iter().any(|c| &c.id == id)
                {
                    k.confirm = None;
                }
                let effects = k.step_sync(SyncEvent::Loaded {
                    attempt,
                    now: tx.clock(),
                });
                k.carry(effects, tx);
            }) as Apply
        });
    }

    /// Follows the engine's events on a service thread, asking for a refresh
    /// on each, reconnecting after a pause when the stream ends. It stops
    /// when the window (and its receiver) goes.
    fn watch_engine(&self) {
        let (tx, waker) = self.jobs.handle();
        let containers = self.services.containers.clone();
        let _ = std::thread::Builder::new()
            .name("kai-engine-events".into())
            .spawn(move || {
                loop {
                    let mut gone = false;
                    let _ = containers.watch_changes(&mut |_| {
                        if tx
                            .send(Box::new(|k: &mut Kai, _: &mut Tx| k.refresh()))
                            .is_err()
                        {
                            gone = true;
                            return ControlFlow::Break(());
                        }
                        if let Some(wake) = &waker {
                            wake();
                        }
                        ControlFlow::Continue(())
                    });
                    if gone {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
            });
    }

    // ── Containers ─────────────────────────────────────────────────────

    /// A row button: destructive actions ask first, in place.
    pub fn act(&mut self, id: ContainerId, action: ContainerAction) {
        if action.is_destructive() {
            self.confirm = Some((id, action));
        } else {
            self.perform(id, action, false);
        }
    }

    /// The second click of a destructive action.
    pub fn confirm_action(&mut self) {
        if let Some((id, action)) = self.confirm.take() {
            self.perform(id, action, true);
        }
    }

    pub fn cancel_confirm(&mut self) {
        self.confirm = None;
    }

    pub fn toggle_stopped(&mut self) {
        self.show_stopped = !self.show_stopped;
        self.relist();
    }

    fn relist(&mut self) {
        let all = self.show_stopped;
        self.rows = self
            .list
            .containers
            .iter()
            .filter(|c| all || c.state.is_active())
            .cloned()
            .collect();
    }

    pub fn is_busy(&self, id: &ContainerId) -> bool {
        self.busy.contains(id)
    }

    fn perform(&mut self, id: ContainerId, action: ContainerAction, confirmed: bool) {
        if !self.busy.insert(id.clone()) {
            return;
        }
        let service = self.services.containers.clone();
        self.jobs.run("kai-container-action", move || {
            let result = service.perform_action(ContainerActionRequest {
                id: id.clone(),
                action,
                confirmed,
            });
            Box::new(move |k: &mut Kai, _: &mut Tx| {
                k.busy.remove(&id);
                match result {
                    Ok(done) => k.done(done_notice(done.action, &done.name)),
                    Err(e) => k.fail(e.to_string()),
                }
                k.refresh();
            })
        });
    }

    // ── Create ─────────────────────────────────────────────────────────

    /// Opens the dialog (fresh, or with `image` filled in: Run on an image).
    pub fn open_create(&mut self, image: Option<&str>) {
        if self.create.is_open() {
            return;
        }
        self.create_form = CreateForm::for_image(image.unwrap_or(""));
        self.create_step(CreateEvent::Open);
    }

    pub fn submit_create(&mut self) {
        let verdict = self.create_form.request();
        self.create_step(CreateEvent::Submit(verdict));
    }

    pub fn remap_ports(&mut self) {
        self.create_step(CreateEvent::Remap);
    }

    pub fn back_to_form(&mut self) {
        self.create_step(CreateEvent::Back);
    }

    pub fn close_create(&mut self) {
        self.create_step(CreateEvent::Close);
    }

    fn create_step(&mut self, event: CreateEvent) {
        for effect in create::step(&mut self.seq, &mut self.create, event) {
            match effect {
                CreateEffect::Check(attempt, request) => {
                    let ports = self.services.ports.clone();
                    self.jobs.run("kai-port-check", move || {
                        let conflicts = ports.check_create(&request);
                        Box::new(move |k: &mut Kai, _: &mut Tx| {
                            k.create_step(CreateEvent::Checked { attempt, conflicts })
                        })
                    });
                }
                CreateEffect::Create(attempt, request) => {
                    let containers = self.services.containers.clone();
                    self.jobs.run("kai-create", move || {
                        let result = containers
                            .create_container(&request)
                            .map(|id| {
                                format!(
                                    "Created {}",
                                    request
                                        .name
                                        .clone()
                                        .unwrap_or_else(|| id.short().to_owned())
                                )
                            })
                            .map_err(|e| e.to_string());
                        Box::new(move |k: &mut Kai, _: &mut Tx| {
                            k.create_step(CreateEvent::Created { attempt, result })
                        })
                    });
                }
                CreateEffect::Done(text) => {
                    self.done(text);
                    self.refresh();
                }
                CreateEffect::Reset => self.create_form = CreateForm::default(),
            }
        }
    }

    // ── Inspector ──────────────────────────────────────────────────────

    /// Shows a container's details beside the table; the same one again
    /// closes the pane.
    pub fn inspect(&mut self, id: ContainerId) {
        if self.inspector.id() == Some(&id) {
            self.close_inspector();
            return;
        }
        self.load_inspector(id, Tab::default());
    }

    /// Reads the inspected container again (after an edit), on the same tab.
    pub fn reinspect(&mut self) {
        if let Inspector::Open { details, tab } = &self.inspector {
            let (id, tab) = (details.id.clone(), *tab);
            self.load_inspector(id, tab);
        }
    }

    fn load_inspector(&mut self, id: ContainerId, tab: Tab) {
        let attempt = self.seq.next();
        self.inspector = Inspector::Loading {
            id: id.clone(),
            attempt,
        };
        self.inspector_pane.set_open(true);
        let containers = self.services.containers.clone();
        self.jobs.run("kai-inspect", move || {
            let result = containers.inspect_container(&id);
            Box::new(move |k: &mut Kai, _: &mut Tx| {
                // Only the answer for what is still being loaded counts.
                if k.inspector
                    != (Inspector::Loading {
                        id: id.clone(),
                        attempt,
                    })
                {
                    return;
                }
                match result {
                    Ok(details) => {
                        k.edit = crate::edit::EditForm::of(&details);
                        k.inspector = Inspector::Open {
                            details: Box::new(details),
                            tab,
                        };
                        if tab == Tab::Logs {
                            k.show_logs(id);
                        }
                    }
                    Err(e) => {
                        k.close_inspector();
                        k.fail(e.to_string());
                    }
                }
            })
        });
    }

    pub fn inspect_tab(&mut self, tab: Tab) {
        if let Inspector::Open { tab: t, details } = &mut self.inspector {
            *t = tab;
            let id = details.id.clone();
            if tab == Tab::Logs {
                self.show_logs(id);
            }
        }
    }

    pub fn close_inspector(&mut self) {
        self.inspector = Inspector::Closed;
        self.inspector_pane.set_open(false);
    }

    // ── Engine ─────────────────────────────────────────────────────────

    /// Starts the engine Kai ships with, then refreshes.
    pub fn start_engine(&mut self) {
        if self.starting_engine {
            return;
        }
        self.starting_engine = true;
        let engine = self.services.engine.clone();
        self.jobs.run("kai-start-engine", move || {
            let result = engine.ensure_running();
            Box::new(move |k: &mut Kai, _: &mut Tx| {
                k.starting_engine = false;
                match result {
                    Ok(EngineStart::Started(info)) => {
                        k.done(format!("Engine started (Kiri {})", info.engine_version))
                    }
                    Ok(EngineStart::AlreadyRunning(_)) => {}
                    Ok(EngineStart::NotRunning(how)) => k.fail(how),
                    Err(e) => k.fail(e.to_string()),
                }
                k.refresh();
            })
        });
    }

    // ── Notices ────────────────────────────────────────────────────────

    pub fn done(&mut self, text: impl Into<String>) {
        self.notice(false, text.into());
    }

    pub fn fail(&mut self, text: impl Into<String>) {
        self.notice(true, text.into());
    }

    fn notice(&mut self, failed: bool, text: String) {
        // The same message twice in a row is one notice.
        if self
            .notices
            .last()
            .is_some_and(|n| n.text == text && n.failed == failed)
        {
            return;
        }
        self.next_notice += 1;
        self.notices.push(Notice {
            id: self.next_notice,
            failed,
            text,
            until: None,
        });
        // Three at most: the oldest goes.
        if self.notices.len() > 3 {
            self.notices.remove(0);
        }
    }

    pub fn dismiss(&mut self, id: u64) {
        self.notices.retain(|n| n.id != id);
    }

    /// Done notices get their deadline on the first frame that shows them and
    /// go when it passes; the deadline is a wake, so an idle window wakes for it.
    fn age_notices(&mut self, now: f64, tx: &mut Tx) -> bool {
        let before = self.notices.len();
        self.notices
            .retain(|n| n.failed || n.until.is_none_or(|t| now < t));
        for n in self
            .notices
            .iter_mut()
            .filter(|n| !n.failed && n.until.is_none())
        {
            let until = now + NOTICE_SECONDS;
            n.until = Some(until);
            tx.wake_at(until);
        }
        before != self.notices.len()
    }
}
