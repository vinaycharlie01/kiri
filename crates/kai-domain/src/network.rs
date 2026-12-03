//! Container networks: user-defined bridges, and the built-in ones.
//!
//! The rules here: subnets are real CIDRs with their host bits clear; a
//! gateway lies inside its subnet; the built-in `bridge`, `host` and `none`
//! networks can be neither created nor removed; a network with containers
//! attached is not removed.

use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

use crate::container::ContainerId;

/// A network's ID or name, safe to put in an API path (the same rule as
/// [`ContainerId`]: `[a-zA-Z0-9][a-zA-Z0-9_.-]*`, at most 128 characters).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NetworkId(String);

/// Why a string is not a valid [`NetworkId`] or network name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidNetworkName(pub String);

impl fmt::Display for InvalidNetworkName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} is not a network name: use letters, digits, '_', '.' or '-', starting with a letter or digit",
            self.0
        )
    }
}

impl std::error::Error for InvalidNetworkName {}

impl NetworkId {
    pub const MAX_LEN: usize = 128;

    pub fn new(value: impl Into<String>) -> Result<Self, InvalidNetworkName> {
        let value = value.into();
        let mut bytes = value.bytes();
        let first_ok = bytes.next().is_some_and(|b| b.is_ascii_alphanumeric());
        let rest_ok = bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
        if first_ok && rest_ok && value.len() <= Self::MAX_LEN {
            Ok(Self(value))
        } else {
            Err(InvalidNetworkName(value))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn short(&self) -> &str {
        let hex = self.0.len() == 64 && self.0.bytes().all(|b| b.is_ascii_hexdigit());
        if hex { &self.0[..12] } else { &self.0 }
    }
}

impl fmt::Display for NetworkId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The networks every engine has, which no one creates or removes.
pub const BUILTIN_NETWORKS: [&str; 3] = ["bridge", "host", "none"];

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum NetworkDriver {
    Bridge,
    Host,
    /// `none`: no networking.
    Null,
    Other(String),
}

impl NetworkDriver {
    pub fn parse(word: &str) -> Self {
        match word {
            "bridge" | "" => Self::Bridge,
            "host" => Self::Host,
            "null" | "none" => Self::Null,
            other => Self::Other(other.to_owned()),
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Bridge => "bridge",
            Self::Host => "host",
            Self::Null => "none",
            Self::Other(s) => s,
        }
    }
}

/// An IP subnet in CIDR form, with its host bits clear: `172.28.0.0/16`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IpamSubnet {
    pub address: IpAddr,
    pub prefix: u8,
}

impl IpamSubnet {
    /// Parses `a.b.c.d/n` or `x::/n`. Rejects a prefix out of range and an
    /// address with host bits set (`10.0.0.1/24`), as engines do.
    pub fn parse(s: &str) -> Result<Self, String> {
        let (addr, prefix) = s
            .trim()
            .split_once('/')
            .ok_or_else(|| format!("{s:?} is not a subnet: write it as 172.28.0.0/16"))?;
        let address =
            IpAddr::from_str(addr).map_err(|_| format!("{addr:?} is not an IP address"))?;
        let prefix: u8 = prefix
            .parse()
            .map_err(|_| format!("{prefix:?} is not a prefix length"))?;
        let max = if address.is_ipv4() { 32 } else { 128 };
        if prefix > max {
            return Err(format!(
                "/{prefix} is too long for an IPv{} subnet (at most /{max})",
                if max == 32 { 4 } else { 6 }
            ));
        }
        let subnet = Self { address, prefix };
        if subnet.network_address() != address {
            return Err(format!(
                "{s} has host bits set: the subnet is {}/{prefix}",
                subnet.network_address()
            ));
        }
        Ok(subnet)
    }

    fn mask_bits(&self) -> u128 {
        let width: u32 = if self.address.is_ipv4() { 32 } else { 128 };
        let p = u32::from(self.prefix);
        if p == 0 {
            0
        } else {
            (!0u128 >> (128 - width)) & !((1u128 << (width - p)) - 1)
        }
    }

    fn bits(ip: IpAddr) -> u128 {
        match ip {
            IpAddr::V4(v4) => u128::from(u32::from(v4)),
            IpAddr::V6(v6) => u128::from(v6),
        }
    }

    fn network_address(&self) -> IpAddr {
        let masked = Self::bits(self.address) & self.mask_bits();
        match self.address {
            IpAddr::V4(_) => IpAddr::V4(std::net::Ipv4Addr::from(masked as u32)),
            IpAddr::V6(_) => IpAddr::V6(std::net::Ipv6Addr::from(masked)),
        }
    }

    /// Whether `ip` lies in this subnet (same family only).
    pub fn contains(&self, ip: IpAddr) -> bool {
        ip.is_ipv4() == self.address.is_ipv4()
            && Self::bits(ip) & self.mask_bits() == Self::bits(self.address)
    }

    /// Whether two subnets share any address.
    pub fn overlaps(&self, other: &IpamSubnet) -> bool {
        self.contains(other.address) || other.contains(self.address)
    }
}

impl fmt::Display for IpamSubnet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.address, self.prefix)
    }
}

