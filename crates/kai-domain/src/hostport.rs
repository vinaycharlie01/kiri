//! Host ports: whether a port a container wants to publish is free on this
//! machine, and if not, who holds it.

use std::fmt;

use crate::container::Protocol;

/// The process holding a port, when the operating system says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortOwner {
    pub pid: u32,
    pub process: String,
}

impl fmt::Display for PortOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (PID {})", self.process, self.pid)
    }
}

/// What a probe found for one host port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortAvailability {
    Free,
    /// Taken; the owner when it could be found (another user's process may
    /// not be visible).
    InUse(Option<PortOwner>),
}

/// A port a container asked for that is taken, and a free one to use instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortConflict {
    pub host_port: u16,
    pub container_port: u16,
    pub protocol: Protocol,
    pub owner: Option<PortOwner>,
    pub suggestion: Option<u16>,
}

impl PortConflict {
    /// One line for a dialog or a notice.
    pub fn describe(&self) -> String {
        let proto = match self.protocol {
            Protocol::Tcp => "tcp",
            Protocol::Udp => "udp",
            Protocol::Sctp => "sctp",
        };
        let who = self
            .owner
            .as_ref()
            .map_or_else(|| "another program".to_owned(), ToString::to_string);
        let mut s = format!("Port {}/{proto} is already used by {who}", self.host_port);
        if let Some(p) = self.suggestion {
            s.push_str(&format!("; {p} is free"));
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflicts_describe_who_and_what_to_use_instead() {
        let c = PortConflict {
            host_port: 5432,
            container_port: 5432,
            protocol: Protocol::Tcp,
            owner: Some(PortOwner {
                pid: 812,
                process: "postgres".into(),
            }),
            suggestion: Some(5433),
        };
        assert_eq!(
            c.describe(),
            "Port 5432/tcp is already used by postgres (PID 812); 5433 is free"
        );
        let unknown = PortConflict {
            owner: None,
            suggestion: None,
            ..c
        };
        assert_eq!(
            unknown.describe(),
            "Port 5432/tcp is already used by another program"
        );
    }
}
