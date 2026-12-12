use std::{fmt, num::NonZeroU64, str::FromStr};

pub(crate) const ENTITY_IRI: &str = "http://www.wikidata.org/entity/";
const SECURE_ENTITY_IRI: &str = "https://www.wikidata.org/entity/";

/// A Wikidata item identifier, `Q` followed by digits without a leading zero.
///
/// Identifiers order by their number, so `Q9` comes before `Q10`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Qid(NonZeroU64);

/// Why a text is not a Wikidata item identifier.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum QidError {
    /// The text is not `Q` followed by digits without a leading zero, or its number exceeds 64 bits.
    #[error("{0:?} is not a Wikidata item identifier")]
    Identifier(String),
    /// The text does not start with the Wikidata entity IRI.
    #[error("{0:?} is not a Wikidata entity IRI")]
    Iri(String),
}

impl Qid {
    /// Reads the identifier from a Wikidata entity IRI in its `http` or `https` form.
    ///
    /// # Errors
    ///
    /// Returns [`QidError::Iri`] when the text does not start with the entity IRI, and
    /// [`QidError::Identifier`] when the rest is not a valid identifier.
    pub fn from_entity_iri(iri: &str) -> Result<Self, QidError> {
        iri.strip_prefix(ENTITY_IRI)
            .or_else(|| iri.strip_prefix(SECURE_ENTITY_IRI))
            .ok_or_else(|| QidError::Iri(iri.to_owned()))?
            .parse()
    }
}

/// Tells whether `digits` spell a positive number without a leading zero.
pub(crate) fn positive_number(digits: &str) -> bool {
    !digits.starts_with('0')
        && !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
}

impl FromStr for Qid {
    type Err = QidError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.strip_prefix('Q')
            .filter(|digits| positive_number(digits))
            .and_then(|digits| digits.parse().ok())
            .map(Self)
            .ok_or_else(|| QidError::Identifier(text.to_owned()))
    }
}

impl fmt::Display for Qid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Q{}", self.0)
    }
}
