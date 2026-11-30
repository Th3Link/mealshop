//! The published data set: accepted submissions, readable without a secret unless the
//! operator asks for a token.
//!
//! A published item is derived from the accepted decisions and the submissions they belong
//! to; nothing is copied. An accepted submission whose content names an item in `revises` is
//! the next revision of that item; every other one starts an item. The index holds only what
//! the list endpoints filter and show.
use crate::{
    Shared, checks, problem, storage,
    store::{self, Decision, Kind, Record},
    with_store,
};
use axum::{
    Json,
    extract::{Path as Segment, Query, State, rejection::QueryRejection},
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
const MAX_SEARCH_BYTES: usize = 100;
fn prefix(kind: Kind) -> &'static str {
    match kind {
        Kind::Recipe => "rec-",
        Kind::Ingredient => "ing-",
    }
}

/// The public id of an item: its kind and the number of the submission that started it.
fn public_id(kind: Kind, root: &str) -> String {
    format!("{}{}", prefix(kind), root.trim_start_matches("sub-"))
}

/// The submission that started the item this content revises, if it names one.
pub(crate) fn revised(kind: Kind, content: &Value) -> Option<String> {
    submission_id(kind, content["revises"].as_str()?)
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

/// The tags of a published item. Nutrition and composition tags are published only when the
/// stored rule report derived them; a contributor's statement never publishes one. Condition
/// tags are the declared ones that are in the vocabulary, marked as declared.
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

/// One accepted submission of an item.
struct Revision {
    submission: String,
    /// The number stored with the decision; orders the revisions of an item.
    number: u32,
    decided_at: u64,
    /// False once a moderator withdrew it; it keeps its number.
    live: bool,
    title: String,
    /// The title as it is searched: lower case, single spaces.
    search: String,
    /// The ingredient lines as they are searched (recipes only).
    ingredients: String,
    language: Option<String>,
    tags: Vec<String>,
}

/// A published item: its revisions in the order they were accepted.
struct Item {
    kind: Kind,
    revisions: Vec<Revision>,
}

impl Item {
    fn first(&self) -> u64 {
        self.revisions.first().map_or(0, |r| r.decided_at)
    }

    /// The newest revision that is not withdrawn, with its number.
    fn latest(&self) -> Option<(usize, &Revision)> {
        self.revisions
            .iter()
            .enumerate()
            .rev()
            .find(|(_, revision)| revision.live)
            .map(|(index, revision)| (index + 1, revision))
    }
}

/// Published items in the order they were first published, keyed by the submission that
/// started them.
#[derive(Default)]
pub(crate) struct Index {
    order: BTreeSet<(u64, String)>,
    items: HashMap<String, Item>,
    /// Accepted submission to the item it belongs to.
    roots: HashMap<String, String>,
}

struct Filter {
    kind: Kind,
    tags: Vec<String>,
    language: Option<String>,
    /// Words that must all occur in the title.
    words: Vec<String>,
    /// Words that must all occur in the ingredient lines.
    ingredient_words: Vec<String>,
    after: Option<(u64, String)>,
    limit: usize,
}

impl Index {
    /// Adds an accepted submission; `live` is false when it was withdrawn since.
    pub(crate) fn insert(
        &mut self,
        rules: &checks::Rules,
        record: &Record,
        decision: &Decision,
        live: bool,
    ) {
        let Ok(content) = serde_json::from_str::<Value>(accepted(record, decision)) else {
            return;
        };
        if self.roots.contains_key(&record.id) {
            return;
        }
        let title = match record.kind {
            Kind::Recipe => &content["title"],
            Kind::Ingredient => &content["name"],
        };
        let root = revised(record.kind, &content).unwrap_or_else(|| record.id.clone());
        let revision = Revision {
            submission: record.id.clone(),
            // A decision from before revisions existed started its item.
            number: decision
                .revision
                .unwrap_or(if root == record.id { 1 } else { u32::MAX }),
            decided_at: decision.decided_at,
            live,
            title: title.as_str().unwrap_or_default().to_owned(),
            search: checks::normalize(title.as_str().unwrap_or_default()),
            ingredients: rules.ingredient_search(&content),
            language: content["language"].as_str().map(str::to_owned),
            tags: tags(rules, &content, &decision.report)
                .into_iter()
                .map(|(tag, ..)| tag.to_owned())
                .collect(),
        };
        let item = self.items.entry(root.clone()).or_insert(Item {
            kind: record.kind,
            revisions: Vec::new(),
        });
        self.order.remove(&(item.first(), root.clone()));
        item.revisions.push(revision);
        item.revisions.sort_by(|a, b| {
            (a.number, a.decided_at, &a.submission).cmp(&(b.number, b.decided_at, &b.submission))
        });
        self.order.insert((item.first(), root.clone()));
        self.roots.insert(record.id.clone(), root);
    }

    /// The revision number an acceptance of this content gets: the next one of the item it
    /// revises, or 1 for a new item. Call it and `insert` under the store lock, so that two
    /// acceptances never get the same number.
    pub(crate) fn next_revision(&self, record: &Record, content: &str) -> u32 {
        serde_json::from_str::<Value>(content)
            .ok()
            .and_then(|content| revised(record.kind, &content))
            .and_then(|root| self.items.get(&root))
            .map_or(1, |item| {
                u32::try_from(item.revisions.len())
                    .unwrap_or(u32::MAX)
                    .saturating_add(1)
            })
    }

    /// The item a submission started, if that submission is published as its first revision.
    fn item(&self, kind: Kind, root: &str) -> Option<&Item> {
        self.items
            .get(root)
            .filter(|item| item.kind == kind && item.revisions.iter().any(|r| r.submission == root))
    }

    /// Whether a new revision of this item can be accepted: it exists and is not withdrawn.
    pub(crate) fn revisable(&self, kind: Kind, root: &str) -> bool {
        self.item(kind, root)
            .is_some_and(|item| item.latest().is_some())
    }

    /// The public id and revision number under which an accepted submission is published.
    pub(crate) fn locate(&self, kind: Kind, submission: &str) -> Option<(String, usize)> {
        let root = self.roots.get(submission)?;
        let number = self
            .item(kind, root)?
            .revisions
            .iter()
            .position(|r| r.submission == submission && r.live)?;
        Some((public_id(kind, root), number + 1))
    }

    /// Marks a withdrawn submission; the item shows its newest remaining revision.
    pub(crate) fn withdraw(&mut self, submission: &str) {
        let revision = self
            .roots
            .get(submission)
            .and_then(|root| self.items.get_mut(root))
            .and_then(|item| {
                item.revisions
                    .iter_mut()
                    .find(|r| r.submission == submission)
            });
        if let Some(revision) = revision {
            revision.live = false;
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
            let Some((number, listing)) = self
                .item(filter.kind, &key.1)
                .and_then(|item| item.latest())
            else {
                continue;
            };
            if filter.tags.iter().any(|tag| !listing.tags.contains(tag))
                || filter
                    .words
                    .iter()
                    .any(|word| !listing.search.contains(word))
                || filter
                    .ingredient_words
                    .iter()
                    .any(|word| !listing.ingredients.contains(word))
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
                "id": public_id(filter.kind, &key.1),
                "revision": number,
                "published_at": key.0,
                "revised_at": listing.decided_at,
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
        words: Vec::new(),
        ingredient_words: Vec::new(),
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
            "q" if filter.words.is_empty()
                && (1..=MAX_SEARCH_BYTES).contains(&value.trim().len()) =>
            {
                filter.words = checks::normalize(&value)
                    .split(' ')
                    .map(str::to_owned)
                    .collect();
            }
            "q" => return Err("q must be 1–100 bytes of text and may be given once"),
            "ingredient"
                if filter.ingredient_words.is_empty()
                    && (1..=MAX_SEARCH_BYTES).contains(&value.trim().len()) =>
            {
                filter.ingredient_words = checks::normalize(&value)
                    .split(' ')
                    .map(str::to_owned)
                    .collect();
            }
            "ingredient" => {
                return Err("ingredient must be 1–100 bytes of text and may be given once");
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
                    "Use tag=<id> (repeatable), language=<code>, q=<words in the title>, ingredient=<words in the ingredient lines>, after=<next> and limit=1–100",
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

/// Which revision of an item to read; the newest one that is not withdrawn by default.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Version {
    revision: Option<usize>,
}

fn withdrawn() -> Response {
    problem(
        StatusCode::GONE,
        "withdrawn",
        "This item was withdrawn from the published data set",
    )
}

pub(crate) async fn read(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    Segment(id): Segment<String>,
    version: Result<Query<Version>, QueryRejection>,
    kind: Kind,
) -> Response {
    if let Some(response) = crate::unread(&shared, &headers) {
        return response;
    }
    let Ok(Query(version)) = version else {
        return bad_query("Use revision=<number> or no query");
    };
    let Some(root) = submission_id(kind, &id) else {
        return not_found();
    };
    // Which submission holds the wanted revision, its number, the newest one and the dates.
    let chosen = {
        let Ok(index) = shared.published.lock() else {
            return storage(&store::Error::Storage);
        };
        let Some(item) = index.item(kind, &root) else {
            return not_found();
        };
        let latest = item.latest().map(|(number, _)| number);
        let wanted = match version.revision {
            Some(number) => number
                .checked_sub(1)
                .and_then(|i| item.revisions.get(i))
                .map(|r| (number, r)),
            None => item.latest(),
        };
        match wanted {
            Some((number, revision)) if revision.live => {
                Ok((revision.submission.clone(), number, latest, item.first()))
            }
            // A number that was never given is unknown; everything else was withdrawn.
            None if version.revision.is_some() => Err(not_found()),
            _ => Err(withdrawn()),
        }
    };
    let (submission, number, latest, first) = match chosen {
        Ok(chosen) => chosen,
        Err(response) => return response,
    };
    let entry = match with_store(shared.clone(), move |store| store.get(&submission)).await {
        Ok(entry) => entry,
        Err(store::Error::NotFound) => return not_found(),
        Err(error) => return storage(&error),
    };
    let Some(decision) = entry.published() else {
        return withdrawn();
    };
    let Ok(mut content) = serde_json::from_str::<Value>(accepted(&entry.record, decision)) else {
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
    // The link to the item is the id it is read under, not content.
    if let Some(content) = content.as_object_mut() {
        content.remove("revises");
    }
    let mut body = json!({
        "id": id,
        "kind": kind,
        "revision": number,
        "latest_revision": latest,
        "published_at": first,
        "revised_at": decision.decided_at,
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
