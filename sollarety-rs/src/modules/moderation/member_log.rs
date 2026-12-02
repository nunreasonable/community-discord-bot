//! Registro de entradas e saidas de membros, ligado por servidor com
//! /config join-log e /config leave-log. Os dois podem apontar para o mesmo
//! canal ou para canais diferentes; sem canal, nada e registrado.

use poise::serenity_prelude as serenity;

use crate::{Data, embeds, embeds::colors};

/// Teto de cargos listados na saida.
const ROLES_MAX: usize = 15;

pub fn on_join(ctx: &serenity::Context, data: &Data, member: &serenity::Member) {
    let Some(channel) = data
        .guild_settings
        .for_guild(member.guild_id.get())
        .and_then(|s| s.join_log_channel_id)
    else {
        return;
    };
    let user = &member.user;
    let mut embed = serenity::CreateEmbed::new()
        .title("Member joined")
        .colour(colors::SPRING_GREEN)
        .thumbnail(user.face())
        .description(format!("<@{}> · {}", user.id, embeds::safe(&user.name)))
        .field(
            "Account created",
            format!("<t:{0}:D> (<t:{0}:R>)", user.created_at().unix_timestamp()),
            true,
        )
        .field("User ID", user.id.to_string(), true)
        .timestamp(serenity::Timestamp::now());
    if let Some(count) = member_count(ctx, member.guild_id) {
        embed = embed.footer(serenity::CreateEmbedFooter::new(format!("{count} members")));
    }
    if user.bot {
        embed = embed.field("Bot", "yes", true);
    }
    send(ctx, channel, embed);
}

pub fn on_leave(
    ctx: &serenity::Context,
    data: &Data,
    guild_id: serenity::GuildId,
    user: &serenity::User,
    member: Option<&serenity::Member>,
) {
    let Some(channel) = data
        .guild_settings
        .for_guild(guild_id.get())
        .and_then(|s| s.leave_log_channel_id)
    else {
        return;
    };
    let mut embed = serenity::CreateEmbed::new()
        .title("Member left")
        .colour(colors::INDIAN_RED)
        .thumbnail(user.face())
        .description(format!("<@{}> · {}", user.id, embeds::safe(&user.name)))
        .field("User ID", user.id.to_string(), true)
        .timestamp(serenity::Timestamp::now());
    if let Some(member) = member {
        if let Some(joined) = member.joined_at {
            embed = embed.field(
                "Joined",
                format!("<t:{0}:D> (<t:{0}:R>)", joined.unix_timestamp()),
                true,
            );
        }
        if !member.roles.is_empty() {
            let mut roles: Vec<String> = member
                .roles
                .iter()
                .take(ROLES_MAX)
                .map(|r| format!("<@&{r}>"))
                .collect();
            if member.roles.len() > ROLES_MAX {
                roles.push(format!("+{}", member.roles.len() - ROLES_MAX));
            }
            embed = embed.field("Roles", roles.join(" "), false);
        }
    }
    if let Some(count) = member_count(ctx, guild_id) {
        embed = embed.footer(serenity::CreateEmbedFooter::new(format!("{count} members")));
    }
    send(ctx, channel, embed);
}

fn member_count(ctx: &serenity::Context, guild_id: serenity::GuildId) -> Option<u64> {
    ctx.cache.guild(guild_id).map(|g| g.member_count)
}

/// Em segundo plano, sem ping nenhum: o registro nao pode segurar os outros
/// modulos nem marcar quem entrou.
fn send(ctx: &serenity::Context, channel: u64, embed: serenity::CreateEmbed) {
    let http = ctx.http.clone();
    tokio::spawn(async move {
        let message = serenity::CreateMessage::new()
            .embed(embed)
            .allowed_mentions(serenity::CreateAllowedMentions::new());
        if let Err(cause) = serenity::ChannelId::new(channel)
            .send_message(&http, message)
            .await
        {
            tracing::warn!("[membros] nao consegui registrar no canal {channel}: {cause}");
        }
    });
}
