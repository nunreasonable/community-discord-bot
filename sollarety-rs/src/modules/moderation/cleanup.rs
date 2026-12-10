//! /clear e /channel-nuke: limpeza de canal maior que o /purge.
//!
//! - /clear apaga N mensagens (ate 1000), as novas em lote e as com mais de
//!   14 dias uma a uma, porque o bulk delete da API recusa essas.
//! - /channel-nuke apaga TUDO: apagar mensagem por mensagem um canal antigo
//!   levaria horas, entao o canal e recriado igual (nome, topico, categoria,
//!   posicao, permissoes, slowmode, NSFW) e o antigo e apagado. O id muda, e
//!   a configuracao do /config que apontava para ele passa para o novo.

use std::time::Duration;

use poise::serenity_prelude as serenity;
use serde_json::json;

use super::util::{self, channel_mention, respond};
use crate::{Context, Error, embeds, modlog};

/// Teto do /clear. Mensagem velha sai uma por chamada, e o token da
/// interacao vale 15 minutos: 1000 cabe com folga mesmo se forem todas velhas.
const CLEAR_MAX: i64 = 1000;
/// O bulk delete so aceita mensagens com menos de 14 dias.
const BULK_AGE_SECS: i64 = 14 * 86_400;
const CONFIRM_WINDOW: Duration = Duration::from_secs(60);
const PREFIX: &str = "nuke:";

/// Deletes a chosen number of messages in this channel
#[poise::command(
    slash_command,
    guild_only,
    default_member_permissions = "MANAGE_MESSAGES",
    required_permissions = "MANAGE_MESSAGES",
    required_bot_permissions = "MANAGE_MESSAGES | READ_MESSAGE_HISTORY"
)]
pub async fn clear(
    ctx: Context<'_>,
    #[description = "How many messages to delete (1 to 1000)"]
    #[min = 1]
    #[max = 1000]
    amount: i64,
) -> Result<(), Error> {
    util::defer(ctx).await?;

    if !(1..=CLEAR_MAX).contains(&amount) {
        return respond(
            ctx,
            embeds::error(
                "Invalid value",
                format!("The amount must be between 1 and {CLEAR_MAX}."),
            ),
        )
        .await;
    }
    let guild_id = util::guild_id(ctx)?;
    let channel = ctx.channel_id();
    let audit = util::reason(ctx, None);
    let wanted = amount as usize;

    let mut deleted = 0usize;
    let mut skipped_pinned = 0usize;
    let mut before: Option<serenity::MessageId> = None;
    let mut failure: Option<String> = None;

    'pages: while deleted < wanted {
        let mut query = serenity::GetMessages::new().limit(100);
        if let Some(id) = before {
            query = query.before(id);
        }
        let page = match channel.messages(ctx, query).await {
            Ok(page) => page,
            Err(cause) => {
                failure = Some(cause.to_string());
                break;
            }
        };
        let Some(last) = page.last() else { break };
        before = Some(last.id);
        let exhausted = page.len() < 100;

        // Fixadas ficam: quem quer o canal limpo de verdade tem o
        // /channel-nuke, e uma fixada costuma ser regra ou aviso.
        let mut take = Vec::new();
        for message in &page {
            if take.len() + deleted >= wanted {
                break;
            }
            if message.pinned {
                skipped_pinned += 1;
            } else {
                take.push(message.id);
            }
        }

        let (recent, old) = split_by_age(&take, chrono::Utc::now().timestamp());
        match delete_recent(ctx, channel, &recent, &audit).await {
            Ok(n) => deleted += n,
            Err(cause) => {
                failure = Some(cause.to_string());
                break;
            }
        }
        for id in old {
            match ctx.http().delete_message(channel, id, Some(&audit)).await {
                Ok(()) => deleted += 1,
                // Alguem apagou antes: nao e falha, so nao conta.
                Err(serenity::Error::Http(serenity::HttpError::UnsuccessfulRequest(e)))
                    if e.status_code == serenity::StatusCode::NOT_FOUND => {}
                Err(cause) => {
                    failure = Some(cause.to_string());
                    break 'pages;
                }
            }
        }

        if exhausted {
            break;
        }
        // Progresso so quando vai demorar (mensagens velhas saem uma a uma).
        if deleted < wanted {
            let _ = respond(
                ctx,
                embeds::info(
                    "Clearing…",
                    format!("{deleted} of {wanted} message(s) deleted so far."),
                ),
            )
            .await;
        }
    }

    let mut text = format!("{deleted} message(s) deleted.");
    if skipped_pinned > 0 {
        text.push_str(&format!(" {skipped_pinned} pinned message(s) were kept."));
    }
    let embed = match (&failure, deleted) {
        (Some(cause), _) => embeds::error(
            "Clear stopped",
            format!("{text}\n\n{}", embeds::trim(cause, 400)),
        ),
        (None, 0) => embeds::info("Nothing to delete", "There are no messages to delete here."),
        (None, _) => embeds::ok("Clear complete", text),
    };
    respond(ctx, embed).await?;

    if deleted > 0 {
        let extra = format!("{deleted} message(s) in {}", channel_mention(channel));
        let entry = modlog::Entry::new("Messages cleared", ctx.author()).extra(&extra);
        modlog::record(ctx, &ctx.data().guild_settings, guild_id, entry).await;
    }
    Ok(())
}

