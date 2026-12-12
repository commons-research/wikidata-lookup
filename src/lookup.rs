use crate::{
    Fields, Qid,
    qid::ENTITY_IRI,
    reply::{self, ReplyError},
};
use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    fmt::Write as _,
};

/// The values of each requested field for one item. A field without values has no entry.
pub type FieldValues = BTreeMap<String, BTreeSet<String>>;

/// The items selected for one key, with their field values.
pub type Items = BTreeMap<Qid, FieldValues>;

/// What a lookup found for an item key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemAnswer {
    /// The item matches the selection, with its field values.
    Selected(FieldValues),
    /// The item exists but does not match the selection.
    OutsideSelection,
    /// Wikidata has no item with this identifier.
    Unknown,
}

/// A lookup of the items that text keys, such as names or `InChIKeys`, select.
#[derive(Clone, Debug)]
pub struct ValueLookup<'lookup> {
    keys: BTreeSet<&'lookup str>,
    fields: &'lookup Fields,
    query: String,
}

/// A lookup of items by their identifiers.
#[derive(Clone, Debug)]
pub struct ItemLookup<'lookup> {
    keys: BTreeSet<Qid>,
    fields: &'lookup Fields,
    query: String,
}

pub(crate) const PRESENCE: &str = "_";
pub(crate) const DECLARATION: &str = "item";
const OUTSIDE: &str = "outside";

impl<'lookup> ValueLookup<'lookup> {
    /// Prepares a lookup of `keys`, where `selection` is a SPARQL pattern that binds the items
    /// of `?key` to `?item`, such as `?item wdt:P225 ?key`.
    pub fn new(
        keys: impl IntoIterator<Item = &'lookup str>,
        selection: &str,
        fields: &'lookup Fields,
    ) -> Self {
        let keys: BTreeSet<_> = keys.into_iter().collect();
        let mut query = head();
        query.push_str("  VALUES ?key {\n");
        for key in &keys {
            query.push_str("    ");
            push_string_literal(&mut query, key);
            query.push('\n');
        }
        query.push_str("  }\n");
        push_records(&mut query, selection, fields);
        query.push_str("}\nGROUP BY ?key\n");
        Self {
            keys,
            fields,
            query,
        }
    }

    /// The SPARQL query to send. Wikidata answers it in the SPARQL JSON results format.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Reads the reply to [`Self::query`], with the selected items of every requested key.
    ///
    /// # Errors
    ///
    /// Returns a [`ReplyError`] when any part of the reply fails the check, so no answer of an
    /// incomplete or inconsistent reply is used.
    pub fn parse(
        &self,
        reply: &serde_json::Value,
    ) -> Result<BTreeMap<&'lookup str, Items>, ReplyError> {
        let mut answers = BTreeMap::new();
        reply::each_binding(reply, |key, records| {
            let &key = self
                .keys
                .get(key)
                .ok_or_else(|| ReplyError::UnrequestedKey(key.to_owned()))?;
            let Entry::Vacant(entry) = answers.entry(key) else {
                return Err(ReplyError::RepeatedKey(key.to_owned()));
            };
            entry.insert(reply::items(records, self.fields, None)?);
            Ok(())
        })?;
        if let Some(missing) = self.keys.iter().find(|key| !answers.contains_key(*key)) {
            return Err(ReplyError::MissingKey((*missing).to_owned()));
        }
        Ok(answers)
    }
}

impl<'lookup> ItemLookup<'lookup> {
    /// Prepares a lookup of the items `keys`, where `selection` is a SPARQL pattern that
    /// `?item` must match, such as `?item wdt:P225 []`.
    pub fn new(
        keys: impl IntoIterator<Item = Qid>,
        selection: &str,
        fields: &'lookup Fields,
    ) -> Self {
        let keys: BTreeSet<_> = keys.into_iter().collect();
        let mut query = head();
        query.push_str("  VALUES (?item ?key) {\n");
        for key in &keys {
            let _ = writeln!(query, "    (wd:{key} \"{key}\")");
        }
        query.push_str("  }\n");
        push_records(&mut query, selection, fields);
        let _ = write!(
            query,
            "  UNION {{\n    ?item schema:version ?revision .\n    FILTER NOT EXISTS {{ {selection} }}\n    BIND(CONCAT(STRAFTER(STR(?item), \"{ENTITY_IRI}\"), \",{OUTSIDE},\") AS ?record)\n  }}\n"
        );
        query.push_str("}\nGROUP BY ?key\n");
        Self {
            keys,
            fields,
            query,
        }
    }

