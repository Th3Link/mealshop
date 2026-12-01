//! Model stages of the checks (F43-AI): a self-hosted micro model for what the rules left
//! open, and a frontier model that runs only when a moderator approves it for one submission.
//!
//! A model never changes a submission and never matches an ingredient on its own. It returns
//! suggestions for lines the rules could not read or match; each suggestion is validated
//! against what was asked and stored as an immutable record for the moderator.
use crate::{Shared, checks::OpenLine, now, store};
use rustls::{ClientConfig, RootCertStore};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

/// Most lines sent to a model in one call; a longer recipe is cut and says so.
const MAX_LINES: usize = 60;
const UNITS: [&str; 8] = ["g", "kg", "ml", "l", "tsp", "tbsp", "pinch", "piece"];
/// Version sent to the Messages API; a newer one may change the request shape.
const ANTHROPIC_VERSION: &str = "2026-10-21";
const INSTRUCTIONS: &str = "You read ingredient lines of cooking recipes. For each line you get its number, its text and a list of candidate ingredients, each with an id and a name. Decide per line: \
ingredient_id: the id of the candidate that is the same food as the line names, or null. A similar food is not the same food; when unsure answer null. Never answer an id that is not among the candidates of that line. \
amount: the amount written in the text as a decimal string with at most six decimal places and a dot, or null. Write fractions as decimals (1/2 is \"0.5\"). Answer null for a range, for words like \"some\", and for a fraction that needs more than six decimal places. Never calculate or estimate an amount. \
unit: one of g, kg, ml, l, tsp, tbsp, pinch, piece when the text states that unit (also abbreviated or in another language), otherwise null. Do not convert between units. \
Answer with JSON only, in this shape: {\"lines\":[{\"line\":1,\"ingredient_id\":null,\"amount\":null,\"unit\":null}]} with one entry per line you were given.";

/// Which request shape a model endpoint speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelApi {
    /// `POST <url>/chat/completions`, as self-hosted model servers offer it.
    OpenAi,
    /// `POST <url>/v1/messages`, the Claude Messages API.
    Anthropic,
}

impl std::str::FromStr for ModelApi {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "openai" => Ok(Self::OpenAi),
            "anthropic" => Ok(Self::Anthropic),
            _ => Err("The model API is \"openai\" or \"anthropic\"".to_owned()),
        }
    }
}

/// One model endpoint the operator configured.
#[derive(Clone, Debug)]
pub struct ModelConfig {
    /// The request shape.
    pub api: ModelApi,
    /// Base URL without the path of the call.
    pub url: String,
    /// Model name as the endpoint knows it.
    pub model: String,
    /// Key for the endpoint, if it needs one.
    pub key: Option<String>,
}

/// A check stage that asks a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Stage {
    Micro,
    Frontier,
}

impl Stage {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Micro => "micro",
            Self::Frontier => "frontier",
        }
    }
}

/// A configured endpoint with its HTTP client.
pub(crate) struct Model {
    config: ModelConfig,
    client: reqwest::Client,
}

/// Why a model run produced no record.
pub(crate) enum Failure {
    /// The operator configured no model for this stage.
    NotConfigured,
    /// The rules left no line open, or an earlier stage already has a suggestion for each.
    NothingOpen,
    /// The endpoint could not be reached, refused, or answered something unusable. The text
    /// names the step and never contains the key or submission content.
    Model(String),
    Storage(store::Error),
}

