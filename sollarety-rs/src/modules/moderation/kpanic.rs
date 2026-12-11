//! /kpanic: o botao de autodestruicao de um servidor inteiro.
//!
//! So UMA conta roda (KPANIC_OWNER, travado pelo id, nao pelo dono da
//! aplicacao): serve para sumir com servidores que o proprio dono administra e
//! nao usa mais. Responde "Panicking" e, em ordem,
//! apaga todos os cargos, apaga todos os canais, bane quem der para banir e,
//! no fim, apaga o servidor - ou sai dele, porque o Discord so deixa o DONO do
//! servidor (um usuario, nao um bot) apagar o servidor. Se o bot nao for o
//! dono, ele limpa tudo e sai; quem e dono apaga o servidor vazio depois.
//!
//! Tudo e "melhor esforco": cada passo tenta e conta o que conseguiu, porque
//! canal de regras da Comunidade, cargo de integracao e o dono do servidor nao
//! podem ser tocados pela API. O relatorio final vai por DM, ja que o canal da
//! resposta efemera e apagado no meio do caminho.

use poise::serenity_prelude as serenity;

use super::util::{self, respond};
use crate::{Context, Error, embeds};

/// A unica conta que pode rodar /kpanic. Travado no id de proposito: nao
/// depende de quem e o dono da aplicacao do bot, so esta conta detona.
const KPANIC_OWNER: serenity::UserId = serenity::UserId::new(1402027244645519371);
/// Teto por chamada do bulk ban da API.
const BULK_BAN_CHUNK: usize = 200;
/// Pagina de membros da API.
const MEMBER_PAGE: u64 = 1000;

/// Wipes and deletes this server — bot owner only
#[poise::command(
    slash_command,
    guild_only,
    default_member_permissions = "ADMINISTRATOR",
    required_bot_permissions = "ADMINISTRATOR"
)]
pub async fn kpanic(ctx: Context<'_>) -> Result<(), Error> {
    util::defer(ctx).await?;

    // Trava unica: so a conta KPANIC_OWNER detona, ninguem mais - nem o dono
    // da aplicacao do bot, nem um admin do servidor.
    if ctx.author().id != KPANIC_OWNER {
        return respond(
            ctx,
            embeds::error("Not for you", "Only the bot's owner can run /kpanic."),
        )
        .await;
    }

    let guild_id = util::guild_id(ctx)?;
    let bot_id = ctx.cache().current_user().id;
    let guild = guild_id.to_partial_guild(ctx).await?;
    let owner_is_bot = guild.owner_id == bot_id;

    // Sem confirmacao: responde "Panicking" e ja comeca. O comando e
    // owner_only, entao quem chega aqui e o dono do bot e sabe o que faz.
    respond(ctx, embeds::info("Panicking", "Wiping the server now.")).await?;

    // --- Execucao ----------------------------------------------------------
    let audit = util::reason(ctx, Some("/kpanic"));
    tracing::warn!(
        "[kpanic] {} detonou o servidor {} ({guild_id})",
        ctx.author().id,
        guild.name
    );

    // Lista de membros ANTES de destruir: o fetch e REST, nao depende de canal
    // nem de cargo, entao sobrevive aos passos seguintes, mas tirar daqui
    // mantem a ordem simples.
    let to_ban = collect_bannable(ctx, guild_id, bot_id, guild.owner_id).await;

    // 1. Cargos.
    let (roles_gone, roles_kept) = delete_roles(ctx, guild_id, &audit).await;
    // 2. Canais.
    let (chans_gone, chans_kept) = delete_channels(ctx, guild_id, &audit).await;
    // 3. Banir.
    let (banned, ban_failed) = match to_ban {
        Ok(ids) => ban_all(ctx, guild_id, &ids, &audit).await,
        Err(cause) => {
            tracing::warn!("[kpanic] nao consegui listar membros: {cause}");
            (0, 0)
        }
    };

    // 4. Apagar o servidor, ou sair quando o bot nao e o dono.
    let server_line = if owner_is_bot {
        match guild_id.delete(ctx).await {
            Ok(()) => "Server deleted.".to_owned(),
            Err(cause) => format!("Couldn't delete the server: {}", embeds::trim(&cause.to_string(), 200)),
        }
    } else {
        match guild_id.leave(ctx).await {
            Ok(()) => "Wiped and left the server (only its owner can delete it).".to_owned(),
            Err(cause) => format!("Wiped it, but couldn't leave: {}", embeds::trim(&cause.to_string(), 200)),
        }
    };

    // --- Relatorio por DM --------------------------------------------------
    // O canal da resposta efemera ja foi apagado; o dono recebe o resumo na DM.
    let mut report = String::new();
    report.push_str(&format!("**{}** ({guild_id})\n", guild.name));
    report.push_str(&format!("• Roles deleted: {roles_gone}"));
    if roles_kept > 0 {
        report.push_str(&format!(" ({roles_kept} couldn't be removed)"));
    }
    report.push_str(&format!("\n• Channels deleted: {chans_gone}"));
    if chans_kept > 0 {
        report.push_str(&format!(" ({chans_kept} couldn't be removed)"));
    }
    report.push_str(&format!("\n• Members banned: {banned}"));
    if ban_failed > 0 {
        report.push_str(&format!(" ({ban_failed} couldn't be banned)"));
    }
    report.push_str(&format!("\n• {server_line}"));

    let dm = ctx
        .author()
        .create_dm_channel(ctx)
        .await
        .map(|c| c.id);
    if let Ok(channel) = dm {
        let _ = channel
            .send_message(
                ctx,
                serenity::CreateMessage::new().embed(embeds::ok("kpanic complete", report)),
            )
            .await;
    }
    Ok(())
}

