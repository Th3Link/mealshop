//! The published data set: accepted submissions, readable without a secret unless the
//! operator asks for a token.
//!
//! A published item is derived from the accepted decision and the submission it belongs to;
//! nothing is copied. The index holds only what the list endpoints filter and show.
use crate::{
    Shared, checks, problem, storage,
    store::{self, Decision, Kind, Record},
    with_store,
};
use axum::{
    Json,
    extract::{Path as Segment, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap},
    ops::Bound,
    sync::Arc,
};

const DEFAULT_PAGE: usize = 50;
const MAX_PAGE: usize = 100;
/// Every published item is the first revision; later revisions are not built.
const REVISION: u32 = 1;

fn prefix(kind: Kind) -> &'static str {
    match kind {
        Kind::Recipe => "rec-",
        Kind::Ingredient => "ing-",
    }
}

/// The public id of a submission once it is published: its kind and the submission's number.
pub(crate) fn public_id(record: &Record) -> String {
    format!(
        "{}{}",
        prefix(record.kind),
        record.id.trim_start_matches("sub-")
    )
}

fn submission_id(kind: Kind, public: &str) -> Option<String> {
    let id = format!("sub-{}", public.strip_prefix(prefix(kind))?);
    store::valid_id(&id).then_some(id)
}

/// The accepted content: the moderator's corrected version, or the upload as sent.
fn accepted<'a>(record: &'a Record, decision: &'a Decision) -> &'a str {
    decision.content.as_deref().unwrap_or(&record.original)
}

/// A published tag: id, class, basis and, for a derived tag, the rule that produced it.
type Tag<'a> = (&'a str, &'a str, &'static str, Option<&'a str>);

/// The tags of a published item. Nutrition tags are published only when the stored rule
/// report derived them; a contributor's statement never publishes one. Composition and
/// condition tags are the declared ones that are in the vocabulary, marked as declared.
fn tags<'a>(rules: &'a checks::Rules, content: &'a Value, report: &'a Value) -> Vec<Tag<'a>> {
    let declared = content["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|tag| Some((tag, rules.tag_class(tag)?, "declared", None)))
        .filter(|(_, class, ..)| *class == "condition");
    let derived = report["derived_tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|tag| tag["status"] == "met")
        .filter_map(|tag| {
            let id = tag["id"].as_str()?;
            Some((id, rules.tag_class(id)?, "derived", tag["rule"].as_str()))
        });
    let mut known: Vec<Tag> = declared.chain(derived).collect();
    known.sort_unstable();
    known.dedup();
    known
}

struct Listing {
    public_id: String,
    kind: Kind,
    published_at: u64,
    title: String,
    language: Option<String>,
    tags: Vec<String>,
}

/// Published items in publication order, keyed by submission id.
#[derive(Default)]
pub(crate) struct Index {
    order: BTreeSet<(u64, String)>,
    entries: HashMap<String, Listing>,
}

struct Filter {
    kind: Kind,
    tags: Vec<String>,
    language: Option<String>,
    after: Option<(u64, String)>,
    limit: usize,
}

impl Index {
    pub(crate) fn insert(&mut self, rules: &checks::Rules, record: &Record, decision: &Decision) {
        let Ok(content) = serde_json::from_str::<Value>(accepted(record, decision)) else {
            return;
        };
        let title = match record.kind {
            Kind::Recipe => &content["title"],
            Kind::Ingredient => &content["name"],
        };
        let listing = Listing {
            public_id: public_id(record),
            kind: record.kind,
            published_at: decision.decided_at,
            title: title.as_str().unwrap_or_default().to_owned(),
            language: content["language"].as_str().map(str::to_owned),
            tags: tags(rules, &content, &decision.report)
                .into_iter()
                .map(|(tag, ..)| tag.to_owned())
                .collect(),
        };
        self.order.insert((listing.published_at, record.id.clone()));
        self.entries.insert(record.id.clone(), listing);
    }

    pub(crate) fn remove(&mut self, submission: &str) {
        if let Some(listing) = self.entries.remove(submission) {
            self.order
                .remove(&(listing.published_at, submission.to_owned()));
        }
    }

    /// One page and the cursor of the next, if more items match.
    fn page(&self, filter: &Filter) -> (Vec<Value>, Option<String>) {
        let start = match &filter.after {
            Some(after) => Bound::Excluded(after.clone()),
            None => Bound::Unbounded,
        };
        let mut rows = Vec::new();
        let mut last = None;
        for key in self.order.range((start, Bound::Unbounded)) {
            let Some(listing) = self.entries.get(&key.1) else {
                continue;
            };
            if listing.kind != filter.kind
                || filter.tags.iter().any(|tag| !listing.tags.contains(tag))
                || filter
                    .language
                    .as_ref()
                    .is_some_and(|language| listing.language.as_ref() != Some(language))
            {
                continue;
            }
            if rows.len() == filter.limit {
                return (
                    rows,
                    last.map(|(at, id): &(u64, String)| format!("{at}.{id}")),
                );
            }
            rows.push(json!({
                "id": listing.public_id,
                "revision": REVISION,
                "published_at": listing.published_at,
                "title": listing.title,
                "language": listing.language,
                "tags": listing.tags,
            }));
            last = Some(key);
        }
        (rows, None)
    }
}

fn bad_query(message: &str) -> Response {
    problem(StatusCode::BAD_REQUEST, "invalid_query", message)
}

fn filter(
    shared: &Shared,
    kind: Kind,
    query: Vec<(String, String)>,
) -> Result<Filter, &'static str> {
    let mut filter = Filter {
        kind,
        tags: Vec::new(),
        language: None,
        after: None,
        limit: DEFAULT_PAGE,
    };
    for (name, value) in query {
        match name.as_str() {
            "tag" if shared.rules.tag_class(&value).is_some() => filter.tags.push(value),
            "tag" => return Err("tag must be an id from GET /v1/tags"),
            "language" if filter.language.is_none() => {
                filter.language = Some(value.to_ascii_lowercase());
            }
            "after" => {
                let cursor = value
                    .split_once('.')
                    .and_then(|(at, id)| Some((at.parse::<u64>().ok()?, id)))
                    .filter(|(_, id)| store::valid_id(id));
                let Some((at, id)) = cursor else {
                    return Err("after must be the \"next\" value of the previous page");
                };
                filter.after = Some((at, id.to_owned()));
            }
            "limit" => match value.parse::<usize>() {
                Ok(limit) if (1..=MAX_PAGE).contains(&limit) => filter.limit = limit,
                _ => return Err("limit must be between 1 and 100"),
            },
            _ => {
                return Err(
                    "Use tag=<id> (repeatable), language=<code>, after=<next> and limit=1–100",
                );
            }
        }
    }
    Ok(filter)
}

