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
use kai_ui_rune::model::Section;
use kai_ui_rune::{Kai, NOTICE_SECONDS, Options, Services, ThemePreference};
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
    let mut rt = kai_ui_rune::app(services(h, launcher), options)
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
    click(&mut rt, &kai_ui_rune::nav_key(Section::Containers));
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
