//! Kai's driven adapter for this machine's ports.
//!
//! [`HostPortProbe`] answers the domain's [`PortProbe`]: a port is free when
//! binding it on `0.0.0.0` succeeds — the same check Kiri's own window makes
//! before publishing a port, and what the engine itself will do. When it is
//! taken, the owning process is looked up: on Linux from `/proc`, on macOS
//! with `lsof`. The owner is best effort: another user's process may be
//! invisible, and then the port is reported in use without an owner.

#![forbid(unsafe_code)]

use std::io::ErrorKind;
use std::net::{TcpListener, UdpSocket};

use kai_domain::{PortAvailability, PortOwner, PortProbe, Protocol};

#[derive(Clone, Copy, Debug, Default)]
pub struct HostPortProbe;

impl PortProbe for HostPortProbe {
    fn probe(&self, port: u16, protocol: Protocol) -> PortAvailability {
        let bound = match protocol {
            Protocol::Tcp => TcpListener::bind(("0.0.0.0", port)).map(drop),
            Protocol::Udp => UdpSocket::bind(("0.0.0.0", port)).map(drop),
            // Nothing portable to bind with: the engine will say.
            Protocol::Sctp => return PortAvailability::Free,
        };
        match bound {
            Ok(()) => PortAvailability::Free,
            Err(e) if e.kind() == ErrorKind::AddrInUse => {
                PortAvailability::InUse(owner(port, protocol))
            }
            // Not allowed to bind here (a low port without privilege) is not
            // "taken": the engine binds with its own rights.
            Err(_) => PortAvailability::Free,
        }
    }
}

#[cfg(target_os = "linux")]
fn owner(port: u16, protocol: Protocol) -> Option<PortOwner> {
    linux::owner(port, protocol)
}

#[cfg(target_os = "macos")]
fn owner(port: u16, protocol: Protocol) -> Option<PortOwner> {
    mac::owner(port, protocol)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn owner(_port: u16, _protocol: Protocol) -> Option<PortOwner> {
    None
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{PortOwner, Protocol};

    /// The socket inode listening on `port`, from `/proc/net/{tcp,tcp6}`
    /// (state 0A, LISTEN) or `/proc/net/{udp,udp6}` (state 07, bound).
    pub fn listening_inode(tables: &[String], port: u16, listen_state: &str) -> Option<u64> {
        tables
            .iter()
            .flat_map(|t| t.lines().skip(1))
            .find_map(|line| {
                let f: Vec<&str> = line.split_whitespace().collect();
                let local_port = f.get(1)?.rsplit_once(':')?.1;
                let matches =
                    u16::from_str_radix(local_port, 16).ok()? == port && *f.get(3)? == listen_state;
                let inode: u64 = f.get(9)?.parse().ok()?;
                (matches && inode != 0).then_some(inode)
            })
    }

    pub fn owner(port: u16, protocol: Protocol) -> Option<PortOwner> {
        let (files, state) = match protocol {
            Protocol::Tcp => (["/proc/net/tcp", "/proc/net/tcp6"], "0A"),
            Protocol::Udp => (["/proc/net/udp", "/proc/net/udp6"], "07"),
            Protocol::Sctp => return None,
        };
        let tables: Vec<String> = files
            .iter()
            .filter_map(|f| std::fs::read_to_string(f).ok())
            .collect();
        let inode = listening_inode(&tables, port, state)?;
        let wanted = format!("socket:[{inode}]");
        for entry in std::fs::read_dir("/proc").ok()?.flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|s| s.parse::<u32>().ok())
            else {
                continue;
            };
            let Ok(fds) = std::fs::read_dir(entry.path().join("fd")) else {
                continue;
            };
            let holds = fds.flatten().any(|fd| {
                std::fs::read_link(fd.path()).is_ok_and(|l| l.as_os_str() == wanted.as_str())
            });
            if holds {
                let process = std::fs::read_to_string(entry.path().join("comm"))
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_default();
                return Some(PortOwner { pid, process });
            }
        }
        None
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{PortOwner, Protocol};

    /// `lsof -F pc` output: `p<pid>` then `c<command>` lines.
    pub fn parse_lsof(out: &str) -> Option<PortOwner> {
        let mut pid = None;
        for line in out.lines() {
            if let Some(p) = line.strip_prefix('p') {
                pid = p.parse().ok();
            } else if let (Some(c), Some(pid)) = (line.strip_prefix('c'), pid) {
                return Some(PortOwner {
                    pid,
                    process: c.to_owned(),
                });
            }
        }
        None
    }

    pub fn owner(port: u16, protocol: Protocol) -> Option<PortOwner> {
        let sel = match protocol {
            Protocol::Tcp => format!("-iTCP:{port}"),
            Protocol::Udp => format!("-iUDP:{port}"),
            Protocol::Sctp => return None,
        };
        let mut cmd = std::process::Command::new("/usr/sbin/lsof");
        cmd.args(["-nP", &sel, "-Fpc"]);
        if protocol == Protocol::Tcp {
            cmd.arg("-sTCP:LISTEN");
        }
        let out = cmd.stderr(std::process::Stdio::null()).output().ok()?;
        parse_lsof(&String::from_utf8_lossy(&out.stdout))
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn lsof_field_output_names_the_owner() {
            let o = super::parse_lsof("p812\ncpostgres\nf5\n").unwrap();
            assert_eq!((o.pid, o.process.as_str()), (812, "postgres"));
            assert!(super::parse_lsof("").is_none());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_someone_listens_on_is_in_use_and_free_once_released() {
        let held = TcpListener::bind(("0.0.0.0", 0)).unwrap();
        let port = held.local_addr().unwrap().port();
        let found = HostPortProbe.probe(port, Protocol::Tcp);
        let PortAvailability::InUse(owner) = found else {
            panic!("{port} should be in use: {found:?}")
        };
        if cfg!(target_os = "linux") {
            let owner = owner.expect("our own process is visible to us");
            assert_eq!(owner.pid, std::process::id());
            assert!(!owner.process.is_empty());
        }
        drop(held);
        assert_eq!(
            HostPortProbe.probe(port, Protocol::Tcp),
            PortAvailability::Free
        );
    }

    #[test]
    fn udp_ports_are_probed_by_udp() {
        let held = UdpSocket::bind(("0.0.0.0", 0)).unwrap();
        let port = held.local_addr().unwrap().port();
        assert!(matches!(
            HostPortProbe.probe(port, Protocol::Udp),
            PortAvailability::InUse(_)
        ));
        drop(held);
        assert_eq!(
            HostPortProbe.probe(port, Protocol::Udp),
            PortAvailability::Free
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn proc_net_tables_find_the_listening_socket() {
        let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   \
            0: 00000000:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 424242 1\n   \
            1: 0100007F:1F91 0100007F:9C40 01 00000000:00000000 00:00000000 00000000  1000        0 515151 1\n"
            .to_owned();
        assert_eq!(
            linux::listening_inode(std::slice::from_ref(&table), 8080, "0A"),
            Some(424242)
        );
        assert_eq!(
            linux::listening_inode(std::slice::from_ref(&table), 8081, "0A"),
            None,
            "established, not listening"
        );
    }
}
