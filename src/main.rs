plugin_toolkit::instrument::bootstrap!();
use plugin_toolkit::plugin::Plugin;

fn main() -> plugin_toolkit::anyhow::Result<()> {
    Plugin::named("homeassistant")
        .service(homeassistant::service::HaBackend::new("homeassistant"))
        .tools(["homeassistant."])
        .serve()
}