/// Ids das mensagens que o bulk delete aceita (menos de 14 dias) e das que
/// precisam sair uma a uma.
fn split_by_age(
    ids: &[serenity::MessageId],
    now: i64,
) -> (Vec<serenity::MessageId>, Vec<serenity::MessageId>) {
    let cutoff = now - BULK_AGE_SECS + 60; // um minuto de folga do relogio
    ids.iter()
        .copied()
        .partition(|id| id.created_at().unix_timestamp() > cutoff)
}

async fn delete_recent(
    ctx: Context<'_>,
    channel: serenity::ChannelId,
    ids: &[serenity::MessageId],
    audit: &str,
) -> Result<usize, Error> {
    match ids {
        [] => {}
        // O bulk delete exige de 2 a 100 ids.
        [one] => {
            ctx.http()
                .delete_message(channel, *one, Some(audit))
                .await?
        }
        many => {
            ctx.http()
                .delete_messages(channel, &json!({ "messages": many }), Some(audit))
                .await?
        }
    }
    Ok(ids.len())
}

/// Deletes every message in this channel by recreating it
#[poise::command(
    slash_command,
    guild_only,
    rename = "channel-nuke",
    default_member_permissions = "MANAGE_CHANNELS",
    required_permissions = "MANAGE_CHANNELS",
    required_bot_permissions = "MANAGE_CHANNELS | MANAGE_ROLES"
)]
pub async fn channel_nuke(ctx: Context<'_>) -> Result<(), Error> {
    util::defer(ctx).await?;
    let guild_id = util::guild_id(ctx)?;

    let old = match ctx.channel_id().to_channel(ctx).await? {
        serenity::Channel::Guild(channel) => channel,
        _ => return respond(ctx, not_supported()).await,
    };
    if !matches!(
        old.kind,
        serenity::ChannelType::Text | serenity::ChannelType::News
    ) {
        return respond(ctx, not_supported()).await;
    }
    // Ticket tem registro proprio preso ao id do canal; recriar quebraria o
    // fechamento e o log dele.
    if ctx.data().tickets.by_channel(old.id.get()).await?.is_some() {
        return respond(
            ctx,
            embeds::error(
                "Not here",
                "This is a ticket channel. Close the ticket instead.",
            ),
        )
        .await;
    }

    let prefix = format!("{PREFIX}{}:", ctx.id());
    let buttons = vec![serenity::CreateActionRow::Buttons(vec![
        serenity::CreateButton::new(format!("{prefix}yes"))
            .label("Nuke the channel")
            .style(serenity::ButtonStyle::Danger),
        serenity::CreateButton::new(format!("{prefix}no"))
            .label("Cancel")
            .style(serenity::ButtonStyle::Secondary),
    ])];
    let confirm = embeds::error(
        format!("Delete every message in #{}?", old.name),
        "The channel is deleted and created again with the same name, topic, category, position, permissions and slowmode. \
         Every message and pin is gone for good, and so are its webhooks and invites. \
         Links to the old channel stop working; the bot's own settings that pointed to it move to the new one.",
    )
    .footer(serenity::CreateEmbedFooter::new("This can't be undone. It expires in 60 seconds."));
    if let poise::Context::Application(app) = ctx {
        app.interaction
            .edit_response(
                ctx.http(),
                serenity::EditInteractionResponse::new()
                    .embed(confirm)
                    .components(buttons),
            )
            .await?;
    }

    let confirmed = loop {
        let Some(press) = serenity::ComponentInteractionCollector::new(ctx)
            .filter({
                let prefix = prefix.clone();
                move |press| press.data.custom_id.starts_with(&prefix)
            })
            .timeout(CONFIRM_WINDOW)
            .await
        else {
            clear_buttons(ctx, embeds::info("Timed out", "Nothing was changed.")).await?;
            return Ok(());
        };
        if press.user.id != ctx.author().id {
            let _ = press
                .create_response(
                    ctx,
                    serenity::CreateInteractionResponse::Message(
                        serenity::CreateInteractionResponseMessage::new()
                            .content("Only the person who ran this command can use these buttons.")
                            .ephemeral(true),
                    ),
                )
                .await;
            continue;
        }
        let yes = press.data.custom_id.ends_with(":yes");
        let embed = if yes {
            embeds::info("Nuking…", "One moment.")
        } else {
            embeds::info("Cancelled", "Nothing was changed.")
        };
        press
            .create_response(
                ctx,
                serenity::CreateInteractionResponse::UpdateMessage(
                    serenity::CreateInteractionResponseMessage::new()
                        .embed(embed)
                        .components(Vec::new()),
                ),
            )
            .await?;
        break yes;
    };
    if !confirmed {
        return Ok(());
    }

    let audit = util::reason(ctx, Some("/channel-nuke"));
    let mut builder = serenity::CreateChannel::new(old.name.clone())
        .kind(old.kind)
        .position(old.position)
        .nsfw(old.nsfw)
        .permissions(old.permission_overwrites.clone())
        .audit_log_reason(&audit);
    if let Some(topic) = &old.topic {
        builder = builder.topic(topic.clone());
    }
    if let Some(parent) = old.parent_id {
        builder = builder.category(parent);
    }
    if let Some(slowmode) = old.rate_limit_per_user {
        builder = builder.rate_limit_per_user(slowmode);
    }
    if let Some(archive) = old.default_auto_archive_duration {
        builder = builder.default_auto_archive_duration(archive);
    }

    let new = match guild_id.create_channel(ctx, builder).await {
        Ok(channel) => channel,
        Err(cause) => {
            return clear_buttons(
                ctx,
                embeds::error(
                    "Failed to nuke",
                    format!(
                        "I couldn't create the new channel, so nothing was deleted.\n\n{}",
                        embeds::trim(&cause.to_string(), 400)
                    ),
                ),
            )
            .await;
        }
    };

    if let Err(cause) = ctx.http().delete_channel(old.id, Some(&audit)).await {
        // O antigo ficou (canal de regras ou de avisos da Comunidade, por
        // exemplo): some com o novo para nao deixar dois iguais.
        let _ = ctx.http().delete_channel(new.id, Some(&audit)).await;
        return clear_buttons(
            ctx,
            embeds::error(
                "Failed to nuke",
                format!(
                    "I couldn't delete this channel, so nothing changed. Discord doesn't let bots delete a Community server's rules or updates channel.\n\n{}",
                    embeds::trim(&cause.to_string(), 400)
                ),
            ),
        )
        .await;
    }

    // A resposta efemera morreu com o canal antigo; o aviso vai no novo.
    let moved = move_settings(ctx, guild_id, old.id.get(), new.id.get()).await;
    let _ = new
        .id
        .send_message(
            ctx,
            serenity::CreateMessage::new().embed(embeds::ok(
                "Channel nuked",
                format!("Every message here was deleted by <@{}>.", ctx.author().id),
            )),
        )
        .await;

    let mut extra = format!("#{} recreated as {}", old.name, channel_mention(new.id));
    if moved > 0 {
        extra.push_str(&format!("; {moved} setting(s) moved to the new channel"));
    }
    let entry = modlog::Entry::new("Channel nuked", ctx.author())
        .extra(&extra)
        .no_target_label("—");
    modlog::record(ctx, &ctx.data().guild_settings, guild_id, entry).await;
    Ok(())
}

