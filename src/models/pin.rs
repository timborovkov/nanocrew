use laravel::model::model;
use laravel::time::Timestamp;

/// What one person can keep on top of their list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pinned {
    Nano(u64),
    Group(u64),
    Page(u64),
}

/// A nano, a group or an artifact that one person keeps on top of their list. Nobody else's list changes.
#[model]
pub struct Pin {
    pub id: u64,
    pub user_id: u64,
    pub nano_id: Option<u64>,
    pub group_id: Option<u64>,
    pub page_id: Option<u64>,
    /// Its place among all that this person pinned. There can be gaps.
    pub position: u32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Pin {
    pub fn what(&self) -> Option<Pinned> {
        self.nano_id
            .map(Pinned::Nano)
            .or(self.group_id.map(Pinned::Group))
            .or(self.page_id.map(Pinned::Page))
    }
}
