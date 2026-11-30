//! Runs the Interdata intake service.
use mealshop_interdata::{ModelApi, ModelConfig};
use std::{env, error::Error, net::SocketAddr};

fn optional(name: &str) -> Result<Option<String>, Box<dyn Error>> {
    match env::var(name) {
        Ok(value) if value.is_empty() => Ok(None),
        Ok(value) => Ok(Some(value)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(format!("{name}: {error}").into()),
    }
}

fn number<T: std::str::FromStr>(name: &str, default: T) -> Result<T, Box<dyn Error>> {
    match optional(name)? {
        Some(value) => value
            .parse()
            .map_err(|_| format!("{name} must be a whole number").into()),
        None => Ok(default),
    }
}

/// A model stage is configured by naming its model. The API defaults to what the stage
/// usually speaks; the Claude API has a default URL, a self-hosted server has none.
fn model(stage: &str, usual: ModelApi) -> Result<Option<ModelConfig>, Box<dyn Error>> {
    let name = |part: &str| format!("INTERDATA_{stage}_MODEL{part}");
    let Some(model) = optional(&name(""))? else {
        return Ok(None);
    };
    let api = match optional(&name("_API"))? {
        Some(value) => value
            .parse()
            .map_err(|e| format!("{}: {e}", name("_API")))?,
        None => usual,
    };
    let url = match (optional(&name("_URL"))?, api) {
        (Some(url), _) => url,
        (None, ModelApi::Anthropic) => "https://api.anthropic.com".to_owned(),
        (None, ModelApi::OpenAi) => return Err(format!("{} is required", name("_URL")).into()),
    };
    Ok(Some(ModelConfig {
        api,
        url,
        model,
        key: optional(&name("_KEY"))?,
    }))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let address: SocketAddr = optional("INTERDATA_LISTEN_ADDR")?
        .unwrap_or_else(|| "127.0.0.1:3100".to_owned())
        .parse()?;
    let app = mealshop_interdata::router(mealshop_interdata::Config {
        upload_secret: optional("INTERDATA_UPLOAD_SECRET")?,
        moderator_secret: optional("INTERDATA_MODERATOR_SECRET")?,
        access_token: optional("INTERDATA_ACCESS_TOKEN")?,
        read_access: optional("INTERDATA_READ_ACCESS")?.map_or(
            Ok(mealshop_interdata::ReadAccess::Public),
            |value| {
                value
                    .parse()
                    .map_err(|e| format!("INTERDATA_READ_ACCESS: {e}"))
            },
        )?,
        read_token: optional("INTERDATA_READ_TOKEN")?,
        moderation_view: optional("INTERDATA_MODERATION_VIEW")?.map_or(
            Ok(mealshop_interdata::ModerationView::Moderators),
            |value| {
                value
                    .parse()
                    .map_err(|e| format!("INTERDATA_MODERATION_VIEW: {e}"))
            },
        )?,
        micro_model: model("MICRO", ModelApi::OpenAi)?,
        frontier_model: model("FRONTIER", ModelApi::Anthropic)?,
        data_dir: optional("INTERDATA_DATA_DIR")?
            .unwrap_or_else(|| "var/interdata".to_owned())
            .into(),
        cdn_origin: optional("INTERDATA_CDN_ORIGIN")?,
        capacity: number("INTERDATA_CAPACITY", 10_000)?,
        uploads_per_minute: number("INTERDATA_UPLOADS_PER_MINUTE", 60)?,
        reads_per_minute: number("INTERDATA_READS_PER_MINUTE", 6000)?,
        cors_origins: optional("INTERDATA_CORS_ORIGINS")?,
    })?;
    let listener = tokio::net::TcpListener::bind(address).await?;
    eprintln!("Interdata listening on {}", listener.local_addr()?);
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

async fn shutdown() {
    #[cfg(unix)]
    {
        if let Ok(mut terminate) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = terminate.recv() => {} }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
