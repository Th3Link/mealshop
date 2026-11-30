//! Declared starting preferences (F41 AC9/10, ADR 0048): what a person said about a few starter
//! dishes at setup. It is a statement, not observed cooking; it never enters the cooking history
//! or the learned aggregates, and hard dietary rules are evaluated elsewhere and always first.
use crate::household::{self, Authority, Shared};
use axum::{
    Extension, Json, Router,
    extract::{Path as Segment, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, put},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_DISHES: usize = 24;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
enum Rating {
    Like,
    Neutral,
    Dislike,
}
/// One rated starter dish, in the person's own order. Title and tags are copied as published so
/// that the statement stays readable when the recipe server is unreachable or the dish is gone.
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Dish {
    id: String,
    title: String,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    rating: Rating,
}
fn slug(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}
impl Dish {
    fn valid(&self) -> bool {
        self.id.strip_prefix("rec-").is_some_and(|hex| {
            hex.len() == 32
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }) && !self.title.trim().is_empty()
            && self.title.chars().count() <= 200
            && !self.title.chars().any(char::is_control)
            && self.language.as_deref().is_none_or(|l| {
                (2..=16).contains(&l.len())
                    && l.split('-')
                        .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric()))
            })
            && self.tags.len() <= 50
            && self.tags.iter().all(|t| slug(t, 64))
            && self.tags.iter().collect::<BTreeSet<_>>().len() == self.tags.len()
    }
}
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Statement {
    /// Unix seconds, set by this service when the statement is saved.
    declared_at: i64,
    /// HTTPS origin the dishes were read from.
    source: String,
    dishes: Vec<Dish>,
}
fn source_valid(source: &str) -> bool {
    source.strip_prefix("https://").is_some_and(|host| {
        !host.is_empty()
            && host.len() <= 253
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'))
    })
}
impl Statement {
    fn valid(&self) -> bool {
        self.declared_at >= 0
            && source_valid(&self.source)
            && (1..=MAX_DISHES).contains(&self.dishes.len())
            && self.dishes.iter().all(Dish::valid)
            && self
                .dishes
                .iter()
                .map(|d| &d.id)
                .collect::<BTreeSet<_>>()
                .len()
                == self.dishes.len()
    }
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Data {
    schema_version: u32,
    revision: u64,
    people: BTreeMap<String, Statement>,
}
pub(crate) struct Store {
    path: PathBuf,
    data: Data,
    writable: bool,
}
impl Store {
    pub(crate) fn open(directory: &Path) -> Result<Self, String> {
        // The file is replaced by rename; a leftover pending file was never published.
        let pending = directory.join(".taste.pending");
        if pending.exists() {
            fs::remove_file(&pending).map_err(|_| "Cannot clear interrupted taste write")?;
        }
        let path = directory.join("taste.json");
        let data = if path.exists() {
            let mut bytes = Vec::new();
            File::open(&path)
                .and_then(|f| f.take(4_194_305).read_to_end(&mut bytes))
                .map_err(|_| "Cannot read declared preferences")?;
            if bytes.len() > 4_194_304 {
                return Err("Declared preferences exceed 4 MiB".to_owned());
            }
            serde_json::from_slice(&bytes).map_err(|_| "Invalid declared preferences")?
        } else {
            Data {
                schema_version: 1,
                ..Data::default()
            }
        };
        if data.schema_version != 1
            || data.people.len() > 200
            || !data.people.values().all(Statement::valid)
        {
            return Err("Invalid declared preferences".to_owned());
        }
        Ok(Self {
            path,
            data,
            writable: true,
        })
    }
    fn persist(&mut self, data: Data) -> Result<(), &'static str> {
        if !self.writable {
            return Err("taste_storage_failed");
        }
        let bytes = serde_json::to_vec(&data).map_err(|_| "taste_storage_failed")?;
        let pending = self.path.with_file_name(".taste.pending");
        let write = || -> std::io::Result<()> {
            let mut options = OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&pending)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            fs::rename(&pending, &self.path)?;
            File::open(
                self.path
                    .parent()
                    .ok_or_else(|| std::io::Error::other("parent"))?,
            )?
            .sync_all()
        };
        if write().is_err() {
            self.writable = false;
            return Err("taste_storage_failed");
        }
        self.data = data;
        Ok(())
    }
    /// Replaces (`Some`) or erases (`None`) one person's statement. Statements of people who are
    /// no longer `members` leave with the same write; nothing else is touched.
    fn replace(
        &mut self,
        person: &str,
        expected: u64,
        declared: Option<Statement>,
        members: &BTreeSet<String>,
    ) -> Result<u64, &'static str> {
        if expected != self.data.revision {
            return Err("taste_conflict");
        }
        if declared.as_ref().is_some_and(|d| !d.valid()) {
            return Err("taste_invalid");
        }
        let mut data = self.data.clone();
        data.people.retain(|id, _| members.contains(id));
        match declared {
            Some(declared) => {
                data.people.insert(person.to_owned(), declared);
            }
            None => {
                if data.people.remove(person).is_none() {
                    return Err("taste_not_found");
                }
            }
        }
        data.revision = data.revision.checked_add(1).ok_or("taste_invalid")?;
        self.persist(data)?;
        Ok(self.data.revision)
    }
}

