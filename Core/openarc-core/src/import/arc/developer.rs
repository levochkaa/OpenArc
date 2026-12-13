//! Arc's Developer Mode sites, from `StorableDeveloperModeState.json`: the hosts the person put in it and the
//! local servers they took out of it, the same two lists OpenArc keeps.

use serde_json::Value;

use crate::import::foundation::{self as f};
use crate::preferences::CoreDeveloperModeHosts;

/// The hosts of a `StorableDeveloperModeState.json`, lowercased, each once.
pub fn read(data: &[u8]) -> Option<CoreDeveloperModeHosts> {
    let root = f::parse_json(data)?;
    let state = f::object(root.get("state"))?;
    let hosts = |key: &str| {
        let mut hosts: Vec<String> = Vec::new();
        for host in f::list(state.get(key)).iter().filter_map(Value::as_str) {
            let host = f::lowercased(host.trim());
            if !host.is_empty() && !hosts.contains(&host) {
                hosts.push(host);
            }
        }
        hosts
    };
    Some(CoreDeveloperModeHosts { enabled: hosts("enabledHosts"), disabled_defaults: hosts("disabledDefaultHosts") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_lists_come_over() {
        let file = br#"{"state": {"enabledHosts": ["Dev.Local", "dev.local", " "], "disabledDefaultHosts": ["localhost"]}, "version": 1}"#;
        let hosts = read(file).expect("hosts");
        assert_eq!(hosts.enabled, vec!["dev.local"]);
        assert_eq!(hosts.disabled_defaults, vec!["localhost"]);
        assert_eq!(read(b"{}"), None);
    }
}
