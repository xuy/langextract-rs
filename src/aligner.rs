//! Text alignment for mapping extractions to source positions.

use crate::data::{AlignmentStatus, CharInterval, Extraction};
use crate::tokenizer::{tokenize, tokenize_lowercase, Token};

/// Align extractions to their positions in the source text.
pub fn align_extractions(source_text: &str, extractions: &mut [Extraction]) {
    let source_tokens = tokenize(source_text);
    let source_tokens_lower: Vec<String> = source_tokens.iter().map(|t| t.text_lower()).collect();

    for extraction in extractions.iter_mut() {
        align_single_extraction(&source_tokens, &source_tokens_lower, extraction);
    }
}

/// Align a single extraction to the source text.
fn align_single_extraction(
    source_tokens: &[Token],
    source_tokens_lower: &[String],
    extraction: &mut Extraction,
) {
    let extraction_tokens_lower = tokenize_lowercase(&extraction.extraction_text);

    if extraction_tokens_lower.is_empty() {
        return;
    }

    // Find matching blocks using a simple LCS-based approach
    if let Some((start_idx, matched_len)) =
        find_best_match(source_tokens_lower, &extraction_tokens_lower)
    {
        let end_idx = start_idx + matched_len;

        // Set character interval from token positions
        let start_token = &source_tokens[start_idx];
        let end_token = &source_tokens[end_idx - 1];

        extraction.char_interval = Some(CharInterval::new(
            start_token.char_start,
            end_token.char_end,
        ));

        // Determine alignment status
        if matched_len == extraction_tokens_lower.len() {
            extraction.alignment_status = Some(AlignmentStatus::MatchExact);
        } else if matched_len > 0 {
            extraction.alignment_status = Some(AlignmentStatus::MatchLesser);
        }
    }
}

/// Find the best matching window in source for the extraction tokens.
/// Returns (start_index, match_length) or None if no match found.
fn find_best_match(source_tokens: &[String], extraction_tokens: &[String]) -> Option<(usize, usize)> {
    if extraction_tokens.is_empty() || source_tokens.is_empty() {
        return None;
    }

    let extraction_len = extraction_tokens.len();
    let mut best_match: Option<(usize, usize)> = None;
    let mut best_score = 0;

    // Scan through source looking for matching sequences
    for window_start in 0..source_tokens.len() {
        // Try to match as many tokens as possible starting from window_start
        let _max_possible = (source_tokens.len() - window_start).min(extraction_len);

        let mut matched = 0;
        let mut extraction_idx = 0;
        let mut source_idx = window_start;

        // Greedy matching: try to match extraction tokens in order
        while extraction_idx < extraction_len && source_idx < source_tokens.len() {
            if source_tokens[source_idx] == extraction_tokens[extraction_idx] {
                matched += 1;
                extraction_idx += 1;
            }
            source_idx += 1;

            // Stop if we've gone too far without matching
            if source_idx - window_start > extraction_len + 2 && matched < extraction_len / 2 {
                break;
            }
        }

        // Check if this is the best match so far
        if matched > best_score && matched > 0 {
            best_score = matched;
            // Calculate actual window size used
            let _window_end = window_start + matched.max(1);
            best_match = Some((window_start, matched));

            // Perfect match found
            if matched == extraction_len {
                break;
            }
        }
    }

    // Also try contiguous matching (exact subsequence)
    for window_start in 0..=source_tokens.len().saturating_sub(extraction_len) {
        let window = &source_tokens[window_start..window_start + extraction_len];
        if window == extraction_tokens {
            return Some((window_start, extraction_len));
        }
    }

    best_match
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_align_exact_match() {
        let source = "Patient John Smith has diabetes.";
        let mut extractions = vec![
            Extraction::new("person".to_string(), "John Smith".to_string()),
        ];

        align_extractions(source, &mut extractions);

        assert!(extractions[0].char_interval.is_some());
        let interval = extractions[0].char_interval.as_ref().unwrap();
        assert_eq!(&source[interval.start_pos..interval.end_pos], "John Smith");
        assert_eq!(extractions[0].alignment_status, Some(AlignmentStatus::MatchExact));
    }

    #[test]
    fn test_align_multiple_extractions() {
        let source = "Jane Doe was diagnosed with hypertension and diabetes.";
        let mut extractions = vec![
            Extraction::new("person".to_string(), "Jane Doe".to_string()),
            Extraction::new("condition".to_string(), "hypertension".to_string()),
            Extraction::new("condition".to_string(), "diabetes".to_string()),
        ];

        align_extractions(source, &mut extractions);

        for extraction in &extractions {
            assert!(extraction.char_interval.is_some());
            assert_eq!(extraction.alignment_status, Some(AlignmentStatus::MatchExact));
        }
    }

    #[test]
    fn test_align_case_insensitive() {
        let source = "JOHN SMITH has a condition.";
        let mut extractions = vec![
            Extraction::new("person".to_string(), "john smith".to_string()),
        ];

        align_extractions(source, &mut extractions);

        assert!(extractions[0].char_interval.is_some());
        let interval = extractions[0].char_interval.as_ref().unwrap();
        assert_eq!(&source[interval.start_pos..interval.end_pos], "JOHN SMITH");
    }

    #[test]
    fn test_align_no_match() {
        let source = "This text has no matching entities.";
        let mut extractions = vec![
            Extraction::new("person".to_string(), "John Smith".to_string()),
        ];

        align_extractions(source, &mut extractions);

        assert!(extractions[0].char_interval.is_none());
        assert!(extractions[0].alignment_status.is_none());
    }

    #[test]
    fn test_find_best_match_exact() {
        let source = vec!["john".to_string(), "smith".to_string(), "has".to_string()];
        let extraction = vec!["john".to_string(), "smith".to_string()];

        let result = find_best_match(&source, &extraction);
        assert_eq!(result, Some((0, 2)));
    }

    #[test]
    fn test_find_best_match_middle() {
        let source = vec!["patient".to_string(), "john".to_string(), "smith".to_string(), "is".to_string()];
        let extraction = vec!["john".to_string(), "smith".to_string()];

        let result = find_best_match(&source, &extraction);
        assert_eq!(result, Some((1, 2)));
    }
}
