//! Admin gate for mutating verbs.
//!
//! A dry run is gated exactly like an execute: the plan shows what would
//! change, so producing it needs the same authority as making the change.
#![allow(clippy::disallowed_types)]

use plugin_toolkit::prelude::*;

/// Fails unless the caller has the `admin` role. Call before any planning.
pub(crate) fn require_admin(ctx: &ToolCtx) -> Result<()> {
    plugin_toolkit::authz::require_admin("this verb, dry run included,", ctx).map(|_| ())
}

#[cfg(test)]
pub(crate) mod testing {
    use plugin_toolkit::contract::CallerIdentity;
    use plugin_toolkit::prelude::*;

    /// A tool context whose caller has `role`, or no caller at all.
    pub(crate) fn ctx(role: Option<&str>) -> ToolCtx {
        let base = plugin_toolkit::tool_manifest::minimal_ctx(
            plugin_toolkit::contract::config::OrcaEnv::default(),
        );
        match role {
            Some(r) => base.with_auth(CallerIdentity {
                user_id: "u-test".into(),
                username: "tester".into(),
                role: r.into(),
                can_mutate: true,
            }),
            None => base,
        }
    }

    /// Asserts `err` is the admin refusal.
    pub(crate) fn assert_refused(err: &plugin_toolkit::anyhow::Error) {
        let s = err.to_string();
        assert!(
            s.contains("permission denied (ref ") && !s.contains("admin"),
            "{err}"
        );
    }
}
