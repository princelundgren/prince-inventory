mod attachments;
mod comments;
mod connection;
mod context;
mod error;
mod exports;
mod extra;
mod fields;
mod imports;
mod items;
mod locations;
mod output;
mod paging;
mod pictures;
mod skill;
mod tags;
mod update;

use std::io::IsTerminal as _;
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{CommandFactory, Parser, Subcommand};

use crate::attachments::AttachmentCommand;
use crate::comments::CommentCommand;
use crate::connection::ConnectionOptions;
use crate::context::Context;
use crate::error::CliError;
use crate::exports::ExportArgs;
use crate::fields::FieldCommand;
use crate::imports::ImportCommand;
use crate::items::ItemCommand;
use crate::locations::LocationCommand;
use crate::output::{Format, is_standard_output};
use crate::tags::TagCommand;

#[derive(Debug, Parser)]
#[command(name = "pinv", version, about = "CLI client for PrinceInventory")]
struct Cli {
    #[command(flatten)]
    connection: ConnectionOptions,

    #[arg(long, global = true, help = "Emit machine-readable JSON output")]
    json: bool,

    #[arg(
        long,
        global = true,
        help = "Print the writes a command would send, without sending them"
    )]
    dry_run: bool,

    #[arg(long, global = true, help = "Delete without asking")]
    yes: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check server health and version
    Status,
    /// List, find, show and change items
    #[command(subcommand)]
    Item(ItemCommand),
    /// List, show and change locations
    #[command(subcommand)]
    Location(LocationCommand),
    /// List and change custom fields
    #[command(subcommand)]
    Field(FieldCommand),
    /// Find the ids of the pictures an item can have
    Pictures {
        /// Only names that have every one of these in their name or their words
        words: Vec<String>,
    },
    /// List, add and delete tags
    #[command(subcommand)]
    Tag(TagCommand),
    /// List, add, save and delete the files of items and locations
    #[command(subcommand)]
    Attach(AttachmentCommand),
    /// List, add, edit and delete comments on items and locations
    #[command(subcommand)]
    Comment(CommentCommand),
    /// Save the inventory to a new file, as a backup or for a spreadsheet
    Export(ExportArgs),
    /// Restore a backup, or add the items of a Homebox
    #[command(subcommand)]
    Import(ImportCommand),
    /// Print instructions for agents
    Skill,
}

impl Command {
    /// Whether the command sends a write, and so has something to dry-run.
    fn writes(&self) -> bool {
        match self {
            Self::Status
            | Self::Skill
            | Self::Export(_)
            | Self::Pictures { .. }
            | Self::Item(
                ItemCommand::List { .. } | ItemCommand::Get { .. } | ItemCommand::Search { .. },
            )
            | Self::Location(
                LocationCommand::List { .. } | LocationCommand::Tree | LocationCommand::Get { .. },
            )
            | Self::Field(FieldCommand::List { .. })
            | Self::Tag(TagCommand::List { .. })
            | Self::Attach(AttachmentCommand::List { .. } | AttachmentCommand::Get { .. })
            | Self::Comment(CommentCommand::List { .. }) => false,
            Self::Item(
                ItemCommand::Add(_)
                | ItemCommand::Edit(_)
                | ItemCommand::Move { .. }
                | ItemCommand::Adjust { .. }
                | ItemCommand::Delete { .. },
            )
            | Self::Location(
                LocationCommand::Add(_)
                | LocationCommand::Edit(_)
                | LocationCommand::Move { .. }
                | LocationCommand::Delete { .. },
            )
            | Self::Field(
                FieldCommand::Add(_)
                | FieldCommand::Edit(_)
                | FieldCommand::Delete { .. }
                | FieldCommand::Preset { .. },
            )
            | Self::Tag(TagCommand::Add { .. } | TagCommand::Delete { .. })
            | Self::Attach(AttachmentCommand::Add(_) | AttachmentCommand::Delete { .. })
            | Self::Comment(
                CommentCommand::Add { .. }
                | CommentCommand::Edit { .. }
                | CommentCommand::Delete { .. },
            )
            | Self::Import(ImportCommand::Archive { .. } | ImportCommand::Homebox(_)) => true,
        }
    }

