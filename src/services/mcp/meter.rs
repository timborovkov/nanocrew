//! Counts what a server streams. Each event is limited in size, but nothing in the protocol limits
//! how many there are.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::StreamExt;
use futures_util::future::ready;
use futures_util::stream::BoxStream;
use laravel::http::client::reqwest;
use laravel::http::client::reqwest::header::{HeaderName, HeaderValue};
use rmcp::model::ClientJsonRpcMessage;
use rmcp::transport::streamable_http_client::{
    SseError, StreamableHttpClient, StreamableHttpError, StreamableHttpPostResponse, StreamableHttpResponseLimits,
};
use sse_stream::Sse;
use tokio::sync::watch;

use super::MAX_RESPONSE_BYTES;

/// What even an empty event counts for, because each one takes work, and some want an answer.
const LEAST: usize = 1024;

type Events = BoxStream<'static, Result<Sse, SseError>>;
type Answer<T> = Result<T, StreamableHttpError<reqwest::Error>>;
type Headers = HashMap<HeaderName, HeaderValue>;

/// How much a server streamed since the last call began.
#[derive(Clone)]
pub struct Meter {
    streamed: Arc<AtomicUsize>,
    full: Arc<watch::Sender<bool>>,
}

/// An HTTP client that ends a server's streams once they've had enough.
#[derive(Clone)]
pub struct MeteredClient {
    client: reqwest::Client,
    meter: Meter,
}

impl Meter {
    pub fn new() -> Self {
        Self {
            streamed: Arc::default(),
            full: Arc::new(watch::Sender::new(false)),
        }
    }

    /// Start counting again, for a new call.
    pub fn reset(&self) {
        self.streamed.store(0, Ordering::Relaxed);
    }

    /// Wait until the server sent more than it may. The connection is no use after that.
    pub async fn overflowed(&self) {
        let mut full = self.full.subscribe();

        // The sender lives as long as this does...
        let _ = full.wait_for(|full| *full).await;
    }

    fn counted(&self, events: Events) -> Events {
        let meter = self.clone();

        events
            .take_while(move |event| ready(!matches!(event, Ok(event) if !meter.has_room_for(event))))
            .boxed()
    }

    fn has_room_for(&self, event: &Sse) -> bool {
        let size = [&event.event, &event.data, &event.id]
            .into_iter()
            .flatten()
            .map(String::len)
            .sum::<usize>()
            .max(LEAST);
        let streamed = self.streamed.fetch_add(size, Ordering::Relaxed) + size;

        if streamed > MAX_RESPONSE_BYTES {
            self.full.send_replace(true);
        }

        !*self.full.borrow()
    }
}

impl MeteredClient {
    pub fn new(client: reqwest::Client, meter: Meter) -> Self {
        Self { client, meter }
    }

    fn metered(&self, answer: StreamableHttpPostResponse) -> StreamableHttpPostResponse {
        match answer {
            StreamableHttpPostResponse::Sse(events, session) => {
                StreamableHttpPostResponse::Sse(self.meter.counted(events), session)
            }
            answer => answer,
        }
    }
}

impl StreamableHttpClient for MeteredClient {
    type Error = reqwest::Error;

    async fn post_message(
        &self,
        uri: Arc<str>,
        message: ClientJsonRpcMessage,
        session_id: Option<Arc<str>>,
        auth_header: Option<String>,
        custom_headers: Headers,
    ) -> Answer<StreamableHttpPostResponse> {
        let limits = StreamableHttpResponseLimits::default();

        self.post_message_with_response_limits(uri, message, session_id, auth_header, custom_headers, limits)
            .await
    }

    async fn post_message_with_response_limits(
        &self,
        uri: Arc<str>,
        message: ClientJsonRpcMessage,
        session_id: Option<Arc<str>>,
        auth_header: Option<String>,
        custom_headers: Headers,
        limits: StreamableHttpResponseLimits,
    ) -> Answer<StreamableHttpPostResponse> {
        let answer = self
            .client
            .post_message_with_response_limits(uri, message, session_id, auth_header, custom_headers, limits)
            .await?;

        Ok(self.metered(answer))
    }

    async fn delete_session(
        &self,
        uri: Arc<str>,
        session_id: Arc<str>,
        auth_header: Option<String>,
        custom_headers: Headers,
    ) -> Answer<()> {
        self.client
            .delete_session(uri, session_id, auth_header, custom_headers)
            .await
    }

    async fn get_stream(
        &self,
        uri: Arc<str>,
        session_id: Option<Arc<str>>,
        last_event_id: Option<String>,
        auth_header: Option<String>,
        custom_headers: Headers,
    ) -> Answer<Events> {
        let limit = MAX_RESPONSE_BYTES;

        self.get_stream_with_max_sse_event_size(uri, session_id, last_event_id, auth_header, custom_headers, limit)
            .await
    }

    async fn get_stream_with_max_sse_event_size(
        &self,
        uri: Arc<str>,
        session_id: Option<Arc<str>>,
        last_event_id: Option<String>,
        auth_header: Option<String>,
        custom_headers: Headers,
        max_sse_event_size: usize,
    ) -> Answer<Events> {
        let events = self
            .client
            .get_stream_with_max_sse_event_size(
                uri,
                session_id,
                last_event_id,
                auth_header,
                custom_headers,
                max_sse_event_size,
            )
            .await?;

        Ok(self.meter.counted(events))
    }
}
