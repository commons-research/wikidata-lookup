use crate::qid::positive_number;
use std::collections::BTreeSet;

/// The values a lookup collects for each selected item.
///
/// A field is either a Wikidata property, collected under its identifier, or a named pattern
/// that binds `?value` for `?item`.
#[derive(Clone, Debug, Default)]
pub struct Fields {
    pub(crate) patterns: Vec<(String, String)>,
    pub(crate) properties: BTreeSet<String>,
}

/// Why a field cannot join a lookup.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FieldError {
    /// The property is not `P` followed by digits without a leading zero.
    #[error("{0:?} is not a Wikidata property identifier")]
    Property(String),
    /// The pattern name is empty or holds a character other than an ASCII letter, digit or `_`.
    #[error("{0:?} is not a field name")]
    Name(String),
    /// Another field already has this name.
    #[error("the field {0:?} is requested twice")]
    Duplicate(String),
}

impl Fields {
    /// Collects every value of a direct property, such as `P846`, under its identifier.
    ///
    /// # Errors
    ///
    /// Returns [`FieldError::Property`] for an invalid identifier and [`FieldError::Duplicate`]
    /// when a field already has that name.
    pub fn add_wikidata_property(&mut self, property: &str) -> Result<(), FieldError> {
        if !property.strip_prefix('P').is_some_and(positive_number) {
            return Err(FieldError::Property(property.to_owned()));
        }
        self.check_unique(property)?;
        self.properties.insert(property.to_owned());
        Ok(())
    }

    /// Collects every `?value` that `pattern` binds for `?item`, under `name`.
    ///
    /// The pattern is SPARQL group content, for example
    /// `?item wdt:P105/rdfs:label ?value . FILTER(LANG(?value) = "en")`. It may use the
    /// prefixes `wd:`, `wdt:`, `rdfs:` and `schema:`. Values are collected as plain strings,
    /// without language tags or datatypes.
    ///
    /// # Errors
    ///
    /// Returns [`FieldError::Name`] for an invalid name and [`FieldError::Duplicate`] when a
    /// field already has that name.
    pub fn add_pattern(&mut self, name: &str, pattern: &str) -> Result<(), FieldError> {
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return Err(FieldError::Name(name.to_owned()));
        }
        self.check_unique(name)?;
        self.patterns.push((name.to_owned(), pattern.to_owned()));
        Ok(())
    }

    pub(crate) fn contains(&self, name: &str) -> bool {
        self.properties.contains(name) || self.patterns.iter().any(|(field, _)| field == name)
    }

    fn check_unique(&self, name: &str) -> Result<(), FieldError> {
        if self.contains(name) {
            Err(FieldError::Duplicate(name.to_owned()))
        } else {
            Ok(())
        }
    }
}