impl Model {
    /// Checks the configuration and prepares the client.
    pub(crate) fn new(config: ModelConfig, name: &str) -> Result<Self, String> {
        let url = url::Url::parse(&config.url)
            .map_err(|_| format!("The {name} model URL is not a URL"))?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
            return Err(format!("The {name} model URL must be an http or https URL"));
        }
        // A key over plain HTTP could be read on the way.
        if config.key.is_some() && url.scheme() != "https" {
            return Err(format!(
                "The {name} model has a key, so its URL must be https"
            ));
        }
        if config.model.trim().is_empty() {
            return Err(format!("The {name} model needs a model name"));
        }
        let tls =
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|_| "Cannot initialize outbound TLS".to_owned())?
                .with_root_certificates(RootCertStore {
                    roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
                })
                .with_no_client_auth();
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .timeout(Duration::from_secs(120))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "Cannot prepare the model client".to_owned())?;
        Ok(Self { config, client })
    }

    /// Sends the open lines and returns the model's answer as JSON.
    async fn ask(&self, lines: &Value) -> Result<Value, String> {
        let base = self.config.url.trim_end_matches('/');
        let question = lines.to_string();
        let request = match self.config.api {
            ModelApi::OpenAi => {
                let request = self
                    .client
                    .post(format!("{base}/chat/completions"))
                    .json(&json!({
                        "model": self.config.model,
                        "temperature": 0,
                        "response_format": {"type": "json_object"},
                        "messages": [
                            {"role": "system", "content": INSTRUCTIONS},
                            {"role": "user", "content": question}
                        ]
                    }));
                match &self.config.key {
                    Some(key) => request.bearer_auth(key),
                    None => request,
                }
            }
            ModelApi::Anthropic => {
                let request = self
                    .client
                    .post(format!("{base}/v1/messages"))
                    .header("anthropic-version", ANTHROPIC_VERSION)
                    .json(&json!({
                        "model": self.config.model,
                        "max_tokens": 16000,
                        "system": INSTRUCTIONS,
                        "messages": [{"role": "user", "content": question}],
                        "output_config": {"format": {"type": "json_schema", "schema": answer_schema()}}
                    }));
                match &self.config.key {
                    Some(key) => request.header("x-api-key", key),
                    None => request,
                }
            }
        };
        let response = request
            .send()
            .await
            .map_err(|_| "The model endpoint could not be reached".to_owned())?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("The model endpoint answered {}", status.as_u16()));
        }
        let body: Value = response
            .json()
            .await
            .map_err(|_| "The model endpoint did not answer JSON".to_owned())?;
        let text = match self.config.api {
            ModelApi::OpenAi => body["choices"][0]["message"]["content"].as_str(),
            ModelApi::Anthropic => {
                // A refusal or a cut-off answer is not a result.
                match body["stop_reason"].as_str() {
                    Some("refusal") => return Err("The model declined the request".to_owned()),
                    Some("max_tokens") => return Err("The model's answer was cut off".to_owned()),
                    _ => {}
                }
                body["content"]
                    .as_array()
                    .and_then(|blocks| blocks.iter().find(|block| block["type"] == "text"))
                    .and_then(|block| block["text"].as_str())
            }
        };
        text.and_then(|text| serde_json::from_str(text).ok())
            .ok_or_else(|| "The model's answer is not the JSON that was asked for".to_owned())
    }
}

fn answer_schema() -> Value {
    let text = json!({"type": ["string", "null"]});
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["lines"],
        "properties": {"lines": {"type": "array", "items": {
            "type": "object",
            "additionalProperties": false,
            "required": ["line", "ingredient_id", "amount", "unit"],
            "properties": {"line": {"type": "integer"}, "ingredient_id": text, "amount": text, "unit": text}
        }}}
    })
}

/// Keeps of the model's answer only what was asked and what can be true: a line that was
/// sent, a candidate that was offered for it, an exact decimal and a known unit. Returns the
/// suggestions and how many parts of the answer were dropped.
fn accepted(asked: &[OpenLine], answer: &Value) -> (Vec<Value>, usize) {
    let mut dropped = 0;
    let mut suggestions = Vec::new();
    for entry in answer["lines"].as_array().into_iter().flatten() {
        let Some(line) = entry["line"]
            .as_u64()
            .and_then(|number| asked.iter().find(|line| line.line as u64 == number))
        else {
            dropped += 1;
            continue;
        };
        if suggestions.iter().any(|s: &Value| s["line"] == line.line) {
            dropped += 1;
            continue;
        }
        let mut keep = |value: &Value, valid: &dyn Fn(&str) -> bool| match value.as_str() {
            Some(text) if valid(text) => Some(text.to_owned()),
            Some(_) => {
                dropped += 1;
                None
            }
            None => None,
        };
        let ingredient = keep(&entry["ingredient_id"], &|id| {
            line.candidates.iter().any(|(candidate, _)| candidate == id)
        });
        let amount = keep(&entry["amount"], &crate::model::decimal);
        let unit = keep(&entry["unit"], &|unit| UNITS.contains(&unit));
        if ingredient.is_some() || amount.is_some() || unit.is_some() {
            suggestions.push(json!({
                "line": line.line,
                "text": line.text,
                "ingredient_id": ingredient,
                "amount": amount,
                "unit": unit,
            }));
        }
    }
    (suggestions, dropped)
}

