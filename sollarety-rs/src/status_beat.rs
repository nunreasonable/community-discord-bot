//! Sinal de vida da pagina de status (apps.daeese.me/sollarety/status).
//!
//! O bot nao tem porta aberta, entao a pagina nao consegue perguntar a ele. O
//! caminho e o mesmo da verificacao Roblox: a cada minuto o bot manda os
//! numeros dele ao Worker, com o mesmo segredo, e a pagina le o Worker. Sem
//! sinal recente, o Worker responde offline.
//!
//! So numeros publicos: tempo conectado, latencia, servidores, membros e
//! versao. Nada da maquina.

use std::{
    sync::{Arc, OnceLock, atomic::AtomicBool, atomic::Ordering},
    time::{Duration, Instant},
};

use poise::serenity_prelude as serenity;
use serde::Serialize;
use tracing::warn;

use crate::config;

const EVERY: Duration = Duration::from_secs(60);

static STARTED: AtomicBool = AtomicBool::new(false);
static SHARDS: OnceLock<Arc<serenity::ShardManager>> = OnceLock::new();

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Beat {
    uptime_seconds: u64,
    latency_ms: Option<u128>,
    guilds: usize,
    members: u64,
    version: &'static str,
}

/// Guardado na subida, para a latencia do heartbeat do shard.
pub fn set_shards(shards: Arc<serenity::ShardManager>) {
    let _ = SHARDS.set(shards);
}

/// Liga o sinal na primeira conexao. O tempo conta dali.
pub fn start(ctx: serenity::Context, http: reqwest::Client) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let since = Instant::now();
    tokio::spawn(async move {
        // O primeiro sai dez segundos depois do Ready, com os servidores ja
        // carregados no cache.
        let first = tokio::time::Instant::now() + Duration::from_secs(10);
        let mut tick = tokio::time::interval_at(first, EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // Avisa uma vez por sequencia de falhas, nao a cada minuto.
        let mut failing = false;
        loop {
            tick.tick().await;
            match send(&ctx, &http, since).await {
                Ok(()) => failing = false,
                Err(cause) if !failing => {
                    warn!("[status] aviso: nao consegui mandar o sinal de vida: {cause}");
                    failing = true;
                }
                Err(_) => {}
            }
        }
    });
}

async fn send(
    ctx: &serenity::Context,
    http: &reqwest::Client,
    since: Instant,
) -> Result<(), String> {
    let settings = config::current().roblox_verify.clone();
    let secret = settings.api_secret.as_deref().unwrap_or_default().trim();
    if settings.status_url.is_empty() || secret.is_empty() {
        return Ok(());
    }
    // O segredo vai no cabecalho: a URL e conferida antes, como no /result.
    let url = url::Url::parse(&settings.status_url).map_err(|e| e.to_string())?;
    if url.scheme() != "https" || !crate::http::is_allowed_url(&url) {
        return Err("endereco recusado".into());
    }

    let beat = Beat {
        uptime_seconds: since.elapsed().as_secs(),
        latency_ms: latency(ctx).await.map(|l| l.as_millis()),
        guilds: ctx.cache.guild_count(),
        members: ctx
            .cache
            .guilds()
            .iter()
            .filter_map(|id| ctx.cache.guild(*id).map(|g| g.member_count))
            .sum(),
        version: env!("CARGO_PKG_VERSION"),
    };

    let response = http
        .post(url)
        .bearer_auth(secret)
        .json(&beat)
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(format!("o Worker respondeu {}", response.status().as_u16()))
    }
}

async fn latency(ctx: &serenity::Context) -> Option<Duration> {
    SHARDS
        .get()?
        .runners
        .lock()
        .await
        .get(&ctx.shard_id)
        .and_then(|r| r.latency)
}
