use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use secrecy::SecretString;
use serde::Deserialize;

use insight_external_sources::ExternalSourceConfig;

const REDACTED_SECRET: &str = "<redacted>";

const SECRET_KEY_SUFFIXES: [&str; 6] =
    ["password", "secret", "token", "key", "dsn", "authorization"];

pub(crate) fn redacted_yaml(config: &toolkit::bootstrap::AppConfig) -> anyhow::Result<String> {
    let mut tree = serde_json::to_value(config)?;
    redact_secrets("", &mut tree);
    Ok(serde_yaml::to_string(&tree)?)
}

fn redact_secrets(key: &str, value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(fields) => {
            for (key, field) in fields {
                redact_secrets(key, field);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                redact_secrets(key, item);
            }
        }
        serde_json::Value::Null => {}
        scalar => {
            if names_a_secret(key) || scalar.as_str().is_some_and(carries_url_credentials) {
                *scalar = serde_json::Value::String(REDACTED_SECRET.to_owned());
            }
        }
    }
}

fn names_a_secret(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    SECRET_KEY_SUFFIXES
        .iter()
        .any(|suffix| key.ends_with(suffix))
}

fn carries_url_credentials(text: &str) -> bool {
    text.split_once("://")
        .is_some_and(|(_, rest)| rest.contains('@'))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisibilityPolicy {
    #[default]
    OrgChart,
    Flat,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct McpConfig {
    pub enabled: bool,
    pub bind_addr: String,
    pub public_url: String,
    pub jwks_url: String,
    pub allow_insecure_private_network: bool,
    pub max_concurrent_queries: usize,
    pub clickhouse_user: String,
    pub clickhouse_password: SecretString,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SqlApiConfig {
    pub enabled: bool,
    pub token: SecretString,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            bind_addr: "0.0.0.0:8086".to_owned(),
            public_url: String::new(),
            jwks_url: String::new(),
            allow_insecure_private_network: false,
            max_concurrent_queries: 16,
            clickhouse_user: "insight_mcp".to_owned(),
            clickhouse_password: SecretString::from(String::new()),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct GearConfig {
    pub database_url: String,

    pub clickhouse_url: String,

    pub clickhouse_database: String,

    pub clickhouse_user: Option<String>,

    pub clickhouse_password: Option<String>,

    pub identity_url: String,

    pub visibility_policy: VisibilityPolicy,

    pub redis_url: String,

    pub metric_catalog: MetricCatalogConfig,

    pub usage: UsageConfig,

    pub ai_assist: AiAssistConfig,

    pub reports: ReportsConfig,

    pub mcp: McpConfig,
    pub sql_api: SqlApiConfig,

    pub external_sources: Vec<ExternalSourceConfig>,
}

impl Default for GearConfig {
    fn default() -> Self {
        Self {
            database_url: String::new(),
            clickhouse_url: String::new(),
            clickhouse_database: default_clickhouse_database(),
            clickhouse_user: None,
            clickhouse_password: None,
            identity_url: String::new(),
            visibility_policy: VisibilityPolicy::default(),
            redis_url: String::new(),
            metric_catalog: MetricCatalogConfig::default(),
            usage: UsageConfig::default(),
            ai_assist: AiAssistConfig::default(),
            reports: ReportsConfig::default(),
            mcp: McpConfig::default(),
            sql_api: SqlApiConfig::default(),
            external_sources: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct MetricCatalogConfig {
    pub tenant_metrics_enabled: bool,

    /// Revalidate managed metric definitions every five minutes after the startup pass.
    ///
    /// Env: `APP__gears__analytics__config__metric_catalog__periodic_validation_enabled`.
    pub periodic_validation_enabled: bool,
}

impl Default for MetricCatalogConfig {
    fn default() -> Self {
        Self {
            tenant_metrics_enabled: false,
            periodic_validation_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ReportsConfig {
    pub temp_dir: PathBuf,
    pub max_batch_cells: usize,
    pub max_total_cells: u64,
    pub max_generated_bytes: usize,
    pub max_xlsx_spool_bytes: usize,
    pub request_timeout_secs: u64,
    pub capacity_wait_secs: u64,
    pub max_concurrent_generations: usize,
    pub max_concurrent_artifacts: usize,
    pub writer_channel_batches: usize,
}

impl Default for ReportsConfig {
    fn default() -> Self {
        Self {
            temp_dir: PathBuf::from("/app/data/reports"),
            max_batch_cells: 100_000,
            max_total_cells: 6_000_000,
            max_generated_bytes: 25 * 1024 * 1024,
            max_xlsx_spool_bytes: 90 * 1024 * 1024,
            request_timeout_secs: 120,
            capacity_wait_secs: 2,
            max_concurrent_generations: 2,
            max_concurrent_artifacts: 2,
            writer_channel_batches: 1,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct UsageConfig {
    pub enabled: bool,
}

impl Default for UsageConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct AiAssistConfig {
    pub enabled: bool,

    pub token_encryption_key: String,

    pub api_key: String,

    pub admin_only: bool,

    pub model: String,

    pub api_base: String,

    pub max_output_tokens: u32,

    pub request_timeout_secs: u64,

    pub max_concurrent: usize,
}

impl AiAssistConfig {
    #[must_use]
    pub fn has_stand_key(&self) -> bool {
        !self.api_key.trim().is_empty()
    }
}

pub const KEY_BYTES: usize = 32;

impl Default for AiAssistConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            token_encryption_key: String::new(),
            api_key: String::new(),
            admin_only: true,
            model: default_ai_model(),
            api_base: default_anthropic_api_base(),
            max_output_tokens: 512,
            request_timeout_secs: 30,
            max_concurrent: 8,
        }
    }
}

impl AiAssistConfig {
    pub fn encryption_key(&self) -> anyhow::Result<[u8; KEY_BYTES]> {
        let raw = BASE64
            .decode(self.token_encryption_key.trim())
            .map_err(|e| anyhow::anyhow!("token_encryption_key is not valid base64: {e}"))?;

        let len = raw.len();
        <[u8; KEY_BYTES]>::try_from(raw.as_slice()).map_err(|_| {
            anyhow::anyhow!("token_encryption_key decodes to {len} bytes, expected {KEY_BYTES}")
        })
    }
}

fn default_ai_model() -> String {
    "claude-sonnet-5".to_owned()
}

fn default_anthropic_api_base() -> String {
    "https://api.anthropic.com".to_owned()
}

fn default_clickhouse_database() -> String {
    "insight".to_owned()
}

#[cfg(test)]
mod tests {
    use insight_external_sources::ExternalSourceProvider;

    use super::*;

    #[test]
    fn printed_config_never_shows_a_secret() -> anyhow::Result<()> {
        let mut config = toolkit::bootstrap::AppConfig::default();
        config.gears.insert(
            "analytics".to_owned(),
            serde_json::json!({
                "config": {
                    "database_url": "mysql://insight:synthetic-db-password@mariadb:3306/analytics",
                    "clickhouse_url": "http://clickhouse:8123",
                    "clickhouse_password": "synthetic-ch-password",
                    "ai_assist": {
                        "api_key": "synthetic-ai-key",
                        "token_encryption_key": "synthetic-encryption-key"
                    },
                    "mcp": { "clickhouse_password": "synthetic-mcp-password" },
                    "sql_api": { "token": 9_876_543_210_u64 }
                }
            }),
        );
        config.database = Some(serde_json::from_value(serde_json::json!({
            "servers": { "main": {
                "dsn": "mysql://insight:synthetic-dsn-password@mariadb:3306/main",
                "password": "synthetic-main-password"
            } }
        }))?);

        let printed = redacted_yaml(&config)?;

        let leaked: Vec<&str> = [
            ("database_url", "synthetic-db-password"),
            ("clickhouse_password", "synthetic-ch-password"),
            ("ai_assist.api_key", "synthetic-ai-key"),
            ("ai_assist.token_encryption_key", "synthetic-encryption-key"),
            ("mcp.clickhouse_password", "synthetic-mcp-password"),
            ("sql_api.token", "9876543210"),
            ("database.servers.main.dsn", "synthetic-dsn-password"),
            ("database.servers.main.password", "synthetic-main-password"),
        ]
        .into_iter()
        .filter(|(_, secret)| printed.contains(secret))
        .map(|(key, _)| key)
        .collect();
        assert!(leaked.is_empty(), "printed in clear: {leaked:?}");
        assert!(
            printed.contains("http://clickhouse:8123"),
            "a value that is not a secret should still print:\n{printed}"
        );
        Ok(())
    }

    #[test]
    fn ai_assist_defaults_to_disabled() -> anyhow::Result<()> {
        let config: GearConfig = serde_json::from_value(serde_json::json!({}))?;

        assert!(!config.ai_assist.enabled);
        assert_eq!(config.ai_assist.model, "claude-sonnet-5");
        Ok(())
    }

    #[test]
    fn a_retired_tenant_scope_key_is_ignored() -> anyhow::Result<()> {
        let config: GearConfig = serde_json::from_value(serde_json::json!({
            "metric_catalog": { "enforce_tenant_scope": false }
        }))?;
        assert!(config.metric_catalog.periodic_validation_enabled);
        Ok(())
    }

    #[test]
    fn metric_validation_repeats_unless_disabled() -> anyhow::Result<()> {
        let omitted: GearConfig = serde_json::from_value(serde_json::json!({
            "metric_catalog": { "tenant_metrics_enabled": false }
        }))?;
        assert!(omitted.metric_catalog.periodic_validation_enabled);

        let one_shot: GearConfig = serde_json::from_value(serde_json::json!({
            "metric_catalog": { "periodic_validation_enabled": false }
        }))?;
        assert!(!one_shot.metric_catalog.periodic_validation_enabled);
        Ok(())
    }

    #[test]
    fn a_stand_without_its_own_key_leaves_it_to_the_caller() {
        assert!(!AiAssistConfig::default().has_stand_key());
    }

    #[test]
    fn whitespace_is_not_a_stand_key() {
        let config = AiAssistConfig {
            api_key: "   ".to_owned(),
            ..AiAssistConfig::default()
        };

        assert!(!config.has_stand_key());
    }

    #[test]
    fn a_configured_stand_key_is_recognised() {
        let config = AiAssistConfig {
            api_key: "sk-ant-x".to_owned(),
            ..AiAssistConfig::default()
        };

        assert!(config.has_stand_key());
    }

    #[test]
    fn explaining_is_admin_only_unless_a_stand_opens_it() -> anyhow::Result<()> {
        let default: GearConfig = serde_json::from_value(serde_json::json!({}))?;
        assert!(default.ai_assist.admin_only);

        let opened: GearConfig = serde_json::from_value(serde_json::json!({
            "ai_assist": { "admin_only": false }
        }))?;
        assert!(!opened.ai_assist.admin_only);
        Ok(())
    }

    #[test]
    fn encryption_key_accepts_32_bytes() -> anyhow::Result<()> {
        let config = AiAssistConfig {
            token_encryption_key: BASE64.encode([7_u8; KEY_BYTES]),
            ..AiAssistConfig::default()
        };

        assert_eq!(config.encryption_key()?, [7_u8; KEY_BYTES]);
        Ok(())
    }

    #[test]
    fn encryption_key_rejects_a_key_of_the_wrong_length() {
        let config = AiAssistConfig {
            token_encryption_key: BASE64.encode([7_u8; 16]),
            ..AiAssistConfig::default()
        };

        assert!(config.encryption_key().is_err());
    }

    #[test]
    fn encryption_key_rejects_non_base64() {
        let config = AiAssistConfig {
            token_encryption_key: "not base64 !!".to_owned(),
            ..AiAssistConfig::default()
        };

        assert!(config.encryption_key().is_err());
    }

    #[test]
    fn visibility_policy_defaults_to_org_chart() -> anyhow::Result<()> {
        let config: GearConfig = serde_json::from_value(serde_json::json!({}))?;

        assert_eq!(config.visibility_policy, VisibilityPolicy::OrgChart);
        Ok(())
    }

    #[test]
    fn visibility_policy_accepts_only_wire_values() -> anyhow::Result<()> {
        for (value, expected) in [
            ("org_chart", VisibilityPolicy::OrgChart),
            ("flat", VisibilityPolicy::Flat),
        ] {
            let config: GearConfig =
                serde_json::from_value(serde_json::json!({ "visibility_policy": value }))?;

            assert_eq!(config.visibility_policy, expected, "for: {value}");
        }

        for value in ["OrgChart", "org-chart", "Flat", "unknown", ""] {
            assert!(
                serde_json::from_value::<GearConfig>(
                    serde_json::json!({ "visibility_policy": value })
                )
                .is_err(),
                "should reject: {value}"
            );
        }
        Ok(())
    }

    #[test]
    fn external_sources_default_to_empty() -> anyhow::Result<()> {
        let config: GearConfig = serde_json::from_value(serde_json::json!({}))?;

        assert!(config.external_sources.is_empty());
        Ok(())
    }

    #[test]
    fn external_sources_deserialize_provider_and_url() -> anyhow::Result<()> {
        let config: GearConfig = serde_json::from_value(serde_json::json!({
            "external_sources": [{
                "id": "source-a",
                "provider": "gitlab",
                "web_base_url": "https://code.example.test/platform"
            }]
        }))?;

        assert_eq!(config.external_sources.len(), 1);
        assert_eq!(config.external_sources[0].id, "source-a");
        assert_eq!(
            config.external_sources[0].provider,
            ExternalSourceProvider::Gitlab
        );
        Ok(())
    }
}
