use crate::{
    Fields, Items, Qid,
    lookup::{DECLARATION, PRESENCE},
};
use serde_json::Value;
use std::collections::BTreeSet;

/// Why a reply cannot be used. One failure rejects the whole reply.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReplyError {
    /// A JSON member of the SPARQL results format is absent.
    #[error("the reply has no {0}")]
    Missing(&'static str),
    /// A JSON member has the wrong JSON type.
    #[error("the reply's {0} has the wrong JSON type")]
    Type(&'static str),
    /// The head variables are not exactly `key`, `recordCount` and `records`.
    #[error("the reply's head variables are not key, recordCount and records")]
    Head,
    /// A binding of the named variable is not a literal.
    #[error("the reply binds {0} to something other than a literal")]
    NotLiteral(&'static str),
    /// The reply answers a key that was not requested.
    #[error("the reply answers {0:?}, which was not requested")]
    UnrequestedKey(String),
    /// The reply answers a key twice.
    #[error("the reply answers {0:?} twice")]
    RepeatedKey(String),
    /// The reply lacks a requested key.
    #[error("the reply lacks the requested key {0:?}")]
    MissingKey(String),
    /// The record count of a key differs from its records.
    #[error("the reply counts {count:?} records for {key:?} but holds {held}")]
    Count {
        /// The key.
        key: String,
        /// The count the reply states.
        count: String,
        /// The number of distinct records the reply holds.
        held: usize,
    },
    /// A key lacks the presence record that every answered key carries.
    #[error("the reply has no presence record for {0:?}")]
    NoPresence(String),
    /// A record is not an item, a field and a value separated by commas.
    #[error("the record {0:?} is malformed")]
    Record(String),
    /// A record names an invalid item.
    #[error("the record {0:?} names an invalid item")]
    Item(String),
    /// A record of an item lookup names an item other than its key.
    #[error("the record {0:?} names an item other than its key")]
    ForeignItem(String),
    /// A record names a field that was not requested.
    #[error("the record {0:?} names a field that was not requested")]
    Field(String),
    /// A record value is empty or not a valid percent-encoding.
    #[error("the record {0:?} has an invalid percent-encoding")]
    Encoding(String),
    /// A record value decodes to invalid UTF-8.
    #[error("the record {0:?} decodes to invalid UTF-8")]
    Utf8(String),
    /// A record gives values for an item that the selection did not declare.
    #[error("the reply gives values for {0}, which the selection did not declare")]
    Undeclared(Qid),
    /// An item key carries the outside-selection marker next to other records.
    #[error("the reply marks {0:?} as outside the selection next to other records")]
    OutsideNotAlone(String),
}

/// Checks the reply's shape and calls `answer` with each key and its records, presence record
/// removed.
pub(crate) fn each_binding<'reply>(
    reply: &'reply Value,
    mut answer: impl FnMut(&'reply str, BTreeSet<&'reply str>) -> Result<(), ReplyError>,
) -> Result<(), ReplyError> {
    let variables = reply
        .get("head")
        .and_then(|head| head.get("vars"))
        .ok_or(ReplyError::Missing("head.vars"))?
        .as_array()
        .ok_or(ReplyError::Type("head.vars"))?;
    let variables: BTreeSet<_> = variables.iter().map(Value::as_str).collect();
    if variables != BTreeSet::from([Some("key"), Some("recordCount"), Some("records")]) {
        return Err(ReplyError::Head);
    }
    let bindings = reply
        .get("results")
        .and_then(|results| results.get("bindings"))
        .ok_or(ReplyError::Missing("results.bindings"))?
        .as_array()
        .ok_or(ReplyError::Type("results.bindings"))?;
    for binding in bindings {
        let key = literal(binding, "key")?;
        let count = literal(binding, "recordCount")?;
        let mut records: BTreeSet<_> = literal(binding, "records")?.split('|').collect();
        if !count.bytes().all(|byte| byte.is_ascii_digit())
            || count.parse::<usize>() != Ok(records.len())
        {
            return Err(ReplyError::Count {
                key: key.to_owned(),
                count: count.to_owned(),
                held: records.len(),
            });
        }
        if !records.remove(PRESENCE) {
            return Err(ReplyError::NoPresence(key.to_owned()));
        }
        answer(key, records)?;
    }
    Ok(())
}

fn literal<'binding>(
    binding: &'binding Value,
    variable: &'static str,
) -> Result<&'binding str, ReplyError> {
    let term = binding.get(variable).ok_or(ReplyError::Missing(variable))?;
    if term.get("type").ok_or(ReplyError::Missing("type"))? != "literal" {
        return Err(ReplyError::NotLiteral(variable));
    }
    term.get("value")
        .ok_or(ReplyError::Missing("value"))?
        .as_str()
        .ok_or(ReplyError::Type("value"))
}

/// Reads the records of one key into its declared items. In an item lookup, `key` is the item
/// every record must name.
pub(crate) fn items(
    records: BTreeSet<&str>,
    fields: &Fields,
    key: Option<Qid>,
) -> Result<Items, ReplyError> {
    let mut items = Items::new();
    let mut described = BTreeSet::new();
    for record in records {
        let mut parts = record.splitn(3, ',');
        let (Some(item), Some(field), Some(encoded)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(ReplyError::Record(record.to_owned()));
        };
        let item: Qid = item
            .parse()
            .map_err(|_| ReplyError::Item(record.to_owned()))?;
        if key.is_some_and(|key| key != item) {
            return Err(ReplyError::ForeignItem(record.to_owned()));
        }
        if field == DECLARATION && encoded.is_empty() {
            items.entry(item).or_default();
            continue;
        }
        if !fields.contains(field) {
            return Err(ReplyError::Field(record.to_owned()));
        }
        described.insert((item, field, decode(encoded, record)?));
    }
    for (item, field, value) in described {
        items
            .get_mut(&item)
            .ok_or(ReplyError::Undeclared(item))?
            .entry(field.to_owned())
            .or_default()
            .insert(value);
    }
    Ok(items)
}

/// Decodes a value that `ENCODE_FOR_URI` wrote.
fn decode(encoded: &str, record: &str) -> Result<String, ReplyError> {
    let invalid = || ReplyError::Encoding(record.to_owned());
    if encoded.is_empty() {
        return Err(invalid());
    }
    let mut decoded = Vec::with_capacity(encoded.len());
    let mut bytes = encoded.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = bytes.next().and_then(hex_digit).ok_or_else(invalid)?;
            let low = bytes.next().and_then(hex_digit).ok_or_else(invalid)?;
            decoded.push(high << 4 | low);
        } else if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'~' | b'-') {
            decoded.push(byte);
        } else {
            return Err(invalid());
        }
    }
    String::from_utf8(decoded).map_err(|_| ReplyError::Utf8(record.to_owned()))
}

fn hex_digit(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}
