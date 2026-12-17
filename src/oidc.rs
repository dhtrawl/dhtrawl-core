use crate::protocol::id::Id;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{
    decode, decode_header, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::env;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::Mutex as AsyncMutex;

const SESSION_ISSUER: &str = "dhtrawl";
const PENDING_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuthSession {
    pub sub: String,
    pub username: String,
    pub role: String,
    pub auth_method: String,
}

impl AuthSession {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SessionClaims {
    sub: String,
    username: String,
    role: String,
    auth_method: String,
    iss: String,
    iat: i64,
    exp: i64,
}

struct PendingLogin {
    nonce: String,
    redirect_uri: String,
    created_at: Instant,
}

#[derive(Debug, thiserror::Error)]
pub enum OidcError {
    #[error("missing OIDC configuration: {0}")]
    MissingConfig(String),
    #[error("OIDC discovery failed: {0}")]
    Discovery(String),
    #[error("OIDC token exchange failed: {0}")]
    TokenExchange(String),
    #[error("invalid OIDC token: {0}")]
    InvalidToken(String),
    #[error("invalid or expired OIDC state")]
    InvalidState,
    #[error("missing OIDC code or state")]
    MissingCodeOrState,
    #[error("OIDC provider returned error: {0}")]
    ProviderError(String),
    #[error("JWKS fetch failed: {0}")]
    Jwks(String),
}

#[derive(Clone, Deserialize)]
struct DiscoveryDocument {
    #[serde(default)]
    issuer: Option<String>,
    #[serde(default)]
    authorization_endpoint: Option<String>,
    #[serde(default)]
    token_endpoint: Option<String>,
    #[serde(default)]
    userinfo_endpoint: Option<String>,
    #[serde(default)]
    jwks_uri: Option<String>,
}

pub struct OidcClient {
    client_id: String,
    client_secret: String,
    issuer: Option<String>,
    authorization_endpoint: String,
    token_endpoint: String,
    userinfo_endpoint: String,
    jwks_uri: String,
    redirect_path: String,
    http: reqwest::Client,
    jwks: AsyncMutex<Option<JwkSet>>,
    pending: Mutex<HashMap<String, PendingLogin>>,
    session_secret: Vec<u8>,
}

fn env_first(names: &[&str]) -> Option<String> {
    for name in names {
        if let Ok(value) = env::var(name) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

impl OidcClient {
    pub async fn from_env() -> Result<Option<Self>, OidcError> {
        let Some(client_id) = env_first(&["OIDC_CLIENT_ID", "LAZYCAT_AUTH_OIDC_CLIENT_ID"]) else {
            return Ok(None);
        };
        let Some(client_secret) =
            env_first(&["OIDC_CLIENT_SECRET", "LAZYCAT_AUTH_OIDC_CLIENT_SECRET"])
        else {
            return Err(OidcError::MissingConfig("OIDC_CLIENT_SECRET".to_string()));
        };
        let mut issuer = env_first(&["OIDC_ISSUER_URI", "LAZYCAT_AUTH_OIDC_ISSUER_URI"]);
        let mut auth_uri = env_first(&["OIDC_AUTH_URI", "LAZYCAT_AUTH_OIDC_AUTH_URI"]);
        let mut token_uri = env_first(&["OIDC_TOKEN_URI", "LAZYCAT_AUTH_OIDC_TOKEN_URI"]);
        let mut userinfo_uri = env_first(&["OIDC_USERINFO_URI", "LAZYCAT_AUTH_OIDC_USERINFO_URI"]);
        let mut jwks_uri = env_first(&["OIDC_JWKS_URI", "LAZYCAT_AUTH_OIDC_JWKS_URI"]);
        let redirect_path =
            env_first(&["OIDC_REDIRECT_PATH"]).unwrap_or_else(|| "/auth/oidc/callback".to_string());

        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| OidcError::Discovery(e.to_string()))?;

        if auth_uri.is_none() || token_uri.is_none() || jwks_uri.is_none() {
            let Some(iss) = issuer.clone() else {
                return Err(OidcError::MissingConfig(
                    "OIDC_ISSUER_URI or OIDC_AUTH_URI/OIDC_TOKEN_URI".to_string(),
                ));
            };
            let discovery_url = format!(
                "{}/.well-known/openid-configuration",
                iss.trim_end_matches('/')
            );
            let doc: DiscoveryDocument = http
                .get(&discovery_url)
                .send()
                .await
                .map_err(|e| OidcError::Discovery(e.to_string()))?
                .error_for_status()
                .map_err(|e| OidcError::Discovery(e.to_string()))?
                .json()
                .await
                .map_err(|e| OidcError::Discovery(e.to_string()))?;
            if let Some(doc_issuer) = doc.issuer {
                issuer = Some(doc_issuer);
            }
            if auth_uri.is_none() {
                auth_uri = doc.authorization_endpoint;
            }
            if token_uri.is_none() {
                token_uri = doc.token_endpoint;
            }
            if userinfo_uri.is_none() {
                userinfo_uri = doc.userinfo_endpoint;
            }
            if jwks_uri.is_none() {
                jwks_uri = doc.jwks_uri;
            }
        }

        let authorization_endpoint = auth_uri
            .ok_or_else(|| OidcError::MissingConfig("authorization endpoint".to_string()))?;
        let token_endpoint =
            token_uri.ok_or_else(|| OidcError::MissingConfig("token endpoint".to_string()))?;
        let userinfo_endpoint = userinfo_uri.unwrap_or_default();
        let jwks_uri = jwks_uri.ok_or_else(|| OidcError::MissingConfig("jwks_uri".to_string()))?;

        let session_secret = match env_first(&["AUTH_SESSION_SECRET"]) {
            Some(secret) => secret.into_bytes(),
            None => {
                let mut hasher = Sha256::new();
                hasher.update(b"dhtrawl:");
                hasher.update(client_id.as_bytes());
                hasher.update(b":");
                hasher.update(client_secret.as_bytes());
                hasher.finalize().to_vec()
            }
        };

        Ok(Some(Self {
            client_id,
            client_secret,
            issuer,
            authorization_endpoint,
            token_endpoint,
            userinfo_endpoint,
            jwks_uri,
            redirect_path,
            http,
            jwks: AsyncMutex::new(None),
            pending: Mutex::new(HashMap::new()),
            session_secret,
        }))
    }

    pub fn redirect_path(&self) -> &str {
        &self.redirect_path
    }

    pub fn start_login(&self, redirect_base: &str) -> Result<String, OidcError> {
        self.prune_pending();
        let state = Id::random().to_hex();
        let nonce = Id::random().to_hex();
        let redirect_uri = format!(
            "{}{}",
            redirect_base.trim_end_matches('/'),
            self.redirect_path
        );
        let mut url = url::Url::parse(&self.authorization_endpoint)
            .map_err(|e| OidcError::ProviderError(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &self.client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("scope", "openid profile email groups")
            .append_pair("state", &state)
            .append_pair("nonce", &nonce);
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                state,
                PendingLogin {
                    nonce,
                    redirect_uri,
                    created_at: Instant::now(),
                },
            );
        Ok(url.to_string())
    }

    fn prune_pending(&self) {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        pending.retain(|_, entry| entry.created_at.elapsed() < PENDING_TTL);
    }

    pub async fn complete_login(&self, code: &str, state: &str) -> Result<AuthSession, OidcError> {
        let pending = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(state)
            .ok_or(OidcError::InvalidState)?;
        if pending.created_at.elapsed() >= PENDING_TTL {
            return Err(OidcError::InvalidState);
        }

        #[derive(Deserialize)]
        struct TokenResponse {
            access_token: Option<String>,
            id_token: Option<String>,
        }
        let token_resp = self
            .http
            .post(&self.token_endpoint)
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", pending.redirect_uri.as_str()),
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
            ])
            .send()
            .await
            .map_err(|e| OidcError::TokenExchange(e.to_string()))?;
        let status = token_resp.status();
        let body_text = token_resp
            .text()
            .await
            .map_err(|e| OidcError::TokenExchange(e.to_string()))?;
        if !status.is_success() {
            return Err(OidcError::TokenExchange(format!(
                "HTTP {status}: {body_text}"
            )));
        }
        let token: TokenResponse = serde_json::from_str(&body_text)
            .map_err(|e| OidcError::TokenExchange(e.to_string()))?;
        let mut claims = if let Some(id_token) = token.id_token.as_deref() {
            self.validate_id_token(id_token, &pending.nonce).await?
        } else {
            return Err(OidcError::InvalidToken("missing id_token".to_string()));
        };

        if !self.userinfo_endpoint.is_empty() {
            if let Some(access_token) = token.access_token.as_deref() {
                if let Ok(resp) = self
                    .http
                    .get(&self.userinfo_endpoint)
                    .bearer_auth(access_token)
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        if let Ok(Value::Object(userinfo)) = resp.json::<Value>().await {
                            if let Value::Object(map) = &mut claims {
                                for (k, v) in userinfo {
                                    map.entry(k).or_insert(v);
                                }
                            }
                        }
                    }
                }
            }
        }

        let sub = claims
            .get("sub")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| OidcError::InvalidToken("missing sub claim".to_string()))?
            .to_string();
        let username = claims
            .get("preferred_username")
            .and_then(Value::as_str)
            .or_else(|| claims.get("name").and_then(Value::as_str))
            .or_else(|| claims.get("email").and_then(Value::as_str))
            .unwrap_or(&sub)
            .to_string();
        let role = if is_admin_claims(&claims) {
            "admin"
        } else {
            "read_only"
        };
        Ok(AuthSession {
            sub,
            username,
            role: role.to_string(),
            auth_method: "oidc".to_string(),
        })
    }

    async fn validate_id_token(
        &self,
        token: &str,
        expected_nonce: &str,
    ) -> Result<Value, OidcError> {
        let header = decode_header(token).map_err(|e| OidcError::InvalidToken(e.to_string()))?;
        if header.alg != Algorithm::RS256 && header.alg != Algorithm::ES256 {
            return Err(OidcError::InvalidToken(format!(
                "unsupported alg: {:?}",
                header.alg
            )));
        }
        let jwks = self.fetch_jwks().await?;
        let jwk = if let Some(kid) = header.kid.as_deref() {
            jwks.find(kid)
        } else {
            jwks.keys.first()
        }
        .ok_or_else(|| OidcError::InvalidToken("matching JWK not found".to_string()))?;
        let key = DecodingKey::from_jwk(jwk).map_err(|e| OidcError::InvalidToken(e.to_string()))?;
        let mut validation = Validation::new(header.alg);
        if let Some(issuer) = &self.issuer {
            validation.set_issuer(&[issuer]);
        }
        validation.set_audience(&[self.client_id.as_str()]);
        let data = decode::<Value>(token, &key, &validation)
            .map_err(|e| OidcError::InvalidToken(e.to_string()))?;
        let claims = data.claims;
        if let Some(nonce) = claims.get("nonce").and_then(Value::as_str) {
            if nonce != expected_nonce {
                return Err(OidcError::InvalidToken("nonce mismatch".to_string()));
            }
        } else {
            return Err(OidcError::InvalidToken("missing nonce".to_string()));
        }
        Ok(claims)
    }

    async fn fetch_jwks(&self) -> Result<JwkSet, OidcError> {
        let mut guard = self.jwks.lock().await;
        if let Some(jwks) = guard.as_ref() {
            return Ok(jwks.clone());
        }
        let jwks: JwkSet = self
            .http
            .get(&self.jwks_uri)
            .send()
            .await
            .map_err(|e| OidcError::Jwks(e.to_string()))?
            .error_for_status()
            .map_err(|e| OidcError::Jwks(e.to_string()))?
            .json()
            .await
            .map_err(|e| OidcError::Jwks(e.to_string()))?;
        *guard = Some(jwks.clone());
        Ok(jwks)
    }

    pub fn session_secret(&self) -> &[u8] {
        &self.session_secret
    }

    pub fn sign_session(&self, session: &AuthSession) -> Result<String, OidcError> {
        sign_session_with_secret(&self.session_secret, session)
    }

    pub fn verify_session(&self, token: &str) -> Option<AuthSession> {
        verify_session_with_secret(&self.session_secret, token)
    }
}

