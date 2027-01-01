use laravel::http::header::CONTENT_TYPE;
use tower_http::CompressionLevel;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{And, Predicate, SizeAbove};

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
pub fn text_compression() -> CompressionLayer<And<SizeAbove, IsText>> {
    CompressionLayer::new()
        .quality(LEVEL)
        .compress_when(SizeAbove::new(MIN_BYTES).and(IsText))
}
