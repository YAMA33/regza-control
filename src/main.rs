mod config;
mod crypto;
mod http_client;
mod pair;
mod remote;
mod server;

use clap::{Args, Parser, Subcommand};
use config::DEFAULT_PORT;
use pair::{run_pair, PairOptions};
use remote::{run_remote, show_usage, RemoteAction};
use server::{run_serve, ServeOptions, UiLang};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser, Debug)]
#[command(
    name = "regza_control",
    version,
    about = "CLI and built-in Web UI tool to pair with and control a REGZA TV."
)]
struct Cli {
    /// Path to the credentials file (default: regza_creds.yaml)
    #[arg(short = 'c', long = "creds", global = true)]
    creds: Option<PathBuf>,

    /// Path to the config file (default: regza_config.yaml)
    #[arg(long = "config", global = true)]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Pair with a REGZA TV and save the credentials
    Pair(PairArgs),

    /// Launch the built-in Web GUI remote control server
    Webui(WebuiArgs),

    /// Query supported v2 remote API endpoints
    Support,

    /// Query current playback status
    Status,

    /// Send a raw GET request to a v2 API path (e.g. /v2/remote/support)
    Get {
        /// API path to query
        path: String,
    },

    /// Switch directly to HDMI input 1-4
    Hdmi {
        /// HDMI port number (1-4)
        number: String,
    },

    /// Send a raw IR key code (e.g. 40BF0F)
    Raw {
        /// Hex key code
        key_code: String,
    },

    /// Send a named key defined in regza_config.yaml
    #[command(external_subcommand)]
    Key(Vec<String>),
}

#[derive(Args, Debug)]
struct PairArgs {
    /// IP address or hostname of the REGZA TV (prompt if omitted)
    #[arg(long)]
    host: Option<String>,

    /// Port of the REGZA TV (default: 4430 or REGZA_PORT env var)
    #[arg(long)]
    port: Option<u16>,

    /// User ID (MAC address) for pairing (prompt if omitted)
    #[arg(long = "user-id")]
    user_id: Option<String>,
}

#[derive(Args, Debug)]
struct WebuiArgs {
    /// Address to bind the HTTP server to (use 0.0.0.0 for LAN/smartphone access)
    #[arg(long, default_value = "127.0.0.1")]
    bind: String,

    /// Port to listen on
    #[arg(short = 'p', long, default_value_t = 8080)]
    port: u16,

    /// Optional directory to override embedded web assets
    #[arg(long = "web-dir")]
    web_dir: Option<PathBuf>,

    /// Automatically open the Web UI in the default browser
    #[arg(long)]
    open: bool,

    /// Default Web UI language (auto detects from browser; overridden by browser selection)
    #[arg(long, value_enum, default_value_t = UiLang::Auto)]
    lang: UiLang,
}

fn default_port() -> u16 {
    env::var("REGZA_PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(DEFAULT_PORT)
}

fn run() -> anyhow::Result<()> {
    let cli = Cli::parse();

    let Some(cmd) = cli.command else {
        return show_usage(cli.config.as_deref());
    };

    match cmd {
        Commands::Pair(args) => run_pair(PairOptions {
            creds_path: cli.creds,
            host: args.host,
            port: args.port.unwrap_or_else(default_port),
            user_id: args.user_id,
        }),
        Commands::Webui(args) => run_serve(ServeOptions {
            bind: args.bind,
            port: args.port,
            creds_path: cli.creds,
            config_path: cli.config,
            web_dir: args.web_dir,
            open_browser: args.open,
            default_lang: args.lang,
        }),
        Commands::Support => run_remote(
            cli.creds.as_deref(),
            cli.config.as_deref(),
            RemoteAction::Support,
        ),
        Commands::Status => run_remote(
            cli.creds.as_deref(),
            cli.config.as_deref(),
            RemoteAction::Status,
        ),
        Commands::Get { path } => run_remote(
            cli.creds.as_deref(),
            cli.config.as_deref(),
            RemoteAction::Get(path),
        ),
        Commands::Hdmi { number } => run_remote(
            cli.creds.as_deref(),
            cli.config.as_deref(),
            RemoteAction::Hdmi(number),
        ),
        Commands::Raw { key_code } => run_remote(
            cli.creds.as_deref(),
            cli.config.as_deref(),
            RemoteAction::Raw(key_code),
        ),
        Commands::Key(args) => {
            let name = args.into_iter().next().unwrap_or_default();
            run_remote(
                cli.creds.as_deref(),
                cli.config.as_deref(),
                RemoteAction::Key(name),
            )
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_webui_defaults_and_options() {
        let cli = Cli::try_parse_from(["regza_control", "webui"]).unwrap();
        match cli.command {
            Some(Commands::Webui(args)) => {
                assert_eq!(args.bind, "127.0.0.1");
                assert_eq!(args.port, 8080);
                assert!(!args.open);
                assert_eq!(args.lang, UiLang::Auto);
            }
            other => panic!("expected Commands::Webui, got {other:?}"),
        }

        let cli_en = Cli::try_parse_from([
            "regza_control",
            "webui",
            "--bind",
            "0.0.0.0",
            "--port",
            "9000",
            "--lang",
            "en",
            "--open",
        ])
        .unwrap();
        match cli_en.command {
            Some(Commands::Webui(args)) => {
                assert_eq!(args.bind, "0.0.0.0");
                assert_eq!(args.port, 9000);
                assert!(args.open);
                assert_eq!(args.lang, UiLang::En);
            }
            other => panic!("expected Commands::Webui, got {other:?}"),
        }

        let cli_serve = Cli::try_parse_from(["regza_control", "serve"]).unwrap();
        assert!(!matches!(cli_serve.command, Some(Commands::Webui(_))));
    }
}