fn not_supported() -> serenity::CreateEmbed {
    embeds::error(
        "Not supported here",
        "/channel-nuke works in text and announcement channels. For a thread, delete the thread.",
    )
}

/// Troca a resposta pelo embed e tira os botoes.
async fn clear_buttons(ctx: Context<'_>, embed: serenity::CreateEmbed) -> Result<(), Error> {
    if let poise::Context::Application(app) = ctx {
        app.interaction
            .edit_response(
                ctx.http(),
                serenity::EditInteractionResponse::new()
                    .embed(embed)
                    .components(Vec::new()),
            )
            .await?;
    }
    Ok(())
}

/// Os canais do /config que eram o antigo passam a ser o novo. Devolve
/// quantos mudaram.
async fn move_settings(ctx: Context<'_>, guild_id: serenity::GuildId, old: u64, new: u64) -> usize {
    let result = ctx
        .data()
        .guild_settings
        .update(|edit| {
            let settings = edit.get(guild_id.get());
            let moved = repoint(settings, old, new);
            if moved > 0 {
                edit.mark_changed();
            }
            moved
        })
        .await;
    match result {
        Ok(moved) => moved,
        Err(cause) => {
            tracing::warn!("channel-nuke: settings not moved to the new channel: {cause}");
            0
        }
    }
}