    /// Whether a notice of a newer version may follow this command.
    fn may_announce_update(&self) -> bool {
        !matches!(self, Self::Skill)
    }
}

/// Why the arguments cannot go together, for the mistakes clap does not see.
fn refusal(cli: &Cli, stdout_is_terminal: bool) -> Option<&'static str> {
    if cli.dry_run && !cli.command.writes() {
        return Some("--dry-run is only for commands that write");
    }
    match &cli.command {
        Command::Skill if cli.json => Some("skill prints Markdown, so it takes no --json"),
        Command::Attach(AttachmentCommand::Get { output, .. })
        | Command::Export(ExportArgs { output, .. })
            if is_standard_output(output) =>
        {
            if cli.json {
                Some("--json and --output - would both write to standard output")
            } else if stdout_is_terminal {
                Some("--output - does not write a file to a terminal: redirect it or give a path")
            } else {
                None
            }
        }
        _ => None,
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Some(refusal) = refusal(&cli, std::io::stdout().is_terminal()) {
        Cli::command()
            .error(ErrorKind::ArgumentConflict, refusal)
            .exit();
    }
    let format = if cli.json { Format::Json } else { Format::Text };
    let check = if cli.command.may_announce_update() {
        update::start(cli.json)
    } else {
        None
    };
    match run(cli, format).await {
        Ok(true) => {
            update::finish(check).await;
            ExitCode::SUCCESS
        }
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            error.report(format);
            ExitCode::from(error.exit)
        }
    }
}

/// Runs the command. `false` is a command that reported its own failure.
async fn run(cli: Cli, format: Format) -> Result<bool, CliError> {
    // Made only for the commands that talk to the server, so that `skill` needs no connection.
    let context = || -> Result<Context, CliError> {
        Ok(Context {
            client: connection::client(&cli.connection)?,
            format,
            dry_run: cli.dry_run,
            assume_yes: cli.yes,
        })
    };
    match cli.command {
        Command::Status => return status(&context()?).await,
        Command::Item(command) => items::run(&context()?, command).await?,
        Command::Location(command) => locations::run(&context()?, command).await?,
        Command::Field(command) => fields::run(&context()?, command).await?,
        Command::Pictures { words } => pictures::run(&context()?, &words).await?,
        Command::Tag(command) => tags::run(&context()?, command).await?,
        Command::Attach(command) => attachments::run(&context()?, command).await?,
        Command::Comment(command) => comments::run(&context()?, command).await?,
        Command::Export(args) => exports::run(&context()?, args).await?,
        Command::Import(command) => imports::run(&context()?, command).await?,
        Command::Skill => skill::print()?,
    }
    Ok(true)
}

/// Prints the server's health, failing when the server is not healthy.
async fn status(context: &Context) -> Result<bool, CliError> {
    let health = context.client.health().await?;
    let text = format!(
        "{} (v{})",
        output::escape_line(&health.status),
        output::escape_line(&health.version)
    );
    context.answer(&health, &text)?;
    Ok(health.status == "ok")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status_with_global_flags() {
        let cli =
            Cli::try_parse_from(["pinv", "--json", "--url", "http://localhost:9000", "status"])
                .unwrap();
        assert!(cli.json);
        assert_eq!(cli.connection.url.as_deref(), Some("http://localhost:9000"));
        assert!(matches!(cli.command, Command::Status));
    }

    #[test]
    fn skill_does_not_look_for_a_newer_version() {
        let command = |name| Cli::try_parse_from(["pinv", name]).unwrap().command;
        assert!(!command("skill").may_announce_update());
        assert!(command("status").may_announce_update());
    }

    #[test]
    fn a_file_does_not_go_to_a_terminal() {
        for command in [&["attach", "get", "1"][..], &["export", "--format", "csv"]] {
            let refused = |output: &str, terminal| {
                let args = [&["pinv"], command, &["--output", output]].concat();
                refusal(&Cli::try_parse_from(args).unwrap(), terminal).is_some()
            };

            assert!(refused("-", true), "{command:?}");
            assert!(!refused("-", false), "{command:?}");
            assert!(!refused("a.pdf", true), "{command:?}");
        }
    }

    #[test]
    fn rejects_raw_token_argv_flag() {
        assert!(Cli::try_parse_from(["pinv", "--token", "pinv_secret", "status"]).is_err());
    }
}
