use std::{collections::BTreeMap, fs, path::Path};

use anyhow::{Context, Result};
use rmcp::{
    ServiceExt,
    service::RunningService,
    transport::{ConfigureCommandExt, StreamableHttpClientTransport, TokioChildProcess},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum McpConfigError {
    #[error("failed to read MCP config {path}: {source}")]
    Read {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse MCP config {path}: {source}")]
    Parse {
        path: String,
        #[source]
        source: toml::de::Error,
    },
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct McpConfig {
    #[serde(default)]
    pub servers: BTreeMap<String, McpServerConfig>,
}

impl McpConfig {
    pub fn from_toml_str(input: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(input)
    }

    pub fn load_optional(path: impl AsRef<Path>) -> Result<Self, McpConfigError> {
        let path = path.as_ref();
        if !path.exists() {
            return Ok(Self::default());
        }

        Self::from_path(path)
    }

    pub fn from_path(path: impl AsRef<Path>) -> Result<Self, McpConfigError> {
        let path = path.as_ref();
        let text = fs::read_to_string(path).map_err(|source| McpConfigError::Read {
            path: path.display().to_string(),
            source,
        })?;

        Self::from_toml_str(&text).map_err(|source| McpConfigError::Parse {
            path: path.display().to_string(),
            source,
        })
    }

    pub fn list_servers(&self) -> Vec<(&str, &McpServerConfig)> {
        self.servers
            .iter()
            .map(|(name, config)| (name.as_str(), config))
            .collect()
    }

    pub fn enabled_servers(&self) -> Vec<(&str, &McpServerConfig)> {
        self.list_servers()
            .into_iter()
            .filter(|(_, config)| config.enabled)
            .collect()
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct McpServerConfig {
    pub transport: McpTransport,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub roots: Vec<String>,
    #[serde(default)]
    pub protocol_version: Option<String>,
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum McpTransport {
    Stdio,
    #[serde(rename = "streamable_http", alias = "http")]
    StreamableHttp,
}

pub type McpClient = RunningService<rmcp::RoleClient, ()>;

#[derive(Debug)]
pub struct LoadedMcpServer {
    pub name: String,
    pub tool_count: usize,
    pub client: McpClient,
}

impl McpServerConfig {
    pub async fn connect(&self, name: &str, workdir: &Path) -> Result<LoadedMcpServer> {
        match self.transport {
            McpTransport::Stdio => self.connect_stdio(name, workdir).await,
            McpTransport::StreamableHttp => self.connect_streamable_http(name).await,
        }
    }

    async fn connect_stdio(&self, name: &str, workdir: &Path) -> Result<LoadedMcpServer> {
        let command = self
            .command
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .with_context(|| format!("MCP server `{name}` is missing `command`"))?;

        let transport =
            TokioChildProcess::new(tokio::process::Command::new(command).configure(|cmd| {
                cmd.current_dir(workdir);
                cmd.args(&self.args);
                cmd.envs(&self.env);
            }))
            .with_context(|| format!("failed to spawn MCP server `{name}`"))?;

        let client = ()
            .serve(transport)
            .await
            .with_context(|| format!("failed to initialize stdio MCP server `{name}`"))?;
        let tool_count = client
            .list_all_tools()
            .await
            .with_context(|| format!("failed to list tools from MCP server `{name}`"))?
            .len();

        Ok(LoadedMcpServer {
            name: name.to_string(),
            tool_count,
            client,
        })
    }

    async fn connect_streamable_http(&self, name: &str) -> Result<LoadedMcpServer> {
        let url = self
            .url
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .with_context(|| format!("MCP server `{name}` is missing `url`"))?;

        let transport = StreamableHttpClientTransport::from_uri(url.to_string());
        let client = ()
            .serve(transport)
            .await
            .with_context(|| format!("failed to initialize streamable HTTP MCP server `{name}`"))?;
        let tool_count = client
            .list_all_tools()
            .await
            .with_context(|| format!("failed to list tools from MCP server `{name}`"))?
            .len();

        Ok(LoadedMcpServer {
            name: name.to_string(),
            tool_count,
            client,
        })
    }
}

pub async fn load_enabled_servers(
    config: &McpConfig,
    workdir: &Path,
) -> Result<Vec<LoadedMcpServer>> {
    let mut loaded = Vec::new();
    for (name, server) in config.enabled_servers() {
        loaded.push(server.connect(name, workdir).await?);
    }
    Ok(loaded)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_CONFIG: &str = r#"
[servers.filesystem]
transport = "stdio"
command = "npx"
args = ["-y", "@modelcontextprotocol/server-filesystem", "."]
roots = ["file:///workspace"]
protocol_version = "2025-11-25"
enabled = true

[servers.remote]
transport = "streamable_http"
url = "http://localhost:8080/mcp"
enabled = false
"#;

    #[test]
    fn parse_mcp_config() {
        let config = McpConfig::from_toml_str(SAMPLE_CONFIG).expect("config should parse");
        assert_eq!(config.servers.len(), 2);

        let fs = config.servers.get("filesystem").expect("filesystem server");
        assert_eq!(fs.transport, McpTransport::Stdio);
        assert_eq!(fs.command.as_deref(), Some("npx"));
        assert_eq!(fs.protocol_version.as_deref(), Some("2025-11-25"));
        assert_eq!(fs.roots, vec!["file:///workspace"]);

        let remote = config.servers.get("remote").expect("remote server");
        assert_eq!(remote.transport, McpTransport::StreamableHttp);
        assert_eq!(remote.url.as_deref(), Some("http://localhost:8080/mcp"));
    }

    #[test]
    fn list_only_enabled_servers() {
        let config = McpConfig::from_toml_str(SAMPLE_CONFIG).expect("config should parse");
        let enabled = config.enabled_servers();
        assert_eq!(enabled.len(), 1);
        assert_eq!(enabled[0].0, "filesystem");
    }
}
