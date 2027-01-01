plugin_toolkit::instrument::bootstrap!();
use plugin_toolkit::plugin::PluginServer;

fn main() -> plugin_toolkit::anyhow::Result<()> {
    homeassistant::link_anchor();
    PluginServer::named("homeassistant", plugin_toolkit::plugin_version!())
        .instance_config::<homeassistant::instance::HaInstance>()
        .service(homeassistant::HaService)
        .device_provider(homeassistant::home::HaDevices)
        .automation_provider(homeassistant::home::HaAutomations)
        .diagnostics(homeassistant::diagnostics::HaDiagnostics)
        .serve()
}
