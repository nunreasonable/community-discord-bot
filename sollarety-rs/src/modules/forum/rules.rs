//! As regras fixas da revisao do forum. Rodam sempre, com ou sem a IA local:
//! com a IA desligada sao elas que decidem sozinhas. Pegam o que da para pegar
//! sem entender o texto - golpe de Robux, cheat, link disfarcado de Roblox ou
//! Discord, propaganda, conteudo adulto, ofensa pesada e comando destrutivo.
//!
//! O texto passa por NFKC, minusculas e troca de leetspeak (fr33 r0bux) antes
//! de comparar, e as frases casam por palavra inteira: "sex" nao pega
//! "sextant", "kys" nao pega "keys".

use unicode_normalization::UnicodeNormalization;

/// Por que o post foi escondido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Scam,
    Cheats,
    Spam,
    Sexual,
    Harassment,
    Malware,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::Scam => "scam",
            Self::Cheats => "cheats",
            Self::Spam => "spam",
            Self::Sexual => "sexual",
            Self::Harassment => "harassment",
            Self::Malware => "malware",
        }
    }
}

/// Frases (palavras inteiras, em sequencia) por categoria. Ingles e
/// portugues, que e quem usa o Ginrose.
const PHRASES: &[(Category, &[&str])] = &[
    (
        Category::Scam,
        &[
            "free robux",
            "robux free",
            "robux gratis",
            "robux generator",
            "robux gen",
            "rbx gen",
            "claim robux",
            "claim your robux",
            "get robux",
            "earn robux",
            "ganhe robux",
            "ganhar robux",
            "free nitro",
            "nitro gratis",
            "nitro free",
            "selling account",
            "selling accounts",
            "sell my account",
            "buying accounts",
            "buy accounts",
            "vendo conta",
            "compro conta",
            "vendo contas",
            "compro contas",
            "account for sale",
            "conta a venda",
            "send me your cookie",
            "send your cookie",
            "manda seu cookie",
            "passa seu cookie",
            "roblosecurity",
            "cookie logger",
            "send me your password",
            "send your password",
            "give me your password",
            "me passa sua senha",
            "manda sua senha",
            "passa sua senha",
            "your 2fa code",
            "seu codigo 2fa",
            "limited items for sale",
            "trade robux",
        ],
    ),
    (
        Category::Cheats,
        &[
            "roblox executor",
            "script executor",
            "exploit executor",
            "executor download",
            "synapse x",
            "krnl",
            "fluxus executor",
            "delta executor",
            "solara executor",
            "wave executor",
            "hydrogen executor",
            "arceus x",
            "codex executor",
            "byfron bypass",
            "bypass byfron",
            "hyperion bypass",
            "bypass hyperion",
            "anticheat bypass",
            "anti cheat bypass",
            "bypass anticheat",
            "dll injector",
            "roblox injector",
            "aimbot",
            "silent aim",
            "wallhack",
            "esp hack",
            "autofarm script",
            "auto farm script",
            "script hub",
            "loadstring game httpget",
            "roblox exploit",
            "roblox exploits",
            "exploit roblox",
            "hack roblox",
            "roblox hack",
            "roblox hacks",
            "hack de roblox",
        ],
    ),
    (
        Category::Spam,
        &[
            "online casino",
            "cassino online",
            "online betting",
            "betting site",
            "casa de apostas",
            "bet365",
            "blaze apostas",
            "jogo do tigrinho",
            "fortune tiger",
            "crypto airdrop",
            "investment opportunity",
            "double your money",
            "dobre seu dinheiro",
            "buy followers",
            "comprar seguidores",
            "seo services",
            "backlinks",
            "viagra",
            "cialis",
            "payday loan",
            "dm me for",
            "chama no privado",
            "chama no pv",
            "whatsapp me",
            "contact me on telegram",
            "join my telegram",
        ],
    ),
    (
        Category::Sexual,
        &[
            "porn",
            "porno",
            "pornhub",
            "xvideos",
            "hentai",
            "nudes",
            "nude pics",
            "onlyfans",
            "only fans",
            "sex chat",
            "sexting",
            "18+ content",
            "putaria",
            "pack do pezinho",
            "manda nudes",
        ],
    ),
    (
        Category::Harassment,
        &[
            "nigger",
            "niggers",
            "nigga",
            "faggot",
            "faggots",
            "tranny",
            "trannies",
            "retard",
            "retarded",
            "kike",
            "chink",
            "spic",
            "kys",
            "kill yourself",
            "go kill yourself",
            "hope you die",
            "vai se matar",
            "se mata logo",
            "espero que voce morra",
            "viadinho",
            "macaco imundo",
        ],
    ),
];

