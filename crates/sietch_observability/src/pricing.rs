use std::{collections::HashMap, fmt};

use serde::{Deserialize, Serialize};
use sietch_common::{ModelId, Usage};

/// A token price, held exactly in micro-dollars per million tokens. Read from a decimal string of
/// dollars, such as `"0.30"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct UsdPerMillionTokens(u64);

const MICROS_PER_DOLLAR: u64 = 1_000_000;

impl UsdPerMillionTokens {
    /// The price `dollars` dollars per million tokens, a non-negative decimal with at most six
    /// decimal places.
    ///
    /// # Errors
    /// [`PriceError`] when `dollars` is not such a decimal, or is too large.
    pub fn parse(dollars: &str) -> Result<Self, PriceError> {
        let invalid = || PriceError(dollars.to_owned());
        let (whole, fraction) = dollars.split_once('.').unwrap_or((dollars, ""));
        let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        if whole.is_empty() || fraction.len() > 6 || !digits(whole) || !digits(fraction) {
            return Err(invalid());
        }
        let whole: u64 = whole.parse().map_err(|_| invalid())?;
        let fraction: u64 = format!("{fraction:0<6}").parse().map_err(|_| invalid())?;
        whole
            .checked_mul(MICROS_PER_DOLLAR)
            .and_then(|micros| micros.checked_add(fraction))
            .map(Self)
            .ok_or_else(invalid)
    }
}

impl TryFrom<String> for UsdPerMillionTokens {
    type Error = PriceError;

    fn try_from(dollars: String) -> Result<Self, Self::Error> {
        Self::parse(&dollars)
    }
}

/// A price that is not a non-negative decimal of dollars with at most six decimal places.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid price {0:?}: expected dollars per million tokens, such as \"0.30\"")]
pub struct PriceError(String);

/// What one model charges per million tokens of each kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct ModelPrice {
    /// Uncached input.
    pub input: UsdPerMillionTokens,
    /// Output, reasoning included.
    pub output: UsdPerMillionTokens,
    /// Input read from the prompt cache.
    pub cache_read: UsdPerMillionTokens,
    /// Input written to the prompt cache.
    pub cache_write: UsdPerMillionTokens,
}

impl ModelPrice {
    /// What `usage` costs at this price, or `None` if it overflows.
    pub(crate) fn cost(&self, usage: &Usage) -> Option<Cost> {
        // tokens × micro-dollars per million tokens = pico-dollars, so the sum is exact.
        [
            (usage.input_tokens, self.input),
            (usage.output_tokens, self.output),
            (usage.cache_read_tokens, self.cache_read),
            (usage.cache_write_tokens, self.cache_write),
        ]
        .into_iter()
        .try_fold(0_u64, |total, (tokens, price)| {
            total.checked_add(tokens.checked_mul(price.0)?)
        })
        .map(Cost)
    }
}

/// The price of each model the sietch may call.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct PriceTable(HashMap<ModelId, ModelPrice>);

impl PriceTable {
    /// A table with `price` for `model`, replacing any it had.
    #[must_use]
    pub fn with(mut self, model: ModelId, price: ModelPrice) -> Self {
        self.0.insert(model, price);
        self
    }

    /// Whether the table prices `model`.
    #[must_use]
    pub fn prices(&self, model: &ModelId) -> bool {
        self.0.contains_key(model)
    }

    /// The price of `model`, if the table has one.
    pub(crate) fn price(&self, model: &ModelId) -> Option<&ModelPrice> {
        self.0.get(model)
    }
}

/// An amount in US dollars, held exactly in pico-dollars.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Cost(u64);

impl Cost {
    /// This cost and `other` together.
    #[must_use]
    pub const fn plus(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

impl fmt::Display for Cost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const PICOS_PER_DOLLAR: u64 = 1_000_000_000_000;
        write!(
            f,
            "${}.{:012}",
            self.0 / PICOS_PER_DOLLAR,
            self.0 % PICOS_PER_DOLLAR
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn price(dollars: &str) -> UsdPerMillionTokens {
        UsdPerMillionTokens::parse(dollars).unwrap()
    }

    #[test]
    fn parses_decimal_dollars() {
        assert_eq!(price("5"), UsdPerMillionTokens(5_000_000));
        assert_eq!(price("0.30"), UsdPerMillionTokens(300_000));
        assert_eq!(price("18.75"), UsdPerMillionTokens(18_750_000));
        assert_eq!(price("0.000001"), UsdPerMillionTokens(1));
    }

    #[test]
    fn refuses_what_is_not_a_price() {
        for bad in ["", ".5", "-1", "1.0000001", "1e3", "one", "1.2.3", " 1"] {
            assert!(UsdPerMillionTokens::parse(bad).is_err(), "{bad:?} parsed");
        }
    }

    #[test]
    fn prices_each_kind_of_token() {
        let model = ModelId::parse("m").unwrap();
        let table = PriceTable::default().with(
            model.clone(),
            ModelPrice {
                input: price("5"),
                output: price("25"),
                cache_read: price("0.50"),
                cache_write: price("6.25"),
            },
        );
        let usage = Usage {
            input_tokens: 1_000,
            output_tokens: 2_000,
            cache_read_tokens: 10_000,
            cache_write_tokens: 4_000,
        };
        // 0.005 + 0.05 + 0.005 + 0.025 = $0.085
        let cost = table.price(&model).unwrap().cost(&usage).unwrap();
        assert_eq!(cost.to_string(), "$0.085000000000");
    }

    #[test]
    fn an_unknown_model_has_no_price() {
        assert!(
            PriceTable::default()
                .price(&ModelId::parse("m").unwrap())
                .is_none()
        );
    }

    #[test]
    fn deserializes_a_table_from_config() {
        let table: PriceTable = serde_json::from_str(
            r#"{"claude-opus-5-5": {"input": "5", "output": "25", "cache_read": "0.50", "cache_write": "6.25"}}"#,
        )
        .unwrap();
        assert!(table.prices(&ModelId::parse("claude-opus-5-5").unwrap()));
    }
}
