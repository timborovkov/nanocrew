mod browser_cache;
mod compression;
mod confirmations;
mod devices;
mod handle_inertia_requests;
mod history;
mod nanos_browser;
mod permissions;
mod shared_pages;

pub use browser_cache::keep_built_files;
pub use compression::{IsText, text_compression};
pub use confirmations::{limit_challenges, limit_confirmations};
pub use devices::{keep_new_cookies, know_device};
pub use handle_inertia_requests::HandleInertiaRequests;
pub use history::encrypt_history;
pub use nanos_browser::refuse_nanos_browser;
pub use permissions::limit_permissions;
pub use shared_pages::{guard_shared_pages, is_shared_page, limit_pictures, limit_visits};
