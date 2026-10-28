use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sietch_common::{AgentId, QueryId, SessionId, Timestamp};
use sietch_model::{CallReport, ModelId, Usage};

use crate::{Cost, Ledger, LedgerError, PriceTable};

/// What one model call consumed and reasoned, priced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallRecord {
    /// The query the call answered.
    pub query: QueryId,
    /// The agent that answered it.
    pub agent: AgentId,
    /// The session the query was a turn of, if it was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
    /// When the call ended.
    pub at: Timestamp,
    /// The model that answered.
    pub model: ModelId,
    /// The tokens the call was billed for.
    pub usage: Usage,
    /// What those tokens cost.
    pub cost: Cost,
    /// The summarized reasoning.
    pub reasoning: String,
}

/// Prices each model call and appends it to the ledger.
#[derive(Debug, Clone)]
pub struct Observability {
    prices: PriceTable,
    ledger: Arc<dyn Ledger>,
}

impl Observability {
    /// Observability pricing with `prices` and recording into `ledger`.
    #[must_use]
    pub fn new(prices: PriceTable, ledger: Arc<dyn Ledger>) -> Self {
        Self { prices, ledger }
    }

    /// Price the call `report` describes, made for `query` (a turn of `session`, if any) and
    /// ended `at`, and append it to the ledger. Returns what was recorded.
    ///
    /// # Errors
    /// [`ObservabilityError`] when the model has no price, the cost overflows, or the ledger
    /// refuses the record.
    pub async fn record(
        &self,
        agent: AgentId,
        query: QueryId,
        session: Option<SessionId>,
        at: Timestamp,
        report: CallReport,
    ) -> Result<CallRecord, ObservabilityError> {
        let cost = self
            .prices
            .price(&report.model)
            .ok_or_else(|| ObservabilityError::UnpricedModel(report.model.clone()))?
            .cost(&report.usage)
            .ok_or(ObservabilityError::CostOverflow)?;
        let record = CallRecord {
            query,
            agent,
            session,
            at,
            model: report.model,
            usage: report.usage,
            cost,
            reasoning: report.reasoning,
        };
        self.ledger.append(record.clone()).await?;
        Ok(record)
    }
}

/// Why a call could not be recorded.
#[derive(Debug, thiserror::Error)]
pub enum ObservabilityError {
    /// The price table has no price for the model that answered.
    #[error("no price for model {0}")]
    UnpricedModel(ModelId),
    /// The call's cost does not fit the ledger's amount.
    #[error("the call's cost overflows")]
    CostOverflow,
    /// The ledger refused the record.
    #[error("could not append the call to the ledger")]
    Ledger(#[from] LedgerError),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InMemoryLedger, ModelPrice, UsdPerMillionTokens};

    fn model() -> ModelId {
        ModelId::parse("claude-opus-5-5").unwrap()
    }

    fn prices() -> PriceTable {
        let price = |dollars| UsdPerMillionTokens::parse(dollars).unwrap();
        PriceTable::default().with(
            model(),
            ModelPrice {
                input: price("5"),
                output: price("25"),
                cache_read: price("0.50"),
                cache_write: price("6.25"),
            },
        )
    }

    fn report(model: ModelId) -> CallReport {
        CallReport {
            model,
            usage: Usage {
                input_tokens: 1_000_000,
                output_tokens: 0,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            },
            reasoning: "thought about it".into(),
        }
    }

    #[tokio::test]
    async fn records_the_priced_call_in_the_ledger() {
        let ledger = Arc::new(InMemoryLedger::default());
        let observability = Observability::new(prices(), ledger.clone());
        let query = QueryId::random();
        let at = Timestamp::from_unix_millis(42);

        let record = observability
            .record(AgentId::Liet, query, None, at, report(model()))
            .await
            .unwrap();

        assert_eq!(record.cost.to_string(), "$5.000000000000");
        assert_eq!(record.reasoning, "thought about it");
        assert_eq!(
            (record.query, record.agent, record.at),
            (query, AgentId::Liet, at)
        );
        assert_eq!(ledger.records(), vec![record]);
    }

    #[tokio::test]
    async fn refuses_a_model_without_a_price() {
        let ledger = Arc::new(InMemoryLedger::default());
        let observability = Observability::new(prices(), ledger.clone());
        let other = ModelId::parse("other").unwrap();

        let result = observability
            .record(
                AgentId::Liet,
                QueryId::random(),
                None,
                Timestamp::from_unix_millis(0),
                report(other),
            )
            .await;

        assert!(matches!(result, Err(ObservabilityError::UnpricedModel(_))));
        assert_eq!(ledger.records(), vec![]);
    }
}
