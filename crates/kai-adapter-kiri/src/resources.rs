//! Docker Engine API JSON → images, volumes and networks. Pure functions,
//! tested on their own against the shapes Kiri's engine answers with.

use kai_domain::image::split_repo_tag;
use kai_domain::{
    ContainerId, ContainerImage, IpamSubnet, Network, NetworkCreateRequest, NetworkDriver,
    NetworkId, NetworkMember, RuntimeError, Volume, VolumeName, VolumePruneReport, VolumeUser,
};
use serde_json::{Value, json};

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

fn bad(what: &str) -> RuntimeError {
    RuntimeError::Engine(format!("the engine answered an unreadable {what}"))
}

/// `GET /images/json`: one row per tag. Untagged (dangling) images are
/// listed too, as `<none>`, since they take disk space and can be removed
/// by ID.
pub fn images(v: &Value) -> Result<Vec<ContainerImage>, RuntimeError> {
    let rows = v.as_array().ok_or_else(|| bad("image list"))?;
    let mut out = Vec::new();
    for row in rows {
        let id = text(&row["Id"]);
        let size_bytes = row["Size"].as_u64().unwrap_or(0);
        let created_unix = row["Created"].as_i64().unwrap_or(0);
        let tags: Vec<&str> = row["RepoTags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|t| *t != "<none>:<none>")
            .collect();
        if tags.is_empty() {
            out.push(ContainerImage {
                id,
                repository: "<none>".into(),
                tag: "<none>".into(),
                size_bytes,
                created_unix,
            });
            continue;
        }
        for t in tags {
            let (repository, tag) = split_repo_tag(t);
            out.push(ContainerImage {
                id: id.clone(),
                repository: repository.to_owned(),
                tag: tag.to_owned(),
                size_bytes,
                created_unix,
            });
        }
    }
    Ok(out)
}

/// One volume object, as `GET /volumes` lists and `POST /volumes/create`
/// returns it, without size or users (those come from elsewhere).
pub fn volume(v: &Value) -> Result<Volume, RuntimeError> {
    let name = VolumeName::new(text(&v["Name"]))
        .map_err(|e| RuntimeError::Engine(format!("the engine listed a volume with {e}")))?;
    Ok(Volume {
        name,
        driver: text(&v["Driver"]),
        mountpoint: text(&v["Mountpoint"]),
        created_at: text(&v["CreatedAt"]),
        size_bytes: None,
        users: Vec::new(),
    })
}

/// `GET /volumes`, sized from `GET /system/df` (`UsageData.Size`, -1 when
/// not measured) and with its users from `GET /containers/json?all=1`
/// (each row's `Mounts` of type `volume`).
pub fn volumes(list: &Value, df: &Value, containers: &Value) -> Result<Vec<Volume>, RuntimeError> {
    let rows = list["Volumes"]
        .as_array()
        .ok_or_else(|| bad("volume list"))?;
    let sizes: Vec<(&str, u64)> = df["Volumes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            Some((
                d["Name"].as_str()?,
                u64::try_from(d["UsageData"]["Size"].as_i64()?).ok()?,
            ))
        })
        .collect();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let mut v = volume(row)?;
        v.size_bytes = sizes
            .iter()
            .find(|(n, _)| *n == v.name.as_str())
            .map(|(_, s)| *s);
        for c in containers.as_array().into_iter().flatten() {
            let mounts_it = c["Mounts"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|m| m["Type"] == "volume" && m["Name"].as_str() == Some(v.name.as_str()));
            if !mounts_it {
                continue;
            }
            let Ok(id) = ContainerId::new(text(&c["Id"])) else {
                continue;
            };
            let name = c["Names"]
                .as_array()
                .and_then(|n| n.first())
                .and_then(Value::as_str)
                .unwrap_or_default();
            v.users.push(VolumeUser {
                name: if name.is_empty() {
                    id.short().to_owned()
                } else {
                    name.trim_start_matches('/').to_owned()
                },
                id,
                running: c["State"] == "running",
            });
        }
        out.push(v);
    }
    Ok(out)
}

