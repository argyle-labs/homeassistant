use plugin_toolkit::anyhow::{anyhow, bail, Result};
use plugin_toolkit::contract::config::OrcaEnv;
use plugin_toolkit::instances::{instances, InstanceConfig, PluginInstance};
use plugin_toolkit::secrets::get_required;
use plugin_toolkit::tool_manifest::minimal_ctx;
use serde::Deserialize;

use crate::{Client, Config};

#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
pub struct HaInstance {
    pub base_url: String,
}

impl InstanceConfig for HaInstance {
    const PLUGIN: &'static str = "homeassistant";
}

pub struct Connected {
    pub name: String,
    pub client: Client,
}

fn enabled() -> Result<Vec<PluginInstance<HaInstance>>> {
    let mut ctx = minimal_ctx(OrcaEnv::default());
    ctx.set_plugin_principal(HaInstance::PLUGIN);
    let mut all: Vec<_> = instances::<HaInstance>(&ctx)?
        .into_iter()
        .filter(|i| i.enabled)
        .collect();
    all.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(all)
}

fn connect_to(instance: &PluginInstance<HaInstance>) -> Result<Connected> {
    crate::check_base_url(&instance.config.base_url).map_err(|e| anyhow!(e))?;
    let decl = instance
        .secrets
        .get("token")
        .ok_or_else(|| anyhow!("instance `{}` has no `token` secret", instance.name))?;
    let token = get_required(&decl.path.to_string())?;
    if token.expose_secret().is_empty() {
        bail!("instance `{}` has an empty token", instance.name);
    }
    Ok(Connected {
        name: instance.name.clone(),
        client: Client::new(Config::new(
            instance.config.base_url.clone(),
            token.expose_secret().clone(),
        )),
    })
}

pub fn all() -> Result<Vec<Connected>> {
    enabled()?.iter().map(connect_to).collect()
}

pub fn named(name: Option<&str>) -> Result<Connected> {
    let all = enabled()?;
    let found = match name {
        Some(n) => all.iter().find(|i| i.name == n),
        None => all.first(),
    };
    connect_to(found.ok_or_else(|| match name {
        Some(n) => anyhow!("no enabled home assistant instance named `{n}`"),
        None => anyhow!("no enabled home assistant instance"),
    })?)
}
