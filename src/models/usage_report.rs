use laravel::model::model;
use laravel::time::Timestamp;
use laravel::time::civil::Date;

/// Where the usage reports of this install are. There's at most one, and none until whoever runs the install was
/// told about them.
#[model]
pub struct UsageReport {
    pub id: u64,
    /// Made up at random, only for these reports.
    pub install: String,
    /// When the notice about them first showed.
    pub told_at: Timestamp,
    /// When they put that notice away.
    pub dismissed_at: Option<Timestamp>,
    /// The last day that was reported.
    pub reported_day: Option<Date>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
