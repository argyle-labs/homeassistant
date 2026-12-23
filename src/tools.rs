//! Home Assistant tool surface.
//!
//! Endpoint registry: `homeassistant.{list, detail, create, update, delete}`
//! — generated wholesale by `#[endpoint_resource]`. Hand-written tools:
//!   - `homeassistant.entities`   list entities (optionally domain-filtered)
//!   - `homeassistant.entity`     single entity state
//!   - `homeassistant.automations`
//!   - `homeassistant.service`    invoke an HA service
//!   - `homeassistant.voice-audit` (in [`crate::voice`]) read-only naming audit
//!
//! The endpoint tools use `#[endpoint_tool]`: the client-resolve + args-struct
//! + `#[orca_tool]` scaffolding is generated, so each tool is just its call.
//!
//! Imports flow through `plugin_toolkit::prelude::*` only.
#![allow(clippy::disallowed_types)]

use plugin_toolkit::prelude::*;
use plugin_toolkit::serde_json as sj;

use crate::{Client, Config, ServiceCall};

// ═══════════════════════════════════════════════════════════════════════════
// homeassistant.{list,detail,create,update,delete} — endpoint registry CRUD.
// ═══════════════════════════════════════════════════════════════════════════

#[endpoint_resource(plugin = "homeassistant")]
pub struct HaEndpoint {
    pub name: String,
    pub base_url: String,
    #[secret]
    pub token: String,
    pub enabled: bool,
}

// ── HTTP client helper ─────────────────────────────────────────────────────

pub(crate) fn make_client(name: &str) -> Result<Client> {
    let row = endpoint_db::get(name)?
        .with_context(|| format!("home assistant endpoint '{name}' not registered"))?;
    if !row.enabled {
        bail!("home assistant endpoint '{name}' is disabled");
    }
    crate::check_base_url(&row.base_url).map_err(|e| anyhow!(e))?;
    let token = plugin_toolkit::secrets::resolve_scoped("homeassistant", name, "token")?;
    Ok(Client::new(Config::new(
        row.base_url,
        non_empty_token(name, token)?,
    )))
}

fn non_empty_token(name: &str, token: plugin_toolkit::secrets::Secret<String>) -> Result<String> {
    let token = token.expose_secret().clone();
    if token.is_empty() {
        bail!("home assistant endpoint '{name}' has an empty token in the secrets store");
    }
    Ok(token)
}

// ═══════════════════════════════════════════════════════════════════════════
// homeassistant.entities — list entities (optionally domain-filtered)
// ═══════════════════════════════════════════════════════════════════════════

#[endpoint_tool(
    id = "01a267f0-b3ff-739c-be9e-a8f882878cfe",
    description = "List entities, optionally filtered to one HA domain.",
    domain = "homeassistant",
    verb = "entities"
)]
async fn ha_entities(
    client: Client,
    #[orca(description = "Optional HA domain filter (light, sensor, switch, …).")]
    #[arg(long)]
    domain: Option<String>,
) -> Result<JsonAny> {
    Ok(client.entity_list(domain.as_deref()).await?.into())
}

// ═══════════════════════════════════════════════════════════════════════════
// homeassistant.entity — single entity state
// ═══════════════════════════════════════════════════════════════════════════

#[endpoint_tool(
    id = "01a267f0-b3ff-71e5-b8d3-dba11e90e516",
    description = "Fetch a single entity's current state.",
    domain = "homeassistant",
    verb = "entity"
)]
async fn ha_entity(
    client: Client,
    #[orca(description = "Entity ID (e.g. \"light.living_room\").")]
    #[arg(long)]
    entity_id: String,
) -> Result<JsonAny> {
    Ok(client.entity_state(&entity_id).await?.into())
}

// ═══════════════════════════════════════════════════════════════════════════
// homeassistant.automations — list automations
// ═══════════════════════════════════════════════════════════════════════════

#[endpoint_tool(
    id = "01a267f0-b3ff-7819-80c7-0c88b7117b6a",
    description = "List configured automations.",
    domain = "homeassistant",
    verb = "automations"
)]
async fn ha_automations(client: Client) -> Result<JsonAny> {
    Ok(client.automation_list().await?.into())
}

// ═══════════════════════════════════════════════════════════════════════════
// homeassistant.service — invoke an HA service
// ═══════════════════════════════════════════════════════════════════════════

#[endpoint_tool(
    id = "01a267f0-b3ff-764c-9567-35b16e2bf861",
    description = "[MUTATES STATE] Invoke a Home Assistant service.",
    domain = "homeassistant",
    verb = "service",
    role = "admin"
)]
async fn ha_service(
    client: Client,
    #[orca(description = "HA service domain (light, switch, automation, …).")]
    #[arg(long)]
    service_domain: String,
    #[orca(description = "HA service name (turn_on, toggle, …).")]
    #[arg(long)]
    service_name: String,
    #[arg(long)] entity_id: Option<String>,
    #[orca(description = "Opaque free-form service-data — upstream-defined.")]
    #[arg(skip)]
    service_data: Option<sj::Map<String, sj::Value>>,
) -> Result<JsonAny> {
    let call = ServiceCall {
        domain: service_domain,
        service: service_name,
        entity_id,
        data: service_data.unwrap_or_default(),
    };
    Ok(client.service_call(&call).await?.into())
}