fn repoint(
    settings: &mut crate::store::guild_settings::GuildSettings,
    old: u64,
    new: u64,
) -> usize {
    let mut moved = 0;
    for slot in [
        &mut settings.moderation_log_channel_id,
        &mut settings.auto_softban_channel_id,
        &mut settings.ticket_log_channel_id,
        &mut settings.join_log_channel_id,
        &mut settings.leave_log_channel_id,
    ] {
        if *slot == Some(old) {
            *slot = Some(new);
            moved += 1;
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::guild_settings::GuildSettings;

    #[test]
    fn repoint_moves_only_the_old_channel() {
        let mut s = GuildSettings::new(1);
        s.moderation_log_channel_id = Some(10);
        s.join_log_channel_id = Some(10);
        s.leave_log_channel_id = Some(11);
        assert_eq!(repoint(&mut s, 10, 20), 2);
        assert_eq!(s.moderation_log_channel_id, Some(20));
        assert_eq!(s.join_log_channel_id, Some(20));
        assert_eq!(s.leave_log_channel_id, Some(11));
    }

    #[test]
    fn split_by_age_sends_old_messages_one_by_one() {
        // Snowflake de um instante: (ms desde 2015 << 22).
        let at = |secs: i64| {
            serenity::MessageId::new((((secs * 1000) - 1_420_070_400_000) as u64) << 22)
        };
        let now = 1_800_000_000;
        let fresh = at(now - 3600);
        let stale = at(now - 20 * 86_400);
        let (recent, old) = split_by_age(&[fresh, stale], now);
        assert_eq!(recent, vec![fresh]);
        assert_eq!(old, vec![stale]);
    }

    #[test]
    fn commands_have_the_right_names_and_permissions() {
        use poise::serenity_prelude::Permissions as P;
        let nuke = channel_nuke();
        assert_eq!(nuke.name, "channel-nuke");
        assert_eq!(
            nuke.required_bot_permissions,
            P::MANAGE_CHANNELS | P::MANAGE_ROLES
        );
        let clear = clear();
        assert_eq!(clear.name, "clear");
        assert_eq!(clear.default_member_permissions, P::MANAGE_MESSAGES);
    }
}
