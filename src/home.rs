#![allow(clippy::disallowed_types)]

use plugin_toolkit::anyhow::{anyhow, bail, Result};
use plugin_toolkit::contract::automation::{Automation, AutomationMode};
use plugin_toolkit::contract::device::{DeviceClass, DeviceReport};
use plugin_toolkit::contract::network::ItemProvider;
use plugin_toolkit::contract::BoxFuture;
use plugin_toolkit::serde_json::{Map, Value};

use crate::instance;
use crate::ServiceCall;

fn states_of(body: &Value) -> impl Iterator<Item = &Value> {
    body.as_array().into_iter().flatten()
}

fn text(v: &Value, pointer: &str) -> Option<String> {
    v.pointer(pointer)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn class_of(domain: &str) -> DeviceClass {
    match domain {
        "light" => DeviceClass::Light,
        "switch" | "input_boolean" | "fan" | "cover" | "lock" | "valve" => DeviceClass::Switch,
        "sensor" | "binary_sensor" | "climate" => DeviceClass::Sensor,
        "media_player" => DeviceClass::Media,
        "camera" | "vacuum" | "button" => DeviceClass::Peripheral,
        _ => DeviceClass::Unknown,
    }
}

pub fn devices(instance: &str, states: &Value) -> Vec<DeviceReport> {
    states_of(states)
        .filter_map(|s| {
            let id = text(s, "/entity_id")?;
            let domain = id.split_once('.').map_or("", |(d, _)| d);
            Some(DeviceReport {
                identities: vec![format!("homeassistant:{instance}/{id}")],
                name: text(s, "/attributes/friendly_name").or(Some(id.clone())),
                kind: Some(class_of(domain)),
                manufacturer: None,
                model: None,
                mac: None,
                ip: None,
                area: None,
            })
        })
        .collect()
}

fn mode_of(mode: Option<&str>) -> AutomationMode {
    match mode {
        Some("restart") => AutomationMode::Restart,
        Some("queued") => AutomationMode::Queued,
        Some("parallel") => AutomationMode::Parallel,
        Some("single") | None => AutomationMode::Single,
        Some(_) => AutomationMode::Unknown,
    }
}

pub fn automations(states: &Value) -> Vec<Automation> {
    states_of(states)
        .filter_map(|s| {
            let id = text(s, "/entity_id")?;
            id.starts_with("automation.").then(|| Automation {
                description: text(s, "/attributes/friendly_name"),
                enabled: s["state"] == "on",
                mode: mode_of(s.pointer("/attributes/mode").and_then(Value::as_str)),
                definition: String::new(),
                name: id,
            })
        })
        .collect()
}

pub struct HaDevices;

impl ItemProvider for HaDevices {
    type Item = DeviceReport;
    type Write = DeviceReport;

    fn name(&self) -> &str {
        "homeassistant"
    }

    fn list(&self) -> BoxFuture<'_, Result<Vec<DeviceReport>>> {
        Box::pin(async {
            let mut out = Vec::new();
            for ha in instance::all()? {
                out.extend(devices(&ha.name, &ha.client.entity_list(None).await?));
            }
            Ok(out)
        })
    }

    fn upsert<'a>(&'a self, _write: &'a DeviceReport) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { bail!("home assistant devices are discovered, not written") })
    }

    fn remove<'a>(&'a self, _name: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { bail!("home assistant devices are discovered, not removed") })
    }
}

pub struct HaAutomations;

fn automation_entity(name: &str) -> Result<&str> {
    name.strip_prefix("automation.")
        .filter(|o| !o.is_empty())
        .map(|_| name)
        .ok_or_else(|| anyhow!("automation name must be `automation.<id>`"))
}

impl ItemProvider for HaAutomations {
    type Item = Automation;
    type Write = Automation;

    fn name(&self) -> &str {
        "homeassistant"
    }

    fn list(&self) -> BoxFuture<'_, Result<Vec<Automation>>> {
        Box::pin(async {
            let mut out = Vec::new();
            for ha in instance::all()? {
                out.extend(automations(&ha.client.automation_list().await?));
            }
            Ok(out)
        })
    }

    fn upsert<'a>(&'a self, write: &'a Automation) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let entity = automation_entity(&write.name)?;
            if !write.definition.trim().is_empty() {
                bail!("home assistant automations are defined in Home Assistant; only `enabled` is set here");
            }
            let call = ServiceCall {
                domain: "automation".into(),
                service: if write.enabled { "turn_on" } else { "turn_off" }.into(),
                entity_id: Some(entity.to_string()),
                data: Map::new(),
            };
            instance::named(None)?.client.service_call(&call).await?;
            Ok(())
        })
    }

    fn remove<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            automation_entity(name)?;
            bail!("home assistant automations are removed in Home Assistant")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plugin_toolkit::serde_json::json;

    #[test]
    fn states_map_to_devices_by_domain() {
        let states = json!([
            {"entity_id": "light.lr", "attributes": {"friendly_name": "Living Room"}},
            {"entity_id": "sensor.t", "attributes": {}},
            {"attributes": {}}
        ]);
        let d = devices("home", &states);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].identities, ["homeassistant:home/light.lr"]);
        assert_eq!(d[0].name.as_deref(), Some("Living Room"));
        assert_eq!(d[0].kind, Some(DeviceClass::Light));
        assert_eq!(d[1].name.as_deref(), Some("sensor.t"));
        assert_eq!(d[1].kind, Some(DeviceClass::Sensor));
    }

    #[test]
    fn automations_carry_state_and_mode() {
        let states = json!([
            {"entity_id": "automation.a", "state": "on", "attributes": {"friendly_name": "A", "mode": "queued"}},
            {"entity_id": "automation.b", "state": "off", "attributes": {"mode": "weird"}},
            {"entity_id": "light.x", "state": "on"}
        ]);
        let a = automations(&states);
        assert_eq!(a.len(), 2);
        assert!(a[0].enabled);
        assert_eq!(a[0].mode, AutomationMode::Queued);
        assert_eq!(a[0].description.as_deref(), Some("A"));
        assert!(!a[1].enabled);
        assert_eq!(a[1].mode, AutomationMode::Unknown);
    }

    #[test]
    fn automation_names_must_be_entities() {
        assert!(automation_entity("automation.x").is_ok());
        assert!(automation_entity("light.x").is_err());
        assert!(automation_entity("automation.").is_err());
    }
}