/// Most points the declared statements can add to one recipe: less than a single five-star
/// rating adds once cooking history is learned (ADR 0053).
const MAX_PLUS: usize = 40;
/// Per attendee, the composition tags of dishes they liked more often than not.
pub(crate) struct Liked {
    people: Vec<BTreeSet<&'static str>>,
}
impl Liked {
    /// Reads the statements of the `attendees` of one meal. People without a statement count
    /// as attendees who declared nothing.
    pub(crate) fn of(
        state: &household::Household,
        attendees: &[String],
    ) -> Result<Self, &'static str> {
        let store = state.taste.lock().map_err(|_| "history_storage_failed")?;
        let people = attendees
            .iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|id| {
                let dishes = store.data.people.get(id).map(|s| s.dishes.as_slice());
                crate::composition::TAGS
                    .into_iter()
                    .filter(|tag| {
                        let count = |rating| {
                            dishes
                                .unwrap_or_default()
                                .iter()
                                .filter(|d| d.rating == rating && d.tags.iter().any(|t| t == tag))
                                .count()
                        };
                        count(Rating::Like) > count(Rating::Dislike)
                    })
                    .collect()
            })
            .collect();
        Ok(Self { people })
    }
    /// The plus for a recipe with these ingredient lines: the share of attendees who liked a
    /// dish with one of the recipe's derived tags, scaled to at most [`MAX_PLUS`].
    pub(crate) fn plus(&self, ingredients: &[&str]) -> crate::feedback::ranking::Declared {
        let derived = crate::composition::tags(ingredients);
        let tags: Vec<_> = derived
            .iter()
            .copied()
            .filter(|tag| self.people.iter().any(|liked| liked.contains(tag)))
            .collect();
        let sharing = self
            .people
            .iter()
            .filter(|liked| derived.iter().any(|tag| liked.contains(tag)))
            .count();
        let points = (sharing * MAX_PLUS)
            .checked_div(self.people.len())
            .and_then(|points| i32::try_from(points).ok())
            .unwrap_or(0);
        crate::feedback::ranking::Declared {
            points,
            rule: (points > 0).then(crate::composition::version),
            tags,
        }
    }
}

pub(crate) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/household/taste", get(read))
        .route(
            "/api/household/people/{person}/taste",
            put(save).delete(erase),
        )
}
fn failure(code: &'static str) -> Response {
    household::reply(
        match code {
            "taste_write_required" => StatusCode::FORBIDDEN,
            "taste_not_found" | "taste_person_missing" => StatusCode::NOT_FOUND,
            "taste_conflict" => StatusCode::CONFLICT,
            "taste_storage_failed" => StatusCode::SERVICE_UNAVAILABLE,
            _ => StatusCode::UNPROCESSABLE_ENTITY,
        },
        json!({"code":code}),
    )
}
fn members(state: &Shared) -> Result<BTreeSet<String>, &'static str> {
    state
        .store
        .lock()
        .map(|store| store.data.members.iter().map(|m| m.id.clone()).collect())
        .map_err(|_| "taste_storage_failed")
}
fn view(state: &Shared) -> Result<serde_json::Value, &'static str> {
    let members = members(state)?;
    let store = state.taste.lock().map_err(|_| "taste_storage_failed")?;
    // A statement of a person who was removed is not shown.
    let people: BTreeMap<_, _> = store
        .data
        .people
        .iter()
        .filter(|(id, _)| members.contains(*id))
        .collect();
    Ok(
        json!({"revision":store.data.revision,"max_dishes":MAX_DISHES,"basis":"declared_at_setup","people":people}),
    )
}
async fn read(State(state): State<Shared>, headers: HeaderMap) -> Response {
    if !household::authorized(&state, &headers) {
        return household::denied();
    }
    match view(&state) {
        Ok(value) => household::reply(StatusCode::OK, value),
        Err(code) => failure(code),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    expected_revision: u64,
    source: String,
    dishes: Vec<Dish>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Guard {
    expected_revision: u64,
}
fn write(
    state: &Shared,
    headers: &HeaderMap,
    who: Option<Extension<Authority>>,
    person: &str,
    expected: u64,
    declared: Option<Statement>,
) -> Response {
    if !household::authorized(state, headers) {
        return household::denied();
    }
    let actor = household::authority(state, headers, who);
    if !household::can_write(state, headers) || actor.role == crate::membership::Role::Reader {
        return failure("taste_write_required");
    }
    let result = members(state).and_then(|members| {
        if !members.contains(person) {
            return Err("taste_person_missing");
        }
        state
            .taste
            .lock()
            .map_err(|_| "taste_storage_failed")?
            .replace(person, expected, declared, &members)
    });
    match result.and_then(|_| view(state)) {
        Ok(value) => household::reply(StatusCode::OK, value),
        Err(code) => failure(code),
    }
}
async fn save(
    State(state): State<Shared>,
    headers: HeaderMap,
    who: Option<Extension<Authority>>,
    Segment(person): Segment<String>,
    body: Result<Json<Input>, JsonRejection>,
) -> Response {
    let Ok(Json(input)) = body else {
        return failure("taste_invalid");
    };
    let Ok(now) = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| ())
        .and_then(|d| i64::try_from(d.as_secs()).map_err(|_| ()))
    else {
        return failure("taste_storage_failed");
    };
    write(
        &state,
        &headers,
        who,
        &person,
        input.expected_revision,
        Some(Statement {
            declared_at: now,
            source: input.source,
            dishes: input.dishes,
        }),
    )
}
async fn erase(
    State(state): State<Shared>,
    headers: HeaderMap,
    who: Option<Extension<Authority>>,
    Segment(person): Segment<String>,
    body: Result<Json<Guard>, JsonRejection>,
) -> Response {
    let Ok(Json(input)) = body else {
        return failure("taste_invalid");
    };
    write(
        &state,
        &headers,
        who,
        &person,
        input.expected_revision,
        None,
    )
}
