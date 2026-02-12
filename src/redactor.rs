//! Document redaction logic - extract entities and replace with placeholders.

use crate::client::OpenAIClient;
use crate::preset::RedactionPreset;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thiserror::Error;
use uuid::Uuid;

#[derive(Error, Debug)]
pub enum RedactionError {
    #[error("Failed to extract entities: {0}")]
    ExtractionFailed(String),
    #[error("Failed to parse LLM response: {0}")]
    ParseError(String),
    #[error("API error: {0}")]
    ApiError(#[from] crate::client::ClientError),
}

/// A single entity occurrence in the document
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityOccurrence {
    pub start: usize,
    pub end: usize,
}

/// Information about a redacted entity
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityInfo {
    /// Original text that was redacted
    pub original: String,
    /// All occurrences in the original document
    pub occurrences: Vec<EntityOccurrence>,
}

/// The entity map - maps placeholders to original values
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityMap {
    /// Unique document identifier
    pub document_id: String,
    /// Preset used for redaction
    pub preset: String,
    /// Map of placeholder -> original entity info
    pub entities: HashMap<String, EntityInfo>,
    /// Statistics
    pub stats: RedactionStats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedactionStats {
    pub total_entities: usize,
    pub total_redactions: usize,
}

/// Result of redaction
#[derive(Debug)]
pub struct RedactionResult {
    /// Redacted document text
    pub redacted_text: String,
    /// Entity map for rehydration
    pub entity_map: EntityMap,
}

/// Extracted entity from LLM response
#[derive(Debug, Deserialize)]
struct ExtractedEntity {
    #[serde(rename = "type")]
    entity_type: String,
    text: String,
}

#[derive(Debug, Deserialize)]
struct ExtractionResponse {
    entities: Vec<ExtractedEntity>,
}

/// Redact a document using a preset and LLM
pub async fn redact_document(
    document: &str,
    preset: &RedactionPreset,
    client: &OpenAIClient,
) -> Result<RedactionResult, RedactionError> {
    // Step 1: Extract entities using LLM
    let entities = extract_entities(document, preset, client).await?;

    // Step 2: Build entity map and generate placeholders
    let (entity_map, placeholder_map) = build_entity_map(document, &entities, preset);

    // Step 3: Replace entities with placeholders
    let redacted_text = apply_redactions(document, &placeholder_map);

    Ok(RedactionResult {
        redacted_text,
        entity_map,
    })
}

/// Extract entities from document using LLM
async fn extract_entities(
    document: &str,
    preset: &RedactionPreset,
    client: &OpenAIClient,
) -> Result<Vec<ExtractedEntity>, RedactionError> {
    let prompt = format!(
        "{}\n\nDocument:\n```\n{}\n```",
        preset.to_extraction_prompt(),
        document
    );

    let response = client.complete(&prompt).await?;

    // Parse response
    parse_extraction_response(&response)
}

/// Parse the LLM's extraction response
fn parse_extraction_response(response: &str) -> Result<Vec<ExtractedEntity>, RedactionError> {
    // Try to find JSON in code fences
    let fence_re = Regex::new(r"```(?:json)?\s*\n?([\s\S]*?)```").unwrap();

    let content = if let Some(captures) = fence_re.captures(response) {
        captures.get(1).map(|m| m.as_str()).unwrap_or(response)
    } else {
        response.trim()
    };

    // Parse JSON
    let parsed: ExtractionResponse = serde_json::from_str(content)
        .map_err(|e| RedactionError::ParseError(format!("JSON parse error: {}. Response: {}", e, content)))?;

    Ok(parsed.entities)
}

/// Build entity map and placeholder assignments
fn build_entity_map(
    document: &str,
    entities: &[ExtractedEntity],
    preset: &RedactionPreset,
) -> (EntityMap, HashMap<String, String>) {
    let mut entity_map = EntityMap {
        document_id: format!("doc_{}", &Uuid::new_v4().to_string()[..8]),
        preset: preset.name.clone(),
        entities: HashMap::new(),
        stats: RedactionStats {
            total_entities: 0,
            total_redactions: 0,
        },
    };

    // Track placeholder indices per entity type
    let mut type_indices: HashMap<String, usize> = HashMap::new();
    // Map original text -> placeholder
    let mut text_to_placeholder: HashMap<String, String> = HashMap::new();
    // Map placeholder -> original text (for replacing)
    let mut placeholder_map: HashMap<String, String> = HashMap::new();

    for entity in entities {
        let entity_type = entity.entity_type.to_uppercase();
        let original_text = entity.text.clone();

        // Check if we already have a placeholder for this exact text
        let placeholder = if let Some(existing) = text_to_placeholder.get(&original_text) {
            existing.clone()
        } else {
            // Generate new placeholder
            let index = type_indices.entry(entity_type.clone()).or_insert(0);
            let placeholder = RedactionPreset::generate_placeholder(&entity_type, *index);
            *index += 1;

            text_to_placeholder.insert(original_text.clone(), placeholder.clone());
            entity_map.stats.total_entities += 1;

            placeholder
        };

        // Find all occurrences of this text in the document
        let occurrences = find_occurrences(document, &original_text);
        entity_map.stats.total_redactions += occurrences.len();

        // Store in entity map
        entity_map.entities.insert(
            placeholder.clone(),
            EntityInfo {
                original: original_text.clone(),
                occurrences,
            },
        );

        placeholder_map.insert(original_text, placeholder);
    }

    (entity_map, placeholder_map)
}

/// Find all occurrences of a text in the document
fn find_occurrences(document: &str, text: &str) -> Vec<EntityOccurrence> {
    let mut occurrences = Vec::new();
    let text_lower = text.to_lowercase();
    let doc_lower = document.to_lowercase();

    let mut start = 0;
    while let Some(pos) = doc_lower[start..].find(&text_lower) {
        let abs_pos = start + pos;
        occurrences.push(EntityOccurrence {
            start: abs_pos,
            end: abs_pos + text.len(),
        });
        start = abs_pos + 1;
    }

    occurrences
}

/// Apply redactions to document
fn apply_redactions(document: &str, placeholder_map: &HashMap<String, String>) -> String {
    let mut result = document.to_string();

    // Sort by length descending to handle overlapping matches correctly
    let mut replacements: Vec<_> = placeholder_map.iter().collect();
    replacements.sort_by(|a, b| b.0.len().cmp(&a.0.len()));

    for (original, placeholder) in replacements {
        // Case-insensitive replacement
        let re = Regex::new(&format!(r"(?i){}", regex::escape(original))).unwrap();
        result = re.replace_all(&result, placeholder.as_str()).to_string();
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_occurrences() {
        let doc = "Acme Corp sued TechStart. Acme Corp claims damages.";
        let occurrences = find_occurrences(doc, "Acme Corp");
        assert_eq!(occurrences.len(), 2);
        assert_eq!(occurrences[0].start, 0);
        assert_eq!(occurrences[1].start, 26);
    }

    #[test]
    fn test_apply_redactions() {
        let doc = "Acme Corp sued TechStart Inc for $5 million.";
        let mut map = HashMap::new();
        map.insert("Acme Corp".to_string(), "PARTY_A".to_string());
        map.insert("TechStart Inc".to_string(), "PARTY_B".to_string());
        map.insert("$5 million".to_string(), "AMOUNT_A".to_string());

        let redacted = apply_redactions(doc, &map);
        assert!(redacted.contains("PARTY_A"));
        assert!(redacted.contains("PARTY_B"));
        assert!(redacted.contains("AMOUNT_A"));
        assert!(!redacted.contains("Acme"));
    }

    #[test]
    fn test_parse_extraction_response() {
        let response = r#"```json
{
  "entities": [
    {"type": "PARTY", "text": "Acme Corp"},
    {"type": "AMOUNT", "text": "$5 million"}
  ]
}
```"#;

        let entities = parse_extraction_response(response).unwrap();
        assert_eq!(entities.len(), 2);
        assert_eq!(entities[0].entity_type, "PARTY");
        assert_eq!(entities[0].text, "Acme Corp");
    }
}
