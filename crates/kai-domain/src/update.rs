//! Changing a container in place: the settings the engine can change while
//! the container exists (name, restart policy, memory and CPU limits).
//! Everything else (image, ports, environment, mounts) is fixed at creation.

use std::fmt;

/// When the engine restarts a container.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum RestartPolicy {
    #[default]
    No,
    Always,
    UnlessStopped,
    /// Restart after a non-zero exit, at most `max_retries` times (0: no limit).
    OnFailure {
        max_retries: u32,
    },
}

impl RestartPolicy {
    pub const CHOICES: [RestartPolicy; 4] = [
        Self::No,
        Self::OnFailure { max_retries: 0 },
        Self::UnlessStopped,
        Self::Always,
    ];

    /// Docker's name for it.
    pub fn name(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::Always => "always",
            Self::UnlessStopped => "unless-stopped",
            Self::OnFailure { .. } => "on-failure",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::No => "Never",
            Self::Always => "Always",
            Self::UnlessStopped => "Unless stopped",
            Self::OnFailure { .. } => "On failure",
        }
    }

    /// From Docker's name; an empty name is `no`.
    pub fn parse(name: &str, max_retries: u32) -> Option<Self> {
        Some(match name {
            "" | "no" => Self::No,
            "always" => Self::Always,
            "unless-stopped" => Self::UnlessStopped,
            "on-failure" => Self::OnFailure { max_retries },
            _ => return None,
        })
    }

    pub fn same_kind(self, other: Self) -> bool {
        self.name() == other.name()
    }
}

impl fmt::Display for RestartPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OnFailure { max_retries } if *max_retries > 0 => {
                write!(f, "on-failure:{max_retries}")
            }
            p => f.write_str(p.name()),
        }
    }
}

/// Memory and CPU limits; `None` is no limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ResourceLimits {
    pub memory_bytes: Option<u64>,
    /// CPUs in billionths (Docker's `NanoCpus`): 1.5 CPUs is 1_500_000_000.
    pub nano_cpus: Option<u64>,
}

impl ResourceLimits {
    /// The engine refuses less than this (Docker's minimum is 6 MiB).
    pub const MIN_MEMORY: u64 = 6 << 20;

    /// Parses "512m", "2g", "1.5g" or a byte count; empty is no limit.
    pub fn parse_memory(text: &str) -> Result<Option<u64>, String> {
        let t = text.trim().to_ascii_lowercase();
        if t.is_empty() {
            return Ok(None);
        }
        let t = t.strip_suffix('b').unwrap_or(&t);
        let (num, mult) = match t.chars().last() {
            Some('k') => (&t[..t.len() - 1], 1u64 << 10),
            Some('m') => (&t[..t.len() - 1], 1 << 20),
            Some('g') => (&t[..t.len() - 1], 1 << 30),
            _ => (t, 1),
        };
        let value: f64 = num
            .trim()
            .parse()
            .map_err(|_| format!("{text:?} is not a memory size such as 512m or 2g"))?;
        let bytes = value * mult as f64;
        if !bytes.is_finite() || bytes < Self::MIN_MEMORY as f64 {
            return Err("A memory limit must be at least 6m".into());
        }
        Ok(Some(bytes as u64))
    }

    /// Parses "1.5" (CPUs); empty is no limit.
    pub fn parse_cpus(text: &str) -> Result<Option<u64>, String> {
        let t = text.trim();
        if t.is_empty() {
            return Ok(None);
        }
        let cpus: f64 = t
            .parse()
            .map_err(|_| format!("{t:?} is not a number of CPUs such as 1.5"))?;
        if !cpus.is_finite() || !(0.01..=1024.0).contains(&cpus) {
            return Err("CPUs must be between 0.01 and 1024".into());
        }
        Ok(Some((cpus * 1e9).round() as u64))
    }

    /// "512m", "1.5g": how a form shows a memory limit.
    pub fn memory_text(bytes: u64) -> String {
        if bytes.is_multiple_of(1 << 30) {
            format!("{}g", bytes >> 30)
        } else if bytes.is_multiple_of(1 << 20) {
            format!("{}m", bytes >> 20)
        } else {
            bytes.to_string()
        }
    }

    pub fn cpus_text(nano: u64) -> String {
        let s = format!("{:.2}", nano as f64 / 1e9);
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// A change to a container's restart policy and limits, applied live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContainerUpdate {
    pub restart: RestartPolicy,
    pub limits: ResourceLimits,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restart_policies_round_trip_through_dockers_names() {
        for p in RestartPolicy::CHOICES {
            assert_eq!(RestartPolicy::parse(p.name(), 0), Some(p));
        }
        assert_eq!(RestartPolicy::parse("", 0), Some(RestartPolicy::No));
        assert_eq!(RestartPolicy::parse("sometimes", 0), None);
        assert_eq!(
            RestartPolicy::OnFailure { max_retries: 3 }.to_string(),
            "on-failure:3"
        );
    }

    #[test]
    fn memory_reads_like_docker() {
        assert_eq!(ResourceLimits::parse_memory("512m"), Ok(Some(512 << 20)));
        assert_eq!(ResourceLimits::parse_memory("2G"), Ok(Some(2 << 30)));
        assert_eq!(ResourceLimits::parse_memory("1.5g"), Ok(Some(3 << 29)));
        assert_eq!(ResourceLimits::parse_memory(" "), Ok(None));
        assert!(
            ResourceLimits::parse_memory("1m")
                .unwrap_err()
                .contains("at least")
        );
        assert!(ResourceLimits::parse_memory("lots").is_err());
        assert_eq!(ResourceLimits::memory_text(512 << 20), "512m");
        assert_eq!(ResourceLimits::memory_text(2 << 30), "2g");
    }

    #[test]
    fn cpus_read_as_a_fraction() {
        assert_eq!(ResourceLimits::parse_cpus("1.5"), Ok(Some(1_500_000_000)));
        assert_eq!(ResourceLimits::parse_cpus(""), Ok(None));
        assert!(ResourceLimits::parse_cpus("0").is_err());
        assert_eq!(ResourceLimits::cpus_text(1_500_000_000), "1.5");
        assert_eq!(ResourceLimits::cpus_text(2_000_000_000), "2");
    }
}
