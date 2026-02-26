use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone)]
struct PowerShadowNode {
    supply: f64,
    primary_demand: f64,
    deferred_demand: f64,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum PowerShadowNodeInput {
    Named {
        #[serde(default)]
        supply: f64,
        #[serde(default)]
        primary_demand: f64,
        #[serde(default)]
        deferred_demand: f64,
    },
    Compact((f64, f64, f64)),
}

impl From<PowerShadowNodeInput> for PowerShadowNode {
    fn from(value: PowerShadowNodeInput) -> Self {
        match value {
            PowerShadowNodeInput::Named {
                supply,
                primary_demand,
                deferred_demand,
            } => Self {
                supply,
                primary_demand,
                deferred_demand,
            },
            PowerShadowNodeInput::Compact((supply, primary_demand, deferred_demand)) => Self {
                supply,
                primary_demand,
                deferred_demand,
            },
        }
    }
}

#[derive(Debug)]
struct PowerShadowPayload {
    backend: String,
    avail: f64,
    smes_avail: f64,
    nodes: Vec<PowerShadowNode>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum PowerShadowPayloadInput {
    Named {
        #[serde(default)]
        backend: String,
        #[serde(default)]
        avail: f64,
        #[serde(default)]
        smes_avail: f64,
        #[serde(default)]
        nodes: Vec<PowerShadowNodeInput>,
    },
    Compact((String, f64, f64, Vec<PowerShadowNodeInput>)),
}

impl From<PowerShadowPayloadInput> for PowerShadowPayload {
    fn from(value: PowerShadowPayloadInput) -> Self {
        match value {
            PowerShadowPayloadInput::Named {
                backend,
                avail,
                smes_avail,
                nodes,
            } => Self {
                backend,
                avail,
                smes_avail,
                nodes: nodes.into_iter().map(Into::into).collect(),
            },
            PowerShadowPayloadInput::Compact((backend, avail, smes_avail, nodes)) => Self {
                backend,
                avail,
                smes_avail,
                nodes: nodes.into_iter().map(Into::into).collect(),
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct PowerShadowSnapshot {
    avail: f64,
    load: f64,
    comparison_avail: f64,
    comparison_load: f64,
    unserved: f64,
    deferred_unserved: f64,
    total_unserved: f64,
    primary_demand: f64,
    served_primary: f64,
}

impl PowerShadowSnapshot {
    fn as_object_json(self) -> Value {
        json!({
            "avail": self.avail,
            "load": self.load,
            "comparison_avail": self.comparison_avail,
            "comparison_load": self.comparison_load,
            "unserved": self.unserved,
            "deferred_unserved": self.deferred_unserved,
            "total_unserved": self.total_unserved,
            "primary_demand": self.primary_demand,
            "served_primary": self.served_primary
        })
    }

    fn as_compact_json(self) -> Value {
        json!([
            self.avail,
            self.load,
            self.comparison_avail,
            self.comparison_load,
            self.unserved,
            self.deferred_unserved,
            self.total_unserved,
            self.primary_demand,
            self.served_primary
        ])
    }
}

fn clamp_non_negative(v: f64) -> f64 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        0.0
    }
}

fn aggregate(nodes: &[PowerShadowNode]) -> (f64, f64, f64) {
    let mut smes_supply = 0.0;
    let mut primary_demand = 0.0;
    let mut deferred_demand = 0.0;

    for node in nodes {
        smes_supply += clamp_non_negative(node.supply);
        primary_demand += clamp_non_negative(node.primary_demand);
        deferred_demand += clamp_non_negative(node.deferred_demand);
    }

    (smes_supply, primary_demand, deferred_demand)
}

fn solve_shadow_fea(avail: f64, smes_avail: f64, nodes: &[PowerShadowNode]) -> PowerShadowSnapshot {
    let (smes_supply, primary_demand, deferred_demand) = aggregate(nodes);

    let avail = clamp_non_negative(avail);
    let smes_avail = clamp_non_negative(smes_avail);
    let base_supply = (avail - smes_avail.max(smes_supply)).max(0.0);
    let total_supply = (base_supply + smes_supply).max(0.0);

    let served_primary = total_supply.min(primary_demand);
    let remaining_supply = (total_supply - served_primary).max(0.0);
    let served_deferred = remaining_supply.min(deferred_demand);
    let predicted_load = (served_primary + served_deferred).max(0.0);

    let unserved = (primary_demand - served_primary).max(0.0);
    let deferred_unserved = (deferred_demand - served_deferred).max(0.0);
    let total_unserved = unserved + deferred_unserved;

    PowerShadowSnapshot {
        avail: total_supply,
        load: predicted_load,
        comparison_avail: avail,
        comparison_load: served_primary.max(0.0),
        unserved,
        deferred_unserved,
        total_unserved,
        primary_demand,
        served_primary,
    }
}

fn solve_strict_capacity_flow(
    avail: f64,
    smes_avail: f64,
    nodes: &[PowerShadowNode],
) -> PowerShadowSnapshot {
    let (smes_supply, primary_demand, deferred_demand) = aggregate(nodes);

    let avail = clamp_non_negative(avail);
    let smes_avail = clamp_non_negative(smes_avail);
    let base_supply = (avail - smes_avail.max(smes_supply)).max(0.0);
    let total_supply = (base_supply + smes_supply).max(0.0);

    let served_primary = total_supply.min(primary_demand);
    let predicted_load = served_primary.max(0.0);

    let unserved = (primary_demand - served_primary).max(0.0);
    let deferred_unserved = deferred_demand.max(0.0);
    let total_unserved = unserved + deferred_unserved;

    PowerShadowSnapshot {
        avail: total_supply,
        load: predicted_load,
        comparison_avail: avail,
        comparison_load: predicted_load,
        unserved,
        deferred_unserved,
        total_unserved,
        primary_demand,
        served_primary,
    }
}

fn solve_by_backend(
    backend: &str,
    avail: f64,
    smes_avail: f64,
    nodes: &[PowerShadowNode],
) -> PowerShadowSnapshot {
    match backend {
        "strict_capacity_flow" => solve_strict_capacity_flow(avail, smes_avail, nodes),
        _ => solve_shadow_fea(avail, smes_avail, nodes),
    }
}

fn solve_payload(payload: &PowerShadowPayload) -> PowerShadowSnapshot {
    solve_by_backend(
        payload.backend.as_str(),
        payload.avail,
        payload.smes_avail,
        &payload.nodes,
    )
}

fn parse_payload(json: &str) -> Option<PowerShadowPayload> {
    let input: PowerShadowPayloadInput = serde_json::from_str(json).ok()?;
    Some(input.into())
}

fn parse_payloads(json: &str) -> Option<Vec<PowerShadowPayload>> {
    let input: Vec<PowerShadowPayloadInput> = serde_json::from_str(json).ok()?;
    Some(input.into_iter().map(Into::into).collect())
}

#[derive(Debug, Clone)]
struct PowerShadowTopology {
    backend: String,
    nodes: Vec<PowerShadowNode>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
enum PowerShadowStatefulId {
    Text(String),
    Unsigned(u64),
    Signed(i64),
    Float(f64),
}

impl PowerShadowStatefulId {
    fn into_key(self) -> String {
        match self {
            PowerShadowStatefulId::Text(v) => v,
            PowerShadowStatefulId::Unsigned(v) => v.to_string(),
            PowerShadowStatefulId::Signed(v) => v.to_string(),
            PowerShadowStatefulId::Float(v) => {
                if v.is_finite() {
                    (v.trunc() as i64).to_string()
                } else {
                    "0".to_string()
                }
            }
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum PowerShadowStatefulRegisterPayloadInput {
    Named {
        id: PowerShadowStatefulId,
        #[serde(default)]
        backend: String,
        #[serde(default)]
        nodes: Vec<PowerShadowNodeInput>,
    },
    Compact((PowerShadowStatefulId, f64, String, Vec<PowerShadowNodeInput>)),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum PowerShadowStatefulSolvePayloadInput {
    Named {
        id: PowerShadowStatefulId,
        #[serde(default)]
        backend: String,
        #[serde(default)]
        avail: f64,
        #[serde(default)]
        smes_avail: f64,
    },
    Compact((PowerShadowStatefulId, f64, f64)),
}

#[derive(Debug, Deserialize)]
struct PowerShadowStatefulPayloadInput {
    #[serde(default)]
    reset: bool,
    #[serde(default)]
    register: Vec<PowerShadowStatefulRegisterPayloadInput>,
    #[serde(default)]
    solve: Vec<PowerShadowStatefulSolvePayloadInput>,
    #[serde(default)]
    remove: Vec<PowerShadowStatefulId>,
}

#[derive(Debug)]
struct PowerShadowStatefulRegisterPayload {
    id: String,
    backend: String,
    nodes: Vec<PowerShadowNode>,
}

impl From<PowerShadowStatefulRegisterPayloadInput> for PowerShadowStatefulRegisterPayload {
    fn from(value: PowerShadowStatefulRegisterPayloadInput) -> Self {
        match value {
            PowerShadowStatefulRegisterPayloadInput::Named { id, backend, nodes } => Self {
                id: id.into_key(),
                backend,
                nodes: nodes.into_iter().map(Into::into).collect(),
            },
            PowerShadowStatefulRegisterPayloadInput::Compact((id, _revision, backend, nodes)) => {
                Self {
                    id: id.into_key(),
                    backend,
                    nodes: nodes.into_iter().map(Into::into).collect(),
                }
            }
        }
    }
}

#[derive(Debug)]
struct PowerShadowStatefulSolvePayload {
    id: String,
    backend: String,
    avail: f64,
    smes_avail: f64,
}

impl From<PowerShadowStatefulSolvePayloadInput> for PowerShadowStatefulSolvePayload {
    fn from(value: PowerShadowStatefulSolvePayloadInput) -> Self {
        match value {
            PowerShadowStatefulSolvePayloadInput::Named {
                id,
                backend,
                avail,
                smes_avail,
            } => Self {
                id: id.into_key(),
                backend,
                avail,
                smes_avail,
            },
            PowerShadowStatefulSolvePayloadInput::Compact((id, avail, smes_avail)) => Self {
                id: id.into_key(),
                backend: String::new(),
                avail,
                smes_avail,
            },
        }
    }
}

#[derive(Debug)]
struct PowerShadowStatefulPayload {
    reset: bool,
    register: Vec<PowerShadowStatefulRegisterPayload>,
    solve: Vec<PowerShadowStatefulSolvePayload>,
    remove: Vec<String>,
}

impl From<PowerShadowStatefulPayloadInput> for PowerShadowStatefulPayload {
    fn from(value: PowerShadowStatefulPayloadInput) -> Self {
        Self {
            reset: value.reset,
            register: value.register.into_iter().map(Into::into).collect(),
            solve: value.solve.into_iter().map(Into::into).collect(),
            remove: value.remove.into_iter().map(PowerShadowStatefulId::into_key).collect(),
        }
    }
}

static POWER_SHADOW_STATEFUL_TOPOLOGIES: OnceLock<Mutex<HashMap<String, PowerShadowTopology>>> =
    OnceLock::new();

fn stateful_topologies() -> &'static Mutex<HashMap<String, PowerShadowTopology>> {
    POWER_SHADOW_STATEFUL_TOPOLOGIES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn solve_stateful_payload(payload: PowerShadowStatefulPayload) -> Option<Vec<Value>> {
    let mut topologies = stateful_topologies().lock().ok()?;
    if payload.reset {
        topologies.clear();
    }
    for id in payload.remove {
        topologies.remove(&id);
    }

    for registration in payload.register {
        topologies.insert(
            registration.id,
            PowerShadowTopology {
                backend: registration.backend,
                nodes: registration.nodes,
            },
        );
    }

    let mut out = Vec::with_capacity(payload.solve.len());
    for solve in payload.solve {
        if let Some(topology) = topologies.get_mut(&solve.id) {
            if !solve.backend.is_empty() {
                topology.backend = solve.backend;
            }
            let snapshot = solve_by_backend(
                topology.backend.as_str(),
                solve.avail,
                solve.smes_avail,
                &topology.nodes,
            );
            out.push(snapshot.as_compact_json());
        } else {
            out.push(Value::Null);
        }
    }
    Some(out)
}

byond_fn!(fn power_shadow_solve(payload_json) {
    let payload = parse_payload(&payload_json)?;
    let out = solve_payload(&payload).as_object_json();
    Some(out.to_string())
});

byond_fn!(fn power_shadow_solve_many(payload_json) {
    let payloads = parse_payloads(&payload_json)?;
    let out: Vec<Value> = payloads
        .iter()
        .map(|payload| solve_payload(payload).as_compact_json())
        .collect();
    Some(Value::Array(out).to_string())
});

byond_fn!(fn power_shadow_stateful_apply(payload_json) {
    let payload_input: PowerShadowStatefulPayloadInput = serde_json::from_str(&payload_json).ok()?;
    let payload: PowerShadowStatefulPayload = payload_input.into();
    let out = solve_stateful_payload(payload)?;
    Some(Value::Array(out).to_string())
});

byond_fn!(fn power_shadow_stateful_reset() {
    let mut topologies = stateful_topologies().lock().ok()?;
    topologies.clear();
    Some("ok".to_string())
});
