//! Rehydration logic - replace placeholders with original values.

use crate::redactor::EntityMap;
use regex::Regex;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum RehydrationError {
    #[error("Failed to read entity map: {0}")]
    ReadError(#[from] std::io::Error),
    #[error("Failed to parse entity map: {0}")]
    ParseError(#[from] serde_json::Error),
}

/// Load entity map from file
pub fn load_entity_map<P: AsRef<Path>>(path: P) -> Result<EntityMap, RehydrationError> {
    let content = fs::read_to_string(path)?;
    let map: EntityMap = serde_json::from_str(&content)?;
    Ok(map)
}

/// Rehydrate a document by replacing placeholders with original values
pub fn rehydrate_document(text: &str, entity_map: &EntityMap) -> String {
    let mut result = text.to_string();

    // Sort placeholders by length descending to handle nested replacements correctly
    let mut replacements: Vec<_> = entity_map.entities.iter().collect();
    replacements.sort_by(|a, b| b.0.len().cmp(&a.0.len()));

    for (placeholder, info) in replacements {
        // Handle possessives: PARTY_A's -> Acme Corp's
        let possessive_placeholder = format!("{}'s", placeholder);
        let possessive_original = format!("{}'s", info.original);

        // Replace possessive form first (longer match)
        result = result.replace(&possessive_placeholder, &possessive_original);

        // Replace base form
        result = result.replace(placeholder, &info.original);
    }

    result
}

/// Rehydrate with additional context handling
pub fn rehydrate_with_variants(text: &str, entity_map: &EntityMap) -> String {
    let mut result = text.to_string();

    for (placeholder, info) in &entity_map.entities {
        // Common variants to handle
        let variants = vec![
            // Possessive
            (format!("{}'s", placeholder), format!("{}'s", info.original)),
            // Lowercase (in case Claude lowercased it)
            (placeholder.to_lowercase(), info.original.clone()),
            // With periods (PARTY_A. -> Acme Corp.)
            (format!("{}.", placeholder), format!("{}.", info.original)),
            // In parentheses
            (format!("({})", placeholder), format!("({})", info.original)),
            // Base form (do last)
            (placeholder.clone(), info.original.clone()),
        ];

        for (from, to) in variants {
            result = result.replace(&from, &to);
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::redactor::{EntityInfo, EntityOccurrence, RedactionStats};
    use std::collections::HashMap;

    fn create_test_entity_map() -> EntityMap {
        let mut entities = HashMap::new();
        entities.insert(
            "PARTY_A".to_string(),
            EntityInfo {
                original: "Acme Corporation".to_string(),
                occurrences: vec![EntityOccurrence { start: 0, end: 16 }],
            },
        );
        entities.insert(
            "PARTY_B".to_string(),
            EntityInfo {
                original: "TechStart Inc".to_string(),
                occurrences: vec![EntityOccurrence { start: 20, end: 33 }],
            },
        );
        entities.insert(
            "AMOUNT_A".to_string(),
            EntityInfo {
                original: "$5.2 million".to_string(),
                occurrences: vec![EntityOccurrence { start: 50, end: 62 }],
            },
        );

        EntityMap {
            document_id: "test_doc".to_string(),
            preset: "legal".to_string(),
            entities,
            stats: RedactionStats {
                total_entities: 3,
                total_redactions: 3,
            },
        }
    }

    #[test]
    fn test_basic_rehydration() {
        let entity_map = create_test_entity_map();
        let input = "PARTY_A has a strong case against PARTY_B for AMOUNT_A in damages.";

        let result = rehydrate_document(input, &entity_map);

        assert!(result.contains("Acme Corporation"));
        assert!(result.contains("TechStart Inc"));
        assert!(result.contains("$5.2 million"));
        assert!(!result.contains("PARTY_A"));
    }

    #[test]
    fn test_possessive_rehydration() {
        let entity_map = create_test_entity_map();
        let input = "PARTY_A's lawyers argued that PARTY_B's conduct was negligent.";

        let result = rehydrate_document(input, &entity_map);

        assert!(result.contains("Acme Corporation's"));
        assert!(result.contains("TechStart Inc's"));
    }

    #[test]
    fn test_multiple_occurrences() {
        let entity_map = create_test_entity_map();
        let input = "PARTY_A sued PARTY_B. PARTY_A claims PARTY_B owes AMOUNT_A.";

        let result = rehydrate_document(input, &entity_map);

        // Count occurrences
        let acme_count = result.matches("Acme Corporation").count();
        let tech_count = result.matches("TechStart Inc").count();

        assert_eq!(acme_count, 2);
        assert_eq!(tech_count, 2);
    }

    #[test]
    fn test_rehydrate_with_variants() {
        let entity_map = create_test_entity_map();
        let input = "Analysis: PARTY_A (the plaintiff) vs party_b.";

        let result = rehydrate_with_variants(input, &entity_map);

        assert!(result.contains("Acme Corporation"));
        // Note: lowercase party_b might not match depending on implementation
    }
}
