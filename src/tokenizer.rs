//! Regex-based tokenizer for text alignment.

use regex::Regex;
use std::sync::LazyLock;

/// Token pattern matching words, numbers, and punctuation.
/// Simplified from Python: `[^\W\d_]+|\d+|([^\w\s]|_)\1*`
/// Since Rust regex doesn't support backreferences, we match single punctuation
/// and merge repeated ones in post-processing.
static TOKEN_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    // [^\W\d_]+ matches word characters (letters) excluding digits and underscore
    // \d+ matches one or more digits
    // [^\w\s]|_ matches a single punctuation/symbol (including underscore)
    Regex::new(r"[^\W\d_]+|\d+|[^\w\s]|_").unwrap()
});

/// A token with its position in the original text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub index: usize,
    pub text: String,
    pub char_start: usize,
    pub char_end: usize,
}

impl Token {
    pub fn new(index: usize, text: String, char_start: usize, char_end: usize) -> Self {
        Self {
            index,
            text,
            char_start,
            char_end,
        }
    }

    /// Returns the lowercased version of the token text for comparison.
    pub fn text_lower(&self) -> String {
        self.text.to_lowercase()
    }
}

/// Tokenize text into a list of tokens with character positions.
/// Merges consecutive identical punctuation marks (e.g., "..." becomes one token).
pub fn tokenize(text: &str) -> Vec<Token> {
    let raw_tokens: Vec<_> = TOKEN_PATTERN
        .find_iter(text)
        .map(|m| (m.as_str().to_string(), m.start(), m.end()))
        .collect();

    let mut tokens = Vec::new();
    let mut i = 0;

    while i < raw_tokens.len() {
        let (token_text, start, mut end) = raw_tokens[i].clone();

        // Check if this is a punctuation character that might repeat
        if token_text.len() == 1 && !token_text.chars().next().unwrap().is_alphanumeric() {
            // Merge consecutive identical punctuation
            let punct_char = token_text.chars().next().unwrap();
            let mut merged_text = token_text.clone();

            while i + 1 < raw_tokens.len() {
                let (next_text, next_start, next_end) = &raw_tokens[i + 1];
                // Check if next token is same punctuation and adjacent
                if next_text.len() == 1
                    && next_text.chars().next() == Some(punct_char)
                    && *next_start == end
                {
                    merged_text.push(punct_char);
                    end = *next_end;
                    i += 1;
                } else {
                    break;
                }
            }

            tokens.push(Token::new(tokens.len(), merged_text, start, end));
        } else {
            tokens.push(Token::new(tokens.len(), token_text, start, end));
        }

        i += 1;
    }

    tokens
}

/// Tokenize text and return only lowercased token strings (for comparison).
pub fn tokenize_lowercase(text: &str) -> Vec<String> {
    TOKEN_PATTERN
        .find_iter(text)
        .map(|m| m.as_str().to_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tokenize_simple() {
        let tokens = tokenize("Hello world");
        assert_eq!(tokens.len(), 2);
        assert_eq!(tokens[0].text, "Hello");
        assert_eq!(tokens[0].char_start, 0);
        assert_eq!(tokens[0].char_end, 5);
        assert_eq!(tokens[1].text, "world");
        assert_eq!(tokens[1].char_start, 6);
        assert_eq!(tokens[1].char_end, 11);
    }

    #[test]
    fn test_tokenize_with_punctuation() {
        let tokens = tokenize("Hello, world!");
        assert_eq!(tokens.len(), 4);
        assert_eq!(tokens[0].text, "Hello");
        assert_eq!(tokens[1].text, ",");
        assert_eq!(tokens[2].text, "world");
        assert_eq!(tokens[3].text, "!");
    }

    #[test]
    fn test_tokenize_with_numbers() {
        let tokens = tokenize("Patient is 42 years old");
        assert_eq!(tokens.len(), 5);
        assert_eq!(tokens[2].text, "42");
    }

    #[test]
    fn test_tokenize_lowercase() {
        let tokens = tokenize_lowercase("Hello World");
        assert_eq!(tokens, vec!["hello", "world"]);
    }

    #[test]
    fn test_repeated_punctuation() {
        let tokens = tokenize("Wait... what??");
        assert_eq!(tokens.len(), 4);
        assert_eq!(tokens[1].text, "...");
        assert_eq!(tokens[3].text, "??");
    }
}
