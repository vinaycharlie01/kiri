//! The desktop, headless: Rune's real `Runtime` lays out and runs the views,
//! with the application's use cases over deterministic fakes and jobs run
//! inline, so every answer lands on the next frame.

use std::sync::Arc;

use kai_application::{
    ActivityFeed, ContainerService, EngineService, NetworkService, PortCheckService, VolumeService,
};
use kai_domain::{ContainerAction, ContainerRuntime, ContainerState, RuntimeError};
use kai_testkit::{
    FakeEvents, FakeLauncher, FakeNetworks, FakePortProbe, FakeRuntime, FakeVolumes, FixedClock,
    container, network, volume,
};
use kai_ui::model::Section;
use kai_ui::{Kai, NOTICE_SECONDS, Options, Services, ThemePreference};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

struct Harness {
    runtime: Arc<FakeRuntime>,
    activity: Arc<ActivityFeed>,
    volumes: Arc<FakeVolumes>,
    networks: Arc<FakeNetworks>,
    probe: Arc<FakePortProbe>,
}

fn harness() -> Harness {
    Harness {
        runtime: Arc::new(FakeRuntime::with(vec![
            container("web", ContainerState::Running),
            container("old", ContainerState::Exited),
        ])),
        activity: Arc::new(ActivityFeed::new(10)),
        volumes: Arc::new(FakeVolumes::with(vec![
            volume("pg-data", Some(4096), &["web"]),
            volume("old-cache", Some(2048), &[]),
        ])),
        networks: Arc::new(FakeNetworks::with(vec![
            network("bridge", Some("172.17.0.0/16"), &["web"]),
            network("host", None, &[]),
        ])),
        probe: Arc::new(FakePortProbe::default()),
    }
}

fn services(h: &Harness, launcher: Option<Arc<FakeLauncher>>) -> Services {
    let clock = Arc::new(FixedClock::epoch());
    Services {
        containers: Arc::new(ContainerService::new(
            h.runtime.clone(),
            Arc::new(FakeEvents::default()),
            h.activity.clone(),
            clock.clone(),
        )),
        activity: h.activity.clone(),
        engine: Arc::new(EngineService::new(
            h.runtime.clone(),
            launcher.map(|l| l as Arc<dyn kai_domain::EngineLauncher>),
        )),
        volumes: Arc::new(VolumeService::new(
            h.volumes.clone(),
            h.activity.clone(),
            clock.clone(),
        )),
        networks: Arc::new(NetworkService::new(
            h.networks.clone(),
            h.activity.clone(),
            clock,
        )),
        ports: Arc::new(PortCheckService::new(h.probe.clone())),
    }
}

/// No periodic refresh and no event thread; jobs inline.
const QUIET: Options = Options {
    refresh_every: None,
    watch_engine: false,
    inline_jobs: true,
    theme: ThemePreference::Dark,
};

