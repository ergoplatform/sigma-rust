//! Code to implement `TokenAmount` JSON encoding

use core::convert::TryFrom;

use alloc::string::String;

use crate::chain::token::TokenAmount;

/// Helper struct to serialize/deserialize `TokenAmount`.
///
/// We use `serde_json::Number` below due to a known `serde_json` bug described here:
/// <https://github.com/serde-rs/json/issues/740>. Basically we can't deserialise any integer types
/// directly within untagged enums when the `arbitrary_precision` feature is used. The workaround is
/// to deserialize as `serde_json::Number` first, then manually convert the type.
///
/// Tries to decode as `BigInt` first, then fallback to string. Encodes as `BigInt` always.
/// see details - <https://docs.rs/serde_with/1.9.4/serde_with/struct.PickFirst.html>
#[cfg(feature = "json")]
#[serde_with::serde_as]
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct TokenAmountJson(
    #[serde_as(as = "serde_with::PickFirst<(_, serde_with::DisplayFromStr)>")] serde_json::Number,
);

impl TryFrom<TokenAmountJson> for TokenAmount {
    type Error = String;

    fn try_from(value: TokenAmountJson) -> Result<Self, Self::Error> {
        if let Some(n) = value.0.as_u64() {
            TokenAmount::try_from(n).map_err(|_| {
                format!(
                    "token amount {n} is outside {}..={}",
                    TokenAmount::MIN_RAW,
                    TokenAmount::MAX_RAW
                )
            })
        } else {
            Err(String::from(
                "can't convert `TokenAmountJson` into `TokenAmount`",
            ))
        }
    }
}

impl From<TokenAmount> for TokenAmountJson {
    fn from(value: TokenAmount) -> Self {
        TokenAmountJson(serde_json::Number::from(value.0))
    }
}

#[cfg(test)]
#[cfg(feature = "json")]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn token_amount_json_rejects_zero_and_above_i64_max() {
        assert!(serde_json::from_str::<TokenAmount>("0").is_err());
        assert!(serde_json::from_str::<TokenAmount>("\"0\"").is_err());
        let above_max = (i64::MAX as u64) + 1;
        let err_num = serde_json::from_str::<TokenAmount>(&above_max.to_string()).unwrap_err();
        assert!(err_num.to_string().contains(&above_max.to_string()));
        assert!(!err_num.to_string().contains("-9223372036854775808"));
        let err_str = serde_json::from_str::<TokenAmount>(&format!("\"{above_max}\"")).unwrap_err();
        assert!(err_str.to_string().contains(&above_max.to_string()));
        let err_u64_max = serde_json::from_str::<TokenAmount>(&u64::MAX.to_string()).unwrap_err();
        assert!(err_u64_max.to_string().contains(&u64::MAX.to_string()));
        assert!(!err_u64_max.to_string().contains("-1"));

        let min = serde_json::from_str::<TokenAmount>("1").unwrap();
        assert_eq!(*min.as_u64(), 1);
        let max = serde_json::from_str::<TokenAmount>(&i64::MAX.to_string()).unwrap();
        assert_eq!(*max.as_u64(), i64::MAX as u64);
    }
}
