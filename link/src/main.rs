use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use rustix::process::geteuid;

use nanocrew_link::address::Address;
use nanocrew_link::home::Home;
use nanocrew_link::program::{self, Settings};
use nanocrew_link::protocol::{ALONE_FOR_SECS, Code, Why};
use nanocrew_link::{Trouble, connect, guard, service};

const HELP: &str = "nanocrew-link lets nanos you pick run commands on this computer, as you.

  nanocrew-link connect <address>   Connect it to your Nanocrew, with a code from Settings, My computers
  nanocrew-link run                 Work, until you close this
  nanocrew-link install             Start by itself when you log in
  nanocrew-link stop                End all that nanos run here, and let nothing new start
  nanocrew-link resume              Let nanos work here again
  nanocrew-link status              Say how it is
  nanocrew-link uninstall           End it, and remove its key, its log and what starts it
";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();

    if let [guard::NAME, command] = arguments[..] {
        return match guard::run(command) {
            Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
            Err(error) => {
                eprintln!("nanocrew-link couldn't run it: {error}");
                ExitCode::from(126)
            }
        };
    }

    match obey(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(trouble) => {
            eprintln!("{trouble}");
            ExitCode::FAILURE
        }
    }
}

fn obey(arguments: &[&str]) -> Result<(), Trouble> {
    if matches!(arguments, [] | ["help" | "--help" | "-h"]) {
        print!("{HELP}");
        return Ok(());
    }

    if matches!(arguments, ["--version" | "-V"]) {
        println!("nanocrew-link {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    if geteuid().is_root() {
        return Err(Trouble::new(
            "nanocrew-link doesn't run as root, because a nano could then do anything here. Use an ordinary user, or make one for it.",
        ));
    }

    let home = Home::of_user()?;

    match arguments {
        ["connect", address] => {
            let address = Address::read(address)?;
            // Otherwise the one that runs would go on with the key from before...
            let Some(_held) = home.hold()? else {
                return Err(Trouble::new(
                    "nanocrew-link runs already. End it first, or run: nanocrew-link uninstall",
                ));
            };
            let code = ask_for_code()?;
            let config = in_background(connect::connect(&home, &address, &code))?;
            println!(
                "\nThis computer is connected, as {}. No nano may use it until you pick one in Settings, My computers.\n\n\
                 Start working:        nanocrew-link run\n\
                 Or with every login:  nanocrew-link install",
                config.name
            );

            Ok(())
        }
        ["run"] => run(home),
        ["install"] => {
            if home.config()?.is_none() {
                return Err(Trouble::new(
                    "Connect this computer first: nanocrew-link connect <address>",
                ));
            }

            let file = service::install(&home, &std::env::current_exe()?)?;
            println!("It runs now, and starts when you log in. {} says so.", file.display());

            if cfg!(target_os = "linux") {
                println!("On a server where nobody is logged in, this keeps it on: loginctl enable-linger");
            }

            Ok(())
        }
        ["stop"] => {
            home.pause()?;
            println!(
                "All that nanos run here ends within a few seconds. Nothing new starts until: nanocrew-link resume"
            );

            Ok(())
        }
        ["resume"] => {
            home.resume()?;
            println!("Nanos may work here again.");

            Ok(())
        }
        ["status"] => status(&home),
        ["uninstall"] => {
            // Ends what one in another window runs too...
            home.pause()?;
            service::uninstall()?;

            if !has_ended(&home)? {
                return Err(Trouble::new(
                    "It still runs in another window. Everything there ends now. Close it, and run this again.",
                ));
            }

            let program = std::env::current_exe()?;
            home.delete()?;
            println!(
                "Its key, its log and what starts it are gone. What's left is the program itself, which you can delete: {}\n\
                 In Nanocrew, this computer stays in the list until you disconnect it there.",
                program.display()
            );

            Ok(())
        }
        _ => Err(Trouble::new(format!("That's not something it knows.\n\n{HELP}"))),
    }
}

fn run(home: Home) -> Result<(), Trouble> {
    if home.config()?.is_none() {
        // No failure, or it would be started again and again...
        println!("This computer isn't connected. Run: nanocrew-link connect <address>");
        return Ok(());
    }

    let Some(_held) = home.hold()? else {
        return Err(Trouble::new("nanocrew-link runs already."));
    };

    if home.is_paused() {
        println!("It's stopped, so nothing starts here until: nanocrew-link resume");
    }

    let settings = Settings {
        home,
        program: std::env::current_exe()?,
        starts_in: std::env::home_dir().unwrap_or_else(|| PathBuf::from("/")),
        alone_for: Duration::from_secs(ALONE_FOR_SECS),
        notifies: true,
    };

    match in_background(program::run(settings))? {
        Why::Replaced => println!(
            "Another program connected with this computer's key, so this one ended. If that wasn't you, disconnect this computer in Settings, My computers."
        ),
        Why::Disconnected | Why::Other => println!("This computer was disconnected in Nanocrew."),
    }

    Ok(())
}

/// Whether nothing runs any more, or won't in a moment.
fn has_ended(home: &Home) -> Result<bool, Trouble> {
    for _ in 0..50 {
        if home.hold()?.is_some() {
            return Ok(true);
        }

        std::thread::sleep(Duration::from_millis(100));
    }

    Ok(false)
}

fn status(home: &Home) -> Result<(), Trouble> {
    match home.config()? {
        Some(config) => println!("Connected to {} as {}.", config.address, config.name),
        None => println!("Not connected to a Nanocrew."),
    }

    println!(
        "{}",
        if home.hold()?.is_none() {
            "It runs."
        } else {
            "It doesn't run now."
        }
    );

    if home.is_paused() {
        println!("You stopped it, so nothing starts here until: nanocrew-link resume");
    }

    if service::is_installed() {
        println!("It starts when you log in.");
    }

    println!("All commands are in {}", home.log().display());

    Ok(())
}

fn ask_for_code() -> Result<Code, Trouble> {
    print!("Paste the code: ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;

    Code::read(&line).ok_or_else(|| Trouble::new("That isn't a whole code. Copy it again."))
}

fn in_background<T>(work: impl Future<Output = Result<T, Trouble>>) -> Result<T, Trouble> {
    // It's the only cryptography built in, but TLS wants to be told...
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(work)
}
