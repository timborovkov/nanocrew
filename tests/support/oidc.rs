//! A fake OpenID Connect provider on this machine. It can lie in every way a real one shouldn't.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use url::Url;

pub const CLIENT: &str = "nanocrew";
pub const SECRET: &str = "a secret: with a colon";

pub struct Key {
    id: String,
    der: Vec<u8>,
    public: Value,
}

impl Key {
    pub fn new(id: &str) -> Self {
        let made = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new()).expect("a key");
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, made.as_ref()).expect("a key");
        let point = pair.public_key().as_ref();

        Self {
            id: id.to_owned(),
            der: made.as_ref().to_vec(),
            public: json!({
                "kty": "EC", "crv": "P-256", "use": "sig", "alg": "ES256", "kid": id,
                "x": BASE64_URL_SAFE_NO_PAD.encode(&point[1..33]),
                "y": BASE64_URL_SAFE_NO_PAD.encode(&point[33..]),
            }),
        }
    }
}

pub struct Behaviour {
    /// Changes to what it says about itself.
    pub about: Map<String, Value>,
    /// Changes to what it says about whoever signs in. Null leaves something out.
    pub claims: Map<String, Value>,
    pub userinfo: Option<Value>,
    /// What it signs with, and what it says it signs with.
    pub signs_with: Key,
    pub shows: Vec<Value>,
    /// Instead of a token it signed.
    pub id_token: Option<String>,
    pub is_down: bool,
    /// Whether it wants a secret.
    pub is_public: bool,
}

struct Code {
    client: String,
    redirect: String,
    nonce: String,
    challenge: String,
    subject: String,
}

#[derive(Clone)]
pub struct FakeProvider {
    pub issuer: String,
    behaviour: Arc<Mutex<Behaviour>>,
    codes: Arc<Mutex<HashMap<String, Code>>>,
    seen: Arc<Mutex<Vec<String>>>,
    /// Taken for as long as it holds back a token.
    pub held: Arc<tokio::sync::Mutex<()>>,
    /// Told when someone asks for one.
    pub waiting: Arc<tokio::sync::Notify>,
}

#[allow(dead_code, reason = "not every test file needs all of it")]
impl FakeProvider {
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let key = Key::new("first");
        let provider = Self {
            issuer: format!("http://{}", listener.local_addr().expect("an address")),
            behaviour: Arc::new(Mutex::new(Behaviour {
                about: Map::new(),
                claims: Map::new(),
                userinfo: None,
                shows: vec![key.public.clone()],
                signs_with: key,
                id_token: None,
                is_down: false,
                is_public: false,
            })),
            codes: Arc::default(),
            seen: Arc::default(),
            held: Arc::default(),
            waiting: Arc::default(),
        };
        let routes = Router::new()
            .route("/.well-known/openid-configuration", get(about))
            .route("/keys", get(keys))
            .route("/userinfo", get(userinfo))
            .route("/token", post(token))
            .with_state(provider.clone());

        tokio::spawn(async move { axum::serve(listener, routes).await });

        provider
    }

    pub fn change(&self) -> MutexGuard<'_, Behaviour> {
        self.behaviour.lock().expect("the lock")
    }

    pub fn claim(&self, name: &str, value: Value) {
        self.change().claims.insert(name.to_owned(), value);
    }

    /// Sign with another key, and say so.
    pub fn rotate(&self, id: &str) {
        let key = Key::new(id);
        let mut behaviour = self.change();
        behaviour.shows = vec![key.public.clone()];
        behaviour.signs_with = key;
    }

    /// How often one of its pages was asked for.
    pub fn asked(&self, page: &str) -> usize {
        self.seen
            .lock()
            .expect("the lock")
            .iter()
            .filter(|seen| *seen == page)
            .count()
    }

    /// What someone's browser does there: they sign in, and it goes back to this address.
    pub fn sign_in(&self, address: &str, subject: &str) -> String {
        let address = Url::parse(address).expect("an address");
        let asked: HashMap<_, _> = address.query_pairs().into_owned().collect();
        assert!(address.as_str().starts_with(&format!("{}/authorize?", self.issuer)));
        assert_eq!(asked["response_type"], "code");
        assert_eq!(asked["code_challenge_method"], "S256");
        assert!(asked["scope"].split(' ').any(|scope| scope == "openid"));

        let code = laravel::str::random(20);
        self.codes.lock().expect("the lock").insert(
            code.clone(),
            Code {
                client: asked["client_id"].clone(),
                redirect: asked["redirect_uri"].clone(),
                nonce: asked["nonce"].clone(),
                challenge: asked["code_challenge"].clone(),
                subject: subject.to_owned(),
            },
        );
        let back = Url::parse(&asked["redirect_uri"]).expect("an address");

        format!("{}?code={code}&state={}", back.path(), asked["state"])
    }

    fn see(&self, page: &str) -> Result<MutexGuard<'_, Behaviour>, StatusCode> {
        self.seen.lock().expect("the lock").push(page.to_owned());
        let behaviour = self.change();

        if behaviour.is_down {
            return Err(StatusCode::BAD_GATEWAY);
        }

        Ok(behaviour)
    }
}

