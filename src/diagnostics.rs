use plugin_toolkit::contract::diagnostics::{
    DiagnoseArgs, DiagnosticsProvider, Finding, FindingKind, Severity,
};
use plugin_toolkit::contract::{BoxFuture, Remediation};
use plugin_toolkit::serde_json::json;

use crate::backups::{CheckStatus, HaBackupCheck};
use crate::instance::{self, Connected};
use crate::supervisor::{HaMountList, HaRepairList};
use crate::voice::{VoiceAudit, VoiceIssue};

pub const PROVIDER: &str = "homeassistant";
pub const BACKUP: &str = "homeassistant.backup";
pub const MOUNT: &str = "homeassistant.mount";
pub const REPAIR: &str = "homeassistant.repair";
pub const VOICE: &str = "homeassistant.voice-naming";
pub const UNREACHABLE: &str = "homeassistant.unreachable";
pub const BACKUP_MAX_AGE_HOURS: i64 = 48;

fn finding(kind: &str, subject: String, severity: Severity, cause: String) -> Finding {
    Finding {
        source: PROVIDER.to_string(),
        kind: FindingKind::from(kind),
        subject,
        severity,
        cause,
        detail: String::new(),
        remediation: Vec::new(),
    }
}

pub fn backup_findings(instance: &str, check: &HaBackupCheck) -> Vec<Finding> {
    let severity = match check.status {
        CheckStatus::Ok => return Vec::new(),
        CheckStatus::Missing => Severity::Crit,
        CheckStatus::Stale | CheckStatus::Degraded => Severity::Warn,
    };
    let problems: Vec<String> = check.problems.iter().map(|p| format!("{p:?}")).collect();
    vec![finding(
        BACKUP,
        instance.to_string(),
        severity,
        format!("backups are {:?}: {}", check.status, problems.join(", ")),
    )]
}

pub fn mount_findings(instance: &str, mounts: &HaMountList) -> Vec<Finding> {
    mounts
        .mounts
        .iter()
        .filter(|m| m.failed || m.state.as_deref() != Some("active"))
        .map(|m| {
            finding(
                MOUNT,
                format!("{instance}/{}", m.name),
                Severity::Crit,
                format!(
                    "mount is {}{}",
                    m.state.as_deref().unwrap_or("unknown"),
                    if m.issues.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", m.issues.join(", "))
                    }
                ),
            )
            .fix(Remediation::Automatic {
                tool: "homeassistant.mount-heal".to_string(),
                args: json!({"instance": instance}).into(),
            })
        })
        .collect()
}

pub fn repair_findings(instance: &str, repairs: &HaRepairList) -> Vec<Finding> {
    repairs
        .issues
        .iter()
        .filter(|i| !i.ignored)
        .map(|i| {
            let severity = match i.severity.as_str() {
                "critical" | "error" => Severity::Crit,
                "warning" => Severity::Warn,
                _ => Severity::Info,
            };
            finding(
                REPAIR,
                format!("{instance}/{}/{}", i.domain, i.issue_id),
                severity,
                i.translation_key
                    .clone()
                    .unwrap_or_else(|| i.issue_id.clone()),
            )
        })
        .collect()
}

pub fn voice_findings(instance: &str, audit: &VoiceAudit) -> Vec<Finding> {
    audit
        .findings
        .iter()
        .map(|f| {
            let severity = if f.issues.contains(&VoiceIssue::PowerCritical) {
                Severity::Warn
            } else {
                Severity::Info
            };
            let issues: Vec<String> = f.issues.iter().map(|i| format!("{i:?}")).collect();
            finding(
                VOICE,
                format!("{instance}/{}", f.entity_id),
                severity,
                issues.join(", "),
            )
        })
        .collect()
}

async fn diagnose_one(ha: &Connected) -> plugin_toolkit::anyhow::Result<Vec<Finding>> {
    let mut out = backup_findings(
        &ha.name,
        &ha.client
            .backup_check(&ha.name, BACKUP_MAX_AGE_HOURS)
            .await?,
    );
    out.extend(mount_findings(&ha.name, &ha.client.mount_list().await?));
    out.extend(repair_findings(&ha.name, &ha.client.repairs_list().await?));
    out.extend(voice_findings(
        &ha.name,
        &crate::voice::audit(&ha.client.entity_list(None).await?),
    ));
    Ok(out)
}

pub struct HaDiagnostics;

impl DiagnosticsProvider for HaDiagnostics {
    fn name(&self) -> &str {
        PROVIDER
    }

    fn kinds(&self) -> Vec<FindingKind> {
        [BACKUP, MOUNT, REPAIR, VOICE, UNREACHABLE]
            .into_iter()
            .map(FindingKind::from)
            .collect()
    }

    fn diagnose(&self, _args: DiagnoseArgs) -> BoxFuture<'_, plugin_toolkit::anyhow::Result<Vec<Finding>>> {
        Box::pin(async {
            let mut out = Vec::new();
            for ha in instance::all()? {
                match diagnose_one(&ha).await {
                    Ok(f) => out.extend(f),
                    Err(e) => out.push(finding(
                        UNREACHABLE,
                        ha.name.clone(),
                        Severity::Crit,
                        format!("{e:#}"),
                    )),
                }
            }
            Ok(out)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supervisor::{HaMount, HaRepairIssue};
    use crate::voice::VoiceFinding;

    fn mount(name: &str, state: &str, failed: bool) -> HaMount {
        HaMount {
            name: name.into(),
            mount_type: "cifs".into(),
            usage: "backup".into(),
            server: "nas".into(),
            share: "b".into(),
            username: None,
            read_only: false,
            state: Some(state.into()),
            failed,
            default_backup_location: false,
            issues: Vec::new(),
            suggestions: Vec::new(),
        }
    }

    #[test]
    fn failed_mounts_offer_the_heal_tool() {
        let list = HaMountList {
            mounts: vec![mount("ok", "active", false), mount("bad", "failed", true)],
            default_backup_mount: None,
            warnings: Vec::new(),
        };
        let f = mount_findings("home", &list);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].subject, "home/bad");
        assert!(matches!(
            &f[0].remediation[0],
            Remediation::Automatic { tool, .. } if tool == "homeassistant.mount-heal"
        ));
    }

    #[test]
    fn ignored_repairs_are_skipped_and_severity_maps() {
        let issue = |id: &str, sev: &str, ignored| HaRepairIssue {
            domain: "d".into(),
            issue_id: id.into(),
            severity: sev.into(),
            translation_key: None,
            placeholders: Default::default(),
            created: None,
            ignored,
            is_fixable: false,
        };
        let list = HaRepairList {
            issues: vec![issue("a", "error", false), issue("b", "warning", true)],
            warnings: Vec::new(),
        };
        let f = repair_findings("home", &list);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].severity, Severity::Crit);
    }

    #[test]
    fn power_critical_voice_names_warn() {
        let audit = VoiceAudit {
            checked: 2,
            findings: vec![
                VoiceFinding {
                    entity_id: "switch.rack".into(),
                    name: None,
                    issues: vec![VoiceIssue::PowerCritical],
                },
                VoiceFinding {
                    entity_id: "light.x".into(),
                    name: None,
                    issues: vec![VoiceIssue::MissingName],
                },
            ],
        };
        let f = voice_findings("home", &audit);
        assert_eq!(f[0].severity, Severity::Warn);
        assert_eq!(f[1].severity, Severity::Info);
    }
}