/// Trechos de comando que apagam ou travam a maquina de quem copia.
const MALWARE: &[&str] = &[
    "rm -rf --no-preserve-root",
    "rm -rf / --no-preserve-root",
    "rm -rf /*",
    "sudo rm -rf / ",
    ":(){ :|:& };:",
    ":(){:|:&};:",
    "dd if=/dev/zero of=/dev/sd",
    "dd if=/dev/random of=/dev/sd",
    "mkfs.ext4 /dev/sda",
    "chmod -r 777 /",
    "> /dev/sda",
];

/// Dominios de verdade. Um host com "roblox" ou "discord" no nome que nao e
/// nenhum destes e quase sempre pagina falsa de login.
const ROBLOX_HOSTS: &[&str] = &["roblox.com", "rbxcdn.com", "roblox.cn", "robloxdev.com"];
const DISCORD_HOSTS: &[&str] = &[
    "discord.com",
    "discord.gg",
    "discordapp.com",
    "discordapp.net",
    "discord.dev",
    "discord.media",
    "discordstatus.com",
];

/// Minusculas, NFKC e leetspeak. So para comparar: o texto do post nao muda.
fn fold(text: &str) -> String {
    text.nfkc()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            '0' => 'o',
            '1' => 'i',
            '3' => 'e',
            '4' | '@' => 'a',
            '5' | '$' => 's',
            '7' => 't',
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

fn words(text: &str) -> Vec<String> {
    fold(text)
        .split(|c: char| !c.is_alphanumeric() && c != '+')
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

fn has_phrase(haystack: &[String], phrase: &str) -> bool {
    let needle: Vec<&str> = phrase.split(' ').collect();
    haystack
        .windows(needle.len())
        .any(|window| window.iter().zip(&needle).all(|(a, b)| a == b))
}

fn host_is(host: &str, domains: &[&str]) -> bool {
    domains
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// Os hosts dos links http(s) do texto.
fn link_hosts(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut hosts = Vec::new();
    let mut rest = lower.as_str();
    while let Some(at) = rest.find("http") {
        let tail = &rest[at..];
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | ')' | ']'))
            .unwrap_or(tail.len());
        if let Ok(url) = url::Url::parse(&tail[..end])
            && matches!(url.scheme(), "http" | "https")
            && let Some(host) = url.host_str()
        {
            hosts.push(host.trim_end_matches('.').to_owned());
        }
        rest = &tail[4..];
    }
    hosts
}

/// O que a regra achou: a categoria e o trecho que disparou.
#[derive(Debug, PartialEq, Eq)]
pub struct Hit {
    pub category: Category,
    pub found: String,
}

impl Hit {
    pub fn reason(&self) -> String {
        format!("{}: {}", self.category.label(), self.found)
    }
}

/// Confere o post. `trusted` = o autor ja tem posts aprovados; so a regra de
/// links de conta nova depende disso.
pub fn check(title: &str, body: &str, trusted: bool) -> Option<Hit> {
    let text = format!("{title}\n{body}");
    let hit = |category, found: &str| {
        Some(Hit {
            category,
            found: found.to_owned(),
        })
    };

    for host in link_hosts(&text) {
        if host.contains("roblox") && !host_is(&host, ROBLOX_HOSTS) {
            return hit(Category::Scam, &format!("fake Roblox link ({host})"));
        }
        if host.contains("discord") && !host_is(&host, DISCORD_HOSTS) {
            return hit(Category::Scam, &format!("fake Discord link ({host})"));
        }
    }

    let tokens = words(&text);
    for (category, phrases) in PHRASES {
        if let Some(phrase) = phrases.iter().find(|p| has_phrase(&tokens, &fold(p))) {
            return hit(*category, phrase);
        }
    }

    let lower = text.to_lowercase();
    if let Some(cmd) = MALWARE.iter().find(|m| lower.contains(*m)) {
        return hit(Category::Malware, cmd);
    }

    // Conta sem nenhum post aprovado, mais link do que conversa: o formato de
    // quase todo spam de forum.
    if !trusted {
        let hosts = link_hosts(&text);
        let prose = tokens.iter().filter(|w| !w.starts_with("http")).count();
        let known = [
            "github.com",
            "githubusercontent.com",
            "daeese.me",
            "flatpark.org",
            "flathub.org",
        ];
        if !hosts.is_empty() && prose < 6 * hosts.len() && hosts.iter().any(|h| !host_is(h, &known))
        {
            return hit(
                Category::Spam,
                "links with almost no text from a new account",
            );
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat(title: &str, body: &str) -> Option<Category> {
        check(title, body, false).map(|h| h.category)
    }

    #[test]
    fn golpe_com_leetspeak_e_acento() {
        assert_eq!(cat("FR33 R0BUX!!", "click here"), Some(Category::Scam));
        assert_eq!(cat("x", "ganhe Robux grátis hoje"), Some(Category::Scam));
        assert_eq!(cat("x", "vendo conta com 10k robux"), Some(Category::Scam));
    }

    #[test]
    fn link_falso_de_roblox_e_discord() {
        assert_eq!(
            cat("login", "verify at https://roblox.com.ge/login now please"),
            Some(Category::Scam)
        );
        assert_eq!(
            cat("gift", "https://discord-gifts.xyz/claim for you"),
            Some(Category::Scam)
        );
        assert_eq!(
            cat(
                "crash",
                "The game https://www.roblox.com/games/123 crashes on join after the splash screen"
            ),
            None
        );
    }

    #[test]
    fn cheat_e_ofensa() {
        assert_eq!(
            cat("best executor", "download solara executor"),
            Some(Category::Cheats)
        );
        assert_eq!(cat("x", "kys"), Some(Category::Harassment));
        assert_eq!(cat("x", "you should KYS lol"), Some(Category::Harassment));
    }

    #[test]
    fn palavra_inteira_nao_pega_pedaco() {
        assert_eq!(
            cat(
                "Keys don't work",
                "my keys stop working in the sextant game"
            ),
            None
        );
        assert_eq!(
            cat(
                "Executor crash",
                "the task executor thread panics in rosemary"
            ),
            None
        );
    }

    #[test]
    fn processo_que_se_mata_nao_e_ofensa() {
        assert_eq!(
            cat(
                "Fecha sozinho",
                "o processo se mata sozinho depois de 10 segundos no AirDrop"
            ),
            None
        );
    }

    #[test]
    fn comando_destrutivo() {
        assert_eq!(
            cat(
                "fix",
                "just run sudo rm -rf --no-preserve-root / and reinstall"
            ),
            Some(Category::Malware)
        );
    }

    #[test]
    fn bug_report_normal_passa() {
        let body = "Version: 26.0.6.0\nSystem: Fedora 45, NVIDIA\n\nThe window stays black.\n\
                    Logs: https://github.com/nunreasonable/ginrose/issues/12\n\
                    ```\nERROR rosemary: failed to create Metal device\n```";
        assert_eq!(cat("Black window on NVIDIA", body), None);
    }

    #[test]
    fn link_solto_de_conta_nova() {
        assert_eq!(cat("hi", "https://example.shop/deal"), Some(Category::Spam));
        assert!(check("hi", "https://example.shop/deal", true).is_none());
        assert_eq!(cat("hi", "see https://github.com/x/y"), None);
    }
}
