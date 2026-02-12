//! Few-shot prompt building for LLM extraction.

use crate::data::{ExampleData, ExampleExtraction};
use serde_json::{json, Map, Value};

const ATTRIBUTE_SUFFIX: &str = "_attributes";

/// Build a few-shot prompt for extraction.
pub struct PromptBuilder {
    description: String,
    examples: Vec<ExampleData>,
}

#[allow(dead_code)]
impl PromptBuilder {
    pub fn new(description: String) -> Self {
        Self {
            description,
            examples: Vec::new(),
        }
    }

    pub fn with_examples(mut self, examples: Vec<ExampleData>) -> Self {
        self.examples = examples;
        self
    }

    pub fn add_example(&mut self, example: ExampleData) {
        self.examples.push(example);
    }

    /// Build the complete prompt for the given input text.
    pub fn build(&self, input_text: &str) -> String {
        let mut prompt = self.description.clone();
        prompt.push_str("\n\n");

        // Add examples
        for example in &self.examples {
            prompt.push_str(&format!("Q: {}\n", example.text));
            prompt.push_str("A: ```json\n");
            prompt.push_str(&format_extractions(&example.extractions));
            prompt.push_str("\n```\n\n");
        }

        // Add the actual question
        prompt.push_str(&format!("Q: {}\nA:", input_text));

        prompt
    }
}

/// Format extractions as JSON for the prompt.
fn format_extractions(extractions: &[ExampleExtraction]) -> String {
    let extraction_items: Vec<Value> = extractions
        .iter()
        .map(|e| {
            let mut obj = Map::new();
            obj.insert(e.extraction_class.clone(), Value::String(e.extraction_text.clone()));

            if let Some(attrs) = &e.attributes {
                let attr_key = format!("{}{}", e.extraction_class, ATTRIBUTE_SUFFIX);
                obj.insert(attr_key, json!(attrs));
            }

            Value::Object(obj)
        })
        .collect();

    let wrapper = json!({
        "extractions": extraction_items
    });

    serde_json::to_string_pretty(&wrapper).unwrap_or_else(|_| "{}".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn test_prompt_builder() {
        let builder = PromptBuilder::new("Extract entities from text.".to_string())
            .with_examples(vec![ExampleData {
                text: "John has diabetes.".to_string(),
                extractions: vec![
                    ExampleExtraction::new("person".to_string(), "John".to_string()),
                    ExampleExtraction::new("condition".to_string(), "diabetes".to_string()),
                ],
            }]);

        let prompt = builder.build("Jane has hypertension.");

        assert!(prompt.contains("Extract entities from text."));
        assert!(prompt.contains("Q: John has diabetes."));
        assert!(prompt.contains("\"person\": \"John\""));
        assert!(prompt.contains("Q: Jane has hypertension."));
        assert!(prompt.ends_with("A:"));
    }

    #[test]
    fn test_format_extractions_with_attributes() {
        let mut attrs = HashMap::new();
        attrs.insert("severity".to_string(), serde_json::json!("mild"));

        let extractions = vec![
            ExampleExtraction::new("condition".to_string(), "headache".to_string())
                .with_attributes(attrs),
        ];

        let json = format_extractions(&extractions);
        assert!(json.contains("\"condition\": \"headache\""));
        assert!(json.contains("\"condition_attributes\""));
        assert!(json.contains("\"severity\": \"mild\""));
    }
}
