use crate::{
    AppError, ForkRequest, Library, Patch, Result, SearchInput, actions, import, mcp, scan, server,
};
use clap::{CommandFactory, Parser, Subcommand, error::ErrorKind};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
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
    #[arg(long, global = true, value_name = "DIRECTORY")]
    root: Option<PathBuf>,
    /// Print compact JSON instead of a summary or indented JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Serve the web app on 127.0.0.1.
    Serve {
        #[arg(long, default_value_t = 7331)]
        port: u16,
    },
    /// Run the MCP server over stdio.
    Mcp,
    /// Scan the library, rebuild its index or import an Org list.
    #[command(subcommand)]
    Library(LibraryCommand),
    /// List, inspect, edit or import models.
    #[command(subcommand)]
    Model(ModelCommand),
    /// Fork a project, open a working copy or reveal files in Finder.
    #[command(subcommand)]
    File(FileCommand),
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
    /// Preview missing model names and source links from the Org list.
    ImportOrg {
        /// Write missing fields to model.yaml.
        #[arg(long, conflicts_with = "dry_run")]
        apply: bool,
        #[arg(long)]
        dry_run: bool,
    },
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
        #[arg(required = true, value_name = "ORIGINAL.3mf")]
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
        #[arg(long, default_value = "none")]
        after: String,
    },
    /// Open the specified or preferred working file in Bambu Studio.
    Open {
        number: String,
        #[arg(long, default_value = "")]
        path: String,
    },
    /// Reveal the specified file or the model folder in Finder.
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
}

fn home() -> Result<PathBuf> {
    env::var_os("HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| AppError::new("INVALID_CONFIG", "HOME is not set.", "未设置 HOME"))
}

fn resolve_root(override_root: Option<PathBuf>) -> Result<PathBuf> {
    let mut root = override_root.unwrap_or_default();
    if root.as_os_str().is_empty() {
        let path = home()?.join(".config/forge3d/config.yaml");
        match fs::read(&path) {
            Ok(data) => {
                root = serde_yaml::from_slice::<Option<Config>>(&data)
                    .map_err(|err| {
                        AppError::new(
                            "INVALID_CONFIG",
                            format!("Could not read configuration {}. {err}", path.display()),
                            format!("无法读取配置文件 {}。{err}", path.display()),
                        )
                    })?
                    .unwrap_or_default()
                    .root;
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
    }
    if root.as_os_str().is_empty() {
        root = home()?.join("Forge3D");
    } else if let Ok(rest) = root.strip_prefix("~") {
        root = home()?.join(rest);
    }
    Ok(std::path::absolute(root)?)
}

// Resolve relative paths before entering the workspace. Never create a
// workspace or a library as a side effect of starting a read-only service.
fn serve(root: PathBuf, port: Option<u16>) -> Result<()> {
    if let Err(err) = env::set_current_dir(home()?.join("Forge3D"))
        && err.kind() != io::ErrorKind::NotFound
    {
        return Err(err.into());
    }
    let runtime = tokio::runtime::Runtime::new()?;
    match port {
        Some(port) => runtime.block_on(server::serve(root, port)),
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
    let plural = |count| if count == 1 { "" } else { "s" };
    let models = library.models.len();
    writeln!(
        out,
        "{models} model{}, {projects} project{}",
        plural(models),
        plural(projects)
    )?;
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

pub fn run() -> Result<()> {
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
            return Ok(());
        }
        Err(err) => {
            return Err(AppError::new(
                "INVALID_ARGUMENT",
                err.to_string().trim(),
                "",
            ));
        }
    };
    let Some(command) = cli.command else {
        Cli::command().print_help()?;
        return Ok(());
    };
    let root = resolve_root(cli.root)?;
    let json = cli.json;
    match command {
        Command::Serve { port } => serve(root, Some(port)),
        Command::Mcp => serve(root, None),
        Command::Library(cmd) => match cmd {
            LibraryCommand::Scan { dry_run } => summary(&scan::scan(&root, !dry_run)?, json),
            LibraryCommand::Rebuild => summary(&scan::rebuild(&root)?, json),
            LibraryCommand::ImportOrg { apply, .. } => {
                output(&import::import_org(&root, !apply)?, json)
            }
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
            } => output(
                &actions::fork(
                    &root,
                    &number,
                    ForkRequest {
                        source,
                        target,
                        after,
                    },
                )?,
                json,
            ),
            FileCommand::Open { number, path } => {
                output(&crate::launch_result(&root, &number, &path, "open")?, json)
            }
            FileCommand::Reveal { number, path } => output(
                &crate::launch_result(&root, &number, &path, "reveal")?,
                json,
            ),
        },
    }
}