fn open_with(h: &Harness, launcher: Option<Arc<FakeLauncher>>, options: Options) -> Runtime<Kai> {
    let mut rt = kai_ui::app(services(h, launcher), options)
        .headless_runtime((1280.0, 820.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn open(h: &Harness) -> Runtime<Kai> {
    open_with(h, None, QUIET)
}

/// A few frames: jobs answer in `poll`, the view commits after.
fn settle(rt: &mut Runtime<Kai>) {
    for _ in 0..3 {
        rt.frame(0.0);
    }
}

fn click(rt: &mut Runtime<Kai>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key:?}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn shortcut(rt: &mut Runtime<Kai>, c: char) {
    let mods = Mods {
        cmd: true,
        ctrl: !cfg!(target_os = "macos"),
        logo: cfg!(target_os = "macos"),
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Command(c),
        mods,
    });
    settle(rt);
}

fn type_text(rt: &mut Runtime<Kai>, field: &str, text: &str) {
    click(rt, field);
    rt.key(KeyEvent {
        key: Key::Text(text.into()),
        mods: Mods::default(),
    });
    settle(rt);
}

/// Clicks the first element that draws exactly `label`.
fn click_text(rt: &mut Runtime<Kai>, label: &str) {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("no text {label:?}"));
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn has(rt: &Runtime<Kai>, key: &str) -> bool {
    rt.find(key).is_some()
}

/// The text drawn inside the element keyed `key` (its own or its descendants').
fn text_of(rt: &Runtime<Kai>, key: &str) -> Option<String> {
    let texts: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some(key) || e.path.split('/').any(|p| p == key))
        .filter_map(|e| e.text)
        .collect();
    (!texts.is_empty()).then(|| texts.join(" "))
}

#[test]
fn opens_on_the_overview_with_what_the_engine_has() {
    let h = harness();
    let rt = open(&h);
    assert_eq!(rt.state.section, Section::Overview);
    let names: Vec<_> = rt
        .state
        .list
        .containers
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(names, ["web", "old"], "active first");
    assert!(!rt.state.is_loading());
    assert!(has(&rt, "engine-card") && has(&rt, "stat-containers") && has(&rt, "running-web"));
    assert!(!has(&rt, "running-old"), "only what runs is under Running");
}

#[test]
fn the_sidebar_and_shortcuts_switch_sections() {
    let h = harness();
    let mut rt = open(&h);
    click(&mut rt, &kai_ui::nav_key(Section::Containers));
    assert_eq!(rt.state.section, Section::Containers);
    shortcut(&mut rt, '1');
    assert_eq!(rt.state.section, Section::Overview);
    shortcut(&mut rt, '5');
    assert_eq!(rt.state.section, Section::Volumes);
    shortcut(&mut rt, ',');
    assert_eq!(rt.state.section, Section::Settings);
}

#[test]
fn planned_entries_are_shown_but_go_nowhere() {
    let h = harness();
    let mut rt = open(&h);
    assert!(has(&rt, "nav-planned-agents"));
    let (x, y) = rt.find("nav-planned-agents").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.section, Section::Overview);
}

#[test]
fn a_stat_tile_opens_its_section() {
    let h = harness();
    let mut rt = open(&h);
    click(&mut rt, "stat-networks");
    assert_eq!(rt.state.section, Section::Networks);
}

#[test]
fn stopping_a_container_reaches_the_engine_and_says_so() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '2');
    click(&mut rt, "web-stop");
    assert_eq!(h.runtime.state_of("web"), Some(ContainerState::Exited));
    assert!(
        rt.state
            .notices
            .iter()
            .any(|n| !n.failed && n.text == "Stopped web"),
        "{:?}",
        rt.state.notices
    );
    assert!(!rt.state.is_busy(&rt.state.list.containers[0].id));
}

#[test]
fn removing_asks_first_and_cancel_keeps_the_container() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '2');
    click(&mut rt, "old-remove");
    assert!(has(&rt, "old-confirm") && has(&rt, "old-cancel"));
    assert!(
        h.runtime.state_of("old").is_some(),
        "nothing removed on the first click"
    );
    click(&mut rt, "old-cancel");
    assert!(!has(&rt, "old-confirm"));
    click(&mut rt, "old-remove");
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.state.confirm, None, "Escape cancels too");
    click(&mut rt, "old-remove");
    click(&mut rt, "old-confirm");
    assert_eq!(h.runtime.state_of("old"), None);
    assert!(!rt.state.list.containers.iter().any(|c| c.name == "old"));
}

#[test]
fn show_stopped_filters_the_table() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '2');
    assert!(has(&rt, "old-remove"));
    click(&mut rt, "show-stopped");
    assert!(!has(&rt, "old-remove") && has(&rt, "web-stop"));
}

#[test]
fn a_failed_action_stays_on_screen_until_closed() {
    let h = harness();
    let mut rt = open(&h);
    h.runtime
        .fail_next(RuntimeError::Engine("the engine said no".into()));
    shortcut(&mut rt, '2');
    click(&mut rt, "web-restart");
    let failed: Vec<_> = rt.state.notices.iter().filter(|n| n.failed).collect();
    assert_eq!(failed.len(), 1, "{:?}", rt.state.notices);
    assert!(failed[0].text.contains("the engine said no"));
    for _ in 0..(NOTICE_SECONDS as usize * 60 + 30) {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        rt.state.notices.iter().any(|n| n.failed),
        "failures do not fade"
    );
}

#[test]
fn a_done_notice_fades_by_itself() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '2');
    click(&mut rt, "web-stop");
    assert!(!rt.state.notices.is_empty());
    for _ in 0..(NOTICE_SECONDS as usize * 60 + 30) {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.state.notices.is_empty(), "{:?}", rt.state.notices);
}