/// `POST /volumes/prune`'s answer.
pub fn prune_report(v: &Value) -> VolumePruneReport {
    VolumePruneReport {
        removed: v["VolumesDeleted"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| n.as_str().map(str::to_owned))
            .collect(),
        reclaimed_bytes: v["SpaceReclaimed"].as_u64().unwrap_or(0),
    }
}

/// One network object, from `GET /networks/{id}` (which carries members).
pub fn network(v: &Value) -> Result<Network, RuntimeError> {
    let id = NetworkId::new(text(&v["Id"]))
        .map_err(|e| RuntimeError::Engine(format!("the engine listed a network with {e}")))?;
    let config = v["IPAM"]["Config"].as_array().and_then(|c| c.first());
    let subnet = config
        .and_then(|c| c["Subnet"].as_str())
        .and_then(|s| IpamSubnet::parse(s).ok());
    let gateway = config
        .and_then(|c| c["Gateway"].as_str())
        .and_then(|g| g.parse().ok());
    let mut members: Vec<NetworkMember> = v["Containers"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(cid, m)| {
            Some(NetworkMember {
                container: ContainerId::new(cid.clone()).ok()?,
                name: text(&m["Name"]),
                ipv4: m["IPv4Address"]
                    .as_str()
                    .filter(|a| !a.is_empty())
                    .map(str::to_owned),
            })
        })
        .collect();
    members.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Network {
        id,
        name: text(&v["Name"]),
        driver: NetworkDriver::parse(v["Driver"].as_str().unwrap_or("")),
        subnet,
        gateway,
        internal: v["Internal"].as_bool().unwrap_or(false),
        ipv6: v["EnableIPv6"].as_bool().unwrap_or(false),
        members,
    })
}

/// The body of `POST /networks/create`: a bridge, with its IPAM config
/// when a subnet was given.
pub fn network_create_body(req: &NetworkCreateRequest) -> Value {
    let mut body = json!({
        "Name": req.name,
        "Driver": "bridge",
        "Internal": req.internal,
        "CheckDuplicate": true,
    });
    if let Some(sn) = req.subnet {
        let mut config = json!({"Subnet": sn.to_string()});
        if let Some(g) = req.gateway {
            config["Gateway"] = g.to_string().into();
        }
        body["IPAM"] = json!({"Driver": "default", "Config": [config]});
    }
    body
}

