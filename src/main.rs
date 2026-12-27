//! heisenbug: practise debugging production incidents.

mod ai;
mod case;
mod config;
mod game;
mod store;
mod tui;

use std::{path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};

use case::{Difficulty, Filter};

#[derive(Parser)]
#[command(version, about = "Practise debugging production incidents")]
struct Cli {
    /// Folder holding `cases/` and `prompts/`
    #[arg(long, global = true, env = "HEISENBUG_HOME")]
    home: Option<PathBuf>,
    /// AI model for this run, as vendor/model
    #[arg(long, global = true, env = "HEISENBUG_MODEL")]
    model: Option<String>,
    /// No clock pressure or interruptions
    #[arg(long, global = true)]
    calm: bool,
    #[command(flatten)]
    filter: FilterArgs,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Args)]
struct FilterArgs {
    /// Only cases with this tag. Repeat to allow several
    #[arg(short, long, global = true)]
    tag: Vec<String>,
    #[arg(short, long, global = true)]
    category: Option<String>,
    #[arg(short, long, global = true)]
    difficulty: Option<Difficulty>,
}

#[derive(Subcommand)]
enum Command {
    /// Open one case directly
    Play { id: String },
    /// List cases
    List,
    /// List tags
    Tags,
    /// Check every case file
    Validate,
    /// Check that the configured AI model answers
    Doctor,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let home = home(cli.home);
    let cases = case::load_all(&home.join("cases"))?;
    let filter = Filter {
        category: cli.filter.category.map(|c| c.to_lowercase()),
        difficulty: cli.filter.difficulty,
        tags: cli.filter.tag.iter().map(|t| t.to_lowercase()).collect(),
        ..Filter::default()
    };
    if let Some(tag) = filter
        .tags
        .iter()
        .find(|t| !cases.iter().any(|c| c.tags.contains(t)))
    {
        anyhow::bail!("no case has the tag `{tag}`; try `heisenbug tags`");
    }
    if let Some(category) = &filter.category {
        let known = case::categories(&cases);
        if !known.contains(category) {
            anyhow::bail!("no category `{category}`; there is {}", known.join(", "));
        }
    }
    let mut config = config::Config::load()?;
    if let Some(model) = cli.model {
        config.model = model;
    }
    let prompts = ai::Prompts::load(&home.join("prompts"))?;

    match cli.command {
        Some(Command::List) => {
            for c in cases.iter().filter(|c| filter.matches(c)) {
                println!(
                    "{:<7} {:<11} {:<30} {}  [{}]",
                    c.difficulty,
                    c.category,
                    c.id,
                    c.title,
                    c.tags.join(", ")
                );
            }
        }
        Some(Command::Tags) => {
            for (tag, count) in case::tag_counts(&cases) {
                println!("{count:>4}  {tag}");
            }
        }
        Some(Command::Validate) => println!("{} cases, all valid", cases.len()),
        Some(Command::Doctor) => {
            let brain = ai::Brain::connect(&config, Arc::new(prompts))?;
            tokio::runtime::Runtime::new()?.block_on(brain.ping())?;
            println!("{} answered. You're ready to play.", config.model);
        }
        command => {
            let runtime = tokio::runtime::Runtime::new()?;
            let data = match std::env::var_os("HEISENBUG_DB") {
                Some(path) => path.into(),
                None => dirs::data_dir()
                    .context("no data directory on this system")?
                    .join("heisenbug")
                    .join("history.db"),
            };
            let store = store::Store::open(&data)?;
            let mut app = tui::App::new(
                cases,
                store,
                config,
                prompts,
                runtime.handle().clone(),
                filter,
                cli.calm,
            )?;
            if let Some(Command::Play { id }) = command {
                app.open(&id)?;
            }
            app.run()?;
            // Do not wait for a model call the player walked away from.
            runtime.shutdown_background();
        }
    }
    Ok(())
}

/// The given folder, else the current one if it looks right, else the source tree.
fn home(given: Option<PathBuf>) -> PathBuf {
    given.unwrap_or_else(|| {
        let here = PathBuf::from(".");
        if here.join("cases").is_dir() && here.join("prompts").is_dir() {
            here
        } else {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        }
    })
}
