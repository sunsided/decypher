//! `serialize_with` helpers for the `js-safe-integers` feature.
//!
//! JavaScript numbers hold integers exactly only within ±(2^53 − 1). An AST
//! integer outside that range serialises as its decimal string; every other
//! integer stays a number.

use serde::{Serialize, Serializer};

/// `Number.MAX_SAFE_INTEGER`: the largest integer a JavaScript number holds exactly.
const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

/// An integer that serialises as a string when JavaScript cannot hold it exactly.
struct SafeInteger(i64);

impl Serialize for SafeInteger {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&self.0) {
            serializer.serialize_i64(self.0)
        } else {
            serializer.collect_str(&self.0)
        }
    }
}

/// Serialises an `i64` field as a number, or as a decimal string outside the safe range.
pub(crate) fn serialize<S: Serializer>(value: &i64, serializer: S) -> Result<S::Ok, S::Error> {
    SafeInteger(*value).serialize(serializer)
}

/// Serialises an `Option<i64>` field like [`serialize`].
pub(crate) fn option<S: Serializer>(value: &Option<i64>, serializer: S) -> Result<S::Ok, S::Error> {
    value.map(SafeInteger).serialize(serializer)
}