#[test]
fn an_unreachable_engine_is_a_status_with_a_start_button() {
    let h = harness();
    h.runtime.set_reachable(false);
    let launcher = Arc::new(FakeLauncher::starting(h.runtime.clone()));
    let mut rt = open_with(&h, Some(launcher.clone()), QUIET);
    assert!(!rt.state.is_connected());
    assert_eq!(
        text_of(&rt, "engine-status")
            .as_deref()
            .map(|t| t.contains("offline")),
        Some(true)
    );
    click(&mut rt, "start-engine");
    assert!(rt.state.is_connected(), "started and refreshed");
    assert_eq!(launcher.launches(), 1);
}

#[test]
fn the_periodic_refresh_notices_changes_without_a_click() {
    let h = harness();
    let options = Options {
        refresh_every: Some(std::time::Duration::from_secs(5)),
        ..QUIET
    };
    let mut rt = open_with(&h, None, options);
    // Someone else stops web, outside Kai.
    let web = rt.state.list.containers[0].id.clone();
    ContainerRuntime::perform(&*h.runtime, &web, ContainerAction::Stop).unwrap();
    for _ in 0..(6 * 60) {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.list.running, 0);
}

#[test]
fn a_container_is_created_from_the_dialog_by_typing() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '2');
    click(&mut rt, "new-container");
    assert!(rt.state.create.is_open());
    type_text(&mut rt, "create-image", "redis:7");
    type_text(&mut rt, "create-name", "cache");
    click(&mut rt, "create-submit");
    let made = h.runtime.created_requests();
    assert_eq!(made.len(), 1, "{:?}", rt.state.create);
    assert_eq!(
        (made[0].image.as_str(), made[0].name.as_deref()),
        ("redis:7", Some("cache"))
    );
    assert!(!rt.state.create.is_open());
    assert!(rt.state.notices.iter().any(|n| n.text == "Created cache"));
}

#[test]
fn a_bad_form_stays_open_and_says_why() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, 'n');
    assert_eq!(rt.state.section, Section::Containers);
    type_text(&mut rt, "create-image", "nginx");
    type_text(&mut rt, "create-host-port", "8080");
    click(&mut rt, "create-submit");
    assert!(rt.state.create.is_open());
    assert!(text_of(&rt, "create-error").is_some_and(|t| t.contains("container port")));
    assert!(h.runtime.created_requests().is_empty());
}

#[test]
fn a_taken_port_is_shown_with_its_owner_and_remapped() {
    let h = harness();
    h.probe.take(
        8080,
        Some(kai_domain::PortOwner {
            pid: 812,
            process: "caddy".into(),
        }),
    );
    let mut rt = open(&h);
    shortcut(&mut rt, '2');
    click(&mut rt, "new-container");
    click(&mut rt, "preset-nginx");
    click(&mut rt, "create-submit");
    let said = text_of(&rt, "conflict-0").unwrap_or_default();
    assert!(
        said.contains("8080") && said.contains("caddy (PID 812)"),
        "{said}"
    );
    assert!(
        h.runtime.created_requests().is_empty(),
        "nothing created while a port is taken"
    );
    click(&mut rt, "conflict-remap");
    assert_eq!(h.runtime.created_requests()[0].port_mappings, [(8081, 80)]);
}

#[test]
fn back_from_a_conflict_keeps_what_was_typed() {
    let h = harness();
    h.probe.take(8080, None);
    let mut rt = open(&h);
    shortcut(&mut rt, '2');
    click(&mut rt, "new-container");
    click(&mut rt, "preset-nginx");
    click(&mut rt, "create-submit");
    click(&mut rt, "conflict-back");
    assert_eq!(
        rt.state.create,
        kai_ui::create::Create::Editing { error: None }
    );
    assert_eq!(rt.state.create_form.host_port.text, "8080");
}

#[test]
fn selecting_a_row_opens_the_inspector_and_again_closes_it() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '2');
    click_text(&mut rt, "old");
    assert!(
        matches!(
            rt.state.inspector,
            kai_ui::inspector::Inspector::Open { .. }
        ),
        "{:?}",
        rt.state.inspector
    );
    assert_eq!(text_of(&rt, "inspector-name").as_deref(), Some("old"));
    click_text(&mut rt, "JSON");
    assert!(has(&rt, "inspector-json"));
    click_text(&mut rt, "old");
    assert!(!rt.state.inspector.is_open());
}

