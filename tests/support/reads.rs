//! Counts what the database reads, for tests about a past that grows. A clock would also measure how
//! busy the machine is.

use std::fs;

use laravel::db;
use laravel::foundation::ApplicationBuilder;

const PAGE: u64 = 4_096;

/// An empty database in a file, because one in memory is never read from disk. Call `migrate` first.
pub fn on_disk(app: ApplicationBuilder, name: &str) -> ApplicationBuilder {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::File::create(&path).expect("an empty file");

    app.with_envs([
        ("DATABASE_URL", format!("sqlite:{}?journal_mode=memory", path.display())),
        // The size of the cache below is only set for one...
        ("DB_MAX_CONNECTIONS", "1".to_owned()),
    ])
}

/// How many pages of the database it takes to do this, counting one again when it's read again.
pub async fn pages_for<T>(work: impl Future<Output = laravel::Result<T>>) -> laravel::Result<(u64, T)> {
    // Nothing is kept, so every page that's looked at comes from the file...
    db::query!("PRAGMA cache_size = 0").statement().await?;
    let before = bytes_read()?;
    let done = work.await?;
    let pages = (bytes_read()? - before) / PAGE;
    db::query!("PRAGMA cache_size = -2000").statement().await?;
    assert!(pages > 0, "the database is in a file");

    Ok((pages, done))
}

/// What all databases of this process have read. Those of other tests are in memory, so they add nothing.
fn bytes_read() -> laravel::Result<u64> {
    let mut bytes = 0;

    for thread in fs::read_dir("/proc/self/task")? {
        let thread = thread?.path();
        // One of another test may end meanwhile...
        let Ok(name) = fs::read_to_string(thread.join("comm")) else {
            continue;
        };

        if name.trim() == "laravel-sqlite" {
            let counts = fs::read_to_string(thread.join("io")).unwrap_or_default();
            let read = counts.lines().find_map(|line| line.strip_prefix("rchar: "));
            bytes += read.and_then(|read| read.parse::<u64>().ok()).unwrap_or_default();
        }
    }

    Ok(bytes)
}
