//! Core data types for langextract.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// Character interval representing a span in the source text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CharInterval {
    pub start_pos: usize,
    pub end_pos: usize,
}

impl CharInterval {
    pub fn new(start_pos: usize, end_pos: usize) -> Self {
        Self { start_pos, end_pos }
    }
}

/// Alignment status indicating how well an extraction matched the source text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AlignmentStatus {
    MatchExact,
    MatchLesser,
}

/// A single extracted entity from the source text.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Extraction {
    pub extraction_class: String,
    pub extraction_text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub char_interval: Option<CharInterval>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alignment_status: Option<AlignmentStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extraction_index: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_index: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attributes: Option<HashMap<String, serde_json::Value>>,
}

#[allow(dead_code)]
impl Extraction {
    pub fn new(extraction_class: String, extraction_text: String) -> Self {
        Self {
            extraction_class,
            extraction_text,
            char_interval: None,
            alignment_status: None,
            extraction_index: None,
            group_index: None,
            attributes: None,
        }
    }

    pub fn with_attributes(mut self, attributes: HashMap<String, serde_json::Value>) -> Self {
        self.attributes = Some(attributes);
        self
    }

    pub fn with_index(mut self, index: i32) -> Self {
        self.extraction_index = Some(index);
        self
    }

    pub fn with_group_index(mut self, group_index: i32) -> Self {
        self.group_index = Some(group_index);
        self
    }
}

/// An annotated document containing the source text and extracted entities.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnnotatedDocument {
    pub document_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub extractions: Vec<Extraction>,
}

impl AnnotatedDocument {
    pub fn new(text: Option<String>, extractions: Vec<Extraction>) -> Self {
        Self {
            document_id: format!("doc_{}", &Uuid::new_v4().to_string()[..8]),
            text,
            extractions,
        }
    }

    pub fn with_id(mut self, id: String) -> Self {
        self.document_id = id;
        self
    }
}

/// Example data for few-shot prompting.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExampleData {
    pub text: String,
    pub extractions: Vec<ExampleExtraction>,
}

/// Simplified extraction for examples (no alignment info needed).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExampleExtraction {
    pub extraction_class: String,
    pub extraction_text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attributes: Option<HashMap<String, serde_json::Value>>,
}

impl ExampleExtraction {
    pub fn new(extraction_class: String, extraction_text: String) -> Self {
        Self {
            extraction_class,
            extraction_text,
            attributes: None,
        }
    }

    pub fn with_attributes(mut self, attributes: HashMap<String, serde_json::Value>) -> Self {
        self.attributes = Some(attributes);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extraction_serialization() {
        let extraction = Extraction::new("person".to_string(), "John Smith".to_string());
        let json = serde_json::to_string(&extraction).unwrap();
        assert!(json.contains("\"extraction_class\":\"person\""));
        assert!(json.contains("\"extraction_text\":\"John Smith\""));
        // Optional fields should not appear when None
        assert!(!json.contains("char_interval"));
    }

    #[test]
    fn test_annotated_document() {
        let doc = AnnotatedDocument::new(
            Some("Test text".to_string()),
            vec![Extraction::new("test".to_string(), "value".to_string())],
        );
        assert!(doc.document_id.starts_with("doc_"));
        assert_eq!(doc.extractions.len(), 1);
    }
}