#[test]
fn removing_the_inspected_container_closes_the_inspector() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '2');
    click_text(&mut rt, "old");
    click(&mut rt, "old-remove");
    click(&mut rt, "old-confirm");
    assert!(!rt.state.inspector.is_open());
}

// ── Images, volumes, networks ─────────────────────────────────────────

#[test]
fn removing_an_image_asks_first_then_removes_it() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '4');
    click(&mut rt, "image-0-remove");
    assert!(
        h.runtime.has_image("nginx:latest"),
        "nothing removed on the first click"
    );
    click(&mut rt, "image-0-remove-confirm");
    assert!(!h.runtime.has_image("nginx:latest"));
    assert!(
        rt.state
            .notices
            .iter()
            .any(|n| n.text == "Removed nginx:latest"),
        "{:?}",
        rt.state.notices
    );
}

#[test]
fn run_on_an_image_opens_create_with_it_filled_in() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '4');
    click(&mut rt, "image-1-run");
    assert_eq!(rt.state.section, Section::Containers);
    assert!(rt.state.create.is_open());
    assert_eq!(rt.state.create_form.image.text, "redis:alpine");
}

#[test]
fn escape_cancels_a_pending_removal() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '4');
    click(&mut rt, "image-0-remove");
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.state.pending, None);
    assert!(has(&rt, "image-0-remove") && !has(&rt, "image-0-remove-confirm"));
}

#[test]
fn an_unused_volume_is_removed_after_confirming_and_a_used_one_cannot_be() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '5');
    // In use first: pg-data (used by web), then old-cache.
    click(&mut rt, "volume-0-remove");
    assert_eq!(rt.state.pending, None, "a used volume's Remove is off");
    click(&mut rt, "volume-1-remove");
    click(&mut rt, "volume-1-remove-confirm");
    assert!(!h.volumes.exists("old-cache") && h.volumes.exists("pg-data"));
}

#[test]
fn prune_says_what_it_frees_and_asks_first() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '5');
    assert!(
        text_of(&rt, "volumes-prune")
            .is_some_and(|t| t.contains("Prune 1 unused") && t.contains("2.0 KB")),
        "{:?}",
        text_of(&rt, "volumes-prune")
    );
    click(&mut rt, "volumes-prune");
    assert!(h.volumes.exists("old-cache"));
    click(&mut rt, "volumes-prune-confirm");
    assert!(!h.volumes.exists("old-cache") && h.volumes.exists("pg-data"));
}

#[test]
fn a_volume_is_created_by_typing_in_its_dialog() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '5');
    click(&mut rt, "new-volume");
    type_text(&mut rt, "volume-name", "cache-data");
    click(&mut rt, "infra-submit");
    assert!(h.volumes.exists("cache-data"));
    assert_eq!(rt.state.dialog, kai_ui::infra::InfraDialog::Closed);
}

#[test]
fn a_network_is_created_with_a_subnet_and_shown_as_a_card() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '6');
    click(&mut rt, "new-network");
    type_text(&mut rt, "network-name", "app");
    type_text(&mut rt, "network-subnet", "10.30.0.0/24");
    type_text(&mut rt, "network-gateway", "10.30.0.1");
    click(&mut rt, "infra-submit");
    assert!(h.networks.exists("app"));
    assert!(
        rt.state
            .networks
            .iter()
            .any(|n| n.name == "app" && n.subnet.is_some_and(|s| s.to_string() == "10.30.0.0/24"))
    );
}

#[test]
fn an_invalid_network_keeps_its_dialog_open_with_the_reason() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '6');
    click(&mut rt, "new-network");
    type_text(&mut rt, "network-name", "app");
    type_text(&mut rt, "network-subnet", "10.30.0.5/24");
    click(&mut rt, "infra-submit");
    assert!(text_of(&rt, "infra-error").is_some_and(|t| t.contains("host bits")));
    assert!(!h.networks.exists("app"));
}