/// A container attached to a network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkMember {
    pub container: ContainerId,
    pub name: String,
    /// `172.18.0.2/16`, when it has one.
    pub ipv4: Option<String>,
}

/// A network entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub id: NetworkId,
    pub name: String,
    pub driver: NetworkDriver,
    pub subnet: Option<IpamSubnet>,
    pub gateway: Option<IpAddr>,
    /// No route out: containers on it reach only each other.
    pub internal: bool,
    pub ipv6: bool,
    pub members: Vec<NetworkMember>,
}

impl Network {
    /// `bridge`, `host` or `none`: always there, never removed.
    pub fn is_builtin(&self) -> bool {
        BUILTIN_NETWORKS.contains(&self.name.as_str())
    }

    pub fn has_member(&self, container: &ContainerId) -> bool {
        self.members
            .iter()
            .any(|m| &m.container == container || m.name == container.as_str())
    }
}

/// Input of CreateNetwork. Kiri creates bridge networks only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkCreateRequest {
    pub name: String,
    pub subnet: Option<IpamSubnet>,
    pub gateway: Option<IpAddr>,
    pub internal: bool,
}

impl NetworkCreateRequest {
    /// The request's own rules; the application checks it against the
    /// networks that exist.
    pub fn validate(&self) -> Result<(), String> {
        NetworkId::new(self.name.clone()).map_err(|e| e.to_string())?;
        if BUILTIN_NETWORKS.contains(&self.name.as_str()) {
            return Err(format!("{} is a built-in network name", self.name));
        }
        match (self.subnet, self.gateway) {
            (None, Some(_)) => Err("a gateway needs a subnet".into()),
            (Some(s), Some(g)) if !s.contains(g) => Err(format!("gateway {g} is not inside {s}")),
            (Some(s), Some(g)) if g == s.address => {
                Err(format!("gateway {g} is the subnet's own address"))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subnet(s: &str) -> IpamSubnet {
        IpamSubnet::parse(s).unwrap()
    }

    #[test]
    fn subnets_parse_and_reject_host_bits() {
        assert_eq!(subnet("172.28.0.0/16").to_string(), "172.28.0.0/16");
        assert_eq!(subnet("fd00::/64").prefix, 64);
        assert!(
            IpamSubnet::parse("10.0.0.1/24")
                .unwrap_err()
                .contains("10.0.0.0/24")
        );
        assert!(IpamSubnet::parse("10.0.0.0/33").is_err());
        assert!(IpamSubnet::parse("10.0.0.0").is_err());
        assert!(IpamSubnet::parse("ten/8").is_err());
        assert_eq!(subnet("0.0.0.0/0").prefix, 0);
    }

    #[test]
    fn containment_and_overlap() {
        let s = subnet("172.28.0.0/16");
        assert!(s.contains("172.28.5.1".parse().unwrap()));
        assert!(!s.contains("172.29.0.1".parse().unwrap()));
        assert!(!s.contains("::1".parse().unwrap()));
        assert!(s.overlaps(&subnet("172.28.4.0/24")));
        assert!(!s.overlaps(&subnet("172.29.0.0/16")));
        assert!(subnet("fd00::/8").contains("fd12::1".parse().unwrap()));
    }

    #[test]
    fn create_requests_check_names_and_gateways() {
        let req = |name: &str, sn: Option<&str>, gw: Option<&str>| NetworkCreateRequest {
            name: name.into(),
            subnet: sn.map(subnet),
            gateway: gw.map(|g| g.parse().unwrap()),
            internal: false,
        };
        assert!(req("app-net", None, None).validate().is_ok());
        assert!(
            req("app-net", Some("10.10.0.0/24"), Some("10.10.0.1"))
                .validate()
                .is_ok()
        );
        assert!(
            req("bridge", None, None)
                .validate()
                .unwrap_err()
                .contains("built-in")
        );
        assert!(req("a b", None, None).validate().is_err());
        assert!(
            req("n", None, Some("10.0.0.1"))
                .validate()
                .unwrap_err()
                .contains("needs a subnet")
        );
        assert!(
            req("n", Some("10.10.0.0/24"), Some("10.11.0.1"))
                .validate()
                .unwrap_err()
                .contains("not inside")
        );
        assert!(
            req("n", Some("10.10.0.0/24"), Some("10.10.0.0"))
                .validate()
                .is_err()
        );
    }

    #[test]
    fn builtin_networks_and_members() {
        let n = Network {
            id: NetworkId::new("abc").unwrap(),
            name: "bridge".into(),
            driver: NetworkDriver::parse("bridge"),
            subnet: None,
            gateway: None,
            internal: false,
            ipv6: false,
            members: vec![NetworkMember {
                container: ContainerId::new("f00d").unwrap(),
                name: "web".into(),
                ipv4: None,
            }],
        };
        assert!(n.is_builtin());
        assert!(n.has_member(&ContainerId::new("web").unwrap()));
        assert!(n.has_member(&ContainerId::new("f00d").unwrap()));
        assert!(!n.has_member(&ContainerId::new("db").unwrap()));
        assert_eq!(NetworkDriver::parse("null").label(), "none");
    }
}
