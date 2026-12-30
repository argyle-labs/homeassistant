use plugin_toolkit::prelude::*;

use crate::{Client, Config};

#[endpoint_resource(plugin = "homeassistant")]
pub struct HaEndpoint {
    pub name: String,
    pub base_url: String,
    #[secret]
    pub token: String,
    pub enabled: bool,
}

pub fn make_client(name: &str) -> Result<Client> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_token_is_refused() {
        let err =
            non_empty_token("ha", plugin_toolkit::secrets::Secret::new(String::new())).unwrap_err();
        assert!(err.to_string().contains("empty token"), "{err}");
        let ok =
            non_empty_token("ha", plugin_toolkit::secrets::Secret::new("t".to_string())).unwrap();
        assert_eq!(ok, "t");
    }
}
