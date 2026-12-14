//! Runs every row of `cases.json`.

use serde_json::{Value, json};
use std::{borrow::Cow, collections::BTreeMap, fs, path::Path, sync::LazyLock};
use wikidata_lookup::{
    FieldError, FieldValues, Fields, ItemAnswer, ItemLookup, Qid, QidError, ReplyError, ValueLookup,
};

const RANK: &str = r#"?item wdt:P105/rdfs:label ?value . FILTER(LANG(?value) = "en")"#;
const NAME_SELECTION: &str = "?item wdt:P225 ?key";
const TAXON_SELECTION: &str = "?item wdt:P225 []";

static CASES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("cases.json")).expect("cases.json is valid JSON")
});

fn rows(section: &str) -> &'static [Value] {
    CASES[section].as_array().expect("a section is an array")
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a case value is a string")
}

fn fields() -> Fields {
    let mut fields = Fields::default();
    fields
        .add_pattern("rank", RANK)
        .expect("rank is a field name");
    fields.add_wikidata_property("P846").expect("P846 is a property");
    fields.add_wikidata_property("P10585").expect("P10585 is a property");
    fields
}

fn qid(value: &Value) -> Qid {
    text(value).parse().expect("a case item is a QID")
}

fn values_json(values: &FieldValues) -> Value {
    values
        .iter()
        .map(|(field, values)| (field.clone(), json!(values)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

const fn qid_error(error: &QidError) -> &'static str {
    match error {
        QidError::Identifier(_) => "Identifier",
        QidError::Iri(_) => "Iri",
    }
}

const fn field_error(error: &FieldError) -> &'static str {
    match error {
        FieldError::Property(_) => "Property",
        FieldError::Name(_) => "Name",
        FieldError::Duplicate(_) => "Duplicate",
    }
}

const fn reply_error(error: &ReplyError) -> &'static str {
    match error {
        ReplyError::Missing(_) => "Missing",
        ReplyError::Type(_) => "Type",
        ReplyError::Head => "Head",
        ReplyError::NotLiteral(_) => "NotLiteral",
        ReplyError::UnrequestedKey(_) => "UnrequestedKey",
        ReplyError::RepeatedKey(_) => "RepeatedKey",
        ReplyError::MissingKey(_) => "MissingKey",
        ReplyError::Count { .. } => "Count",
        ReplyError::NoPresence(_) => "NoPresence",
        ReplyError::Record(_) => "Record",
        ReplyError::Item(_) => "Item",
        ReplyError::ForeignItem(_) => "ForeignItem",
        ReplyError::Field(_) => "Field",
        ReplyError::Encoding(_) => "Encoding",
        ReplyError::Utf8(_) => "Utf8",
        ReplyError::Undeclared(_) => "Undeclared",
        ReplyError::OutsideNotAlone(_) => "OutsideNotAlone",
    }
}

/// Compares an outcome with the row's `answer` or `error`, naming the row on a mismatch.
fn expect(row: &Value, outcome: &Result<Value, &'static str>) -> Option<String> {
    let expected = row
        .get("error")
        .map_or_else(|| Ok(&row["answer"]), |error| Err(text(error)));
    (outcome.as_ref().map_err(|error| *error) != expected)
        .then(|| format!("{row}\n  expected {expected:?}\n  got      {outcome:?}"))
}

fn report(failures: &[String]) {
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn qid_rows() {
    let failures: Vec<_> = rows("qid")
        .iter()
        .filter_map(|row| {
            let input = text(&row["input"]);
            let parsed = match text(&row["form"]) {
                "bare" => input.parse::<Qid>(),
                _ => Qid::from_iri(input),
            };
            expect(
                row,
                &parsed
                    .map(|item| item.to_string().into())
                    .map_err(|error| qid_error(&error)),
            )
        })
        .collect();
    report(&failures);
}

#[test]
fn qids_order_by_number() {
    let expected: Vec<_> = rows("order").iter().map(qid).collect();
    let mut sorted = expected.clone();
    sorted.reverse();
    sorted.sort();
    assert_eq!(sorted, expected);
}

#[test]
fn field_rows() {
    let failures: Vec<_> = rows("fields")
        .iter()
        .filter_map(|row| {
            let mut fields = Fields::default();
            let added = row["add"]
                .as_array()
                .expect("add is an array")
                .iter()
                .try_for_each(|field| match text(&field[0]) {
                    "property" => fields.add_wikidata_property(text(&field[1])),
                    _ => fields.add_pattern(text(&field[1]), RANK),
                });
            let outcome = added
                .map(|()| Value::Null)
                .map_err(|error| field_error(&error));
            expect(row, &outcome)
        })
        .collect();
    report(&failures);
}

#[test]
fn query_rows() {
    let fields = fields();
    for row in rows("queries") {
        let keys = row["keys"].as_array().expect("keys is an array");
        let query = match text(&row["lookup"]) {
            "value" => ValueLookup::new(keys.iter().map(text), NAME_SELECTION, &fields)
                .query()
                .to_owned(),
            _ => ItemLookup::new(keys.iter().map(qid), TAXON_SELECTION, &fields)
                .query()
                .to_owned(),
        };
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join(text(&row["query"]));
        let expected = fs::read_to_string(&path).expect("the expected query file exists");
        assert_eq!(query, expected, "{}", path.display());
    }
}

fn reply(row: &Value) -> Cow<'_, Value> {
    if let Some(reply) = row.get("reply") {
        return Cow::Borrowed(reply);
    }
    Cow::Owned({
        let bindings: Vec<_> = row["bindings"]
            .as_array()
            .expect("bindings is an array")
            .iter()
            .map(|binding| {
                json!({
                    "key": {"type": "literal", "value": binding[0]},
                    "recordCount": {
                        "datatype": "http://www.w3.org/2001/XMLSchema#integer",
                        "type": "literal",
                        "value": binding[1]
                    },
                    "records": {"type": "literal", "value": binding[2]}
                })
            })
            .collect();
        json!({
            "head": {"vars": ["key", "recordCount", "records"]},
            "results": {"bindings": bindings}
        })
    })
}

fn item_answer(answer: &ItemAnswer) -> Value {
    match answer {
        ItemAnswer::Selected(values) => values_json(values),
        ItemAnswer::OutsideSelection => "outside".into(),
        ItemAnswer::Unknown => "unknown".into(),
    }
}

#[test]
fn reply_rows() {
    let fields = fields();
    let failures: Vec<_> = rows("replies")
        .iter()
        .filter_map(|row| {
            let keys = row["keys"].as_array().expect("keys is an array");
            let reply = reply(row);
            let outcome = match text(&row["lookup"]) {
                "value" => ValueLookup::new(keys.iter().map(text), NAME_SELECTION, &fields)
                    .parse(&reply)
                    .map(|answers| {
                        answers
                            .iter()
                            .map(|(key, items)| {
                                let items: BTreeMap<_, _> = items
                                    .iter()
                                    .map(|(item, values)| (item.to_string(), values_json(values)))
                                    .collect();
                                ((*key).to_owned(), json!(items))
                            })
                            .collect::<serde_json::Map<_, _>>()
                            .into()
                    }),
                _ => ItemLookup::new(keys.iter().map(qid), TAXON_SELECTION, &fields)
                    .parse(&reply)
                    .map(|answers| {
                        answers
                            .iter()
                            .map(|(item, answer)| (item.to_string(), item_answer(answer)))
                            .collect::<serde_json::Map<_, _>>()
                            .into()
                    }),
            };
            expect(row, &outcome.map_err(|error| reply_error(&error)))
        })
        .collect();
    report(&failures);
}
