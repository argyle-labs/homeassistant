use plugin_toolkit::service::{
    BoxFuture, Routes, Runtime, ServiceBackend, ServiceCapability, ServiceError, ServiceStatus,
};

use crate::endpoint::make_client;

#[derive(Debug, Clone)]
pub struct HaBackend {
    provider: &'static str,
}

impl HaBackend {
    pub fn new(provider: &'static str) -> Self {
        Self { provider }
    }
}

pub fn version_status(version: Option<&str>) -> ServiceStatus {
    match version {
        Some(v) => ServiceStatus {
            healthy: true,
            detail: format!("home assistant {v}"),
            ..Default::default()
        },
        None => ServiceStatus {
            healthy: false,
            detail: "home assistant /api/config reported no version".into(),
            ..Default::default()
        },
    }
}

impl ServiceBackend for HaBackend {
    fn provider(&self) -> &str {
        self.provider
    }

    fn runtimes(&self) -> Vec<Runtime> {
        vec![Runtime::Docker, Runtime::Podman, Runtime::Lxc]
    }

    fn capabilities(&self) -> Vec<ServiceCapability> {
        vec![
            ServiceCapability::Backup,
            ServiceCapability::Restore,
            ServiceCapability::Status,
        ]
    }

    fn default_port(&self) -> u16 {
        8123
    }

    fn data_paths(&self) -> Vec<String> {
        vec!["/config".to_string()]
    }

    fn status<'a>(
        &'a self,
        instance: &'a str,
        _routes: &'a Routes,
    ) -> BoxFuture<'a, Result<ServiceStatus, ServiceError>> {
        Box::pin(async move {
            let client =
                make_client(instance).map_err(|e| ServiceError::Other(format!("{e:#}")))?;
            let version = client
                .version()
                .await
                .map_err(|e| ServiceError::Transport(e.to_string()))?;
            Ok(version_status(version.as_deref()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reported_version_is_healthy() {
        let up = version_status(Some("2026.12.1"));
        assert!(up.healthy);
        assert_eq!(up.detail, "home assistant 2026.12.1");
        assert!(!version_status(None).healthy);
    }

    #[test]
    fn backend_declares_config_as_its_only_state() {
        let b = HaBackend::new("homeassistant");
        assert_eq!(b.default_port(), 8123);
        assert_eq!(b.data_paths(), ["/config"]);
        assert!(!b.capabilities().contains(&ServiceCapability::Deploy));
    }
}