#[test]
fn the_bridge_is_drawn_and_containers_connect_and_disconnect() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '6');
    // bridge has web on it: its topology is a rune-mermaid diagram.
    let bridge = rt
        .state
        .networks
        .iter()
        .position(|n| n.name == "bridge")
        .unwrap();
    assert!(has(&rt, &format!("network-{bridge}-topology")));
    click(&mut rt, &format!("network-{bridge}-connect"));
    click(&mut rt, "connect-0");
    assert!(h.networks.member("bridge", "old"), "old joined the bridge");
    let bridge = rt
        .state
        .networks
        .iter()
        .position(|n| n.name == "bridge")
        .unwrap();
    click(&mut rt, &format!("network-{bridge}-member-0-disconnect"));
    assert!(!h.networks.member("bridge", "web"));
}

#[test]
fn host_and_none_offer_no_connect() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '6');
    let host = rt
        .state
        .networks
        .iter()
        .position(|n| n.name == "host")
        .unwrap();
    assert!(
        has(&rt, &format!("network-{host}-name")) && !has(&rt, &format!("network-{host}-connect"))
    );
}

// ── Palette and settings ──────────────────────────────────────────────

#[test]
fn the_palette_finds_a_section_and_return_opens_it() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, 'k');
    assert!(rt.state.palette.is_some());
    assert!(
        rt.state
            .palette_results()
            .iter()
            .all(|r| r.title != "Machines"),
        "planned sections have no screen to open"
    );
    rt.key(KeyEvent {
        key: Key::Text("volu".into()),
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.state.palette_results()[0].title, "Volumes");
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.state.section, Section::Volumes);
    assert!(rt.state.palette.is_none());
}

#[test]
fn the_palette_opens_a_container_in_the_inspector() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, 'k');
    rt.key(KeyEvent {
        key: Key::Text("old".into()),
        mods: Mods::default(),
    });
    settle(&mut rt);
    let at = rt
        .state
        .palette_results()
        .iter()
        .position(|r| r.title == "old")
        .expect("old is found");
    for _ in 0..at {
        rt.key(KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
    }
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.state.section, Section::Containers);
    assert_eq!(text_of(&rt, "inspector-name").as_deref(), Some("old"));
}

#[test]
fn escape_closes_the_palette() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, 'k');
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(rt.state.palette.is_none());
}

#[test]
fn settings_switch_the_theme_and_show_what_the_engine_reports() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, ',');
    assert!(text_of(&rt, "engine-fact-1").is_some_and(|t| t.contains("Docker API")));
    click_text(&mut rt, "Light");
    assert_eq!(rt.state.theme(), ThemePreference::Light);
    let bg = |rt: &Runtime<Kai>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("main"))
            .map(|e| e.fill)
    };
    let light = bg(&rt);
    click_text(&mut rt, "Dark");
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert_ne!(bg(&rt), light, "the screen changes colour");
}

#[test]
fn shift_shortcut_toggles_stopped_containers() {
    let h = harness();
    let mut rt = open(&h);
    let mods = Mods {
        cmd: true,
        shift: true,
        ctrl: !cfg!(target_os = "macos"),
        logo: cfg!(target_os = "macos"),
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods,
    });
    settle(&mut rt);
    assert!(!rt.state.show_stopped);
}

// ── Logs and edits ────────────────────────────────────────────────────

/// Clicks the inspector tab labelled `label` (the sidebar has a Logs too).
fn click_tab(rt: &mut Runtime<Kai>, label: &str) {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.text.as_deref() == Some(label) && e.path.split('/').any(|p| p == "inspector-tabs")
        })
        .unwrap_or_else(|| panic!("no tab {label:?}"));
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn select_all_and_type(rt: &mut Runtime<Kai>, field: &str, text: &str) {
    click(rt, field);
    let mods = Mods {
        cmd: true,
        ctrl: !cfg!(target_os = "macos"),
        logo: cfg!(target_os = "macos"),
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods,
    });
    rt.key(KeyEvent {
        key: Key::Text(text.into()),
        mods: Mods::default(),
    });
    settle(rt);
}

