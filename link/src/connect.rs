//! Connecting this computer to someone's Nanocrew, with the code it shows them.

use rustix::system::uname;

use crate::Trouble;
use crate::address::Address;
use crate::home::{Config, Home};
use crate::line::Line;
use crate::protocol::{Code, FromComputer, Hello, Keys, Meeting, ToComputer};

/// Who this computer says it is.
pub fn hello(session: String, paused: bool) -> Hello {
    let about = uname();
    let name = about.nodename().to_string_lossy();
    let name = name.trim_end_matches(".local");

    Hello {
        session,
        version: env!("CARGO_PKG_VERSION").to_owned(),
        system: std::env::consts::OS.to_owned(),
        name: if name.is_empty() { "Computer" } else { name }.to_owned(),
        runs_as: std::env::var("USER").unwrap_or_else(|_| "unknown".to_owned()),
        paused,
    }
}

/// Use a code. After that, Nanocrew knows this computer by a new key.
pub async fn connect(home: &Home, address: &Address, code: &Code) -> Result<Config, Trouble> {
    let keys = Keys::new()?;
    let (clear, meeting) = Meeting::pair(&keys, code)?;
    let refused = |trouble: Trouble| {
        Trouble::new(format!(
            "{trouble}\nA code works once, for ten minutes. If yours is older, get a new one."
        ))
    };
    let (mut line, server) = Line::open(address, clear, meeting).await.map_err(refused)?;
    line.say(&FromComputer::Hello(hello(String::new(), home.is_paused())))
        .await?;

    let ToComputer::Welcome { name } = line.hear().await.map_err(refused)? else {
        return Err(refused(Trouble::new("Nanocrew didn't let this computer in.")));
    };

    let config = Config::new(address.to_string(), name, &keys, &server);
    home.save(&config)?;

    Ok(config)
}
