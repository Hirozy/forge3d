use crate::{
    AppError, ForkRequest, Library, Patch, Result, SearchInput, Slicer, actions, agent, import,
    mcp, scan, server,
};
use clap::{
    CommandFactory, Parser, Subcommand, ValueHint,
    builder::styling::{AnsiColor, Style},
    error::ErrorKind,
};
use clap_complete::aot::{Generator, Shell};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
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
The default working directory for serve and mcp is ~/Forge3D."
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
    /// Serve the web app on 127.0.0.1.
    Serve {
        /// Listening port. Use 0 to pick a free port and print its URL.
        #[arg(long, default_value_t = 7331)]
        port: u16,
    },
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

#[derive(Default, Deserialize)]
#[serde(default)]
struct Config {
    root: PathBuf,
    bambu_studio: Option<PathBuf>,
    orca_slicer: Option<PathBuf>,
}

pub(crate) fn home() -> Result<PathBuf> {
    let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env::var_os(variable)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| {
            AppError::new(
                "INVALID_CONFIG",
                format!("{variable} is not set."),
                format!("未设置 {variable}"),
            )
        })
}

// Agent instructions and product folders belong to the same workspace.
pub(crate) fn workspace(root: &Path, home: &Path) -> PathBuf {
    let default = home.join("Forge3D");
    if root == default.join("Models") {
        default
    } else {
        root.to_owned()
    }
}

fn config() -> Result<Config> {
    let path = home()?.join(".config/forge3d/config.yaml");
    match fs::read(&path) {
        Ok(data) => {
            // Windows PowerShell can prefix UTF-8 config files with a BOM.
            let yaml = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data);
            serde_yaml::from_slice::<Option<Config>>(yaml)
                .map(Option::unwrap_or_default)
                .map_err(|err| {
                    AppError::new(
                        "INVALID_CONFIG",
                        format!("Could not read configuration {}. {err}", path.display()),
                        format!("无法读取配置文件 {}。{err}", path.display()),
                    )
                })
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
        Err(err) => Err(err.into()),
    }
}

fn expand_home(path: PathBuf) -> Result<PathBuf> {
    match path.strip_prefix("~") {
        Ok(rest) => Ok(home()?.join(rest)),
        Err(_) => Ok(path),
    }
}

pub(crate) fn slicer_path(slicer: Slicer) -> Result<Option<PathBuf>> {
    let config = config()?;
    let path = match slicer {
        Slicer::Bambu => config.bambu_studio,
        Slicer::Orca => config.orca_slicer,
    };
    path.map(expand_home).transpose()
}

fn resolve_root(override_root: Option<PathBuf>) -> Result<PathBuf> {
    let mut root = override_root.unwrap_or_default();
    if root.as_os_str().is_empty() {
        root = config()?.root;
    }
    if root.as_os_str().is_empty() {
        root = home()?.join("Forge3D");
    }
    Ok(std::path::absolute(expand_home(root)?)?)
}

// Resolve relative paths before entering the workspace. Never create a
// workspace or a library as a side effect of starting a read-only service.
fn serve(root: PathBuf, port: Option<u16>, json: bool) -> Result<()> {
    if let Err(err) = env::set_current_dir(home()?.join("Forge3D"))
        && err.kind() != io::ErrorKind::NotFound
    {
        return Err(err.into());
    }
    let runtime = tokio::runtime::Runtime::new()?;
    match port {
        Some(port) => runtime.block_on(server::serve(root, port, json)),
        None => runtime.block_on(mcp::serve(root)),
    }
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

pub(crate) fn server_banner(library: &Library, addr: std::net::SocketAddr, json: bool) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let url = format!("http://{addr}/");
    let models = library.models.len();
    let projects = library
        .models
        .iter()
        .flat_map(|m| &m.files)
        .filter(|f| f.project())
        .count();
    if json {
        return serde_json::json!({
            "event": "ready", "version": version, "url": url, "root": library.root,
            "indexed": library.indexed, "models": models, "projects": projects
        })
        .to_string();
    }

    let mode = if library.indexed {
        format!(
            "Indexed (auto-refresh every {}s)",
            server::REFRESH_INTERVAL.as_secs()
        )
    } else {
        "Read-only preview. Select \"Build index\" in the web app to edit.".into()
    };
    let bold = Style::new().bold();
    let green = AnsiColor::Green.on_default();
    let link = AnsiColor::Cyan.on_default().bold();
    let root = &library.root;
    let counts = totals(models, projects);
    format!(
        "
  {bold}Forge3D v{version}{bold:#} is {green}ready{green:#}

  Web UI    {link}{url}{link:#}
  Library   {root}
  Contents  {counts}
  Mode      {mode}

  Press {bold}Ctrl+C{bold:#} to stop.
"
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
        Command::Serve { port } => serve(root, Some(port), json),
        Command::Mcp => serve(root, None, json),
        Command::Agent(AgentCommand::Init { dry_run, force }) => {
            let report = if dry_run {
                agent::preview(&root, force)?
            } else {
                agent::init(&root, None, force)?
            };
            output(&report, json)
        }
        Command::Library(cmd) => match cmd {
            LibraryCommand::Scan { dry_run } => summary(&scan::scan(&root, !dry_run)?, json),
            LibraryCommand::Rebuild => summary(&scan::rebuild(&root)?, json),
        },
        Command::Model(cmd) => match cmd {
            ModelCommand::List(q) => summary(&crate::search(&root, q)?, json),
            ModelCommand::Get { number } => output(&crate::details(&root, &number)?, json),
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
