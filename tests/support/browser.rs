//! A browser that keeps its cookies from one request to the next.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use app::models::User;
use laravel::testing::prelude::*;
use laravel::testing::{TestRequest, TestResponse};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Clone)]
pub struct Browser<'a> {
    app: &'a Application,
    cookies: BTreeMap<String, String>,
    /// The same as they came, encrypted.
    raw: BTreeMap<String, String>,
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
            raw: BTreeMap::new(),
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
                Some(value) => {
                    let raw = header.split(';').next().expect("a cookie").to_owned();
                    self.raw.insert(name.to_owned(), raw);
                    self.cookies.insert(name.to_owned(), value)
                }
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

    /// The same, but not as a page.
    pub async fn look_as_json(&self, url: &str) -> TestResponse {
        self.with(self.app.get(url)).header("accept", "application/json").await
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

    /// Have a cookie that didn't come with an answer.
    pub fn have(&mut self, name: &str, value: &str) {
        self.cookies.insert(name.to_owned(), value.to_owned());
    }

    /// Open something for real that goes on, such as a stream. Returns once it's there.
    pub async fn open(&self, url: &str, headers: &str) -> TcpStream {
        let (answer, server) = self.knock(url, headers).await;
        assert!(
            answer.starts_with("HTTP/1.1 200") || answer.starts_with("HTTP/1.1 101"),
            "{answer}"
        );

        server
    }

    /// The same, whatever the answer is.
    pub async fn knock(&self, url: &str, headers: &str) -> (String, TcpStream) {
        let mut server = self.connect().await;
        let head = format!(
            "GET {url} HTTP/1.1\r\nHost: localhost\r\n{headers}User-Agent: {}\r\nCookie: {}\r\n\r\n",
            self.agent,
            self.raw_cookies(),
        );
        server.write_all(head.as_bytes()).await.expect("a request");
        let answer = read_head(&mut server).await;

        (answer, server)
    }

    async fn connect(&self) -> TcpStream {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let server = TcpStream::connect(listener.local_addr().expect("an address"))
            .await
            .expect("a connection");
        // With who's calling, as the real server has it...
        let router = self
            .app
            .clone()
            .into_router()
            .into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, router).await });

        server
    }

    fn raw_cookies(&self) -> String {
        let cookies: Vec<_> = self
            .raw
            .iter()
            .filter(|(name, _)| self.cookies.contains_key(*name))
            .map(|(_, raw)| raw.as_str())
            .collect();

        cookies.join("; ")
    }

    /// Send a request for real, without its body. Returns once the server waits for that.
    pub async fn begin(&self, method: &str, url: &str, body: &Value) -> Unfinished {
        let body = body.to_string();
        let headers = format!("Content-Type: application/json\r\nContent-Length: {}", body.len());

        self.begin_with(method, url, &headers, body.into_bytes()).await
    }

    /// The same for a form with a file.
    pub async fn begin_upload(&self, url: &str, fields: &[(&str, &str)], file: (&str, &[u8])) -> Unfinished {
        let mut body = String::new();

        for (name, value) in fields {
            body += &format!("--part\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n");
        }

        let (name, contents) = file;
        body += &format!(
            "--part\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"export.json\"\r\n\
             Content-Type: application/octet-stream\r\n\r\n"
        );
        let body = [body.as_bytes(), contents, b"\r\n--part--\r\n"].concat();
        let headers = format!(
            "Content-Type: multipart/form-data; boundary=part\r\nContent-Length: {}",
            body.len()
        );

        self.begin_with("POST", url, &headers, body).await
    }

    /// Send all of it, except for its end.
    pub async fn begin_without_end(&self, method: &str, url: &str, body: &Value) -> Unfinished {
        let body = body.to_string();
        let mut request = self
            .begin_with(
                method,
                url,
                "Content-Type: application/json\r\nTransfer-Encoding: chunked",
                b"0\r\n\r\n".to_vec(),
            )
            .await;
        let piece = format!("{:x}\r\n{body}\r\n", body.len());
        request.server.write_all(piece.as_bytes()).await.expect("the body");

        request
    }

    /// For what reads no body, so all of it comes when it's finished.
    pub async fn ready(&self, method: &str, url: &str) -> Unfinished {
        let body = format!(
            "{method} {url} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nAccept: application/json\r\n\
             Sec-Fetch-Site: same-origin\r\nUser-Agent: {}\r\nCookie: {}\r\n\r\n",
            self.agent,
            self.raw_cookies(),
        );

        Unfinished {
            server: self.connect().await,
            body: body.into_bytes(),
        }
    }

    async fn begin_with(&self, method: &str, url: &str, headers: &str, body: Vec<u8>) -> Unfinished {
        let mut server = self.connect().await;
        let head = format!(
            "{method} {url} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nExpect: 100-continue\r\n\
             Accept: application/json\r\n{headers}\r\n\
             Sec-Fetch-Site: same-origin\r\nUser-Agent: {}\r\nCookie: {}\r\n\r\n",
            self.agent,
            self.raw_cookies(),
        );
        server.write_all(head.as_bytes()).await.expect("a request");
        let waits = read_head(&mut server).await;
        assert!(waits.starts_with("HTTP/1.1 100"), "{waits}");

        Unfinished { server, body }
    }
}

/// A request whose body is still on its way.
pub struct Unfinished {
    server: TcpStream,
    body: Vec<u8>,
}

#[allow(dead_code, reason = "not every test file needs it")]
impl Unfinished {
    /// Send the body, and give back the status.
    pub async fn finish(self) -> u16 {
        let body = self.body.clone();

        self.go_on(&body).await
    }

    /// Send one more piece of a body, and give back the status without ever ending it.
    pub async fn send_more(self) -> u16 {
        self.go_on(b"1\r\n \r\n").await
    }

    async fn go_on(mut self, rest: &[u8]) -> u16 {
        self.server.write_all(rest).await.expect("the body");
        let head = read_head(&mut self.server).await;

        head.split(' ')
            .nth(1)
            .and_then(|status| status.parse().ok())
            .expect("a status")
    }
}

async fn read_head(server: &mut TcpStream) -> String {
    let mut head = Vec::new();

    while !head.ends_with(b"\r\n\r\n") {
        head.push(server.read_u8().await.expect("an answer"));
    }

    String::from_utf8(head).expect("text")
}