#[orca_struct(args)]
pub struct HaBackupsArgs {
    #[orca(description = "Registered endpoint name.")]
    #[arg(long)]
    pub endpoint: String,
}

#[orca_tool(
    id = "01a267ee-f4d7-756e-bb65-b463b2c6c198",
    domain = "homeassistant",
    verb = "backups",
    role = "admin",
    description = "List Home Assistant's native backups with each copy's agent, size, and protection."
)]
async fn ha_backups(args: HaBackupsArgs, ctx: &ToolCtx) -> Result<crate::backups::HaBackupList> {
    crate::authz::require_admin(ctx)?;
    make_client(&args.endpoint)?
        .backup_list(&args.endpoint)
        .await
}

#[orca_struct(args)]
pub struct HaBackupCheckArgs {
    #[orca(description = "Registered endpoint name.")]
    #[arg(long)]
    pub endpoint: String,
    #[orca(description = "Hours after which the newest backup counts as stale.")]
    #[arg(long, default_value_t = 48)]
    #[serde(default = "default_max_age_hours")]
    pub max_age_hours: i64,
}

fn default_max_age_hours() -> i64 {
    48
}

#[orca_tool(
    id = "01a267ee-f4d7-7fa2-811e-1166aef0f915",
    domain = "homeassistant",
    verb = "backup-check",
    description = "Grade Home Assistant's native backups for freshness and off-box coverage. Integrity is not verified: Home Assistant exposes no backup checksum. Returns agent ids (operational mount names, scrubbed) but no backup names or error text, so read-role callers see no free-form upstream content."
)]
async fn ha_backup_check(
    args: HaBackupCheckArgs,
    _ctx: &ToolCtx,
) -> Result<crate::backups::HaBackupCheck> {
    crate::backups::validate_max_age_hours(args.max_age_hours)?;
    make_client(&args.endpoint)?
        .backup_check(&args.endpoint, args.max_age_hours)
        .await
}

#[orca_struct(args)]
pub struct HaEndpointArgs {
    #[orca(description = "Registered endpoint name.")]
    #[arg(long)]
    pub endpoint: String,
}

#[orca_tool(
    id = "01a267ee-f4d7-73d4-b052-23f2016e49d1",
    domain = "homeassistant",
    verb = "backup-status",
    role = "read",
    description = "List Home Assistant backup agents and locations, the last automatic backup result, and failed uploads."
)]
async fn ha_backup_status(
    args: HaEndpointArgs,
    _ctx: &ToolCtx,
) -> Result<crate::backups::HaBackupStatus> {
    make_client(&args.endpoint)?
        .backup_status(&args.endpoint)
        .await
}

#[orca_tool(
    id = "01a267ee-f4d7-7165-9b02-b33beb28848c",
    domain = "homeassistant",
    verb = "mount-list",
    role = "read",
    description = "List Supervisor network storage mounts with usage, state, and failure issues. Never returns passwords."
)]
async fn ha_mount_list(
    args: HaEndpointArgs,
    _ctx: &ToolCtx,
) -> Result<crate::supervisor::HaMountList> {
    make_client(&args.endpoint)?.mount_list().await
}

#[orca_tool(
    id = "01a267ee-f4d7-7b7c-9379-45ab2d29de86",
    domain = "homeassistant",
    verb = "repairs-list",
    role = "read",
    description = "List open Home Assistant repair issues."
)]
async fn ha_repairs_list(
    args: HaEndpointArgs,
    _ctx: &ToolCtx,
) -> Result<crate::supervisor::HaRepairList> {
    make_client(&args.endpoint)?.repairs_list().await
}

#[orca_struct(args)]
pub struct HaMountRepairArgs {
    #[orca(description = "Registered endpoint name.")]
    #[arg(long)]
    pub endpoint: String,
    #[orca(description = "Supervisor mount name.")]
    #[arg(long)]
    pub mount: String,
    #[orca(description = "New server host.")]
    #[arg(long)]
    #[serde(default)]
    pub server: Option<String>,
    #[orca(description = "New share (cifs) or export path (nfs).")]
    #[arg(long)]
    #[serde(default)]
    pub share: Option<String>,
    #[orca(description = "New cifs username.")]
    #[arg(long)]
    #[serde(default)]
    pub username: Option<String>,
    #[orca(
        description = "orca secret ref holding the cifs password; required for any cifs update."
    )]
    #[arg(long)]
    #[serde(default)]
    pub password_secret: Option<String>,
    #[orca(description = "Apply the change. Without it the tool only returns the plan.")]
    #[arg(long)]
    #[serde(default)]
    pub execute: bool,
}