/// `POST /containers/{id}/update`'s body: the restart policy always, each
/// limit when set (the engine leaves a limit not given as it is).
pub fn update_body(u: &kai_domain::ContainerUpdate) -> Value {
    let retries = match u.restart {
        kai_domain::RestartPolicy::OnFailure { max_retries } => max_retries,
        _ => 0,
    };
    let mut body =
        json!({"RestartPolicy": {"Name": u.restart.name(), "MaximumRetryCount": retries}});
    if let Some(m) = u.limits.memory_bytes {
        body["Memory"] = m.into();
    }
    if let Some(n) = u.limits.nano_cpus {
        body["NanoCpus"] = n.into();
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    const CID: &str = "4f1c0a5e2b3d4c5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6";

    #[test]
    fn images_split_tags_at_the_tag_and_keep_dangling_ones() {
        let v = json!([
            {"Id": "sha256:aaa", "RepoTags": ["localhost:5000/app:1", "app:latest"], "Size": 10, "Created": 5},
            {"Id": "sha256:bbb", "RepoTags": ["<none>:<none>"], "Size": 7},
            {"Id": "sha256:ccc", "Size": 3}
        ]);
        let imgs = images(&v).unwrap();
        let refs: Vec<_> = imgs.iter().map(ContainerImage::reference).collect();
        assert_eq!(
            refs,
            [
                "localhost:5000/app:1",
                "app:latest",
                "<none>:<none>",
                "<none>:<none>"
            ]
        );
        assert_eq!(imgs[2].id, "sha256:bbb");
        assert!(images(&json!({})).is_err());
    }

    #[test]
    fn volumes_get_sizes_from_df_and_users_from_container_mounts() {
        let list = json!({"Volumes": [
            {"Name": "pg-data", "Driver": "local", "Mountpoint": "/v/pg-data", "CreatedAt": "2026-11-01T00:00:00Z"},
            {"Name": "cache", "Driver": "local", "Mountpoint": "/v/cache"}
        ], "Warnings": []});
        let df = json!({"Volumes": [
            {"Name": "pg-data", "UsageData": {"Size": 4096, "RefCount": 1}},
            {"Name": "cache", "UsageData": {"Size": -1, "RefCount": 0}}
        ]});
        let containers = json!([
            {"Id": CID, "Names": ["/db"], "State": "running", "Mounts": [{"Type": "volume", "Name": "pg-data"}, {"Type": "bind", "Source": "/x"}]},
            {"Id": "abc123", "Names": ["/web"], "State": "exited", "Mounts": [{"Type": "bind", "Name": "cache"}]}
        ]);
        let vols = volumes(&list, &df, &containers).unwrap();
        assert_eq!(vols[0].size_bytes, Some(4096));
        assert_eq!(vols[0].users.len(), 1);
        assert_eq!(
            (vols[0].users[0].name.as_str(), vols[0].users[0].running),
            ("db", true)
        );
        assert_eq!(vols[1].size_bytes, None, "-1 means not measured");
        assert!(
            vols[1].is_orphaned(),
            "a bind mount with the same name is not a user"
        );
    }

    #[test]
    fn a_volume_name_that_could_alter_a_path_is_refused() {
        assert!(volume(&json!({"Name": "../etc"})).is_err());
    }

    #[test]
    fn prune_reports_read_dockers_fields() {
        let r = prune_report(&json!({"VolumesDeleted": ["a1", "b2"], "SpaceReclaimed": 2048}));
        assert_eq!((r.removed.len(), r.reclaimed_bytes), (2, 2048));
        assert_eq!(
            prune_report(&json!({"VolumesDeleted": null})),
            VolumePruneReport::default()
        );
    }

    #[test]
    fn networks_read_ipam_and_members() {
        let v = json!({
            "Id": "8d1e2f", "Name": "app", "Driver": "bridge", "Internal": true, "EnableIPv6": false,
            "IPAM": {"Config": [{"Subnet": "172.22.1.0/24", "Gateway": "172.22.1.1"}]},
            "Containers": {CID: {"Name": "web", "IPv4Address": "172.22.1.2/24"}, "abc": {"Name": "db", "IPv4Address": ""}}
        });
        let n = network(&v).unwrap();
        assert_eq!(n.subnet.unwrap().to_string(), "172.22.1.0/24");
        assert_eq!(n.gateway.unwrap().to_string(), "172.22.1.1");
        assert!(n.internal);
        let names: Vec<_> = n
            .members
            .iter()
            .map(|m| (m.name.as_str(), m.ipv4.as_deref()))
            .collect();
        assert_eq!(names, [("db", None), ("web", Some("172.22.1.2/24"))]);
        let host =
            network(&json!({"Id": "h1", "Name": "host", "Driver": "host", "IPAM": {"Config": []}}))
                .unwrap();
        assert_eq!((host.driver, host.subnet), (NetworkDriver::Host, None));
    }

    #[test]
    fn network_create_bodies_carry_ipam_only_with_a_subnet() {
        let plain = NetworkCreateRequest {
            name: "app".into(),
            subnet: None,
            gateway: None,
            internal: false,
        };
        assert_eq!(network_create_body(&plain)["IPAM"], Value::Null);
        let with = NetworkCreateRequest {
            name: "data".into(),
            subnet: Some(IpamSubnet::parse("10.20.0.0/24").unwrap()),
            gateway: Some("10.20.0.1".parse().unwrap()),
            internal: true,
        };
        let b = network_create_body(&with);
        assert_eq!(
            b["IPAM"]["Config"][0],
            json!({"Subnet": "10.20.0.0/24", "Gateway": "10.20.0.1"})
        );
        assert_eq!(
            (b["Driver"].as_str(), b["Internal"].as_bool()),
            (Some("bridge"), Some(true))
        );
    }
}