/// Runs one model stage for a submission and stores the result once. A stored result is
/// returned as it is; the model is not asked again. `approved_by` is the moderator who asked
/// for the run, absent for the automatic micro stage.
pub(crate) async fn run(
    shared: Arc<Shared>,
    id: String,
    stage: Stage,
    approved_by: Option<String>,
) -> Result<store::Outcome<Value>, Failure> {
    let model = match stage {
        Stage::Micro => shared.micro.as_ref(),
        Stage::Frontier => shared.frontier.as_ref(),
    }
    .ok_or(Failure::NotConfigured)?;
    let lookup = id.clone();
    let (record, stored, earlier) = crate::with_store(shared.clone(), move |store| {
        let entry = store.get(&lookup)?;
        if entry.decision.is_some() {
            return Err(store::Error::Decided);
        }
        Ok((
            entry.record,
            store.model_check(&lookup, stage.name())?,
            store.model_check(&lookup, Stage::Micro.name())?,
        ))
    })
    .await
    .map_err(Failure::Storage)?;
    if let Some(stored) = stored {
        return Ok(store::Outcome::Replayed(stored));
    }
    let report = shared
        .rules
        .report(&record)
        .ok_or(Failure::Storage(store::Error::Storage))?;
    let mut open = shared.rules.open_lines(&report);
    // The frontier model gets only what the micro model had no suggestion for.
    if stage == Stage::Frontier
        && let Some(earlier) = &earlier
    {
        open.retain(|line| {
            !earlier["suggestions"]
                .as_array()
                .is_some_and(|all| all.iter().any(|s| s["line"] == line.line))
        });
    }
    if open.is_empty() {
        return Err(Failure::NothingOpen);
    }
    let truncated = open.len() > MAX_LINES;
    open.truncate(MAX_LINES);
    let question = json!({"lines": open.iter().map(|line| json!({
        "line": line.line,
        "text": line.text,
        "candidates": line.candidates.iter().map(|(id, name)| json!({"id": id, "name": name})).collect::<Vec<_>>(),
    })).collect::<Vec<_>>()});
    let answer = model.ask(&question).await.map_err(Failure::Model)?;
    let (suggestions, dropped) = accepted(&open, &answer);
    let check = json!({
        "schema_version": 1,
        "submission": id,
        "stage": stage,
        "api": match model.config.api { ModelApi::OpenAi => "openai", ModelApi::Anthropic => "anthropic" },
        "model": model.config.model,
        "ran_at": now(),
        "approved_by": approved_by,
        "rules": crate::checks::RULES_VERSION,
        "asked_lines": open.iter().map(|line| line.line).collect::<Vec<_>>(),
        "truncated": truncated,
        "suggestions": suggestions,
        "dropped": dropped,
    });
    crate::with_store(shared, move |store| {
        store.save_model_check(&id, stage.name(), &check)
    })
    .await
    .map_err(Failure::Storage)
}

/// Works through submissions for the micro stage, one at a time, so that uploads never wait
/// for a model. A failure is reported on standard error without content and not retried
/// until the next start; a moderator can ask for the run.
pub(crate) async fn worker(
    shared: std::sync::Weak<Shared>,
    mut queue: tokio::sync::mpsc::UnboundedReceiver<String>,
) {
    while let Some(id) = queue.recv().await {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        if let Err(Failure::Model(reason)) = run(shared, id.clone(), Stage::Micro, None).await {
            eprintln!("Micro model check of {id} failed: {reason}");
        }
    }
}
