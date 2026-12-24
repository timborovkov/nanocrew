//! A browser that keeps its cookies from one request to the next.

use std::collections::BTreeMap;

use app::models::User;
use laravel::testing::prelude::*;
use laravel::testing::{TestRequest, TestResponse};
use serde_json::{Value, json};

#[derive(Clone)]
pub struct Browser<'a> {
    app: &'a Application,
    cookies: BTreeMap<String, String>,
    pub agent: String,
    /// Where it is, if the server trusts a proxy to say so.
    pub address: Option<String>,
}

#[allow(dead_code, reason = "not every test file needs all of it")]
impl<'a> Browser<'a> {
    pub fn new(app: &'a Application) -> Self {
        Self {
            app,
            cookies: BTreeMap::new(),
            agent: "Mozilla/5.0 (X11; Linux x86_64) Firefox/140.0".into(),
            address: None,
        }
    }

    fn with(&self, mut request: TestRequest) -> TestRequest {
        for (name, value) in &self.cookies {
            request = request.cookie(name, value);
        }

        if let Some(address) = &self.address {
            request = request.header("x-forwarded-for", address);
        }

        request.header("user-agent", &self.agent)
    }

    pub fn keep(&mut self, answer: &TestResponse) {
        for header in answer.headers().get_all("set-cookie") {
            let header = header.to_str().expect("a cookie");
            let name = header.split('=').next().expect("a name");

            match answer.cookie(name).filter(|_| !header.contains("Max-Age=0")) {
                Some(value) => self.cookies.insert(name.to_owned(), value),
                None => self.cookies.remove(name),
            };
        }
    }

    pub async fn get(&mut self, url: &str) -> TestResponse {
        let answer = self.with(self.app.get(url)).await;
        self.keep(&answer);
        answer
    }

    pub async fn post(&mut self, url: &str, body: Value) -> TestResponse {
        let answer = self.with(self.app.post(url)).json(body).await;
        self.keep(&answer);
        answer
    }

    pub async fn put(&mut self, url: &str, body: Value) -> TestResponse {
        let answer = self.with(self.app.put(url)).json(body).await;
        self.keep(&answer);
        answer
    }

    pub async fn patch(&mut self, url: &str, body: Value) -> TestResponse {
        let answer = self.with(self.app.patch(url)).json(body).await;
        self.keep(&answer);
        answer
    }

    pub async fn delete(&mut self, url: &str) -> TestResponse {
        let answer = self.with(self.app.delete(url)).json(json!({})).await;
        self.keep(&answer);
        answer
    }

    /// Without keeping what comes back, so others can go at once.
    pub async fn look(&self, url: &str) -> TestResponse {
        self.with(self.app.get(url)).await
    }

    /// The same for a form.
    pub async fn send(&self, url: &str, body: &Value) -> TestResponse {
        self.with(self.app.post(url)).json(body.clone()).await
    }

    pub async fn log_in(&mut self, user: &User) -> TestResponse {
        let form = json!({ "email": user.email, "password": "password" });
        let answer = self.post("/login", form).await;
        answer.assert_redirect().assert_authenticated_as(user);
        answer
    }

    /// Forget the session, as after two hours, but not the cookies that last.
    pub fn lose_session(&mut self) {
        self.cookies.retain(|name, _| !name.ends_with("_session"));
    }

    pub fn forget(&mut self, name: &str) {
        self.cookies.remove(name);
    }

    pub fn cookie(&self, name: &str) -> Option<&String> {
        self.cookies.get(name)
    }
}
