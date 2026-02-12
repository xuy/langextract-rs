//! Configuration file parsing.

use crate::data::{ExampleData, ExampleExtraction};
use serde::Deserialize;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ConfigError {
    #[error("Failed to read config file: {0}")]
    ReadError(#[from] std::io::Error),
    #[error("Failed to parse config file: {0}")]
    ParseError(#[from] serde_yaml::Error),
    #[error("Missing required field: {0}")]
    MissingField(String),
    #[error("Environment variable not found: {0}")]
    EnvVarNotFound(String),
}

/// Configuration for langextract.
#[derive(Debug, Clone)]
pub struct Config {
    pub model: String,
    pub api_key: String,
    pub base_url: Option<String>,
    pub temperature: Option<f32>,
    pub prompt_description: String,
    pub examples: Vec<ExampleData>,
}

/// Raw config structure for YAML parsing.
#[derive(Debug, Deserialize)]
struct RawConfig {
    model: String,
    api_key: Option<String>,
    base_url: Option<String>,
    temperature: Option<f32>,
    prompt_description: String,
    examples: Vec<RawExampleData>,
}

#[derive(Debug, Deserialize)]
struct RawExampleData {
    text: String,
    extractions: Vec<RawExtraction>,
}

#[derive(Debug, Deserialize)]
struct RawExtraction {
    extraction_class: String,
    extraction_text: String,
    #[serde(default)]
    attributes: Option<HashMap<String, serde_json::Value>>,
}

impl Config {
    /// Load configuration from a YAML file.
    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self, ConfigError> {
        let content = fs::read_to_string(path)?;
        Self::from_yaml(&content)
    }

    /// Load configuration from a YAML string.
    pub fn from_yaml(yaml: &str) -> Result<Self, ConfigError> {
        let raw: RawConfig = serde_yaml::from_str(yaml)?;

        // Resolve API key (from config or environment variable)
        let api_key = resolve_api_key(raw.api_key)?;

        // Convert raw examples to ExampleData
        let examples = raw
            .examples
            .into_iter()
            .map(|e| ExampleData {
                text: e.text,
                extractions: e
                    .extractions
                    .into_iter()
                    .map(|ex| {
                        let mut extraction =
                            ExampleExtraction::new(ex.extraction_class, ex.extraction_text);
                        if let Some(attrs) = ex.attributes {
                            extraction = extraction.with_attributes(attrs);
                        }
                        extraction
                    })
                    .collect(),
            })
            .collect();

        Ok(Config {
            model: raw.model,
            api_key,
            base_url: raw.base_url,
            temperature: raw.temperature,
            prompt_description: raw.prompt_description,
            examples,
        })
    }
}

/// Resolve API key from config value or environment variable.
fn resolve_api_key(config_value: Option<String>) -> Result<String, ConfigError> {
    match config_value {
        Some(key) if key.starts_with("${") && key.ends_with('}') => {
            // Environment variable reference like ${OPENAI_API_KEY}
            let var_name = &key[2..key.len() - 1];
            env::var(var_name).map_err(|_| ConfigError::EnvVarNotFound(var_name.to_string()))
        }
        Some(key) => Ok(key),
        None => {
            // Try common environment variables
            env::var("OPENAI_API_KEY")
                .or_else(|_| env::var("LANGEXTRACT_API_KEY"))
                .map_err(|_| ConfigError::MissingField("api_key".to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_config() {
        let yaml = r#"
model: gpt-4o-mini
api_key: test-key-123
prompt_description: Extract entities from text.
examples:
  - text: "John has diabetes."
    extractions:
      - extraction_class: person
        extraction_text: John
      - extraction_class: condition
        extraction_text: diabetes
"#;

        let config = Config::from_yaml(yaml).unwrap();
        assert_eq!(config.model, "gpt-4o-mini");
        assert_eq!(config.api_key, "test-key-123");
        assert_eq!(config.examples.len(), 1);
        assert_eq!(config.examples[0].extractions.len(), 2);
    }

    #[test]
    fn test_parse_config_with_attributes() {
        let yaml = r#"
model: gpt-4
api_key: test-key
prompt_description: Test
examples:
  - text: "Test text"
    extractions:
      - extraction_class: condition
        extraction_text: diabetes
        attributes:
          severity: mild
          chronic: true
"#;

        let config = Config::from_yaml(yaml).unwrap();
        let attrs = config.examples[0].extractions[0].attributes.as_ref().unwrap();
        assert!(attrs.contains_key("severity"));
    }

    #[test]
    fn test_parse_config_with_base_url() {
        let yaml = r#"
model: llama2
api_key: not-needed
base_url: http://localhost:11434/v1
prompt_description: Test
examples: []
"#;

        let config = Config::from_yaml(yaml).unwrap();
        assert_eq!(config.base_url, Some("http://localhost:11434/v1".to_string()));
    }
}
