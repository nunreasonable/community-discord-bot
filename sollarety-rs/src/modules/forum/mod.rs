//! Forum do Ginrose (apps.daeese.me/ginrose/forum): o Sollarety e o
//! supervisor. Revisa os posts novos (review.rs) e traz o /forum, que mostra o
//! que entrou e modera pelo Discord.
//!
//! O /forum existe em todo servidor. O recent e publico (o forum e publico);
//! o resto e de quem esta em forum.modIds, e o Worker confere de novo pelo
//! MOD_IDS dele em tudo o que muda alguma coisa.

mod api;
mod review;
mod rules;

use poise::{CreateReply, serenity_prelude as serenity};
use serde_json::json;

use crate::{Context, Data, Error, config, embeds, scope};

pub use review::start;

/// Para os links do /forum queue (o /bot/reports nao manda a base).
const FORUM_URL: &str = "https://apps.daeese.me/ginrose/forum/";

pub fn commands() -> Vec<poise::Command<Data, Error>> {
    vec![scope::guild_only(forum())]
}

/// Ginrose forum: new posts and moderation
#[poise::command(
    slash_command,
    guild_only,
    default_member_permissions = "MANAGE_MESSAGES",
    subcommand_required,
    subcommands("recent", "queue", "hide", "restore", "ban", "unban")
)]
pub async fn forum(_ctx: Context<'_>) -> Result<(), Error> {
    Ok(())
}

/// Quem usou esta em forum.modIds? Lido a cada uso, como o admin.
async fn ensure(ctx: Context<'_>) -> Result<bool, Error> {
    let allowed = config::current()
        .forum
        .mod_ids
        .contains(&ctx.author().id.get());
    if !allowed {
        ctx.send(
            CreateReply::default()
                .embed(embeds::error(
                    "Forum moderators only",
                    "Only forum moderators can use this. Anyone can use /forum recent.",
                ))
                .ephemeral(true),
        )
        .await?;
    }
    Ok(allowed)
}

fn failure(error: &api::ApiError) -> serenity::CreateEmbed {
    let text = match error.0.as_str() {
        "not_configured" => "The forum isn't set up on this bot (forum.apiSecret).",
        "forbidden" => {
            "Only forum moderators can do that. The list lives in the forum Worker (MOD_IDS)."
        }
        "not_found" => "There's no post with that number.",
        code if code.starts_with("unavailable") => {
            "Couldn't reach the forum. Try again in a moment."
        }
        _ => "The forum refused the request.",
    };
    embeds::error(
        "Forum",
        format!("{text} (`{}`)", error.0.split(':').next().unwrap_or("")),
    )
}

fn topic_url(base: &str, id: u64) -> String {
    format!("{}?t={id}", base.trim_end_matches('/').to_owned() + "/")
}

fn when(ms: i64) -> String {
    format!("<t:{}:R>", ms / 1000)
}

fn kind_label(kind: &str, status: Option<&str>, solved: bool) -> String {
    match (kind, status) {
        ("bug", Some(s)) => format!("bug · {s}"),
        ("question", _) if solved => "question · answered".into(),
        (k, _) => k.to_owned(),
    }
}