/// Todos os membros menos o proprio bot e o dono do servidor (o Discord recusa
/// banir o dono). Pagina ate o fim; para na primeira pagina que vier curta.
async fn collect_bannable(
    ctx: Context<'_>,
    guild_id: serenity::GuildId,
    bot_id: serenity::UserId,
    owner_id: serenity::UserId,
) -> Result<Vec<serenity::UserId>, Error> {
    let mut ids = Vec::new();
    let mut after: Option<serenity::UserId> = None;
    loop {
        let page = guild_id.members(ctx, Some(MEMBER_PAGE), after).await?;
        let got = page.len();
        if let Some(last) = page.last() {
            after = Some(last.user.id);
        }
        for member in &page {
            let id = member.user.id;
            if id != bot_id && id != owner_id {
                ids.push(id);
            }
        }
        if (got as u64) < MEMBER_PAGE {
            break;
        }
    }
    Ok(ids)
}

/// Bane em lotes de 200 (o teto do bulk ban). Devolve (banidos, falhas). Um
/// lote que a API recuse inteiro vira falha de todos os ids do lote.
async fn ban_all(
    ctx: Context<'_>,
    guild_id: serenity::GuildId,
    ids: &[serenity::UserId],
    reason: &str,
) -> (usize, usize) {
    let mut banned = 0usize;
    let mut failed = 0usize;
    for chunk in ids.chunks(BULK_BAN_CHUNK) {
        match guild_id.bulk_ban(ctx.http(), chunk, 0, Some(reason)).await {
            Ok(result) => {
                banned += result.banned_users.len();
                failed += result.failed_users.len();
            }
            Err(cause) => {
                failed += chunk.len();
                tracing::warn!("[kpanic] lote de ban falhou: {cause}");
            }
        }
    }
    (banned, failed)
}

/// Apaga todo cargo que der. Pula o @everyone (id igual ao do servidor) e os
/// cargos gerenciados (bot, booster, integracao), que a API nao deixa apagar.
async fn delete_roles(
    ctx: Context<'_>,
    guild_id: serenity::GuildId,
    reason: &str,
) -> (usize, usize) {
    let roles = match guild_id.roles(ctx).await {
        Ok(roles) => roles,
        Err(cause) => {
            tracing::warn!("[kpanic] nao consegui listar cargos: {cause}");
            return (0, 0);
        }
    };
    let mut gone = 0usize;
    let mut kept = 0usize;
    for (id, role) in roles {
        if id.get() == guild_id.get() || role.managed {
            continue;
        }
        match ctx.http().delete_role(guild_id, id, Some(reason)).await {
            Ok(()) => gone += 1,
            Err(cause) => {
                kept += 1;
                tracing::warn!("[kpanic] cargo {id} nao apagado: {cause}");
            }
        }
    }
    (gone, kept)
}

/// Apaga todo canal que der. Threads somem com o canal pai, entao nao entram
/// aqui; canal de regras/updates de servidor Comunidade a API recusa.
async fn delete_channels(
    ctx: Context<'_>,
    guild_id: serenity::GuildId,
    reason: &str,
) -> (usize, usize) {
    let channels = match guild_id.channels(ctx).await {
        Ok(channels) => channels,
        Err(cause) => {
            tracing::warn!("[kpanic] nao consegui listar canais: {cause}");
            return (0, 0);
        }
    };
    let mut gone = 0usize;
    let mut kept = 0usize;
    for id in channels.into_keys() {
        match ctx.http().delete_channel(id, Some(reason)).await {
            Ok(_) => gone += 1,
            Err(cause) => {
                kept += 1;
                tracing::warn!("[kpanic] canal {id} nao apagado: {cause}");
            }
        }
    }
    (gone, kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kpanic_is_locked_to_one_account_and_needs_admin() {
        use poise::serenity_prelude::Permissions as P;
        let cmd = kpanic();
        assert_eq!(cmd.name, "kpanic");
        assert!(cmd.guild_only);
        assert_eq!(cmd.required_bot_permissions, P::ADMINISTRATOR);
        // A trava real e o id dentro do comando, nao um atributo do poise.
        assert_eq!(KPANIC_OWNER.get(), 1402027244645519371);
    }
}
