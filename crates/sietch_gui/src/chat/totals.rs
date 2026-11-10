//! What a session has used so far, summed from the model calls of its turns: the footer under the
//! composer reads it.

use sietch_common::ModelId;
use sietch_observability::{CallRecord, Cost};

/// The sum of the model calls seen so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Totals {
    cost: Cost,
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
    model: Option<ModelId>,
    /// The input side of the latest call: what the model had in its context.
    context_tokens: u64,
    calls: usize,
}

impl Totals {
    /// Totals with nothing in them.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add one model call.
    pub fn record(&mut self, call: &CallRecord) {
        let usage = &call.usage;
        self.cost = self.cost.plus(call.cost);
        self.input_tokens = self.input_tokens.saturating_add(usage.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(usage.output_tokens);
        self.cache_read_tokens = self
            .cache_read_tokens
            .saturating_add(usage.cache_read_tokens);
        self.cache_write_tokens = self
            .cache_write_tokens
            .saturating_add(usage.cache_write_tokens);
        self.context_tokens = usage
            .input_tokens
            .saturating_add(usage.cache_read_tokens)
            .saturating_add(usage.cache_write_tokens);
        self.model = Some(call.model.clone());
        self.calls += 1;
    }

    /// How many model calls it holds.
    #[must_use]
    pub const fn calls(&self) -> usize {
        self.calls
    }

    /// What the calls cost together.
    #[must_use]
    pub const fn cost(&self) -> Cost {
        self.cost
    }

    /// The model of the latest call, `None` before the first.
    #[must_use]
    pub const fn model(&self) -> Option<&ModelId> {
        self.model.as_ref()
    }

    /// Output tokens, together.
    #[must_use]
    pub const fn output_tokens(&self) -> u64 {
        self.output_tokens
    }

    /// The tokens the latest call had in its context: input, cache reads and cache writes.
    #[must_use]
    pub const fn context_tokens(&self) -> u64 {
        self.context_tokens
    }

    /// The share of input tokens that came from the prompt cache, as a whole percent:
    /// `cache_read / (input + cache_read + cache_write)`. `None` before any input.
    #[must_use]
    pub fn cache_hit_percent(&self) -> Option<u64> {
        let total = u128::from(self.input_tokens)
            + u128::from(self.cache_read_tokens)
            + u128::from(self.cache_write_tokens);
        if total == 0 {
            return None;
        }
        let percent = u128::from(self.cache_read_tokens) * 100 / total;
        Some(u64::try_from(percent).unwrap_or(100))
    }

    /// How full a context window of `window` tokens is, as a whole percent, at most 100. `None`
    /// before the first call or for an empty window.
    #[must_use]
    pub fn context_percent(&self, window: u64) -> Option<u64> {
        if self.calls == 0 || window == 0 {
            return None;
        }
        let percent = u128::from(self.context_tokens) * 100 / u128::from(window);
        Some(u64::try_from(percent).map_or(100, |percent| percent.min(100)))
    }
}

/// A cost in the shortest form that still says something: "$0.015", and "<$0.001" for a call that
/// cost something but less than that.
#[must_use]
pub fn cost_text(cost: Cost) -> String {
    // `Cost` displays as dollars and twelve decimals ("$0.085000000000"); the fraction is cut,
    // not rounded, to three places.
    let text = cost.to_string();
    let Some((dollars, fraction)) = text.split_once('.') else {
        return text;
    };
    let shown: String = fraction.chars().take(3).collect();
    if dollars == "$0" && shown == "000" && fraction.chars().any(|digit| digit != '0') {
        return "<$0.001".to_owned();
    }
    format!("{dollars}.{shown}")
}

#[cfg(test)]
mod tests {
    use sietch_common::{AgentId, QueryId, Timestamp, Usage};

    use super::*;

    fn call(model: &str, usage: Usage, pico: &str) -> CallRecord {
        CallRecord {
            query: QueryId::random(),
            agent: AgentId::Liet,
            session: None,
            at: Timestamp::from_unix_millis(0),
            model: ModelId::parse(model).expect("a model id"),
            usage,
            cost: serde_json::from_str(pico).expect("a cost"),
            reasoning: String::new(),
        }
    }

    fn usage(input: u64, output: u64, read: u64, write: u64) -> Usage {
        Usage {
            input_tokens: input,
            output_tokens: output,
            cache_read_tokens: read,
            cache_write_tokens: write,
        }
    }

    #[test]
    fn nothing_is_known_before_the_first_call() {
        let totals = Totals::new();
        assert_eq!(totals.calls(), 0);
        assert_eq!(totals.model(), None);
        assert_eq!(totals.cache_hit_percent(), None);
        assert_eq!(totals.context_percent(1_000_000), None);
        assert_eq!(cost_text(totals.cost()), "$0.000");
    }

    #[test]
    fn calls_add_up_and_the_latest_model_and_context_win() {
        let mut totals = Totals::new();
        totals.record(&call("model-a", usage(1_000, 100, 0, 3_000), "10000000000"));
        totals.record(&call("model-b", usage(200, 50, 7_800, 0), "5000000000"));

        assert_eq!(totals.calls(), 2);
        assert_eq!(totals.cost().to_string(), "$0.015000000000");
        assert_eq!(totals.output_tokens(), 150);
        assert_eq!(totals.model().map(ModelId::as_str), Some("model-b"));
        assert_eq!(totals.context_tokens(), 8_000);
    }

    #[test]
    fn the_cache_hit_rate_is_reads_over_all_input() {
        let mut totals = Totals::new();
        totals.record(&call("m", usage(1_000, 0, 0, 3_000), "0"));
        assert_eq!(totals.cache_hit_percent(), Some(0));
        totals.record(&call("m", usage(1_000, 0, 8_000, 0), "0"));
        // 8000 / (2000 + 8000 + 3000)
        assert_eq!(totals.cache_hit_percent(), Some(61));
    }

    #[test]
    fn the_context_percent_is_capped_at_a_full_window() {
        let mut totals = Totals::new();
        totals.record(&call("m", usage(10_000, 0, 10_000, 0), "0"));
        assert_eq!(totals.context_percent(1_000_000), Some(2));
        assert_eq!(totals.context_percent(10_000), Some(100));
        assert_eq!(totals.context_percent(0), None);
    }

    #[test]
    fn a_cost_is_cut_to_three_decimals_and_a_tiny_one_is_said() {
        let cost = |pico: &str| serde_json::from_str::<Cost>(pico).expect("a cost");
        assert_eq!(cost_text(cost("15000000000")), "$0.015");
        assert_eq!(cost_text(cost("1234000000000")), "$1.234");
        assert_eq!(cost_text(cost("400000000")), "<$0.001");
        assert_eq!(cost_text(cost("0")), "$0.000");
    }
}