type Answer = Result<Json<Value>, (StatusCode, Json<Value>)>;

fn failed(status: StatusCode) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "error": "server_error" })))
}

fn merge(value: &mut Value, changes: &Map<String, Value>) {
    let value = value.as_object_mut().expect("an object");

    for (name, change) in changes {
        if change.is_null() {
            value.remove(name);
        } else {
            value.insert(name.clone(), change.clone());
        }
    }
}

async fn about(State(provider): State<FakeProvider>) -> Answer {
    let behaviour = provider.see("about").map_err(failed)?;
    let issuer = &provider.issuer;
    let mut about = json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/authorize"),
        "token_endpoint": format!("{issuer}/token"),
        "jwks_uri": format!("{issuer}/keys"),
        "userinfo_endpoint": format!("{issuer}/userinfo"),
    });
    merge(&mut about, &behaviour.about);

    Ok(Json(about))
}

async fn keys(State(provider): State<FakeProvider>) -> Answer {
    let behaviour = provider.see("keys").map_err(failed)?;

    Ok(Json(json!({ "keys": behaviour.shows })))
}

async fn userinfo(State(provider): State<FakeProvider>, headers: HeaderMap) -> Answer {
    let behaviour = provider.see("userinfo").map_err(failed)?;
    assert_eq!(headers["authorization"], "Bearer an-access-token");

    behaviour
        .userinfo
        .clone()
        .map(Json)
        .ok_or_else(|| failed(StatusCode::NOT_FOUND))
}

async fn token(
    State(provider): State<FakeProvider>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Answer {
    provider.waiting.notify_one();
    let _held = provider.held.lock().await;
    let behaviour = provider.see("token").map_err(failed)?;
    let encoded = |text: &str| url::form_urlencoded::byte_serialize(text.as_bytes()).collect::<String>();
    let pair = BASE64_STANDARD.encode(format!("{}:{}", encoded(CLIENT), encoded(SECRET)));
    let is_basic = headers
        .get("authorization")
        .is_some_and(|header| header.as_bytes() == format!("Basic {pair}").as_bytes());
    let is_post = form.get("client_secret").is_some_and(|secret| secret == SECRET);

    if !behaviour.is_public && !is_basic && !is_post {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "invalid_client", "error_description": "PRIVATE WORDS" })),
        ));
    }

    let code = provider.codes.lock().expect("the lock").remove(&form["code"]);
    let fits = code.as_ref().is_some_and(|code| {
        code.redirect == form["redirect_uri"]
            && code.challenge == BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&form["code_verifier"]))
    });
    let Some(code) = code.filter(|_| fits) else {
        return Err((StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid_grant" }))));
    };

    let now = laravel::time::Timestamp::now().as_second();
    let mut claims = json!({
        "iss": provider.issuer,
        "aud": code.client,
        "sub": code.subject,
        "nonce": code.nonce,
        "iat": now,
        "exp": now + 300,
        "email": format!("{}@example.com", code.subject),
        "email_verified": true,
        "name": format!("{} from Example", code.subject),
    });
    merge(&mut claims, &behaviour.claims);
    let mut header = Header::new(Algorithm::ES256);
    header.kid = Some(behaviour.signs_with.id.clone());
    let signed = jsonwebtoken::encode(&header, &claims, &EncodingKey::from_ec_der(&behaviour.signs_with.der));

    Ok(Json(json!({
        "access_token": "an-access-token",
        "token_type": "Bearer",
        "id_token": behaviour.id_token.clone().unwrap_or_else(|| signed.expect("a token")),
    })))
}
