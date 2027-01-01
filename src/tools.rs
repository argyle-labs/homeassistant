#![allow(clippy::disallowed_types)]

use plugin_toolkit::prelude::*;
use plugin_toolkit::serde_json as sj;

use crate::instance;
use crate::supervisor::{HaMountHeal, HaMountRepair, MountChange};
use crate::ServiceCall;

#[orca::object(args)]
pub struct HaServiceArgs {
    #[orca(optional)]
    #[arg(long)]
    pub instance: Option<String>,
    #[arg(long)]
    pub service_domain: String,
    #[arg(long)]
    pub service_name: String,
    #[orca(optional)]
    #[arg(long)]
    pub entity_id: Option<String>,
    #[orca(optional, description = "Service data in the upstream service's own shape.")]
    #[arg(skip)]
    pub service_data: Option<sj::Map<String, sj::Value>>,
}

#[orca::tool(
    id = "01a267f0-b3ff-764c-9567-35b16e2bf861",
    domain = "homeassistant",
    verb = "service",
    role = "admin",
    description = "Invoke a Home Assistant service."
)]
async fn call_service(args: HaServiceArgs, _ctx: &ToolCtx) -> Result<JsonAny> {
    let call = ServiceCall {
        domain: args.service_domain,
        service: args.service_name,
        entity_id: args.entity_id,
        data: args.service_data.unwrap_or_default(),
    };
    Ok(instance::named(args.instance.as_deref())?
        .client
        .service_call(&call)
        .await?
        .into())
}

#[orca::object(args)]
pub struct HaMountRepairArgs {
    #[orca(optional)]
    #[arg(long)]
    pub instance: Option<String>,
    #[arg(long)]
    pub mount: String,
    #[orca(optional)]
    #[arg(long)]
    pub server: Option<String>,
    #[orca(optional, description = "Share (cifs) or export path (nfs).")]
    #[arg(long)]
    pub share: Option<String>,
    #[orca(optional)]
    #[arg(long)]
    pub username: Option<String>,
    #[orca(optional, description = "Secret ref holding the cifs password; required for any cifs update.")]
    #[arg(long)]
    pub password_secret: Option<String>,
}

#[orca::tool(
    id = "01a267ee-f4d7-7c11-be28-4ec6cef07f92",
    domain = "homeassistant",
    verb = "mount-repair",
    role = "admin",
    dry_run_aware = true,
    description = "Reload a Supervisor mount, optionally updating its server, share or credentials first."
)]
async fn repair_mount(args: HaMountRepairArgs, ctx: &ToolCtx) -> Result<HaMountRepair> {
    let change = MountChange {
        server: args.server,
        share: args.share,
        username: args.username,
        password_secret: args.password_secret,
    };
    instance::named(args.instance.as_deref())?
        .client
        .mount_repair(&args.mount, &change, !ctx.dry_run(), |name| {
            plugin_toolkit::secrets::get_required(name)
        })
        .await
}

#[orca::object(args)]
pub struct HaMountHealArgs {
    #[orca(optional)]
    #[arg(long)]
    pub instance: Option<String>,
}

#[orca::tool(
    id = "01a267ee-f4d7-71d8-8199-f35eee6108ca",
    domain = "homeassistant",
    verb = "mount-heal",
    role = "admin",
    dry_run_aware = true,
    description = "Reload every Supervisor mount that is failed or not active."
)]
async fn heal_mounts(args: HaMountHealArgs, ctx: &ToolCtx) -> Result<HaMountHeal> {
    instance::named(args.instance.as_deref())?
        .client
        .mount_heal(!ctx.dry_run())
        .await
}
