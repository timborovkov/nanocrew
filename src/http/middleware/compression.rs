use std::convert::Infallible;
use std::future::ready;

use axum::body::Body;
use laravel::http::header::{ACCEPT_ENCODING, CONTENT_TYPE};
use laravel::http::{Next, Request, Response, middleware};
use tower::{Layer, ServiceExt, service_fn};
use tower_http::CompressionLevel;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{Predicate, SizeAbove};

/// Anything smaller fits in a packet or two either way.
const MIN_BYTES: u64 = 1024;

/// Every page is packed anew for each request, and most of the time a long chat took went into that. With Brotli,
/// which browsers take over HTTPS and on the same computer, this is several times as fast as gzip's usual 6, and
/// smaller. gzip is about a third larger than it was, for a fifth of the time.
const LEVEL: CompressionLevel = CompressionLevel::Precise(4);

/// What pages are made of. Everything else stays as it is: pictures, sound and backups are packed already and
/// a browser wants to know their length, and the feed has to go out as it comes.
const TEXT: [&str; 6] = [
    "text/html",
    "text/css",
    "text/javascript",
    "application/javascript",
    "application/json",
    "image/svg+xml",
];

#[derive(Clone, Copy)]
pub struct IsText;

impl Predicate for IsText {
    fn should_compress<B>(&self, response: &axum::http::Response<B>) -> bool {
        response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|kind| kind.to_str().ok())
            .is_some_and(|kind| TEXT.contains(&kind.split(';').next().unwrap_or_default().trim()))
    }
}

/// Compress pages and their files for browsers that take it, because no proxy in front has to.
///
/// That's done once the page is there. As a layer round the page, it would keep the state of Brotli on the stack
/// for all that makes the page, which has only 2 MB.
#[middleware]
pub async fn compress_text(request: Request, next: Next) -> Response {
    let mut asked = axum::http::Request::new(());

    for accepted in request.headers().get_all(ACCEPT_ENCODING) {
        asked.headers_mut().append(ACCEPT_ENCODING, accepted.clone());
    }

    let response = next.run(request).await;

    Box::pin(compress(asked, response)).await
}

async fn compress(asked: axum::http::Request<()>, response: Response) -> Response {
    let mut made = Some(response.into_http());
    let page = service_fn(move |_| ready(Ok::<_, Infallible>(made.take().unwrap_or_default())));
    let layer = CompressionLayer::new()
        .quality(LEVEL)
        .compress_when(SizeAbove::new(MIN_BYTES).and(IsText));
    let Ok(response) = layer.layer(page).oneshot(asked).await;

    Response::from_http(response.map(Body::new))
}