pub(crate) fn list(
    shared: &Shared,
    headers: &HeaderMap,
    kind: Kind,
    query: Vec<(String, String)>,
) -> Response {
    if let Some(response) = crate::unread(shared, headers) {
        return response;
    }
    let filter = match filter(shared, kind, query) {
        Ok(filter) => filter,
        Err(message) => return bad_query(message),
    };
    let Ok(index) = shared.published.lock() else {
        return storage(&store::Error::Storage);
    };
    let (items, next) = index.page(&filter);
    Json(json!({"items": items, "next": next})).into_response()
}

fn not_found() -> Response {
    problem(
        StatusCode::NOT_FOUND,
        "not_found",
        "Nothing is published under this id",
    )
}

pub(crate) async fn read(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Segment(id): Segment<String>,
    kind: Kind,
) -> Response {
    if let Some(response) = crate::unread(&shared, &headers) {
        return response;
    }
    let Some(submission) = submission_id(kind, &id) else {
        return not_found();
    };
    let entry = match with_store(shared.clone(), move |store| store.get(&submission)).await {
        Ok(entry) => entry,
        Err(store::Error::NotFound) => return not_found(),
        Err(error) => return storage(&error),
    };
    if entry.record.kind != kind {
        return not_found();
    }
    if entry.withdrawal.is_some() {
        return problem(
            StatusCode::GONE,
            "withdrawn",
            "This item was withdrawn from the published data set",
        );
    }
    let Some(decision) = entry.published() else {
        return not_found();
    };
    let Ok(content) = serde_json::from_str::<Value>(accepted(&entry.record, decision)) else {
        return storage(&store::Error::Storage);
    };
    let tags: Vec<Value> = tags(&shared.rules, &content, &decision.report)
        .into_iter()
        .map(|(tag, class, basis, rule)| {
            let mut tag = json!({"id": tag, "class": class, "basis": basis});
            if let Some(rule) = rule {
                tag["rule"] = json!(rule);
            }
            tag
        })
        .collect();
    let mut checks = decision.report.clone();
    if let Some(report) = checks.as_object_mut() {
        report.remove("id");
        report.remove("kind");
    }
    let mut body = json!({
        "id": id,
        "kind": kind,
        "revision": REVISION,
        "published_at": decision.decided_at,
        "tags": tags,
        "checks": checks,
        "content": content,
    });
    if kind == Kind::Recipe {
        body["license"] = content_license(&body["content"]);
    }
    Json(body).into_response()
}

/// A recipe's dedication as stored with the accepted content.
fn content_license(content: &Value) -> Value {
    content["license"].clone()
}
