//! O lado HTTP do forum: a API em daeese.me/api/forum/bot/*, com o
//! FORUM_BOT_SECRET no Authorization. Tudo o que vem de la e texto de usuario.

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::config;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: String,
    pub name: String,
    pub handle: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuePost {
    pub id: u64,
    pub topic_id: u64,
    pub title: String,
    pub category: String,
    pub kind: String,
    pub first: bool,
    pub body: String,
    pub author: User,
    pub author_good_posts: u64,
    pub author_account_created_at: i64,
}

#[derive(Debug, Deserialize)]
pub struct Queue {
    pub posts: Vec<QueuePost>,
}

#[derive(Debug, Serialize)]
pub struct Review {
    pub id: u64,
    /// "ok" ou "hide".
    pub verdict: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Topic {
    pub id: u64,
    pub category: String,
    pub kind: String,
    pub title: String,
    pub created_at: i64,
    pub replies: i64,
    pub status: Option<String>,
    pub solved_post_id: Option<u64>,
    pub author: Option<User>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub topic_id: u64,
    pub title: String,
    pub body: String,
    pub created_at: i64,
    pub author: Option<User>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recent {
    pub forum_url: String,
    pub topics: Vec<Topic>,
    pub replies: Vec<Reply>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reported {
    pub post_id: u64,
    pub topic_id: u64,
    pub title: String,
    pub body: String,
    pub count: u64,
    pub reasons: String,
    pub hidden: bool,
    pub author: Option<User>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hidden {
    pub post_id: u64,
    pub topic_id: u64,
    pub title: String,
    pub body: String,
    pub hidden_by: String,
    pub reason: Option<String>,
    pub author: Option<User>,
}

#[derive(Debug, Deserialize)]
pub struct Reports {
    pub reports: Vec<Reported>,
    pub hidden: Vec<Hidden>,
}

/// Erro da API: o codigo que o Worker devolveu ("forbidden", "not_found"...)
/// ou "unavailable" quando nem chegou la.
#[derive(Debug)]
pub struct ApiError(pub String);

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn endpoint(path: &str) -> Result<(url::Url, String), ApiError> {
    let settings = config::current().forum.clone();
    let (base, secret) = settings
        .endpoint()
        .ok_or_else(|| ApiError("not_configured".into()))?;
    let url = url::Url::parse(&format!("{}{path}", base.as_str().trim_end_matches('/')))
        .map_err(|_| ApiError("not_configured".into()))?;
    Ok((url, secret.to_owned()))
}

async fn finish<T: DeserializeOwned>(
    response: Result<reqwest::Response, reqwest::Error>,
) -> Result<T, ApiError> {
    let response = response.map_err(|e| ApiError(format!("unavailable: {}", e.without_url())))?;
    let status = response.status();
    if status.is_success() {
        return response
            .json::<T>()
            .await
            .map_err(|_| ApiError("bad_response".into()));
    }
    #[derive(Deserialize)]
    struct Failure {
        error: String,
    }
    let code = response
        .json::<Failure>()
        .await
        .map(|f| f.error)
        .unwrap_or_else(|_| format!("http_{}", status.as_u16()));
    Err(ApiError(code))
}

pub async fn get<T: DeserializeOwned>(http: &reqwest::Client, path: &str) -> Result<T, ApiError> {
    let (url, secret) = endpoint(path)?;
    finish(http.get(url).bearer_auth(secret).send().await).await
}

pub async fn post<B: Serialize, T: DeserializeOwned>(
    http: &reqwest::Client,
    path: &str,
    body: &B,
) -> Result<T, ApiError> {
    let (url, secret) = endpoint(path)?;
    finish(http.post(url).bearer_auth(secret).json(body).send().await).await
}

/// So para saber se a resposta foi 2xx.
#[derive(Deserialize)]
pub struct Ok {}

#[cfg(test)]
mod tests {
    use super::*;

    // Respostas reais do Worker (wrangler dev local), para o formato nao
    // descolar do que o bot le.
    const QUEUE: &str = r#"{"posts":[{"id":1,"topicId":1,"title":"Crash on launch with NVIDIA","category":"ginrose","kind":"bug","first":true,"body":"It crashes.","createdAt":1796320268020,"author":{"id":"200000000000000000","name":"Alice","handle":"alice","avatar":null},"authorGoodPosts":0,"authorAccountCreatedAt":1467754115820}]}"#;
    const RECENT: &str = r#"{"forumUrl":"https://apps.daeese.me/ginrose/forum/","topics":[{"id":3,"category":"ginrose","kind":"bug","title":"Black window after updating to 26.0.6.0","createdAt":1796320848982,"lastPostAt":1796320848982,"pinned":false,"locked":false,"hidden":false,"status":"open","solvedPostId":null,"replies":0,"author":{"id":"100000000000000001","name":"Mod","handle":"mod","avatar":null},"lastAuthor":{"id":"100000000000000001","name":"Mod","handle":"mod","avatar":null}},{"id":2,"category":"studio","kind":"question","title":"Studio plugins folder location","createdAt":1796320268056,"lastPostAt":1796320278884,"pinned":false,"locked":false,"hidden":false,"status":null,"solvedPostId":3,"replies":0,"author":{"id":"300000000000000000","name":"Bob","handle":"bob","avatar":null},"lastAuthor":{"id":"400000000000000000","name":"Carol","handle":"carol","avatar":null}},{"id":1,"category":"ginrose","kind":"bug","title":"Crash on launch with NVIDIA","createdAt":1796320268020,"lastPostAt":1796320268020,"pinned":false,"locked":false,"hidden":false,"status":"open","solvedPostId":null,"replies":0,"author":{"id":"200000000000000000","name":"Alice","handle":"alice","avatar":null},"lastAuthor":{"id":"200000000000000000","name":"Alice","handle":"alice","avatar":null}}],"replies":[]}"#;
    const REPORTS: &str = r#"{"reports":[],"hidden":[{"postId":3,"topicId":2,"title":"Studio plugins folder location","body":"Check ~/.local/share/ginrose-studio for the prefix.","hiddenBy":"sollarety","reason":"scam link","at":1796320278884,"author":{"id":"400000000000000000","name":"Carol","handle":"carol","avatar":null}}]}"#;

    #[test]
    fn le_as_respostas_do_worker() {
        let queue: Queue = serde_json::from_str(QUEUE).unwrap();
        assert_eq!(queue.posts[0].author.handle, "alice");
        let recent: Recent = serde_json::from_str(RECENT).unwrap();
        assert!(!recent.topics.is_empty());
        let _: Reports = serde_json::from_str(REPORTS).unwrap();
    }
}
