use crate::mcp;
use clap::{CommandFactory, Parser, Subcommand, ValueHint, error::ErrorKind};
use clap_complete::aot::{Generator, Shell};
use forge3d_core::{
    AppError, ForkRequest, Library, Patch, Result, SearchInput, Slicer, actions, agent,
    config::{home, resolve_root},
    import, scan,
};
use serde::Serialize;
use std::{
    env,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Parser)]
#[command(
    name = "forge3d",
    version,
    about = "Forge3D · Local 3MF library",
    after_help = "Use forge3d <command> --help for options. Keep leading zeros in model numbers.
The default working directory for mcp is ~/Forge3D."
)]
struct Cli {
    /// Library directory (overrides ~/.config/forge3d/config.yaml and ~/Forge3D).
    #[arg(long, global = true, value_name = "DIRECTORY", value_hint = ValueHint::DirPath)]
    root: Option<PathBuf>,
    /// Print compact JSON results and send errors to stderr as JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<CliCommand>,
}

#[derive(Subcommand)]
enum CliCommand {
    #[command(flatten)]
    Workspace(Box<Command>),
    /// Print a shell completion script to stdout.
    #[command(
        alias = "completions",
        after_help = "Example: forge3d completion zsh > _forge3d"
    )]
    Completion {
        #[arg(value_enum)]
        shell: Shell,
    },
}

#[derive(Subcommand)]
enum Command {
    /// Run the MCP server over stdio.
    Mcp,
    /// Configure Codex and Claude Code for this workspace.
    #[command(subcommand)]
    Agent(AgentCommand),
    /// Scan the library or rebuild its index.
    #[command(subcommand)]
    Library(LibraryCommand),
    /// List, inspect, edit or import models.
    #[command(subcommand)]
    Model(ModelCommand),
    /// Fork, annotate, open or locate project files.
    #[command(subcommand)]
    File(FileCommand),
}

#[derive(Subcommand)]
enum AgentCommand {
    /// Set up workspace instructions and the Forge3D MCP server.
    Init {
        /// Preview the workspace and planned file changes without writing.
        #[arg(long)]
        dry_run: bool,
        /// Rewrite the Forge3D instructions and MCP entries, even if already configured.
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
enum LibraryCommand {
    /// Build or refresh the index.
    Scan {
        /// Preview without creating or updating the index.
        #[arg(long)]
        dry_run: bool,
    },
    /// Rebuild the index from disk.
    Rebuild,
}

#[derive(Subcommand)]
enum ModelCommand {
    /// Search models and filter by category or favorites.
    List(SearchInput),
    /// Show files, metadata and the current revision.
    Get { number: String },
    /// Update only the supplied fields. Use the revision from model get.
    Update {
        number: String,
        #[arg(long)]
        revision: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        url: Option<String>,
        #[arg(long)]
        author: Option<String>,
        #[arg(long)]
        category: Option<String>,
        /// Comma-separated tags. Pass an empty string to clear.
        #[arg(long)]
        tags: Option<String>,
        #[arg(long, num_args=0..=1, default_missing_value="true", require_equals=true)]
        favorite: Option<bool>,
        /// Model-wide notes. Use file notes for an individual working file.
        #[arg(long)]
        notes: Option<String>,
        #[arg(long, value_name = "RELATIVE_PATH")]
        cover: Option<String>,
    },
    /// Set or clear the preferred working file.
    Prefer {
        number: String,
        #[arg(long)]
        revision: String,
        #[arg(long, required_unless_present = "clear", conflicts_with = "clear", value_name = "WORKING_FILE", value_parser = clap::builder::NonEmptyStringValueParser::new())]
        path: Option<String>,
        #[arg(long)]
        clear: bool,
    },
    /// Import original 3MF files as a new model.
    Import {
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "")]
        url: String,
        #[arg(required = true, value_name = "ORIGINAL.3mf", value_hint = ValueHint::FilePath)]
        files: Vec<PathBuf>,
    },
}

#[derive(Subcommand)]
enum FileCommand {
    /// Create an independent working copy without overwriting any file.
    Fork {
        number: String,
        #[arg(long, value_name = "RELATIVE_PATH")]
        source: String,
        #[arg(long, value_name = "working/copy.3mf")]
        target: String,
        /// Action to perform after a successful copy.
        #[arg(long, default_value = "none", value_parser = ["none", "open", "reveal"])]
        after: String,
        /// Slicer to use with --after open.
        #[arg(long, value_enum, default_value = "bambu")]
        slicer: Slicer,
    },
    /// Set or clear the change notes for one working file.
    Notes {
        number: String,
        #[arg(long, value_name = "WORKING_FILE")]
        path: String,
        /// Current revision from model get.
        #[arg(long, value_parser = clap::builder::NonEmptyStringValueParser::new())]
        revision: String,
        /// Describe what changed. Pass an empty string to clear.
        #[arg(long, value_name = "TEXT")]
        notes: String,
    },
    /// Open the specified or preferred working file in Bambu Studio or OrcaSlicer.
    Open {
        number: String,
        #[arg(long, default_value = "")]
        path: String,
        #[arg(long, value_enum, default_value = "bambu")]
        slicer: Slicer,
    },
    /// Show the specified file or the model folder in the file manager.
    Reveal {
        number: String,
        #[arg(long, default_value = "")]
        path: String,
    },
}

// Resolve relative paths before entering the workspace. Never create a
// workspace or a library as a side effect of starting a read-only service.
fn run_mcp(root: PathBuf) -> Result<()> {
    if let Err(err) = env::set_current_dir(home()?.join("Forge3D"))
        && err.kind() != io::ErrorKind::NotFound
    {
        return Err(err.into());
    }
    tokio::runtime::Runtime::new()?.block_on(mcp::serve(root))
}

