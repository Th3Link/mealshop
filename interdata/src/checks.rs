//! Stage 1 of the check pipeline: deterministic rules (F43 slice 2).
//!
//! A report is a pure function of the stored upload and the embedded reference data, so it is
//! computed on request and not stored. Findings are suggestions; the submission is never
//! changed. Whatever the rules cannot settle is marked `open` for a later stage or a reviewer.
use crate::{
    decimal::Micro,
    model,
    store::{Kind, Record},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Version of the rule set; part of every report so that results stay attributable.
pub(crate) const RULES_VERSION: &str = "interdata-rules-4";
const STAGE: &str = "rules";
/// Units of the catalogue's nutrient ids; the same table as `src/nutrition/nutrients.rs` of
/// the household server (a test compares them).
const NUTRIENT_UNITS: &[(&str, &str)] = &[
    ("energy_kcal", "kcal"),
    ("energy_kj", "kJ"),
    ("total_sugars", "g"),
    ("saturated_fat", "g"),
    ("salt", "g"),
    ("protein", "g"),
    ("fat", "g"),
    ("carbohydrate", "g"),
    ("available_carbohydrate", "g"),
    ("fibre", "g"),
    ("calcium", "mg"),
    ("iron", "mg"),
    ("magnesium", "mg"),
    ("potassium", "mg"),
    ("sodium", "mg"),
    ("vitamin_c", "mg"),
    ("folate", "µg"),
    ("food_folate", "µg"),
    ("beta_glucan", "g"),
    ("soluble_fibre", "g"),
];
/// Mass times reading is in 10⁻¹² units per 100 g; this divisor turns the sum into the unit.
const PER_100_G: u128 = 100_000_000_000_000;
const NUTRITION_BASIS: &str = "Line masses times the catalogue readings per 100 g edible portion of the matched ingredients as entered: reference compositions, not measurements of the products used, and without cooking losses or yield.";
const NUTRITION_ROUNDING: &str =
    "Two decimal places, half up, from exact sums; per serving is divided before rounding.";
/// A line above this mass per serving is flagged for a second look. A heuristic, not a limit.
const GRAMS_PER_SERVING_FLAG: u32 = 2000;

#[derive(Deserialize)]
struct CatalogueFile {
    version: String,
    ingredients: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    name: String,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    translations: BTreeMap<String, Translation>,
    #[serde(default)]
    nutrients: BTreeMap<String, Amount>,
}

#[derive(Deserialize)]
struct Translation {
    name: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
}

#[derive(Deserialize)]
struct Amount {
    amount: Option<String>,
}

#[derive(Deserialize)]
struct ConversionFile {
    version: String,
    entries: Vec<Conversion>,
}

#[derive(Deserialize)]
struct Conversion {
    id: String,
    unit: String,
    evidence: Evidence,
}

#[derive(Deserialize)]
struct Evidence {
    ingredient_id: String,
    grams_per_base_unit: String,
    source_url: String,
    version: String,
    uncertainty: String,
}

#[derive(Deserialize)]
struct CompositionFile {
    version: String,
    entries: Vec<Identity>,
}

/// What one catalogue ingredient is by the identity of its source record
/// (`data/composition.json`). An ingredient without an entry is unknown.
#[derive(Deserialize)]
struct Identity {
    ingredient_id: String,
    origin: String,
    gluten_cereal: bool,
    lactose: Lactose,
    slaughter_products: Slaughter,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Lactose {
    None,
    Contains,
    Free,
    Unknown,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Slaughter {
    None,
    Contains,
    Unknown,
}

/// How a composition tag follows from the identities of the matched ingredients, as stated
/// in the vocabulary clients read.
#[derive(Deserialize)]
#[serde(tag = "check", rename_all = "snake_case")]
enum CompositionRule {
    /// Every ingredient has one of these origins.
    OriginsOnly {
        origins: Vec<String>,
        /// Also none may contain, or possibly contain, products of slaughter.
        #[serde(default)]
        without_slaughter_products: bool,
    },
    /// At least one ingredient has one of these origins.
    OriginPresent { origins: Vec<String> },
    /// No ingredient is, or is made of, a cereal containing gluten.
    NoGlutenCereal,
    /// No ingredient contains lactose.
    NoLactose,
}

#[derive(Deserialize)]
struct TagFile {
    version: String,
    tags: Vec<Tag>,
}

#[derive(Deserialize)]
struct Tag {
    id: String,
    class: String,
    rule: Option<TagRule>,
}

/// How a nutrition tag is calculated, as stated in the vocabulary clients read: every
/// condition must hold.
#[derive(Deserialize)]
struct TagRule {
    #[serde(default)]
    conditions: Vec<RuleCondition>,
    /// Set instead of conditions for a composition tag.
    composition: Option<CompositionRule>,
}

#[derive(Deserialize)]
struct RuleCondition {
    kind: RuleKind,
    nutrient: String,
    compare: Compare,
    threshold: String,
    unit: String,
    kcal_per_gram: Option<String>,
}

#[derive(Clone, Copy, Deserialize, serde::Serialize)]
enum RuleKind {
    /// Share of the recipe's energy that comes from the nutrient, in percent.
    #[serde(rename = "energy_share")]
    EnergyShare,
    /// Grams of the nutrient per 100 kcal.
    #[serde(rename = "per_100_kcal")]
    Per100Kcal,
    /// Grams of the nutrient in one serving.
    #[serde(rename = "per_serving")]
    PerServing,
}

#[derive(Clone, Copy, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Compare {
    AtLeast,
    AtMost,
}

/// One parsed condition of a derived tag.
struct Condition {
    kind: RuleKind,
    nutrient: String,
    compare: Compare,
    threshold: Micro,
    unit: String,
    kcal_per_gram: Micro,
}

/// The parsed rule of one derived tag.
struct Derivation {
    tag: String,
    conditions: Vec<Condition>,
}

/// Exact sums of a fully resolved recipe: mass times reading per nutrient (10⁻¹² units per
/// 100 g), and the stated servings.
struct Sums<'a> {
    nutrients: BTreeMap<&'a str, u128>,
    servings: Option<u32>,
}

/// Reference data the rules compare uploads with.
pub(crate) struct Rules {
    catalogue_version: String,
    /// Normalized name or alias in any language to the ingredient ids that carry it.
    names: BTreeMap<String, BTreeSet<String>>,
    /// Ingredient id to its English catalogue name.
    labels: BTreeMap<String, String>,
    /// Ingredient id to whether the catalogue has an energy reading for it.
    /// Readings per 100 g edible portion of each catalogue ingredient, by nutrient id.
    profiles: BTreeMap<String, BTreeMap<String, Micro>>,
    nutrients: BTreeSet<String>,
    conversions_version: String,
    conversions: BTreeMap<(String, String), Vec<Conversion>>,
    tags_version: String,
    tags: BTreeMap<String, String>,
    derivations: Vec<Derivation>,
    composition_version: String,
    identities: BTreeMap<String, Identity>,
    compositions: Vec<(String, CompositionRule)>,
    vocabulary: Value,
}

#[derive(Clone, Copy)]
enum Level {
    /// Worth knowing; nothing to resolve.
    Info,
    /// Not settled by the rules; a later stage or a reviewer decides.
    Open,
}

#[derive(Default)]
struct Findings(Vec<Value>);

impl Findings {
    fn add(
        &mut self,
        kind: &str,
        level: Level,
        line: Option<usize>,
        message: String,
        evidence: Value,
    ) {
        let (severity, open) = match level {
            Level::Info => ("info", false),
            Level::Open => ("warning", true),
        };
        let mut finding = json!({
            "kind": kind,
            "severity": severity,
            "open": open,
            "stage": STAGE,
            "rule": format!("{kind}/1"),
            "line": line,
        });
        finding["message"] = Value::String(message);
        finding["evidence"] = evidence;
        self.0.push(finding);
    }
}

pub(crate) fn normalize(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The units the recipe model knows; anything else stays as written and is reported.
fn canonical_unit(written: &str) -> Option<&'static str> {
    let lower = written.trim().trim_end_matches('.').to_lowercase();
    Some(match lower.as_str() {
        "g" | "gr" | "gram" | "grams" | "gramm" => "g",
        "kg" | "kilogram" | "kilograms" | "kilogramm" => "kg",
        "ml" | "milliliter" | "milliliters" | "millilitre" | "millilitres" => "ml",
        "l" | "liter" | "liters" | "litre" | "litres" => "l",
        "tsp" | "teaspoon" | "teaspoons" | "tl" | "teelöffel" => "tsp",
        "tbsp" | "tablespoon" | "tablespoons" | "el" | "esslöffel" => "tbsp",
        "piece" | "pieces" | "pc" | "pcs" | "stück" | "stk" => "piece",
        _ => return None,
    })
}

/// What a written line states: `<decimal> [unit] <name>`, with a decimal point or comma.
struct Written {
    amount: Option<String>,
    unit: Option<&'static str>,
    name: String,
}

fn number(token: &str) -> Option<String> {
    let decimal = if token.matches(',').count() == 1 && !token.contains('.') {
        token.replace(',', ".")
    } else {
        token.to_owned()
    };
    model::decimal(&decimal).then_some(decimal)
}

/// Reads a leading amount and unit. Ranges, fractions and anything else leave the whole text
/// as the name, so nothing is guessed.
fn written(text: &str) -> Written {
    let whole = || Written {
        amount: None,
        unit: None,
        name: text.trim().to_owned(),
    };
    let mut words = text.split_whitespace();
    let Some(first) = words.next() else {
        return whole();
    };
    let split = first
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(first.len());
    let (head, glued) = first.split_at(split);
    let Some(amount) = number(head) else {
        return whole();
    };
    let rest: Vec<&str> = words.collect();
    let (unit, name) = if glued.is_empty() {
        match rest.split_first() {
            Some((word, tail)) if canonical_unit(word).is_some() => (canonical_unit(word), tail),
            _ => (None, rest.as_slice()),
        }
    } else {
        match canonical_unit(glued) {
            Some(unit) => (Some(unit), rest.as_slice()),
            None => return whole(),
        }
    };
    Written {
        amount: Some(amount),
        unit,
        name: name.join(" "),
    }
}

/// A recipe line the rules could not settle, as it is put to a model: its text and the
/// catalogue ingredients it may be, by id and English name.
pub(crate) struct OpenLine {
    pub(crate) line: usize,
    pub(crate) text: String,
    pub(crate) candidates: Vec<(String, String)>,
}

/// Most candidates offered for one line.
const MAX_CANDIDATES: usize = 12;

struct Matched {
    status: &'static str,
    id: Option<String>,
    candidates: Vec<String>,
}

impl Rules {
    /// Loads the reference data compiled into the binary.
    pub(crate) fn embedded() -> Result<Self, String> {
        Self::load(
            include_str!("../../data/catalogue.json"),
            include_str!("../../data/conversions.json"),
            include_str!("../../data/composition.json"),
            include_str!("../tags.json"),
        )
    }

    fn load(
        catalogue: &str,
        conversions: &str,
        composition: &str,
        tags: &str,
    ) -> Result<Self, String> {
        let composition: CompositionFile =
            serde_json::from_str(composition).map_err(|e| format!("composition: {e}"))?;
        let catalogue: CatalogueFile =
            serde_json::from_str(catalogue).map_err(|e| format!("catalogue: {e}"))?;
        let conversion_file: ConversionFile =
            serde_json::from_str(conversions).map_err(|e| format!("conversions: {e}"))?;
        let vocabulary: Value = serde_json::from_str(tags).map_err(|e| format!("tags: {e}"))?;
        let tag_file: TagFile =
            serde_json::from_value(vocabulary.clone()).map_err(|e| format!("tags: {e}"))?;
        let mut names: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut profiles = BTreeMap::new();
        let mut nutrients = BTreeSet::new();
        let mut labels = BTreeMap::new();
        for entry in catalogue.ingredients {
            labels.insert(entry.id.clone(), entry.name.clone());
            let translated = entry
                .translations
                .values()
                .flat_map(|t| t.name.iter().chain(&t.aliases));
            for name in std::iter::once(&entry.name)
                .chain(&entry.aliases)
                .chain(translated)
            {
                let key = normalize(name);
                if !key.is_empty() {
                    names.entry(key).or_default().insert(entry.id.clone());
                }
            }
            nutrients.extend(entry.nutrients.keys().cloned());
            let readings = entry
                .nutrients
                .into_iter()
                .filter_map(|(id, reading)| Some((id, Micro::parse(reading.amount.as_deref()?)?)))
                .collect();
            profiles.insert(entry.id, readings);
        }
        let mut derivations = Vec::new();
        let mut compositions = Vec::new();
        let mut tag_classes = BTreeMap::new();
        for tag in tag_file.tags {
            tag_classes.insert(tag.id.clone(), tag.class);
            let Some(rule) = tag.rule else { continue };
            if let Some(composition) = rule.composition {
                compositions.push((tag.id, composition));
                continue;
            }
            let number = |text: &str| {
                Micro::parse(text)
                    .ok_or_else(|| format!("tags: {}: \"{text}\" is not a decimal", tag.id))
            };
            let mut conditions = Vec::new();
            for condition in &rule.conditions {
                conditions.push(Condition {
                    kind: condition.kind,
                    nutrient: condition.nutrient.clone(),
                    compare: condition.compare,
                    threshold: number(&condition.threshold)?,
                    unit: condition.unit.clone(),
                    kcal_per_gram: number(condition.kcal_per_gram.as_deref().unwrap_or("0"))?,
                });
            }
            if conditions.is_empty() {
                return Err(format!("tags: {}: a rule needs a condition", tag.id));
            }
            derivations.push(Derivation {
                tag: tag.id,
                conditions,
            });
        }
        let mut conversions: BTreeMap<(String, String), Vec<Conversion>> = BTreeMap::new();
        for entry in conversion_file.entries {
            conversions
                .entry((entry.evidence.ingredient_id.clone(), entry.unit.clone()))
                .or_default()
                .push(entry);
        }
        Ok(Self {
            catalogue_version: catalogue.version,
            names,
            labels,
            profiles,
            nutrients,
            conversions_version: conversion_file.version,
            conversions,
            tags_version: tag_file.version,
            derivations,
            tags: tag_classes,
            composition_version: composition.version,
            identities: composition
                .entries
                .into_iter()
                .map(|identity| (identity.ingredient_id.clone(), identity))
                .collect(),
            compositions,
            vocabulary,
        })
    }

    /// Catalogue ingredients whose names share a word with what was written, best first. A
    /// plain lexical shortlist to keep a model's choice inside the catalogue; it matches
    /// nothing by itself.
    fn shortlist(&self, written: &str) -> Vec<String> {
        let wanted = normalize(written);
        let words: Vec<&str> = wanted.split(' ').filter(|w| w.len() >= 3).collect();
        let mut scores: BTreeMap<&String, usize> = BTreeMap::new();
        for (name, ids) in &self.names {
            let score = words
                .iter()
                .filter(|word| {
                    name.split(' ')
                        .filter(|part| part.len() >= 3)
                        .any(|part| part.contains(**word) || word.contains(part))
                })
                .count();
            for id in ids.iter().filter(|_| score > 0) {
                let best = scores.entry(id).or_default();
                *best = (*best).max(score);
            }
        }
        let mut ranked: Vec<(&String, usize)> = scores.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        ranked
            .into_iter()
            .take(MAX_CANDIDATES)
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// The lines of a recipe's rule report that a model may help with: a written line whose
    /// ingredient is not matched or whose amount could not be read.
    pub(crate) fn open_lines(&self, report: &Value) -> Vec<OpenLine> {
        let mut open = Vec::new();
        for line in report["lines"].as_array().into_iter().flatten() {
            let (Some(number), Some(text)) = (line["line"].as_u64(), line["text"].as_str()) else {
                continue;
            };
            let unmatched = line["ingredient"]["id"].is_null();
            if !unmatched && !line["amount"].is_null() {
                continue;
            }
            let listed: Vec<String> = line["ingredient"]["candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| id.as_str().map(str::to_owned))
                .collect();
            let ids = match line["ingredient"]["id"].as_str() {
                Some(id) => vec![id.to_owned()],
                None if listed.is_empty() => self.shortlist(&written(text).name),
                None => listed,
            };
            open.push(OpenLine {
                line: usize::try_from(number).unwrap_or(usize::MAX),
                text: text.to_owned(),
                candidates: ids
                    .into_iter()
                    .filter_map(|id| Some((self.labels.get(&id)?.clone(), id)))
                    .map(|(label, id)| (id, label))
                    .collect(),
            });
        }
        open
    }

    /// The class of a tag of the vocabulary.
    /// What the ingredient lines of an uploaded recipe can be searched by, lower case: the
    /// written text and, for a line that names a catalogue ingredient, that ingredient's name
    /// and id.
    pub(crate) fn ingredient_search(&self, content: &Value) -> String {
        let mut found = Vec::new();
        for line in content["ingredients"].as_array().into_iter().flatten() {
            if let Some(text) = line["text"].as_str() {
                found.push(normalize(text));
            }
            if let Some(id) = line["ingredient_id"].as_str() {
                found.push(normalize(&id.replace('-', " ")));
                if let Some(name) = self.labels.get(id) {
                    found.push(normalize(name));
                }
            }
        }
        found.join(" | ")
    }

    pub(crate) fn tag_class(&self, tag: &str) -> Option<&str> {
        self.tags.get(tag).map(String::as_str)
    }

    /// The closed tag vocabulary as published to clients.
    pub(crate) fn vocabulary(&self) -> &Value {
        &self.vocabulary
    }

    /// Exact matches only: the whole name, or the part before a comma or parenthesis.
    fn lookup(&self, name: &str) -> BTreeSet<String> {
        let full = normalize(name);
        let head = normalize(name.split([',', '(']).next().unwrap_or(""));
        [full, head]
            .iter()
            .find_map(|key| self.names.get(key))
            .cloned()
            .unwrap_or_default()
    }

    fn ingredient_of(&self, n: usize, line: &model::Line, name: &str, f: &mut Findings) -> Matched {
        let found = |status, id| Matched {
            status,
            id,
            candidates: Vec::new(),
        };
        if let Some(declared) = &line.ingredient_id {
            if self.profiles.contains_key(declared) {
                return found("matched", Some(declared.clone()));
            }
            f.add(
                "unknown_ingredient_id",
                Level::Open,
                Some(n),
                format!("Line {n}: the catalogue has no ingredient \"{declared}\""),
                json!({"ingredient_id": declared}),
            );
            return found("unknown_id", None);
        }
        if name.is_empty() {
            return found("missing", None);
        }
        let mut ids: Vec<String> = self.lookup(name).into_iter().collect();
        match ids.len() {
            1 => found("matched", ids.pop()),
            0 => {
                f.add(
                    "ingredient_unmatched",
                    Level::Open,
                    Some(n),
                    format!("Line {n}: no catalogue name or alias equals \"{name}\""),
                    json!({"name": name}),
                );
                found("unmatched", None)
            }
            _ => {
                f.add(
                    "ingredient_ambiguous",
                    Level::Open,
                    Some(n),
                    format!("Line {n}: \"{name}\" names several catalogue ingredients; one has to be chosen"),
                    json!({"name": name, "candidates": ids}),
                );
                Matched {
                    status: "ambiguous",
                    id: None,
                    candidates: ids,
                }
            }
        }
    }

    /// Grams of a normalized quantity: stated mass, or a conversion with retained evidence.
    fn grams(&self, amount: Micro, unit: &str, id: Option<&String>) -> (Option<Micro>, Value) {
        if unit == "g" {
            return (Some(amount), Value::Null);
        }
        let entries = id.and_then(|id| self.conversions.get(&(id.clone(), unit.to_owned())));
        let Some([only]) = entries.map(Vec::as_slice) else {
            return (None, Value::Null);
        };
        let grams = Micro::parse(&only.evidence.grams_per_base_unit).and_then(|g| amount.times(g));
        match grams {
            Some(grams) => (
                Some(grams),
                json!({
                    "conversion_id": only.id,
                    "grams_per_unit": only.evidence.grams_per_base_unit,
                    "source_url": only.evidence.source_url,
                    "version": only.evidence.version,
                    "uncertainty": only.evidence.uncertainty,
                }),
            ),
            None => (None, Value::Null),
        }
    }

    fn line(
        &self,
        n: usize,
        line: &model::Line,
        servings: Option<u32>,
        f: &mut Findings,
    ) -> (Value, Result<(String, Micro), &'static str>) {
        let text = written(line.text.as_deref().unwrap_or(""));
        // Structured fields win; a line that states any of them is not read for the others.
        let structured = line.amount.is_some() || line.unit.is_some();
        let amount_text = if structured {
            line.amount.clone()
        } else {
            text.amount
        };
        let amount = amount_text.as_deref().and_then(Micro::parse);
        let unit = match &line.unit {
            Some(stated) => {
                let unit = canonical_unit(stated);
                if unit.is_none() {
                    f.add(
                        "unknown_unit",
                        Level::Open,
                        Some(n),
                        format!("Line {n}: the unit \"{stated}\" is not one of g, kg, ml, l, tsp, tbsp or piece; it is kept as written"),
                        json!({"unit": stated}),
                    );
                }
                unit
            }
            None if structured => None,
            None => text.unit,
        };
        let matched = self.ingredient_of(n, line, &text.name, f);
        let thousand = Micro::whole(1000);
        let normalized = amount.zip(unit).and_then(|(a, u)| match u {
            "kg" => a.times(thousand).map(|v| (v, "g")),
            "l" => a.times(thousand).map(|v| (v, "ml")),
            other => Some((a, other)),
        });
        let (grams, evidence) = normalized.map_or((None, Value::Null), |(a, u)| {
            self.grams(a, u, matched.id.as_ref())
        });
        if amount.is_some_and(Micro::is_zero) {
            f.add(
                "zero_amount",
                Level::Open,
                Some(n),
                format!("Line {n}: the amount is zero"),
                Value::Null,
            );
        }
        let limit =
            servings.and_then(|s| Micro::whole(GRAMS_PER_SERVING_FLAG).times(Micro::whole(s)));
        if let (Some(grams), Some(limit)) = (grams, limit)
            && grams > limit
        {
            f.add(
                "amount_implausible",
                Level::Open,
                Some(n),
                format!("Line {n}: more than {GRAMS_PER_SERVING_FLAG} g per serving; check amount, unit and servings"),
                json!({"grams": grams.to_string(), "servings": servings}),
            );
        }
        // What the nutrition sum needs from this line, or what is missing for it.
        let part = match (&matched.id, grams) {
            (None, _) => Err("ingredient"),
            (Some(_), None) => Err("mass"),
            (Some(id), Some(_)) if !self.has_energy(id) => Err("nutrition_profile"),
            (Some(id), Some(grams)) => Ok((id.clone(), grams)),
        };
        let value = json!({
            "line": n,
            "text": line.text,
            "ingredient": {
                "status": matched.status,
                "id": matched.id,
                "candidates": matched.candidates,
            },
            "amount": amount_text,
            "unit": line.unit.as_deref().or(unit),
            "normalized": normalized.map(|(a, u)| json!({"amount": a.to_string(), "unit": u})),
            "grams": grams.map(|g| g.to_string()),
            "grams_evidence": evidence,
        });
        (value, part)
    }

    fn tag(&self, tag: &str, derived: &[Value], f: &mut Findings) {
        let evidence = json!({"tag": tag, "vocabulary": self.tags_version});
        let outcome = derived.iter().find(|d| d["id"] == tag);
        if let Some(outcome) = outcome.filter(|d| d["status"] != "unknown") {
            let met = outcome["status"] == "met";
            f.add(
                if met { "tag_confirmed" } else { "tag_contradicted" },
                if met { Level::Info } else { Level::Open },
                None,
                if met {
                    format!("The declared tag \"{tag}\" matches what was derived from the recipe")
                } else {
                    format!("The declared tag \"{tag}\" contradicts what was derived from the recipe; it will not be published")
                },
                json!({"tag": tag, "vocabulary": self.tags_version, "derived": outcome}),
            );
            return;
        }
        match self.tags.get(tag).map(String::as_str) {
            None => f.add(
                "unknown_tag",
                Level::Open,
                None,
                format!("The tag \"{tag}\" is not in the vocabulary; see GET /v1/tags"),
                evidence,
            ),
            Some("condition") => f.add(
                "condition_tag_unverified",
                Level::Info,
                None,
                format!("\"{tag}\" is an unverified suitability hint, not a medical statement; no rule reviews it yet"),
                evidence,
            ),
            Some(class) => f.add(
                "declared_tag_unconfirmed",
                Level::Open,
                None,
                format!("The {class} tag \"{tag}\" was declared but could not be derived from the recipe; it will not be published"),
                evidence,
            ),
        }
    }

    fn recipe(&self, recipe: &model::Recipe) -> Value {
        let mut f = Findings::default();
        let mut lines = Vec::new();
        let mut incomplete = Vec::new();
        let mut parts = Vec::new();
        for (index, line) in recipe.ingredients.iter().enumerate() {
            let (value, part) = self.line(index + 1, line, recipe.servings, &mut f);
            lines.push(value);
            match part {
                Ok(part) => parts.push(part),
                Err(missing) => incomplete.push(json!({"line": index + 1, "missing": missing})),
            }
        }
        let (nutrition, sums) = if incomplete.is_empty() {
            let (nutrition, sums) = self.nutrition(&parts, recipe.servings);
            (nutrition, Some(sums))
        } else {
            (json!({"status": "incomplete", "missing": incomplete}), None)
        };
        let ingredients: Vec<Option<&str>> = lines
            .iter()
            .map(|line| line["ingredient"]["id"].as_str())
            .collect();
        let derived: Vec<Value> = self
            .compositions
            .iter()
            .map(|(tag, rule)| self.compose(tag, rule, &ingredients))
            .chain(
                self.derivations
                    .iter()
                    .map(|rule| self.derive(rule, sums.as_ref())),
            )
            .collect();
        if !incomplete.is_empty() {
            f.add(
                "nutrition_incomplete",
                Level::Open,
                None,
                format!(
                    "Nutrition is not calculated: {} of {} lines lack a matched ingredient, a mass or a nutrition profile",
                    incomplete.len(),
                    lines.len()
                ),
                json!({"lines": incomplete}),
            );
        }
        if recipe.servings.is_none() {
            f.add(
                "servings_missing",
                Level::Info,
                None,
                "No servings are stated; amounts per serving cannot be judged".to_owned(),
                Value::Null,
            );
        }
        if recipe.steps.is_empty() {
            f.add(
                "steps_missing",
                Level::Info,
                None,
                "The recipe has no steps".to_owned(),
                Value::Null,
            );
        }
        for tag in &recipe.tags {
            self.tag(tag, &derived, &mut f);
        }
        json!({"lines": lines, "nutrition": nutrition, "derived_tags": derived, "findings": f.0})
    }

    /// What one ingredient line says about a composition rule: whether it speaks for the tag,
    /// or why that is unknown. Nothing is concluded from an unmatched or unclassified line.
    fn judge(
        &self,
        rule: &CompositionRule,
        ingredient: Option<&str>,
    ) -> Result<bool, &'static str> {
        let id = ingredient.ok_or("The ingredient is not matched with the catalogue")?;
        let identity = self
            .identities
            .get(id)
            .ok_or("The ingredient is not classified; its composition is unknown")?;
        match rule {
            CompositionRule::OriginsOnly {
                origins,
                without_slaughter_products,
            } => {
                if !origins.contains(&identity.origin) {
                    Ok(false)
                } else if *without_slaughter_products
                    && identity.slaughter_products != Slaughter::None
                {
                    Err("A milk product commonly made with rennet, which may be of animal origin")
                } else {
                    Ok(true)
                }
            }
            CompositionRule::OriginPresent { origins } => Ok(origins.contains(&identity.origin)),
            CompositionRule::NoGlutenCereal => Ok(!identity.gluten_cereal),
            CompositionRule::NoLactose => match identity.lactose {
                Lactose::Contains => Ok(false),
                Lactose::Unknown => {
                    Err("The lactose content of this milk product depends on how it was made")
                }
                Lactose::None | Lactose::Free => Ok(true),
            },
        }
    }

    /// Applies one composition rule to the matched ingredients of all lines. A "contains" tag
    /// is met by one line; every other tag needs all lines. Unknown lines never count for or
    /// against a tag, they only keep it from being decided.
    fn compose(&self, tag: &str, rule: &CompositionRule, ingredients: &[Option<&str>]) -> Value {
        let judged: Vec<Result<bool, &str>> = ingredients
            .iter()
            .map(|ingredient| self.judge(rule, *ingredient))
            .collect();
        let any = matches!(rule, CompositionRule::OriginPresent { .. });
        let unknown = judged.iter().any(Result::is_err);
        let status = if any {
            if judged.contains(&Ok(true)) {
                "met"
            } else if unknown {
                "unknown"
            } else {
                "not_met"
            }
        } else if judged.contains(&Ok(false)) {
            "not_met"
        } else if unknown || judged.is_empty() {
            "unknown"
        } else {
            "met"
        };
        // The lines that decide or block the outcome; the rest only agree with it.
        let lines: Vec<Value> = judged
            .iter()
            .zip(ingredients)
            .enumerate()
            .filter_map(|(index, (outcome, ingredient))| {
                let (status, reason) = match outcome {
                    Ok(speaks_for) if *speaks_for == any => {
                        (if any { "met" } else { "not_met" }, None)
                    }
                    Ok(_) => return None,
                    Err(reason) => ("unknown", Some(*reason)),
                };
                Some(json!({
                    "line": index + 1,
                    "ingredient": ingredient,
                    "status": status,
                    "reason": reason,
                }))
            })
            .collect();
        json!({
            "id": tag,
            "class": self.tags.get(tag),
            "rule": format!("{}/{tag}", self.tags_version),
            "status": status,
            "identity": self.composition_version,
            "lines": lines,
        })
    }

    /// Applies one tag rule to the exact sums. The tag is met when every condition is met and
    /// not met as soon as one is not. Otherwise it is unknown: a missing reading, missing
    /// servings or incomplete nutrition never count for or against a tag.
    fn derive(&self, rule: &Derivation, sums: Option<&Sums>) -> Value {
        let conditions: Vec<Value> = rule
            .conditions
            .iter()
            .map(|condition| {
                let mut checked = json!({
                    "kind": condition.kind,
                    "nutrient": condition.nutrient,
                    "compare": condition.compare,
                    "threshold": condition.threshold.to_string(),
                    "unit": condition.unit,
                });
                match Self::evaluate(condition, sums) {
                    Ok((met, value)) => {
                        checked["status"] = json!(if met { "met" } else { "not_met" });
                        checked["value"] = json!(value.to_string());
                    }
                    Err(reason) => {
                        checked["status"] = json!("unknown");
                        checked["reason"] = json!(reason);
                    }
                }
                checked
            })
            .collect();
        let status = if conditions.iter().any(|c| c["status"] == "not_met") {
            "not_met"
        } else if conditions.iter().all(|c| c["status"] == "met") {
            "met"
        } else {
            "unknown"
        };
        json!({
            "id": rule.tag,
            "class": self.tags.get(&rule.tag),
            "rule": format!("{}/{}", self.tags_version, rule.tag),
            "status": status,
            "conditions": conditions,
        })
    }

    /// Whether one condition holds and the figure it was judged on, or why that is unknown.
    fn evaluate(condition: &Condition, sums: Option<&Sums>) -> Result<(bool, Micro), &'static str> {
        const OVERFLOW: &str = "The amounts are too large to compare exactly";
        let sums = sums.ok_or("The nutrition of the recipe is incomplete")?;
        let nutrient = *sums
            .nutrients
            .get(condition.nutrient.as_str())
            .ok_or("An ingredient has no reading for the nutrient this rule needs")?;
        let energy = || {
            sums.nutrients
                .get("energy_kcal")
                .copied()
                .filter(|energy| *energy > 0)
                .ok_or("The recipe has no energy")
        };
        let threshold = condition.threshold.micros();
        // Each kind gives the two sides of the comparison and the ratio that is shown.
        let (left, right, shown) = match condition.kind {
            RuleKind::EnergyShare => {
                let energy = energy()?;
                let share = nutrient
                    .checked_mul(condition.kcal_per_gram.micros())
                    .and_then(|v| v.checked_mul(100));
                (
                    share,
                    threshold.checked_mul(energy),
                    share.zip(energy.checked_mul(1_000_000)),
                )
            }
            RuleKind::Per100Kcal => {
                let energy = energy()?;
                let per = nutrient.checked_mul(100);
                (
                    per.and_then(|v| v.checked_mul(1_000_000)),
                    threshold.checked_mul(energy),
                    per.zip(Some(energy)),
                )
            }
            RuleKind::PerServing => {
                let servings = sums
                    .servings
                    .filter(|servings| *servings > 0)
                    .ok_or("The recipe states no servings")?;
                // The sum is in 10⁻¹⁴ units, the threshold in millionths: 10⁸ aligns them.
                let portion = u128::from(servings);
                (
                    Some(nutrient),
                    threshold
                        .checked_mul(portion)
                        .and_then(|v| v.checked_mul(100_000_000)),
                    Some(nutrient).zip(PER_100_G.checked_mul(portion)),
                )
            }
        };
        let (left, right) = left.zip(right).ok_or(OVERFLOW)?;
        let value = shown
            .and_then(|(numerator, denominator)| Micro::rounded(numerator, denominator))
            .ok_or(OVERFLOW)?;
        let met = match condition.compare {
            Compare::AtLeast => left >= right,
            Compare::AtMost => left <= right,
        };
        Ok((met, value))
    }

    fn has_energy(&self, ingredient: &str) -> bool {
        self.profiles
            .get(ingredient)
            .is_some_and(|readings| readings.contains_key("energy_kcal"))
    }

    /// Sums the catalogue readings of fully resolved lines. A nutrient is reported only when
    /// every ingredient has a reading for it; otherwise it is listed as unknown, never as zero.
    fn nutrition<'a>(
        &self,
        parts: &'a [(String, Micro)],
        servings: Option<u32>,
    ) -> (Value, Sums<'a>) {
        let mut exact = BTreeMap::new();
        let mut nutrients = Vec::new();
        let mut unknown = Vec::new();
        for (id, unit) in NUTRIENT_UNITS {
            if !self.nutrients.contains(*id) {
                continue;
            }
            let mut sum = Some(0u128);
            let mut lacking = BTreeSet::new();
            for (ingredient, grams) in parts {
                match self.profiles.get(ingredient).and_then(|p| p.get(*id)) {
                    Some(reading) => {
                        sum = sum
                            .zip(grams.product(*reading))
                            .and_then(|(sum, part)| sum.checked_add(part));
                    }
                    None => {
                        lacking.insert(ingredient.as_str());
                    }
                }
            }
            let total = sum.and_then(|sum| Micro::rounded(sum, PER_100_G));
            let (Some(sum), Some(total), true) = (sum, total, lacking.is_empty()) else {
                unknown.push(json!({"id": id, "unit": unit, "ingredients": lacking}));
                continue;
            };
            exact.insert(*id, sum);
            let per_serving = servings
                .filter(|servings| *servings > 0)
                .and_then(|servings| PER_100_G.checked_mul(u128::from(servings)))
                .and_then(|portion| Micro::rounded(sum, portion));
            nutrients.push(json!({
                "id": id,
                "unit": unit,
                "total": total.to_string(),
                "per_serving": per_serving.map(|value| value.to_string()),
            }));
        }
        let nutrition = json!({
            "status": "complete",
            "servings": servings,
            "basis": NUTRITION_BASIS,
            "rounding": NUTRITION_ROUNDING,
            "nutrients": nutrients,
            "unknown": unknown,
        });
        (
            nutrition,
            Sums {
                nutrients: exact,
                servings,
            },
        )
    }

    fn ingredient(&self, ingredient: &model::Ingredient) -> Value {
        let mut f = Findings::default();
        let existing: BTreeSet<String> = std::iter::once(&ingredient.name)
            .chain(&ingredient.aliases)
            .flat_map(|name| self.lookup(name))
            .collect();
        if !existing.is_empty() {
            f.add(
                "already_in_catalogue",
                Level::Open,
                None,
                "A catalogue ingredient already carries this name or alias".to_owned(),
                json!({"candidates": existing}),
            );
        }
        if ingredient.source.is_none() {
            f.add(
                "identity_only",
                Level::Info,
                None,
                "No source record: this can only become an identity with unknown nutrition"
                    .to_owned(),
                Value::Null,
            );
        }
        let unknown: Vec<&String> = ingredient
            .nutrients_per_100g
            .keys()
            .filter(|id| !self.nutrients.contains(*id))
            .collect();
        if !unknown.is_empty() {
            f.add(
                "unknown_nutrient",
                Level::Open,
                None,
                "Some nutrient ids are not used by the catalogue".to_owned(),
                json!({"nutrients": unknown}),
            );
        }
        json!({"findings": f.0})
    }

    /// The rule report for a buffered submission; `None` if its stored text cannot be read.
    pub(crate) fn report(&self, record: &Record) -> Option<Value> {
        let mut report = match record.kind {
            Kind::Recipe => self.recipe(&model::stored_recipe(&record.original)?),
            Kind::Ingredient => self.ingredient(&model::stored_ingredient(&record.original)?),
        };
        let settled = report["findings"]
            .as_array()
            .is_some_and(|all| all.iter().all(|f| f["open"] == false));
        report["id"] = json!(record.id);
        report["kind"] = json!(record.kind);
        report["stage"] = json!(STAGE);
        report["settled"] = json!(settled);
        report["versions"] = json!({
            "rules": RULES_VERSION,
            "catalogue": self.catalogue_version,
            "conversions": self.conversions_version,
            "tags": self.tags_version,
            "composition": self.composition_version,
        });
        Some(report)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::store::Status;

    fn report(kind: Kind, body: &Value) -> Value {
        let record = Record {
            schema_version: 1,
            id: "sub-0".to_owned(),
            kind,
            status: Status::Received,
            received_at: 0,
            idempotency_key: "k".to_owned(),
            original: body.to_string(),
        };
        Rules::embedded().unwrap().report(&record).unwrap()
    }

    fn recipe(lines: &Value, tags: &Value) -> Value {
        report(
            Kind::Recipe,
            &json!({"license": "CC0-1.0", "title": "T", "servings": 2, "ingredients": lines,
                "steps": [{"text": "Cook."}], "tags": tags}),
        )
    }

    fn kinds(report: &Value) -> Vec<&str> {
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["kind"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn written_lines_are_read_without_guessing() {
        let cases = [
            ("250 g rote Linsen", Some("250"), Some("g"), "rote Linsen"),
            ("1,5 kg Mehl", Some("1.5"), Some("kg"), "Mehl"),
            ("250g Mehl", Some("250"), Some("g"), "Mehl"),
            ("2 EL Olivenöl", Some("2"), Some("tbsp"), "Olivenöl"),
            ("2 Eier", Some("2"), None, "Eier"),
            ("1/2 TL Salz", None, None, "1/2 TL Salz"),
            ("1-2 Zwiebeln", None, None, "1-2 Zwiebeln"),
            ("Salz", None, None, "Salz"),
            ("2x Ei", None, None, "2x Ei"),
        ];
        for (text, amount, unit, name) in cases {
            let w = written(text);
            assert_eq!(
                (w.amount.as_deref(), w.unit, w.name.as_str()),
                (amount, unit, name),
                "{text}"
            );
        }
    }

    #[test]
    fn exact_match_normalizes_and_converts_only_with_evidence() {
        let r = recipe(
            &json!([{"text": "2 TL Kümmel"}, {"text": "1,5 kg Olivenöl, kalt gepresst"}, {"text": "2 EL Olivenöl"}]),
            &json!([]),
        );
        let lines = r["lines"].as_array().unwrap();
        assert_eq!(lines[0]["ingredient"]["id"], "caraway-seed");
        assert_eq!(
            lines[0]["normalized"],
            json!({"amount": "2", "unit": "tsp"})
        );
        assert_eq!(lines[0]["grams"], "4.2");
        assert_eq!(lines[0]["grams_evidence"]["grams_per_unit"], "2.1");
        assert_eq!(lines[1]["ingredient"]["id"], "olive-oil");
        assert_eq!(
            lines[1]["normalized"],
            json!({"amount": "1500", "unit": "g"})
        );
        assert_eq!(lines[1]["grams"], "1500");
        // A spoon of oil has no retained conversion: the mass stays unknown.
        assert_eq!(lines[2]["ingredient"]["status"], "matched");
        assert_eq!(lines[2]["grams"], Value::Null);
        assert_eq!(kinds(&r), ["nutrition_incomplete"]);
        assert_eq!(
            r["findings"][0]["evidence"]["lines"],
            json!([{"line": 3, "missing": "mass"}])
        );
        assert_eq!(r["settled"], false);
        assert_eq!(r["findings"][0]["stage"], "rules");
        assert_eq!(r["versions"]["rules"], RULES_VERSION);
    }

    #[test]
    fn a_fully_resolved_recipe_is_settled() {
        let r = recipe(
            &json!([{"text": "100 g Olivenöl"}, {"ingredient_id": "caraway-seed", "amount": "1", "unit": "tsp"}]),
            &json!([]),
        );
        assert_eq!(r["findings"], json!([]));
        assert_eq!(r["settled"], true);
    }

    fn reading<'a>(report: &'a Value, list: &str, id: &str) -> &'a Value {
        report["nutrition"][list]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap_or(&Value::Null)
    }

    #[test]
    fn nutrition_is_summed_exactly_from_matched_lines_and_rounded_once() {
        // 250 g olive oil and 2 tsp caraway seed (2.1 g each, retained evidence), 2 servings.
        let r = recipe(
            &json!([{"text": "250 g Olivenöl"}, {"ingredient_id": "caraway-seed", "amount": "2", "unit": "tsp"}]),
            &json!([]),
        );
        let n = &r["nutrition"];
        assert_eq!(n["status"], "complete");
        assert_eq!(n["servings"], 2);
        assert!(
            n["basis"]
                .as_str()
                .unwrap()
                .contains("per 100 g edible portion")
        );
        assert!(n["rounding"].as_str().unwrap().contains("half up"));
        // Calculated by hand from the catalogue readings per 100 g:
        // kcal 250×8.99 + 4.2×3.33 = 2261.486; fat 249.75 + 0.6132 = 250.3632;
        // protein 4.2×0.198 = 0.8316; fibre 4.2×0.38 = 1.596;
        // calcium 250×0.00231528 + 4.2×6.89 = 29.51682.
        for (id, unit, total, per_serving) in [
            ("energy_kcal", "kcal", "2261.49", "1130.74"),
            ("fat", "g", "250.36", "125.18"),
            ("protein", "g", "0.83", "0.42"),
            ("fibre", "g", "1.6", "0.8"),
            ("calcium", "mg", "29.52", "14.76"),
        ] {
            assert_eq!(
                reading(&r, "nutrients", id),
                &json!({"id": id, "unit": unit, "total": total, "per_serving": per_serving}),
            );
        }
        // A reading one ingredient lacks makes the nutrient unknown, never a partial sum.
        assert_eq!(reading(&r, "nutrients", "carbohydrate"), &Value::Null);
        assert_eq!(
            reading(&r, "unknown", "carbohydrate"),
            &json!({"id": "carbohydrate", "unit": "g", "ingredients": ["olive-oil"]}),
        );
        assert_eq!(
            reading(&r, "unknown", "available_carbohydrate")["ingredients"],
            json!(["caraway-seed"]),
        );
        // Nutrients the catalogue does not carry at all are not listed.
        assert_eq!(reading(&r, "unknown", "salt"), &Value::Null);
        assert_eq!(r["versions"]["rules"], "interdata-rules-4");
    }

    #[test]
    fn nutrition_is_incomplete_instead_of_guessed() {
        let r = recipe(
            &json!([{"text": "250 g Olivenöl"}, {"text": "1 Prise Salz"}, {"text": "2 EL Olivenöl"}]),
            &json!([]),
        );
        assert_eq!(
            r["nutrition"],
            json!({"status": "incomplete", "missing": [
                {"line": 2, "missing": "ingredient"},
                {"line": 3, "missing": "mass"}
            ]}),
        );
        assert!(kinds(&r).contains(&"nutrition_incomplete"));

        // Without servings there is a total but no value per serving.
        let whole = report(
            Kind::Recipe,
            &json!({"license": "CC0-1.0", "title": "T", "ingredients": [{"text": "100 g Olivenöl"}]}),
        );
        assert_eq!(
            reading(&whole, "nutrients", "energy_kcal"),
            &json!({"id": "energy_kcal", "unit": "kcal", "total": "899", "per_serving": null}),
        );
        // Ingredient uploads have no nutrition block.
        let lentil = report(Kind::Ingredient, &json!({"name": "Zzz new food"}));
        assert_eq!(lentil.get("nutrition"), None);
    }

    #[test]
    fn nutrient_units_match_the_household_server() {
        let server = include_str!("../../src/nutrition/nutrients.rs");
        let defined: Vec<&str> = server.lines().filter(|l| l.contains("=> (\"")).collect();
        assert_eq!(defined.len(), NUTRIENT_UNITS.len());
        for (id, unit) in NUTRIENT_UNITS {
            let line = defined
                .iter()
                .find(|l| l.contains(&format!("=> (\"{id}\", ")))
                .unwrap_or_else(|| panic!("{id} is not a server nutrient"));
            assert!(line.contains(&format!(", \"{unit}\", ")), "{id}: {line}");
        }
        let rules = Rules::embedded().unwrap();
        for id in &rules.nutrients {
            assert!(NUTRIENT_UNITS.iter().any(|(known, _)| known == id), "{id}");
        }
    }

    fn derived<'a>(report: &'a Value, tag: &str) -> &'a Value {
        report["derived_tags"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["id"] == tag)
            .unwrap()
    }

    fn line(id: &str) -> Value {
        json!({"ingredient_id": id, "amount": "100", "unit": "g"})
    }

    /// Outcome of the six composition tags, in vocabulary order.
    fn composition(report: &Value) -> Vec<(&str, &str)> {
        report["derived_tags"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["class"] == "composition")
            .map(|d| (d["id"].as_str().unwrap(), d["status"].as_str().unwrap()))
            .collect()
    }

    #[test]
    fn composition_tags_follow_the_identity_of_every_matched_ingredient() {
        // Plants only.
        let plants = recipe(
            &json!([
                line("red-lentils-dry"),
                line("olive-oil"),
                line("table-salt")
            ]),
            &json!(["vegan", "gluten-free"]),
        );
        assert_eq!(
            composition(&plants),
            [
                ("vegan", "met"),
                ("vegetarian", "met"),
                ("fish", "not_met"),
                ("beef", "not_met"),
                ("lactose-free", "met"),
                ("gluten-free", "met")
            ]
        );
        assert_eq!(derived(&plants, "vegan")["lines"], json!([]));
        assert_eq!(
            derived(&plants, "vegan")["identity"],
            "composition-identity-1"
        );
        assert_eq!(kinds(&plants), ["tag_confirmed", "tag_confirmed"]);

        // Milk and a gluten cereal decide four tags; the deciding lines are named.
        let dairy = recipe(
            &json!([
                line("wheat-flour-type-405"),
                line("milk-3-5-pasteurised"),
                line("egg-whole-raw")
            ]),
            &json!(["vegan", "vegetarian"]),
        );
        assert_eq!(
            composition(&dairy),
            [
                ("vegan", "not_met"),
                ("vegetarian", "met"),
                ("fish", "not_met"),
                ("beef", "not_met"),
                ("lactose-free", "not_met"),
                ("gluten-free", "not_met")
            ]
        );
        assert_eq!(
            derived(&dairy, "vegan")["lines"],
            json!([
                {"line": 2, "ingredient": "milk-3-5-pasteurised", "status": "not_met", "reason": null},
                {"line": 3, "ingredient": "egg-whole-raw", "status": "not_met", "reason": null}
            ])
        );
        assert_eq!(derived(&dairy, "gluten-free")["lines"][0]["line"], 1);
        assert_eq!(kinds(&dairy), ["tag_contradicted", "tag_confirmed"]);

        // Meat is neither; lactose-free milk is a milk product without lactose.
        let chicken = recipe(
            &json!([
                line("chicken-breast-fillet-raw"),
                line("milk-3-5-lactose-free-uht")
            ]),
            &json!([]),
        );
        assert_eq!(
            composition(&chicken)[..2],
            [("vegan", "not_met"), ("vegetarian", "not_met")]
        );
        assert_eq!(derived(&chicken, "lactose-free")["status"], "met");
    }

    #[test]
    fn composition_tags_stay_unknown_instead_of_being_guessed() {
        let unknown = |report: &Value, tag: &str| {
            let tag = derived(report, tag);
            assert_eq!(tag["status"], "unknown", "{tag}");
            tag["lines"][0]["reason"].as_str().unwrap().to_owned()
        };
        // A line that is not matched says nothing, although every other line is a plant.
        let unmatched = recipe(
            &json!([line("olive-oil"), {"text": "1 Prise Zauberpulver"}]),
            &json!(["vegan"]),
        );
        for (_, status) in composition(&unmatched) {
            assert_eq!(status, "unknown");
        }
        assert!(unknown(&unmatched, "vegan").contains("not matched"));
        assert!(kinds(&unmatched).contains(&"declared_tag_unconfirmed"));

        // A product the identity file leaves unclassified is unknown, never free of anything.
        let product = recipe(&json!([line("margarine-full-fat-fortified")]), &json!([]));
        assert!(unknown(&product, "gluten-free").contains("not classified"));
        assert!(unknown(&product, "vegan").contains("not classified"));

        // Cheese is not vegan for certain, but rennet and lactose are open.
        let cheese = recipe(&json!([line("gouda-48-fat-dry-matter")]), &json!([]));
        assert_eq!(derived(&cheese, "vegan")["status"], "not_met");
        assert!(unknown(&cheese, "vegetarian").contains("rennet"));
        assert!(unknown(&cheese, "lactose-free").contains("lactose"));
        assert_eq!(derived(&cheese, "gluten-free")["status"], "met");

        // One known contradiction decides although another line is unknown.
        let mixed = recipe(
            &json!([line("wheat-flour-type-405"), {"text": "1 Prise Zauberpulver"}]),
            &json!([]),
        );
        assert_eq!(derived(&mixed, "gluten-free")["status"], "not_met");
        assert_eq!(derived(&mixed, "vegan")["status"], "unknown");
        // Oats count as a cereal containing gluten.
        let oats = recipe(&json!([line("oat-flakes")]), &json!([]));
        assert_eq!(derived(&oats, "gluten-free")["status"], "not_met");
    }

    #[test]
    fn every_catalogue_ingredient_is_classified_or_explicitly_left_open() {
        let catalogue: Value =
            serde_json::from_str(include_str!("../../data/catalogue.json")).unwrap();
        let file: Value =
            serde_json::from_str(include_str!("../../data/composition.json")).unwrap();
        let listed = |key: &str| -> BTreeSet<String> {
            file[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["ingredient_id"].as_str().unwrap().to_owned())
                .collect()
        };
        let (classified, open) = (listed("entries"), listed("unclassified"));
        assert!(classified.is_disjoint(&open));
        let all: BTreeSet<String> = catalogue["ingredients"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            classified.union(&open).cloned().collect::<BTreeSet<_>>(),
            all
        );
        assert_eq!(file["catalogue_version"], catalogue["version"]);
    }

    /// Status and value of each condition of a derived tag, in vocabulary order.
    fn conditions(report: &Value, tag: &str) -> Vec<(String, String)> {
        derived(report, tag)["conditions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                let text = |key: &str| c[key].as_str().unwrap_or("-").to_owned();
                (text("status"), text("value"))
            })
            .collect()
    }

    fn pair(a: (&str, &str), b: (&str, &str)) -> Vec<(String, String)> {
        [a, b]
            .iter()
            .map(|(status, value)| ((*status).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn nutrition_tags_need_the_energy_share_and_the_amount_per_serving() {
        // 200 g dry lentils in 2 servings. Per 100 g: 323 kcal, 23.357 g protein, 1.7 g fat,
        // 17.6 g fibre, 44.8 g available carbohydrate. Calculated by hand:
        // protein 23.357×4/323 = 28.93 % and 23.357 g per serving;
        // fibre 17.6×100/323 = 5.45 g per 100 kcal and 17.6 g per serving;
        // fat 1.7×9/323 = 4.74 % and 1.7 g per serving;
        // carbohydrate 44.8×4/323 = 55.48 % and 44.8 g per serving.
        let lentils = recipe(
            &json!([{"ingredient_id": "lentils-dry", "amount": "200", "unit": "g"}]),
            &json!(["low-carb", "high-protein"]),
        );
        assert_eq!(derived(&lentils, "high-protein")["status"], "met");
        assert_eq!(
            conditions(&lentils, "high-protein"),
            pair(("met", "28.93"), ("met", "23.36"))
        );
        assert_eq!(
            conditions(&lentils, "high-fibre"),
            pair(("met", "5.45"), ("met", "17.6"))
        );
        assert_eq!(derived(&lentils, "low-fat")["status"], "met");
        assert_eq!(
            conditions(&lentils, "low-fat"),
            pair(("met", "4.74"), ("met", "1.7"))
        );
        assert_eq!(derived(&lentils, "low-carb")["status"], "not_met");
        assert_eq!(
            conditions(&lentils, "low-carb"),
            pair(("not_met", "55.48"), ("not_met", "44.8"))
        );
        assert_eq!(
            derived(&lentils, "low-carb")["rule"],
            "interdata-tags-3/low-carb"
        );
        assert_eq!(kinds(&lentils), ["tag_contradicted", "tag_confirmed"]);
        assert_eq!(lentils["settled"], false);

        // Both conditions must hold: 100 g in 2 servings keeps every share but leaves
        // 11.68 g protein and 8.8 g fibre per serving. Protein falls below 20 g; fibre stays
        // above 6 g.
        let small = recipe(
            &json!([{"ingredient_id": "lentils-dry", "amount": "100", "unit": "g"}]),
            &json!([]),
        );
        assert_eq!(derived(&small, "high-protein")["status"], "not_met");
        assert_eq!(
            conditions(&small, "high-protein"),
            pair(("met", "28.93"), ("not_met", "11.68"))
        );
        assert_eq!(derived(&small, "high-fibre")["status"], "met");
    }

    #[test]
    fn nutrition_tags_stay_unknown_instead_of_being_guessed() {
        // Caraway seed has only a carbohydrate value that includes fibre: low-carb is unknown.
        let mixed = recipe(
            &json!([{"text": "250 g Olivenöl"}, {"ingredient_id": "caraway-seed", "amount": "2", "unit": "tsp"}]),
            &json!(["low-carb"]),
        );
        assert_eq!(derived(&mixed, "low-carb")["status"], "unknown");
        let first = &derived(&mixed, "low-carb")["conditions"][0];
        assert!(first["reason"].is_string());
        assert_eq!(first.get("value"), None);
        assert_eq!(kinds(&mixed), ["declared_tag_unconfirmed"]);

        // An unresolved line makes every nutrition tag unknown, never "not met".
        let open = recipe(&json!([{"text": "1 Prise Salz"}]), &json!([]));
        for tag in ["high-protein", "high-fibre", "low-fat", "low-carb"] {
            assert_eq!(derived(&open, tag)["status"], "unknown", "{tag}");
        }

        // Without servings the share is known but the amount per serving is not. A share that
        // already fails settles the tag; a share that holds leaves it unknown.
        let whole = report(
            Kind::Recipe,
            &json!({"license": "CC0-1.0", "title": "T",
                "ingredients": [{"ingredient_id": "lentils-dry", "amount": "200", "unit": "g"}]}),
        );
        assert_eq!(derived(&whole, "low-carb")["status"], "not_met");
        assert_eq!(derived(&whole, "high-protein")["status"], "unknown");
        assert_eq!(
            derived(&whole, "high-protein")["conditions"][1]["reason"],
            "The recipe states no servings"
        );

        // Exactly on a threshold counts: 20 % of energy and 20 g per serving are "at least".
        let rules = Rules::embedded().unwrap();
        let protein = rules
            .derivations
            .iter()
            .find(|d| d.tag == "high-protein")
            .unwrap();
        let at = |protein_grams: u128, servings: u32| {
            let sums = Sums {
                nutrients: BTreeMap::from([
                    ("protein", protein_grams * PER_100_G),
                    ("energy_kcal", 400 * PER_100_G),
                ]),
                servings: Some(servings),
            };
            rules.derive(protein, Some(&sums))["status"].clone()
        };
        assert_eq!(at(20, 1), "met");
        assert_eq!(at(19, 1), "not_met");
        assert_eq!(at(40, 2), "met");
        assert_eq!(at(39, 2), "not_met");
    }

    #[test]
    fn nearby_or_ambiguous_names_are_never_substituted() {
        let r = recipe(
            &json!([
                {"text": "500 ml Hafermilch"},
                {"text": "1 Prise Salz"},
                {"ingredient_id": "no-such-thing", "amount": "1", "unit": "cup"},
                {"text": "0 g Olivenöl"},
                {"text": "5 kg Olivenöl"}
            ]),
            &json!([]),
        );
        let lines = r["lines"].as_array().unwrap();
        assert_eq!(lines[0]["ingredient"]["status"], "ambiguous");
        assert_eq!(lines[0]["ingredient"]["id"], Value::Null);
        assert_eq!(
            lines[0]["ingredient"]["candidates"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert_eq!(lines[1]["ingredient"]["status"], "unmatched");
        assert_eq!(lines[2]["ingredient"]["status"], "unknown_id");
        assert_eq!(lines[2]["unit"], "cup");
        assert_eq!(lines[2]["normalized"], Value::Null);
        assert_eq!(
            kinds(&r),
            [
                "ingredient_ambiguous",
                "ingredient_unmatched",
                "unknown_unit",
                "unknown_ingredient_id",
                "zero_amount",
                "amount_implausible",
                "nutrition_incomplete"
            ]
        );
    }

    #[test]
    fn tags_are_compared_with_the_vocabulary_by_class() {
        let r = recipe(
            &json!([{"text": "100 g Olivenöl"}, {"text": "1 Prise Zauberpulver"}]),
            &json!(["vegan", "fatty-liver", "keto"]),
        );
        // One line is not matched, so "vegan" cannot be derived and stays unconfirmed.
        assert_eq!(
            kinds(&r),
            [
                "ingredient_unmatched",
                "nutrition_incomplete",
                "declared_tag_unconfirmed",
                "condition_tag_unverified",
                "unknown_tag"
            ]
        );
        assert_eq!(r["findings"][2]["open"], true);
        assert_eq!(r["findings"][3]["open"], false);
        assert_eq!(r["settled"], false);
    }

    #[test]
    fn ingredient_uploads_are_compared_with_the_catalogue() {
        let known = report(Kind::Ingredient, &json!({"name": "Olivenöl"}));
        assert_eq!(kinds(&known), ["already_in_catalogue", "identity_only"]);
        assert_eq!(
            known["findings"][0]["evidence"]["candidates"],
            json!(["olive-oil"])
        );
        let source = json!({"name": "S", "url": "https://s.example/1", "record_id": "1",
            "version": "1", "retrieved_on": "2026-11-29", "license": "CC0-1.0"});
        let new = report(
            Kind::Ingredient,
            &json!({"name": "Zzz new food", "source": source, "nutrients_per_100g": {
                "protein": {"amount": "1", "unit": "g"}, "unobtainium": {"amount": "1", "unit": "g"}}}),
        );
        assert_eq!(kinds(&new), ["unknown_nutrient"]);
        assert_eq!(
            new["findings"][0]["evidence"]["nutrients"],
            json!(["unobtainium"])
        );
    }
}