    /// The SPARQL query to send. Wikidata answers it in the SPARQL JSON results format.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Reads the reply to [`Self::query`], with an answer for every requested item.
    ///
    /// # Errors
    ///
    /// Returns a [`ReplyError`] when any part of the reply fails the check, so no answer of an
    /// incomplete or inconsistent reply is used.
    pub fn parse(
        &self,
        reply: &serde_json::Value,
    ) -> Result<BTreeMap<Qid, ItemAnswer>, ReplyError> {
        let mut answers = BTreeMap::new();
        reply::each_binding(reply, |key, records| {
            let item = key
                .parse::<Qid>()
                .ok()
                .filter(|item| self.keys.contains(item))
                .ok_or_else(|| ReplyError::UnrequestedKey(key.to_owned()))?;
            let Entry::Vacant(entry) = answers.entry(item) else {
                return Err(ReplyError::RepeatedKey(key.to_owned()));
            };
            let outside = format!("{item},{OUTSIDE},");
            let answer = if records.contains(outside.as_str()) {
                if records.len() != 1 {
                    return Err(ReplyError::OutsideNotAlone(key.to_owned()));
                }
                ItemAnswer::OutsideSelection
            } else {
                reply::items(records, self.fields, Some(item))?
                    .remove(&item)
                    .map_or(ItemAnswer::Unknown, ItemAnswer::Selected)
            };
            entry.insert(answer);
            Ok(())
        })?;
        if let Some(missing) = self.keys.iter().find(|key| !answers.contains_key(*key)) {
            return Err(ReplyError::MissingKey(missing.to_string()));
        }
        Ok(answers)
    }
}

fn head() -> String {
    format!(
        r#"PREFIX wd: <{ENTITY_IRI}>
PREFIX wdt: <http://www.wikidata.org/prop/direct/>
PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
PREFIX schema: <http://schema.org/>
SELECT ?key (COUNT(DISTINCT ?record) AS ?recordCount)
       (GROUP_CONCAT(DISTINCT ?record; SEPARATOR="|") AS ?records) WHERE {{
"#
    )
}

/// Appends the presence record of every key and the records of its selected items.
fn push_records(query: &mut String, selection: &str, fields: &Fields) {
    let _ = write!(
        query,
        "  {{ BIND(\"{PRESENCE}\" AS ?record) }}\n  UNION {{\n    {selection}\n    {{ BIND(\"{DECLARATION}\" AS ?field) BIND(\"\" AS ?value) }}\n"
    );
    for (name, pattern) in &fields.patterns {
        let _ = writeln!(
            query,
            "    UNION {{ {pattern} BIND(\"{name}\" AS ?field) }}"
        );
    }
    if !fields.properties.is_empty() {
        query.push_str("    UNION {\n      VALUES (?predicate ?field) { ");
        for property in &fields.properties {
            let _ = write!(query, "(wdt:{property} \"{property}\") ");
        }
        query.push_str("}\n      ?item ?predicate ?value .\n    }\n");
    }
    let _ = write!(
        query,
        "    BIND(CONCAT(STRAFTER(STR(?item), \"{ENTITY_IRI}\"), \",\", ?field, \",\", ENCODE_FOR_URI(STR(?value))) AS ?record)\n  }}\n"
    );
}

fn push_string_literal(query: &mut String, text: &str) {
    query.push('"');
    for character in text.chars() {
        match character {
            '"' => query.push_str("\\\""),
            '\\' => query.push_str("\\\\"),
            '\n' => query.push_str("\\n"),
            '\r' => query.push_str("\\r"),
            _ => query.push(character),
        }
    }
    query.push('"');
}
