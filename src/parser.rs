//! Response parsing for LLM extraction output.

use crate::data::Extraction;
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;
use thiserror::Error;

const ATTRIBUTE_SUFFIX: &str = "_attributes";
const EXTRACTIONS_KEY: &str = "extractions";

/// Regex pattern for extracting content from code fences.
static FENCE_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"```(?:json|JSON)?\s*\n?([\s\S]*?)```").unwrap()
});

#[derive(Error, Debug)]
#[allow(dead_code)]
pub enum ParseError {
    #[error("No JSON content found in response")]
    NoContent,
    #[error("Invalid JSON: {0}")]
    InvalidJson(#[from] serde_json::Error),
    #[error("Missing '{EXTRACTIONS_KEY}' key in response")]
    MissingExtractionsKey,
    #[error("'{EXTRACTIONS_KEY}' is not an array")]
    ExtractionsNotArray,
    #[error("Extraction item is not an object")]
    ItemNotObject,
}

/// Parse LLM response into extractions.
pub fn parse_response(response: &str) -> Result<Vec<Extraction>, ParseError> {
    // Step 1: Extract content from code fences if present
    let content = extract_fence_content(response);

    // Step 2: Parse as JSON
    let value: serde_json::Value = serde_json::from_str(&content)?;

    // Step 3: Extract from wrapper, bare array, or schema-style object
    let extractions_array = if let Some(obj) = value.as_object() {
        if let Some(extractions) = obj.get(EXTRACTIONS_KEY) {
            // Standard wrapped format: {"extractions": [...]}
            extractions.as_array().ok_or(ParseError::ExtractionsNotArray)?
        } else {
            // Schema-style response: direct object with fields
            // Treat the whole object as a single extraction group
            return Ok(parse_schema_response_object(obj));
        }
    } else if let Some(arr) = value.as_array() {
        // Allow bare array without wrapper
        arr
    } else {
        return Err(ParseError::MissingExtractionsKey);
    };

    // Step 4: Convert each item to Extraction
    let mut extractions = Vec::new();
    for (group_idx, item) in extractions_array.iter().enumerate() {
        let obj = item.as_object().ok_or(ParseError::ItemNotObject)?;
        let parsed = parse_extraction_object(obj, group_idx as i32)?;
        extractions.extend(parsed);
    }

    Ok(extractions)
}

/// Parse a schema-style response object into extractions.
/// Each field becomes its own extraction with the field name as class.
fn parse_schema_response_object(obj: &serde_json::Map<String, serde_json::Value>) -> Vec<Extraction> {
    let mut extractions = Vec::new();

    for (idx, (key, value)) in obj.iter().enumerate() {
        let extraction_text = match value {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::Bool(b) => if *b { "yes".to_string() } else { "no".to_string() },
            serde_json::Value::Array(arr) => {
                // Join array elements as comma-separated string
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
            _ => continue, // Skip null and nested objects
        };

        let mut extraction = Extraction::new(key.clone(), extraction_text);
        extraction.extraction_index = Some(idx as i32);
        extraction.group_index = Some(0);
        extractions.push(extraction);
    }

    extractions
}

/// Extract content from code fences, or return original if no fences.
fn extract_fence_content(response: &str) -> String {
    if let Some(captures) = FENCE_PATTERN.captures(response) {
        captures.get(1).map(|m| m.as_str().to_string()).unwrap_or_else(|| response.to_string())
    } else {
        // Try to find JSON object directly
        let trimmed = response.trim();
        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            trimmed.to_string()
        } else {
            response.to_string()
        }
    }
}

/// Parse a single extraction object into one or more Extractions.
fn parse_extraction_object(
    obj: &serde_json::Map<String, serde_json::Value>,
    group_index: i32,
) -> Result<Vec<Extraction>, ParseError> {
    let mut extractions = Vec::new();
    let mut extraction_index = 0;

    // Collect attribute keys
    let attr_keys: Vec<String> = obj
        .keys()
        .filter(|k| k.ends_with(ATTRIBUTE_SUFFIX))
        .cloned()
        .collect();

    // Process each key that's not an attribute key
    for (key, value) in obj.iter() {
        if key.ends_with(ATTRIBUTE_SUFFIX) {
            continue;
        }

        // Get the extraction text
        let extraction_text = match value {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => continue, // Skip non-string/number values
        };

        // Look for corresponding attributes
        let attr_key = format!("{}{}", key, ATTRIBUTE_SUFFIX);
        let attributes = if attr_keys.contains(&attr_key) {
            obj.get(&attr_key)
                .and_then(|v| v.as_object())
                .map(|attrs| {
                    attrs
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect::<HashMap<String, serde_json::Value>>()
                })
        } else {
            None
        };

        let mut extraction = Extraction::new(key.clone(), extraction_text);
        extraction.extraction_index = Some(extraction_index);
        extraction.group_index = Some(group_index);
        if let Some(attrs) = attributes {
            extraction.attributes = Some(attrs);
        }

        extractions.push(extraction);
        extraction_index += 1;
    }

    Ok(extractions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_response_with_fences() {
        let response = r#"```json
{
  "extractions": [
    {
      "person": "John Smith",
      "person_attributes": {
        "role": "patient"
      }
    }
  ]
}
```"#;

        let extractions = parse_response(response).unwrap();
        assert_eq!(extractions.len(), 1);
        assert_eq!(extractions[0].extraction_class, "person");
        assert_eq!(extractions[0].extraction_text, "John Smith");
        assert!(extractions[0].attributes.is_some());
    }

    #[test]
    fn test_parse_response_without_fences() {
        let response = r#"{
  "extractions": [
    {"condition": "diabetes"}
  ]
}"#;

        let extractions = parse_response(response).unwrap();
        assert_eq!(extractions.len(), 1);
        assert_eq!(extractions[0].extraction_class, "condition");
        assert_eq!(extractions[0].extraction_text, "diabetes");
    }

    #[test]
    fn test_parse_multiple_extractions_per_group() {
        let response = r#"{
  "extractions": [
    {
      "person": "Jane",
      "condition": "hypertension"
    }
  ]
}"#;

        let extractions = parse_response(response).unwrap();
        assert_eq!(extractions.len(), 2);
        assert!(extractions.iter().any(|e| e.extraction_class == "person"));
        assert!(extractions.iter().any(|e| e.extraction_class == "condition"));
    }

    #[test]
    fn test_parse_bare_array() {
        let response = r#"[{"medication": "aspirin"}]"#;
        let extractions = parse_response(response).unwrap();
        assert_eq!(extractions.len(), 1);
        assert_eq!(extractions[0].extraction_class, "medication");
    }

    #[test]
    fn test_parse_schema_style_response() {
        let response = r#"```json
{
  "document_type": "email",
  "main_topic": "job offer",
  "key_entities": ["John", "Acme Corp"],
  "action_required": "yes"
}
```"#;

        let extractions = parse_response(response).unwrap();
        assert_eq!(extractions.len(), 4);

        let doc_type = extractions.iter().find(|e| e.extraction_class == "document_type").unwrap();
        assert_eq!(doc_type.extraction_text, "email");

        let entities = extractions.iter().find(|e| e.extraction_class == "key_entities").unwrap();
        assert_eq!(entities.extraction_text, "John, Acme Corp");
    }
}
