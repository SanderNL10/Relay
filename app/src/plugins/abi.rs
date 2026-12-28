//! Plugin interface: the C ABI shared with the DLLs, plus the manifest JSON they return.

pub use relay_plugin_sdk::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifestSetting {
    pub key: String,
    #[serde(default)]
    pub default: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub settings: Vec<PluginManifestSetting>,
}
