use laravel::mail::Mailable;

#[derive(Mailable)]
#[mail(subject = "{inviter} invited you to {space}")]
pub struct Invitation {
    pub inviter: String,
    pub space: String,
    pub link: String,
    /// How long the link works.
    pub days: i64,
}
