//! Redaction presets for different domains (legal, medical, finance, etc.)

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum PresetError {
    #[error("Failed to read preset file: {0}")]
    ReadError(#[from] std::io::Error),
    #[error("Failed to parse preset: {0}")]
    ParseError(#[from] serde_yaml::Error),
    #[error("Unknown preset: {0}. Available: legal")]
    UnknownPreset(String),
    #[error("Preset must have at least one entity type")]
    EmptyPreset,
}

/// An entity type to extract and redact
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityType {
    /// Name prefix for placeholders (e.g., "PARTY" -> PARTY_A, PARTY_B)
    pub name: String,
    /// Description for the LLM prompt
    pub description: String,
    /// Pattern for generating placeholders (sequential = _A, _B, _C)
    #[serde(default = "default_pattern")]
    pub pattern: String,
}

fn default_pattern() -> String {
    "sequential".to_string()
}

/// A redaction preset containing entity types to extract
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedactionPreset {
    /// Name of the preset
    pub name: String,
    /// Description of what this preset is for
    #[serde(default)]
    pub description: Option<String>,
    /// Entity types to extract and redact
    pub entity_types: Vec<EntityType>,
}

impl RedactionPreset {
    /// Load a preset from a YAML file
    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self, PresetError> {
        let content = fs::read_to_string(path)?;
        Self::from_yaml(&content)
    }

    /// Parse a preset from YAML string
    pub fn from_yaml(yaml: &str) -> Result<Self, PresetError> {
        let preset: RedactionPreset = serde_yaml::from_str(yaml)?;
        if preset.entity_types.is_empty() {
            return Err(PresetError::EmptyPreset);
        }
        Ok(preset)
    }

    /// Load a built-in preset by name
    pub fn builtin(name: &str) -> Result<Self, PresetError> {
        match name.to_lowercase().as_str() {
            "legal" => Self::from_yaml(LEGAL_PRESET),
            _ => Err(PresetError::UnknownPreset(name.to_string())),
        }
    }

    /// Generate prompt for entity extraction
    pub fn to_extraction_prompt(&self) -> String {
        let mut prompt = String::new();

        if let Some(desc) = &self.description {
            prompt.push_str(desc);
            prompt.push_str("\n\n");
        }

        prompt.push_str("Extract the following types of sensitive entities from the document. For each entity found, identify its type and the exact text.\n\n");
        prompt.push_str("Entity types to extract:\n");

        for entity_type in &self.entity_types {
            prompt.push_str(&format!("- **{}**: {}\n", entity_type.name, entity_type.description));
        }

        prompt.push_str("\nReturn as JSON in this format:\n");
        prompt.push_str("```json\n");
        prompt.push_str("{\n");
        prompt.push_str("  \"entities\": [\n");
        prompt.push_str("    {\"type\": \"PARTY\", \"text\": \"Acme Corporation\"},\n");
        prompt.push_str("    {\"type\": \"AMOUNT\", \"text\": \"$5.2 million\"}\n");
        prompt.push_str("  ]\n");
        prompt.push_str("}\n");
        prompt.push_str("```\n");
        prompt.push_str("\nExtract ALL instances of each entity type. Be thorough.");

        prompt
    }

    /// Generate a placeholder for an entity type (e.g., PARTY_A, PARTY_B)
    pub fn generate_placeholder(entity_type: &str, index: usize) -> String {
        let suffix = (b'A' + index as u8) as char;
        format!("{}_{}", entity_type, suffix)
    }
}

// Built-in legal preset
const LEGAL_PRESET: &str = r#"
name: legal
description: Redact sensitive entities from legal documents
entity_types:
  - name: PARTY
    description: Names of parties in the case (plaintiff, defendant, companies, individuals)
  - name: ATTORNEY
    description: Names of attorneys, law firms, or legal representatives
  - name: JUDGE
    description: Names of judges or court officials
  - name: WITNESS
    description: Names of witnesses
  - name: CASE_NUM
    description: Case numbers, docket numbers, or legal references
  - name: AMOUNT
    description: Dollar amounts, settlements, damages, fees
  - name: DATE
    description: Specific dates (filing dates, hearing dates, incident dates)
  - name: ADDRESS
    description: Physical addresses, locations
  - name: PHONE
    description: Phone numbers
  - name: EMAIL
    description: Email addresses
  - name: SSN
    description: Social security numbers or tax IDs
  - name: ACCOUNT
    description: Bank account numbers, financial account references
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_legal_preset() {
        let preset = RedactionPreset::builtin("legal").unwrap();
        assert_eq!(preset.name, "legal");
        assert!(!preset.entity_types.is_empty());
        assert!(preset.entity_types.iter().any(|e| e.name == "PARTY"));
    }

    #[test]
    fn test_generate_placeholder() {
        assert_eq!(RedactionPreset::generate_placeholder("PARTY", 0), "PARTY_A");
        assert_eq!(RedactionPreset::generate_placeholder("PARTY", 1), "PARTY_B");
        assert_eq!(RedactionPreset::generate_placeholder("AMOUNT", 2), "AMOUNT_C");
    }

    #[test]
    fn test_extraction_prompt() {
        let preset = RedactionPreset::builtin("legal").unwrap();
        let prompt = preset.to_extraction_prompt();
        assert!(prompt.contains("PARTY"));
        assert!(prompt.contains("AMOUNT"));
        assert!(prompt.contains("entities"));
    }

    #[test]
    fn test_unknown_preset() {
        let result = RedactionPreset::builtin("unknown");
        assert!(result.is_err());
    }
}