/// Shows the newest topics and replies
#[poise::command(slash_command, guild_only)]
async fn recent(
    ctx: Context<'_>,
    #[description = "How many of each (1-15, default 8)"]
    #[min = 1]
    #[max = 15]
    count: Option<u8>,
) -> Result<(), Error> {
    ctx.defer().await?;
    let count = count.unwrap_or(8);
    let data: api::Recent =
        match api::get(&ctx.data().http, &format!("/bot/recent?limit={count}")).await {
            Ok(d) => d,
            Err(e) => {
                ctx.send(CreateReply::default().embed(failure(&e))).await?;
                return Ok(());
            }
        };

    let base = data.forum_url.clone();
    let topics = if data.topics.is_empty() {
        "Nothing yet.".to_owned()
    } else {
        data.topics
            .iter()
            .map(|t| {
                format!(
                    "**[{}]({})**\n{} · {} · {} · {} {}",
                    embeds::plain(&t.title, 90),
                    topic_url(&base, t.id),
                    kind_label(&t.kind, t.status.as_deref(), t.solved_post_id.is_some()),
                    if t.category == "studio" {
                        "Studio"
                    } else {
                        "Ginrose"
                    },
                    t.author
                        .as_ref()
                        .map_or("?".into(), |a| embeds::plain(&a.name, 40)),
                    when(t.created_at),
                    if t.replies > 0 {
                        format!(
                            "· {} repl{}",
                            t.replies,
                            if t.replies == 1 { "y" } else { "ies" }
                        )
                    } else {
                        String::new()
                    }
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let replies = data
        .replies
        .iter()
        .map(|r| {
            format!(
                "**{}** in [{}]({}) {}\n> {}",
                r.author
                    .as_ref()
                    .map_or("?".into(), |a| embeds::plain(&a.name, 40)),
                embeds::plain(&r.title, 60),
                topic_url(&base, r.topic_id),
                when(r.created_at),
                embeds::plain(&r.body.replace('\n', " "), 120)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let mut embed =
        embeds::info("Ginrose forum · new topics", embeds::trim(&topics, 4000)).url(base.clone());
    if !replies.is_empty() {
        embed = embed.field("Latest replies", embeds::trim(&replies, 1024), false);
    }
    ctx.send(CreateReply::default().embed(embed)).await?;
    Ok(())
}

/// Lists reported posts and posts hidden by moderation
#[poise::command(slash_command, guild_only)]
async fn queue(ctx: Context<'_>) -> Result<(), Error> {
    if !ensure(ctx).await? {
        return Ok(());
    }
    ctx.defer_ephemeral().await?;
    let data: api::Reports = match api::get(&ctx.data().http, "/bot/reports").await {
        Ok(d) => d,
        Err(e) => {
            ctx.send(CreateReply::default().embed(failure(&e)).ephemeral(true))
                .await?;
            return Ok(());
        }
    };
    let forum_url = FORUM_URL;
    let author = |a: &Option<api::User>| {
        a.as_ref().map_or("?".into(), |a| {
            format!(
                "{} @{} (`{}`)",
                embeds::plain(&a.name, 40),
                embeds::plain(&a.handle, 40),
                a.id
            )
        })
    };
    let reports = data
        .reports
        .iter()
        .take(10)
        .map(|r| {
            format!(
                "**#{}** in [{}]({}){} by {}\n{} report(s): {}\n> {}",
                r.post_id,
                embeds::plain(&r.title, 60),
                topic_url(forum_url, r.topic_id),
                if r.hidden { " · hidden" } else { "" },
                author(&r.author),
                r.count,
                embeds::plain(&r.reasons, 160),
                embeds::plain(&r.body.replace('\n', " "), 160)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let hidden = data
        .hidden
        .iter()
        .take(10)
        .map(|h| {
            format!(
                "**#{}** in [{}]({}) by {}\nhidden by {}{}\n> {}",
                h.post_id,
                embeds::plain(&h.title, 60),
                topic_url(forum_url, h.topic_id),
                author(&h.author),
                embeds::plain(&h.hidden_by, 30),
                h.reason
                    .as_deref()
                    .map_or(String::new(), |r| format!(": {}", embeds::plain(r, 120))),
                embeds::plain(&h.body.replace('\n', " "), 160)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let embed = embeds::info(
        "Ginrose forum · moderation",
        "Use `/forum restore` or `/forum hide` with the post number.",
    )
    .field(
        "Reported",
        if reports.is_empty() {
            "Nothing waiting.".into()
        } else {
            embeds::trim(&reports, 1024)
        },
        false,
    )
    .field(
        "Hidden",
        if hidden.is_empty() {
            "Nothing hidden.".into()
        } else {
            embeds::trim(&hidden, 1024)
        },
        false,
    );
    ctx.send(CreateReply::default().embed(embed).ephemeral(true))
        .await?;
    Ok(())
}

async fn moderate(ctx: Context<'_>, body: serde_json::Value, done: String) -> Result<(), Error> {
    ctx.defer_ephemeral().await?;
    let mut body = body;
    body["actor"] = json!(ctx.author().id.to_string());
    let embed = match api::post::<_, api::Ok>(&ctx.data().http, "/bot/moderate", &body).await {
        Ok(_) => {
            tracing::info!("[forum] {} por {}", done, ctx.author().id);
            embeds::ok("Forum", done)
        }
        Err(e) => failure(&e),
    };
    ctx.send(CreateReply::default().embed(embed).ephemeral(true))
        .await?;
    Ok(())
}

/// Hides a forum post (the first post of a topic hides the whole topic)
#[poise::command(slash_command, guild_only)]
async fn hide(
    ctx: Context<'_>,
    #[description = "The post number (from /forum queue)"] post: u64,
    #[description = "Why (the author sees it)"]
    #[max_length = 300]
    reason: Option<String>,
) -> Result<(), Error> {
    if !ensure(ctx).await? {
        return Ok(());
    }
    moderate(
        ctx,
        json!({ "target": "post", "id": post, "action": "hide", "reason": reason }),
        format!("Post #{post} hidden."),
    )
    .await
}

/// Shows a hidden forum post again and clears its reports
#[poise::command(slash_command, guild_only)]
async fn restore(
    ctx: Context<'_>,
    #[description = "The post number (from /forum queue)"] post: u64,
) -> Result<(), Error> {
    if !ensure(ctx).await? {
        return Ok(());
    }
    moderate(
        ctx,
        json!({ "target": "post", "id": post, "action": "restore" }),
        format!("Post #{post} is visible again."),
    )
    .await
}

/// Stops someone from posting on the forum
#[poise::command(slash_command, guild_only)]
async fn ban(
    ctx: Context<'_>,
    #[description = "Who"] user: serenity::User,
    #[description = "How many days (leave empty for forever)"]
    #[min = 1]
    #[max = 3650]
    days: Option<u32>,
    #[description = "Why (they see it on the forum)"]
    #[max_length = 300]
    reason: Option<String>,
) -> Result<(), Error> {
    if !ensure(ctx).await? {
        return Ok(());
    }
    let span = days.map_or("for good".to_owned(), |d| format!("for {d} day(s)"));
    moderate(
        ctx,
        json!({ "target": "user", "id": user.id.to_string(), "action": "ban", "days": days.unwrap_or(0), "reason": reason }),
        format!("{} can't post on the forum {span}.", embeds::plain(&user.name, 40)),
    )
    .await
}

/// Lets someone post on the forum again
#[poise::command(slash_command, guild_only)]
async fn unban(ctx: Context<'_>, #[description = "Who"] user: serenity::User) -> Result<(), Error> {
    if !ensure(ctx).await? {
        return Ok(());
    }
    moderate(
        ctx,
        json!({ "target": "user", "id": user.id.to_string(), "action": "unban" }),
        format!(
            "{} can post on the forum again.",
            embeds::plain(&user.name, 40)
        ),
    )
    .await
}