#[test]
fn the_logs_screen_shows_a_containers_lines_and_filters_them() {
    let h = harness();
    h.runtime.set_logs(
        "web",
        &[
            "listening on :80",
            "GET /health 200",
            "error: upstream timed out",
        ],
    );
    let mut rt = open(&h);
    shortcut(&mut rt, '7');
    assert_eq!(rt.state.section, Section::Logs);
    click(&mut rt, "logs-pick-0");
    assert_eq!(rt.state.logs.lines.len(), 3);
    assert_eq!(text_of(&rt, "logs-count").as_deref(), Some("3 lines"));
    type_text(&mut rt, "logs-filter", "error");
    assert_eq!(text_of(&rt, "logs-count").as_deref(), Some("1 of 3 lines"));
}

#[test]
fn following_reads_new_lines_while_shown_and_stops_when_hidden() {
    let h = harness();
    h.runtime.set_logs("web", &["one"]);
    let mut rt = open(&h);
    shortcut(&mut rt, '7');
    click(&mut rt, "logs-pick-0");
    click(&mut rt, "logs-follow");
    h.runtime.set_logs("web", &["one", "two"]);
    for _ in 0..(3 * 60) {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.logs.lines.len(), 2, "a followed log reads again");
    shortcut(&mut rt, '1');
    h.runtime.set_logs("web", &["one", "two", "three"]);
    for _ in 0..(5 * 60) {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.logs.lines.len(), 2, "a hidden log is not read");
}

#[test]
fn the_inspector_has_the_containers_logs() {
    let h = harness();
    h.runtime.set_logs("old", &["bye"]);
    let mut rt = open(&h);
    shortcut(&mut rt, '2');
    click_text(&mut rt, "old");
    click_tab(&mut rt, "Logs");
    assert_eq!(
        rt.state.logs.lines.first().map(|l| l.text.as_str()),
        Some("bye")
    );
    assert!(has(&rt, "log-viewer"));
}

#[test]
fn a_container_is_renamed_from_the_edit_tab() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '2');
    click_text(&mut rt, "old");
    click_tab(&mut rt, "Edit");
    select_all_and_type(&mut rt, "edit-name", "archive");
    click(&mut rt, "edit-rename");
    assert!(
        h.runtime.state_of("archive").is_some() && h.runtime.state_of("old").is_none(),
        "{:?}",
        rt.state.edit.error
    );
    assert!(
        rt.state
            .notices
            .iter()
            .any(|n| n.text == "Renamed to archive")
    );
}

#[test]
fn restart_policy_and_limits_are_applied_from_the_edit_tab() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '2');
    click_text(&mut rt, "web");
    click_tab(&mut rt, "Edit");
    click_text(&mut rt, "Always");
    type_text(&mut rt, "edit-memory", "512m");
    type_text(&mut rt, "edit-cpus", "1.5");
    click(&mut rt, "edit-apply");
    let id = rt
        .state
        .list
        .containers
        .iter()
        .find(|c| c.name == "web")
        .unwrap()
        .id
        .clone();
    let d = ContainerRuntime::inspect_container(&*h.runtime, &id).unwrap();
    assert_eq!(d.restart_policy, "always", "{:?}", rt.state.edit.error);
    assert_eq!(d.limits.memory_bytes, Some(512 << 20));
    assert_eq!(d.limits.nano_cpus, Some(1_500_000_000));
}

#[test]
fn a_bad_limit_stays_on_the_form_with_the_reason() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '2');
    click_text(&mut rt, "web");
    click_tab(&mut rt, "Edit");
    type_text(&mut rt, "edit-memory", "lots");
    click(&mut rt, "edit-apply");
    assert!(text_of(&rt, "edit-error").is_some_and(|t| t.contains("memory size")));
}

#[test]
fn an_image_gets_another_name_from_its_row() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '4');
    click(&mut rt, "image-0-tag");
    type_text(&mut rt, "tag-name", "my-web:1.0");
    click(&mut rt, "infra-submit");
    assert!(h.runtime.has_image("my-web:1.0"));
    assert_eq!(rt.state.dialog, kai_ui::infra::InfraDialog::Closed);
}

#[test]
fn a_volumes_details_say_it_cannot_be_changed() {
    let h = harness();
    let mut rt = open(&h);
    shortcut(&mut rt, '5');
    assert!(has(&rt, "volume-details-hint"));
    click_text(&mut rt, "old-cache");
    assert!(has(&rt, "volume-details") && has(&rt, "volume-fixed"));
}
