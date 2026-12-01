//! AI chat domain policy.

const DEFAULT_TRIGGERS: [&str; 2] = ["ai", "assistant"];

/// A detected AI mention in a chat message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiMention {
    /// Mention trigger without the leading `@`.
    pub trigger: String,
}

/// AI response ready to be rendered as a chat message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiResponse {
    /// The response content.
    pub content: String,
    /// The agent name to display.
    pub agent_name: String,
    /// The model used.
    pub model: Option<String>,
}

impl AiResponse {
    /// Format the response as a chat message.
    pub fn to_chat_message(&self) -> String {
        format!("[{}]: {}", self.agent_name, self.content)
    }
}

pub fn default_triggers() -> Vec<String> {
    DEFAULT_TRIGGERS.iter().map(ToString::to_string).collect()
}

/// Detect if a message contains an AI mention.
///
/// Supports formats like `@ai`, `@AI`, and configured trigger names. Uses a word
/// boundary check to avoid false positives like `@airplane`.
pub fn detect_ai_mention(message: &str, triggers: &[String]) -> Option<AiMention> {
    for word in message.split_whitespace() {
        let lower_word = word.to_lowercase();
        for trigger in triggers {
            let trigger = trigger.to_lowercase();
            let pattern = format!("@{trigger}");
            if lower_word == pattern {
                return Some(AiMention { trigger });
            }
        }
    }

    None
}

/// Extract the prompt by removing configured AI mentions while preserving case.
pub fn extract_prompt(message: &str, triggers: &[String]) -> String {
    let patterns = triggers
        .iter()
        .map(|trigger| format!("@{}", trigger.to_lowercase()))
        .collect::<Vec<_>>();
    let mut cleaned = String::new();
    let mut last_end = 0;

    for (start, _) in message.match_indices('@') {
        if start < last_end {
            continue;
        }
        if let Some(len) = patterns
            .iter()
            .filter_map(|pattern| mention_end(&message[start..], pattern))
            .max()
        {
            cleaned.push_str(&message[last_end..start]);
            last_end = start + len;
        }
    }

    cleaned.push_str(&message[last_end..]);
    cleaned.trim().to_string()
}

fn mention_end(candidate: &str, folded_pattern: &str) -> Option<usize> {
    let mut folded_len = 0;
    for (offset, ch) in candidate.char_indices() {
        // Lowercasing can change byte lengths. Keep the end offset in the original text.
        folded_len += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
        if folded_len >= folded_pattern.len() {
            let end = offset + ch.len_utf8();
            return (folded_len == folded_pattern.len()
                && !candidate
                    .as_bytes()
                    .get(end)
                    .is_some_and(u8::is_ascii_alphanumeric)
                && candidate[..end].to_lowercase() == folded_pattern)
                .then_some(end);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_ai_mention() {
        let triggers = default_triggers();

        assert!(detect_ai_mention("@ai hello", &triggers).is_some());
        assert!(detect_ai_mention("@AI what's up", &triggers).is_some());
        assert!(detect_ai_mention("Hey @assistant help", &triggers).is_some());
        assert!(detect_ai_mention("@ASSISTANT please", &triggers).is_some());
        assert!(detect_ai_mention("hello @ai", &triggers).is_some());
        assert_eq!(
            detect_ai_mention("@Assistant Keep My Case @AI", &triggers),
            Some(AiMention {
                trigger: "assistant".to_string(),
            }),
        );
    }

    #[test]
    fn ignores_non_mentions() {
        let triggers = default_triggers();

        assert!(detect_ai_mention("hello world", &triggers).is_none());
        assert!(detect_ai_mention("email@test.com", &triggers).is_none());
        assert!(detect_ai_mention("someone@example.com", &triggers).is_none());
        assert!(detect_ai_mention("@airplane is flying", &triggers).is_none());
        assert!(detect_ai_mention("@aid is needed", &triggers).is_none());
        assert!(detect_ai_mention("@ailing health", &triggers).is_none());
        assert!(detect_ai_mention("@ai, hello", &triggers).is_none());
    }

    #[test]
    fn extracts_prompt() {
        let triggers = default_triggers();

        assert_eq!(extract_prompt("@ai hello", &triggers), "hello");
        assert_eq!(extract_prompt("hello @ai", &triggers), "hello");
        assert_eq!(extract_prompt("@AI what's up", &triggers), "what's up");
        assert_eq!(
            extract_prompt("Hey @assistant help me", &triggers),
            "Hey  help me"
        );
        assert_eq!(
            extract_prompt("Hello World @ai How Are You?", &triggers),
            "Hello World  How Are You?"
        );
        assert_eq!(
            extract_prompt("@airplane is cool @ai but this is removed", &triggers),
            "@airplane is cool  but this is removed"
        );
    }

    #[test]
    fn extracts_all_configured_mentions_and_preserves_prompt_text() {
        let mut triggers = default_triggers();
        for (message, prompt) in [
            ("@ai Keep My Case @assistant", "Keep My Case"),
            ("@Assistant Keep My Case @AI", "Keep My Case"),
            ("  @AI, Keep  My Case! @assistant.  ", ", Keep  My Case! ."),
            (
                "@airplane @Assistantship @Ai こんにちは Café",
                "@airplane @Assistantship  こんにちは Café",
            ),
        ] {
            assert_eq!(extract_prompt(message, &triggers), prompt);
        }

        triggers.push("Room-Guide".to_string());
        assert_eq!(
            detect_ai_mention("Bonjour @ROOM-guide @ai", &triggers),
            Some(AiMention {
                trigger: "room-guide".to_string()
            }),
        );
        assert_eq!(
            extract_prompt(" @ROOM-guide İstanbul 你好 @AI ", &triggers),
            "İstanbul 你好",
        );
        let custom = ["ÉCHO".to_string()];
        assert!(detect_ai_mention("Café @écho", &custom).is_some());
        assert_eq!(extract_prompt("Café @écho !", &custom), "Café  !");
    }

    #[test]
    fn matches_mention_case_and_order_without_matching_prefixes() {
        let triggers = default_triggers();
        let ai_spellings = ["@ai", "@AI", "@Ai"];
        let assistant_spellings = ["@assistant", "@ASSISTANT", "@Assistant"];
        let prompt = "Keep My Case @airplane @assistantship — Café";
        for (first, last, expected_trigger) in [
            (ai_spellings, assistant_spellings, "ai"),
            (assistant_spellings, ai_spellings, "assistant"),
        ] {
            for head in first {
                for tail in last {
                    let message = format!("{head} {prompt} {tail}");
                    assert_eq!(
                        detect_ai_mention(&message, &triggers)
                            .map(|mention| mention.trigger)
                            .as_deref(),
                        Some(expected_trigger),
                        "{message}",
                    );
                    assert_eq!(extract_prompt(&message, &triggers), prompt, "{message}");

                    let near_prefixes = format!("{head}plane {prompt} {tail}ship");
                    assert_eq!(detect_ai_mention(&near_prefixes, &triggers), None);
                    assert_eq!(extract_prompt(&near_prefixes, &triggers), near_prefixes);
                }
            }
        }
    }

    #[test]
    fn formats_ai_response_as_chat_message() {
        let response = AiResponse {
            content: "Hello! How can I help?".to_string(),
            agent_name: "ai".to_string(),
            model: Some("gpt-4o-mini".to_string()),
        };

        assert_eq!(response.to_chat_message(), "[ai]: Hello! How can I help?");
    }
}
