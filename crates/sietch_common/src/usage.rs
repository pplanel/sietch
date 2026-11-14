use serde::{Deserialize, Serialize};

use crate::ModelId;

/// The tokens of one call, by how they are billed. The four counts are disjoint: their sum is
/// every token of the call.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// Input tokens neither read from nor written to the prompt cache.
    pub input_tokens: u64,
    /// Output tokens, reasoning included.
    pub output_tokens: u64,
    /// Input tokens read from the prompt cache.
    pub cache_read_tokens: u64,
    /// Input tokens written to the prompt cache.
    pub cache_write_tokens: u64,
}

/// What one model call consumed, and the reasoning it summarized.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallReport {
    /// The model that answered.
    pub model: ModelId,
    /// The tokens the call was billed for.
    pub usage: Usage,
    /// The whole summarized reasoning, empty when the model did not reason.
    pub reasoning: String,
}