fn output(value: &impl Serialize, json: bool) -> Result<()> {
    let mut out = io::stdout().lock();
    if json {
        serde_json::to_writer(&mut out, value)?;
    } else {
        serde_json::to_writer_pretty(&mut out, value)?;
    }
    writeln!(out)?;
    Ok(())
}

fn totals(models: usize, projects: usize) -> String {
    let plural = |count| if count == 1 { "" } else { "s" };
    format!(
        "{models} model{}, {projects} project{}",
        plural(models),
        plural(projects)
    )
}

fn summary(library: &Library, json: bool) -> Result<()> {
    if json {
        return output(library, true);
    }
    let mut out = io::stdout().lock();
    let mut projects = 0;
    for model in &library.models {
        let count = model.files.iter().filter(|f| f.project()).count();
        projects += count;
        writeln!(out, "{}  {}  ({count})", model.number, model.name)?;
        for warning in &model.warnings {
            writeln!(out, "  ! {warning}")?;
        }
    }
    for warning in &library.warnings {
        writeln!(out, "! {warning}")?;
    }
    writeln!(out, "{}", totals(library.models.len(), projects))?;
    Ok(())
}

fn update(root: &Path, number: &str, patch: Patch, json: bool) -> Result<()> {
    if patch.revision.is_empty() {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "Pass the revision from model get with --revision.",
            "",
        ));
    }
    output(&actions::update(root, number, patch)?, json)
}

fn json_error(err: AppError) -> ExitCode {
    eprintln!("{}", serde_json::json!(err));
    ExitCode::FAILURE
}

pub fn run() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(args) => args,
        Err(err)
            if matches!(
                err.kind(),
                ErrorKind::DisplayHelp
                    | ErrorKind::DisplayVersion
                    | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
            ) =>
        {
            print!("{err}");
            return ExitCode::SUCCESS;
        }
        Err(err) => {
            // Parsing failed before clap could return the global flags.
            if env::args_os()
                .skip(1)
                .take_while(|arg| arg != "--")
                .any(|arg| arg == "--json")
            {
                return json_error(AppError::new(
                    "INVALID_ARGUMENT",
                    err.to_string().trim(),
                    "",
                ));
            }
            let _ = err.print();
            return ExitCode::FAILURE;
        }
    };
    let json = cli.json;
    match execute(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) if json => json_error(err),
        Err(err) => {
            eprintln!("error: {err}");
            if !err.suggestion.is_empty() {
                eprintln!("  tip: try '{}'", err.suggestion);
            }
            ExitCode::FAILURE
        }
    }
}

fn execute(cli: Cli) -> Result<()> {
    let command = match cli.command {
        None => {
            Cli::command().print_help()?;
            return Ok(());
        }
        Some(CliCommand::Completion { shell }) => {
            let mut cmd = Cli::command().bin_name("forge3d");
            cmd.build();
            shell.try_generate(&cmd, &mut io::stdout().lock())?;
            return Ok(());
        }
        Some(CliCommand::Workspace(command)) => *command,
    };
    let root = resolve_root(cli.root)?;
    let json = cli.json;
    match command {
        Command::Mcp => run_mcp(root),
        Command::Agent(AgentCommand::Init { dry_run, force }) => {
            let executable = env::current_exe()?;
            let report = if dry_run {
                agent::preview(&root, force, &executable)?
            } else {
                agent::init(&root, None, force, &executable)?
            };
            output(&report, json)
        }
        Command::Library(cmd) => match cmd {
            LibraryCommand::Scan { dry_run } => summary(&scan::scan(&root, !dry_run)?, json),
            LibraryCommand::Rebuild => summary(&scan::rebuild(&root)?, json),
        },
        Command::Model(cmd) => match cmd {
            ModelCommand::List(q) => summary(&forge3d_core::search(&root, q)?, json),
            ModelCommand::Get { number } => output(&forge3d_core::details(&root, &number)?, json),
            ModelCommand::Import { name, url, files } => {
                output(&import::import_model(&root, &name, &url, &files)?, json)
            }
            ModelCommand::Prefer {
                number,
                revision,
                path,
                ..
            } => update(
                &root,
                &number,
                Patch {
                    revision,
                    preferred: Some(path.unwrap_or_default()),
                    ..Patch::default()
                },
                json,
            ),
            ModelCommand::Update {
                number,
                revision,
                name,
                url,
                author,
                category,
                tags,
                favorite,
                notes,
                cover,
            } => {
                let tags = tags.map(|raw| {
                    raw.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect()
                });
                update(
                    &root,
                    &number,
                    Patch {
                        revision,
                        name,
                        url,
                        author,
                        category,
                        tags,
                        favorite,
                        notes,
                        cover,
                        preferred: None,
                    },
                    json,
                )
            }
        },
        Command::File(cmd) => match cmd {
            FileCommand::Fork {
                number,
                source,
                target,
                after,
                slicer,
            } => output(
                &actions::fork(
                    &root,
                    &number,
                    ForkRequest {
                        source,
                        target,
                        after,
                        slicer,
                    },
                )?,
                json,
            ),
            FileCommand::Notes {
                number,
                path,
                revision,
                notes,
            } => output(
                &actions::set_file_notes(&root, &number, &path, &revision, &notes)?,
                json,
            ),
            FileCommand::Open {
                number,
                path,
                slicer,
            } => output(
                &crate::launch_result(&root, &number, &path, "open", slicer)?,
                json,
            ),
            FileCommand::Reveal { number, path } => output(
                &crate::launch_result(&root, &number, &path, "reveal", Slicer::default())?,
                json,
            ),
        },
    }
}
