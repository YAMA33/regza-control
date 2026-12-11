mod config;
mod crypto;
mod http_client;
mod pair;
mod remote;
mod server;
mod target;

use clap::{Args, Parser, Subcommand};
use config::DEFAULT_PORT;
use pair::{PairOptions, run_pair};
use remote::{RemoteAction, run_remote, show_usage};
use server::{ServeOptions, UiLang, run_serve};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use target::{TargetAction, run_target};

#[derive(Parser, Debug)]
#[command(
    name = "regza_control",
    version,
    about = "CLI and built-in Web UI tool to pair with and control REGZA TVs."
)]
struct Cli {
    /// Path to the credentials file (default: regza_creds.yaml)
    #[arg(short = 'c', long = "creds", global = true)]
    creds: Option<PathBuf>,

    /// Target TV name in the credentials file (or REGZA_TARGET env var)
    #[arg(short = 't', long = "target", global = true)]
    target: Option<String>,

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

    /// Manage paired TV targets (list, switch default, remove)
    #[command(alias = "targets")]
    Target(TargetArgs),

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

    /// Set the paired target as the default target
    #[arg(long = "default")]
    set_default: bool,
}

#[derive(Args, Debug)]
struct TargetArgs {
    #[command(subcommand)]
    action: Option<TargetSubcommand>,
}

#[derive(Subcommand, Debug)]
enum TargetSubcommand {
    /// List registered TV targets
    #[command(alias = "ls")]
    List,

    /// Show or switch the default target
    #[command(alias = "use")]
    Default {
        /// Target name to set as default (omit to show current default)
        name: Option<String>,
    },

    /// Remove a registered target from the credentials file
    #[command(aliases = ["rm", "delete"])]
    Remove {
        /// Target name to remove
        name: String,
    },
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

fn resolve_target_arg(cli_target: Option<String>) -> Option<String> {
    cli_target
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            env::var("REGZA_TARGET")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
}

fn run() -> anyhow::Result<()> {
    let cli = Cli::parse();

    let Some(cmd) = cli.command else {
        return show_usage(cli.config.as_deref());
    };

    match cmd {
        Commands::Pair(args) => run_pair(PairOptions {
            creds_path: cli.creds,
            target: cli.target,
            set_default: args.set_default,
            host: args.host,
            port: args.port.unwrap_or_else(default_port),
            user_id: args.user_id,
        }),
        Commands::Target(args) => {
            let action = match args.action {
                None | Some(TargetSubcommand::List) => TargetAction::List,
                Some(TargetSubcommand::Default { name }) => TargetAction::Default(name),
                Some(TargetSubcommand::Remove { name }) => TargetAction::Remove(name),
            };
            run_target(cli.creds.as_deref(), action)
        }
        Commands::Webui(args) => {
            let target = resolve_target_arg(cli.target);
            run_serve(ServeOptions {
                bind: args.bind,
                port: args.port,
                creds_path: cli.creds,
                initial_target: target,
                config_path: cli.config,
                web_dir: args.web_dir,
                open_browser: args.open,
                default_lang: args.lang,
            })
        }
        Commands::Support => {
            let target = resolve_target_arg(cli.target);
            run_remote(
                cli.creds.as_deref(),
                target.as_deref(),
                cli.config.as_deref(),
                RemoteAction::Support,
            )
        }
        Commands::Status => {
            let target = resolve_target_arg(cli.target);
            run_remote(
                cli.creds.as_deref(),
                target.as_deref(),
                cli.config.as_deref(),
                RemoteAction::Status,
            )
        }
        Commands::Get { path } => {
            let target = resolve_target_arg(cli.target);
            run_remote(
                cli.creds.as_deref(),
                target.as_deref(),
                cli.config.as_deref(),
                RemoteAction::Get(path),
            )
        }
        Commands::Hdmi { number } => {
            let target = resolve_target_arg(cli.target);
            run_remote(
                cli.creds.as_deref(),
                target.as_deref(),
                cli.config.as_deref(),
                RemoteAction::Hdmi(number),
            )
        }
        Commands::Raw { key_code } => {
            let target = resolve_target_arg(cli.target);
            run_remote(
                cli.creds.as_deref(),
                target.as_deref(),
                cli.config.as_deref(),
                RemoteAction::Raw(key_code),
            )
        }
        Commands::Key(args) => {
            let target = resolve_target_arg(cli.target);
            let name = args.into_iter().next().unwrap_or_default();
            run_remote(
                cli.creds.as_deref(),
                target.as_deref(),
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
        assert_eq!(cli.target, None);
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
            "-t",
            "living",
            "--bind",
            "0.0.0.0",
            "-p",
            "9000",
            "--lang",
            "en",
            "--open",
        ])
        .unwrap();
        assert_eq!(cli_en.target.as_deref(), Some("living"));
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

    #[test]
    fn test_cli_target_option_and_subcommands() {
        let cli_key = Cli::try_parse_from(["regza_control", "-t", "bedroom", "power"]).unwrap();
        assert_eq!(cli_key.target.as_deref(), Some("bedroom"));
        assert!(matches!(cli_key.command, Some(Commands::Key(_))));

        let cli_pair = Cli::try_parse_from([
            "regza_control",
            "pair",
            "-t",
            "living",
            "--host",
            "192.168.1.10",
            "--default",
        ])
        .unwrap();
        assert_eq!(cli_pair.target.as_deref(), Some("living"));
        match cli_pair.command {
            Some(Commands::Pair(args)) => {
                assert_eq!(args.host.as_deref(), Some("192.168.1.10"));
                assert!(args.set_default);
            }
            other => panic!("expected Commands::Pair, got {other:?}"),
        }

        let cli_list = Cli::try_parse_from(["regza_control", "target", "list"]).unwrap();
        assert!(matches!(
            cli_list.command,
            Some(Commands::Target(TargetArgs {
                action: Some(TargetSubcommand::List)
            }))
        ));

        let cli_ls = Cli::try_parse_from(["regza_control", "target", "ls"]).unwrap();
        assert!(matches!(
            cli_ls.command,
            Some(Commands::Target(TargetArgs {
                action: Some(TargetSubcommand::List)
            }))
        ));

        let cli_def =
            Cli::try_parse_from(["regza_control", "target", "default", "living"]).unwrap();
        match cli_def.command {
            Some(Commands::Target(TargetArgs {
                action: Some(TargetSubcommand::Default { name }),
            })) => assert_eq!(name.as_deref(), Some("living")),
            other => panic!("expected TargetSubcommand::Default, got {other:?}"),
        }

        let cli_rm = Cli::try_parse_from(["regza_control", "target", "remove", "bedroom"]).unwrap();
        match cli_rm.command {
            Some(Commands::Target(TargetArgs {
                action: Some(TargetSubcommand::Remove { name }),
            })) => assert_eq!(name, "bedroom"),
            other => panic!("expected TargetSubcommand::Remove, got {other:?}"),
        }
    }
}
