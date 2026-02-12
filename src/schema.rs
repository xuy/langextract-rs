//! Dynamic schema support for flexible extraction.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum SchemaError {
    #[error("Failed to read schema file: {0}")]
    ReadError(#[from] std::io::Error),
    #[error("Failed to parse schema: {0}")]
    ParseError(#[from] serde_yaml::Error),
    #[error("Schema must have at least one field")]
    EmptySchema,
}

/// A field definition in the extraction schema.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaField {
    /// Name of the field to extract (e.g., "topic", "document_type")
    pub name: String,
    /// Description of what this field should contain (used in prompt)
    pub description: String,
    /// Optional: expected type hint (string, list, date, etc.)
    #[serde(default)]
    pub field_type: Option<String>,
    /// Optional: whether this field is required
    #[serde(default = "default_true")]
    pub required: bool,
}

fn default_true() -> bool {
    true
}

/// A dynamic extraction schema.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractionSchema {
    /// Human-readable name for this schema
    #[serde(default)]
    pub name: Option<String>,
    /// Purpose/description of what this schema is for
    #[serde(default)]
    pub purpose: Option<String>,
    /// Fields to extract from documents
    pub fields: Vec<SchemaField>,
}

#[allow(dead_code)]
impl ExtractionSchema {
    /// Load schema from a YAML file.
    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self, SchemaError> {
        let content = fs::read_to_string(path)?;
        Self::from_yaml(&content)
    }

    /// Parse schema from YAML string.
    pub fn from_yaml(yaml: &str) -> Result<Self, SchemaError> {
        let schema: ExtractionSchema = serde_yaml::from_str(yaml)?;
        if schema.fields.is_empty() {
            return Err(SchemaError::EmptySchema);
        }
        Ok(schema)
    }

    /// Generate a prompt description from the schema.
    pub fn to_prompt_description(&self) -> String {
        let mut desc = String::new();

        if let Some(purpose) = &self.purpose {
            desc.push_str(purpose);
            desc.push_str("\n\n");
        }

        desc.push_str("Extract the following information from the document:\n\n");

        for field in &self.fields {
            desc.push_str(&format!("- **{}**: {}", field.name, field.description));
            if let Some(field_type) = &field.field_type {
                desc.push_str(&format!(" (type: {})", field_type));
            }
            if !field.required {
                desc.push_str(" [optional]");
            }
            desc.push('\n');
        }

        desc.push_str("\nReturn the extracted information as JSON with these exact field names.");

        desc
    }

    /// Generate few-shot example structure (empty template).
    pub fn to_example_template(&self) -> serde_json::Value {
        let mut obj = serde_json::Map::new();
        for field in &self.fields {
            obj.insert(
                field.name.clone(),
                serde_json::Value::String(format!("<{}>", field.name)),
            );
        }
        serde_json::json!({ "extractions": [obj] })
    }
}

/// Generate a schema suggestion prompt for a given file type/purpose.
pub fn generate_schema_suggestion_prompt(purpose: &str, sample_filenames: &[String]) -> String {
    let mut prompt = format!(
        r#"I need to create an extraction schema for organizing files.

Purpose: {}

"#,
        purpose
    );

    if !sample_filenames.is_empty() {
        prompt.push_str("Sample filenames in the folder:\n");
        for (i, name) in sample_filenames.iter().take(10).enumerate() {
            prompt.push_str(&format!("{}. {}\n", i + 1, name));
        }
        prompt.push('\n');
    }

    prompt.push_str(
        r#"Suggest a schema with 3-6 fields that would help organize these files.
For each field, provide:
- name: A short snake_case identifier
- description: What information this field captures
- field_type: The expected type (string, date, list, number)

Return as YAML in this format:
```yaml
name: suggested_schema
purpose: <purpose description>
fields:
  - name: field_name
    description: What to extract
    field_type: string
```"#,
    );

    prompt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_schema() {
        let yaml = r#"
name: document_organizer
purpose: Categorize documents by type and topic
fields:
  - name: document_type
    description: Type of document (invoice, report, letter, etc.)
  - name: topic
    description: Main subject or topic
  - name: date
    description: Any date mentioned
    field_type: date
    required: false
"#;

        let schema = ExtractionSchema::from_yaml(yaml).unwrap();
        assert_eq!(schema.fields.len(), 3);
        assert_eq!(schema.fields[0].name, "document_type");
        assert!(schema.fields[0].required);
        assert!(!schema.fields[2].required);
    }

    #[test]
    fn test_to_prompt_description() {
        let schema = ExtractionSchema {
            name: Some("test".to_string()),
            purpose: Some("Organize files".to_string()),
            fields: vec![
                SchemaField {
                    name: "topic".to_string(),
                    description: "Main topic".to_string(),
                    field_type: None,
                    required: true,
                },
            ],
        };

        let desc = schema.to_prompt_description();
        assert!(desc.contains("Organize files"));
        assert!(desc.contains("**topic**"));
        assert!(desc.contains("Main topic"));
    }
}