pub fn sign_session_with_secret(secret: &[u8], session: &AuthSession) -> Result<String, OidcError> {
    let now = chrono::Utc::now().timestamp();
    let claims = SessionClaims {
        sub: session.sub.clone(),
        username: session.username.clone(),
        role: session.role.clone(),
        auth_method: session.auth_method.clone(),
        iss: SESSION_ISSUER.to_string(),
        iat: now,
        exp: now + 7 * 24 * 60 * 60,
    };
    encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret),
    )
    .map_err(|e| OidcError::InvalidToken(e.to_string()))
}

pub fn verify_session_with_secret(secret: &[u8], token: &str) -> Option<AuthSession> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.set_issuer(&[SESSION_ISSUER]);
    let data =
        decode::<SessionClaims>(token, &DecodingKey::from_secret(secret), &validation).ok()?;
    Some(AuthSession {
        sub: data.claims.sub,
        username: data.claims.username,
        role: data.claims.role,
        auth_method: data.claims.auth_method,
    })
}

fn is_admin_claims(claims: &Value) -> bool {
    if let Some(role) = claims.get("role").and_then(Value::as_str) {
        if role.eq_ignore_ascii_case("admin") {
            return true;
        }
    }
    if let Some(groups) = claims.get("groups") {
        match groups {
            Value::Array(items) => {
                for item in items {
                    let matched = match item {
                        Value::String(s) => is_admin_group(s),
                        Value::Object(obj) => {
                            obj.get("name")
                                .and_then(Value::as_str)
                                .map(is_admin_group)
                                .unwrap_or(false)
                                || obj
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .map(is_admin_group)
                                    .unwrap_or(false)
                        }
                        _ => false,
                    };
                    if matched {
                        return true;
                    }
                }
            }
            Value::String(s) => {
                if s.split([',', ';', '|']).any(is_admin_group) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn is_admin_group(value: &str) -> bool {
    value.eq_ignore_ascii_case("ADMIN") || value.eq_ignore_ascii_case("admin")
}

#[cfg(test)]
impl OidcClient {
    pub(crate) fn test_client() -> OidcClient {
        OidcClient {
            client_id: "client".to_string(),
            client_secret: "secret".to_string(),
            issuer: Some("https://example.test/sys/oauth".to_string()),
            authorization_endpoint: "https://example.test/sys/oauth/auth".to_string(),
            token_endpoint: "https://example.test/sys/oauth/token".to_string(),
            userinfo_endpoint: "https://example.test/sys/oauth/userinfo".to_string(),
            jwks_uri: "https://example.test/sys/oauth/keys".to_string(),
            redirect_path: "/auth/oidc/callback".to_string(),
            http: reqwest::Client::new(),
            jwks: AsyncMutex::new(None),
            pending: Mutex::new(HashMap::new()),
            session_secret: b"test-secret".to_vec(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_url_contains_state_nonce_and_redirect() {
        let client = OidcClient::test_client();
        let url = client
            .start_login("https://dhtrawl.box.heiyu.space")
            .unwrap();
        assert!(url.starts_with("https://example.test/sys/oauth/auth?"));
        assert!(url.contains("response_type=code"));
        assert!(url.contains("client_id=client"));
        assert!(url.contains(
            "redirect_uri=https%3A%2F%2Fdhtrawl.box.heiyu.space%2Fauth%2Foidc%2Fcallback"
        ));
        assert!(url.contains("state="));
        assert!(url.contains("nonce="));
    }

    #[test]
    fn session_token_roundtrip() {
        let client = OidcClient::test_client();
        let session = AuthSession {
            sub: "user-1".to_string(),
            username: "alice".to_string(),
            role: "admin".to_string(),
            auth_method: "oidc".to_string(),
        };
        let token = client.sign_session(&session).unwrap();
        assert_eq!(client.verify_session(&token), Some(session));
        assert!(client.verify_session("invalid").is_none());
    }

    #[test]
    fn maps_admin_groups() {
        assert!(is_admin_claims(&serde_json::json!({"groups": ["ADMIN"]})));
        assert!(is_admin_claims(
            &serde_json::json!({"groups": [{"name": "admin"}]})
        ));
        assert!(is_admin_claims(&serde_json::json!({"role": "admin"})));
        assert!(!is_admin_claims(&serde_json::json!({"groups": ["users"]})));
    }
}
