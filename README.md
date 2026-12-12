# wikidata-lookup

[![CI](https://github.com/commons-research/wikidata-lookup/actions/workflows/rust.yml/badge.svg)](https://github.com/commons-research/wikidata-lookup/actions/workflows/rust.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

Wikidata item identifiers and keyed SPARQL lookups with a strict reply check, as plain data. The crate builds the query text and reads the reply. Your program sends the query with its own client, timeouts and retries.

## Item identifiers

A [`Qid`] is `Q` followed by digits without a leading zero, so `Q42` is accepted and `Q0042`, `q42`, `Q`, `Q0` and `42` are refused. [`Qid::from_entity_iri`] reads `http://www.wikidata.org/entity/Q42` and its `https` form. Identifiers order by their number.

```rust
use wikidata_lookup::Qid;

let douglas_adams: Qid = "Q42".parse()?;
assert_eq!(Qid::from_entity_iri("https://www.wikidata.org/entity/Q42")?, douglas_adams);
assert!("Q0042".parse::<Qid>().is_err());
# Ok::<(), wikidata_lookup::QidError>(())
```

## Keyed lookups

A lookup takes its keys, a SPARQL pattern that selects the items of a key, and the [`Fields`] to collect for each selected item. A field is a property collected under its identifier, or a named pattern that binds `?value` for `?item`.

- [`ValueLookup`] takes text keys, such as names or `InChIKey` strings, and a pattern that binds the items of `?key` to `?item`. Each key gets its selected items with their field values.
- [`ItemLookup`] takes [`Qid`] keys and a pattern that `?item` must match. Each key gets [`ItemAnswer::Selected`] with its field values, [`ItemAnswer::OutsideSelection`] for an existing item that does not match, or [`ItemAnswer::Unknown`].

```rust
use std::collections::BTreeSet;
use wikidata_lookup::{Fields, Qid, ValueLookup};

let mut fields = Fields::default();
fields.add_pattern("rank", r#"?item wdt:P105/rdfs:label ?value . FILTER(LANG(?value) = "en")"#)?;
fields.add_property("P846")?;

let lookup = ValueLookup::new(["Quercus robur", "Morus"], "?item wdt:P225 ?key", &fields);
assert!(lookup.query().contains("?item wdt:P225 ?key"));

// The program posts lookup.query() and passes the decoded JSON reply.
let reply = serde_json::json!({
    "head": {"vars": ["key", "recordCount", "records"]},
    "results": {"bindings": [
        {
            "key": {"type": "literal", "value": "Quercus robur"},
            "recordCount": {"type": "literal", "value": "4"},
            "records": {"type": "literal", "value": "_|Q165145,item,|Q165145,rank,species|Q165145,P846,2878688"}
        },
        {
            "key": {"type": "literal", "value": "Morus"},
            "recordCount": {"type": "literal", "value": "3"},
            "records": {"type": "literal", "value": "_|Q44789,item,|Q1651414,item,"}
        }
    ]}
});
let answers = lookup.parse(&reply)?;

let oak = &answers["Quercus robur"][&"Q165145".parse::<Qid>()?];
assert_eq!(oak["rank"], BTreeSet::from(["species".to_owned()]));
assert_eq!(answers["Morus"].len(), 2);
# Ok::<(), Box<dyn std::error::Error>>(())
```

## The reply check

One reply answers a batch of keys, and any of these makes the whole reply a [`ReplyError`], so none of its answers are used:

- a requested key missing from the reply, an unrequested key, or a key answered twice
- a record count that differs from the records
- a key without its presence record
- a record on an invalid item, or in an item lookup on an item other than its key
- an empty value, an invalid percent-encoding, or a value that decodes to invalid UTF-8
- a field that was not requested, or field values for an item the selection did not declare
- the outside-selection marker next to other records

Every answer of the crate is a row of [`tests/cases.json`](tests/cases.json).

## License

MIT OR Apache-2.0, at your option.