#[orca_tool(
    id = "01a267ee-f4d7-7c11-be28-4ec6cef07f92",
    domain = "homeassistant",
    verb = "mount-repair",
    role = "admin",
    description = "[SENSITIVE] [MUTATES STATE] Reload a Supervisor mount, optionally updating server, share, or credentials first. Returns the plan only unless `execute` is set."
)]
async fn ha_mount_repair(
    args: HaMountRepairArgs,
    ctx: &ToolCtx,
) -> Result<crate::supervisor::HaMountRepair> {
    crate::authz::require_admin(ctx)?;
    let change = crate::supervisor::MountChange {
        server: args.server,
        share: args.share,
        username: args.username,
        password_secret: args.password_secret,
    };
    make_client(&args.endpoint)?
        .mount_repair(&args.mount, &change, args.execute, |name| {
            plugin_toolkit::secrets::get_required(name)
        })
        .await
}

#[orca_struct(args)]
pub struct HaMountHealArgs {
    #[orca(description = "Registered endpoint name.")]
    #[arg(long)]
    pub endpoint: String,
    #[orca(
        description = "Reload the unhealthy mounts. Without it the tool only returns the plan."
    )]
    #[arg(long)]
    #[serde(default)]
    pub execute: bool,
}

#[orca_tool(
    id = "01a267ee-f4d7-71d8-8199-f35eee6108ca",
    domain = "homeassistant",
    verb = "mount-heal",
    role = "admin",
    description = "[SENSITIVE] [MUTATES STATE] Reload every Supervisor mount that is failed or not active; healthy mounts are left alone. Returns the plan only unless `execute` is set."
)]
async fn ha_mount_heal(
    args: HaMountHealArgs,
    ctx: &ToolCtx,
) -> Result<crate::supervisor::HaMountHeal> {
    crate::authz::require_admin(ctx)?;
    make_client(&args.endpoint)?.mount_heal(args.execute).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authz::testing::{assert_refused, ctx};

    #[test]
    fn empty_token_is_refused() {
        let err =
            non_empty_token("ha", plugin_toolkit::secrets::Secret::new(String::new())).unwrap_err();
        assert!(err.to_string().contains("empty token"), "{err}");
        let ok =
            non_empty_token("ha", plugin_toolkit::secrets::Secret::new("t".to_string())).unwrap();
        assert_eq!(ok, "t");
    }

    #[tokio::test]
    async fn backups_list_requires_admin() {
        for role in [Some("user"), Some("viewer"), None] {
            let args = HaBackupsArgs {
                endpoint: "ha".into(),
            };
            assert_refused(&ha_backups(args, &ctx(role)).await.unwrap_err());
        }
        let args = HaBackupsArgs {
            endpoint: "ha".into(),
        };
        let err = ha_backups(args, &ctx(Some("admin"))).await.unwrap_err();
        assert!(!err.to_string().contains("admin role required"), "{err}");
    }

    #[tokio::test]
    async fn mount_repair_requires_admin() {
        let args = || HaMountRepairArgs {
            endpoint: "ha".into(),
            mount: "maple_backups".into(),
            server: None,
            share: None,
            username: None,
            password_secret: None,
            execute: false,
        };
        for role in [Some("user"), Some("viewer"), None] {
            assert_refused(&ha_mount_repair(args(), &ctx(role)).await.unwrap_err());
        }
        let err = ha_mount_repair(args(), &ctx(Some("admin")))
            .await
            .unwrap_err();
        assert!(!err.to_string().contains("admin role required"), "{err}");
    }

    #[tokio::test]
    async fn mount_heal_requires_admin() {
        let args = || HaMountHealArgs {
            endpoint: "ha".into(),
            execute: false,
        };
        for role in [Some("user"), Some("viewer"), None] {
            assert_refused(&ha_mount_heal(args(), &ctx(role)).await.unwrap_err());
        }
        let err = ha_mount_heal(args(), &ctx(Some("admin")))
            .await
            .unwrap_err();
        assert!(!err.to_string().contains("admin role required"), "{err}");
    }

    #[tokio::test]
    async fn backup_check_is_not_admin_gated_and_validates_max_age() {
        let args = HaBackupCheckArgs {
            endpoint: "ha".into(),
            max_age_hours: 48,
        };
        let err = ha_backup_check(args, &ctx(Some("user"))).await.unwrap_err();
        assert!(!err.to_string().contains("admin role required"), "{err}");
        let args = HaBackupCheckArgs {
            endpoint: "ha".into(),
            max_age_hours: 0,
        };
        let err = ha_backup_check(args, &ctx(Some("user"))).await.unwrap_err();
        assert!(err.to_string().contains("max_age_hours"), "{err}");
    }
}
