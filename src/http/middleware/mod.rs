mod handle_inertia_requests;
mod shared_pages;

pub use handle_inertia_requests::HandleInertiaRequests;
pub use shared_pages::{guard_shared_pages, is_shared_page, limit_pictures, limit_visits};
