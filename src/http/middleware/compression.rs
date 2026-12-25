use laravel::http::header::CONTENT_TYPE;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{And, Predicate, SizeAbove};

/// Anything smaller fits in a packet or two either way.
const MIN_BYTES: u64 = 1024;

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
pub fn text_compression() -> CompressionLayer<And<SizeAbove, IsText>> {
    CompressionLayer::new().compress_when(SizeAbove::new(MIN_BYTES).and(IsText))
}
