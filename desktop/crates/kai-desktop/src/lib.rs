//! The composition root's wiring, shared by Kai's binaries: the one place
//! that knows concrete adapters. It builds them and hands them to the use
//! cases as ports. Swapping the engine (or any other adapter) is a change
//! here only.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use kai_adapter_host::HostPortProbe;
use kai_adapter_kiri::{KiriEngine, KiriLauncher};
use kai_application::{
    ActivityFeed, ContainerService, EngineService, NetworkService, PortCheckService, VolumeService,
};
use kai_domain::{Clock, EngineLauncher};

/// The system clock, as the `Clock` port.
struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// Every application service, over the real adapters.
#[derive(Clone, Debug)]
pub struct Wiring {
    pub containers: Arc<ContainerService>,
    pub activity: Arc<ActivityFeed>,
    pub engine: Arc<EngineService>,
    pub volumes: Arc<VolumeService>,
    pub networks: Arc<NetworkService>,
    pub ports: Arc<PortCheckService>,
}

/// Builds the services over Kiri's engine at `engine`; `kiri` is the engine
/// binary Kai may start when it is not running.
pub fn wire(engine: KiriEngine, kiri: Option<PathBuf>) -> Wiring {
    let launcher = kiri
        .map(|bin| Arc::new(KiriLauncher::new(bin, engine.socket())) as Arc<dyn EngineLauncher>);
    let engine = Arc::new(engine);
    let activity = Arc::new(ActivityFeed::new(200));
    let clock = Arc::new(SystemClock);
    // The Kiri engine is also the volume and network port; this machine's
    // ports are checked by the host adapter.
    Wiring {
        containers: Arc::new(ContainerService::new(
            engine.clone(),
            engine.clone(),
            activity.clone(),
            clock.clone(),
        )),
        engine: Arc::new(EngineService::new(engine.clone(), launcher)),
        volumes: Arc::new(VolumeService::new(
            engine.clone(),
            activity.clone(),
            clock.clone(),
        )),
        networks: Arc::new(NetworkService::new(engine, activity.clone(), clock)),
        ports: Arc::new(PortCheckService::new(Arc::new(HostPortProbe))),
        activity,
    }
}
