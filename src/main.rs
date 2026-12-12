use anyhow::{anyhow, bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use dm::{
    config::{tools::Tools, Providers},
    day, home, jobs,
    output::{JsonLines, PlainText, Sink},
    record::Record,
    request::{read_providers, Request, DEFAULT_AGENT},
    who::Who,
    Store,
};
use std::{
    io::{IsTerminal, Read},
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum Format {
    #[value(name = "stream-json")]
    StreamJson,
    #[value(name = "text")]
    Text,
}

fn sink_for(format: Format) -> Box<dyn Sink> {
    let stdout = std::io::stdout();
    match format {
        Format::StreamJson => Box::new(JsonLines(stdout)),
        Format::Text => Box::new(PlainText(stdout)),
    }
}

/// Answers a direct message straight away, keeps transcripts, summarises them, and lets the model recall them.
#[derive(Parser)]
#[command(name = "dm", version, args_conflicts_with_subcommands = true)]
struct Cli {
    /// Where dm keeps its data [default: $DM_HOME, else ~/.dm]
    #[arg(long, global = true, value_parser = path)]
    home: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
    #[command(flatten)]
    ask: Ask,
}

#[derive(Args)]
struct Ask {
    /// The message to answer. Given alone (`dm -p`), the request is read and the reply printed as plain text
    #[arg(short = 'p', long = "print", num_args = 0..=1, value_name = "MESSAGE")]
    print: Option<Option<String>>,
    /// The request JSON [default: stdin, unless -p gives the message]
    #[arg(long, value_parser = path)]
    request: Option<PathBuf>,
    /// stream-json: JSON lines; text: the reply alone [default: text with -p, else stream-json]
    #[arg(long, value_enum)]
    output_format: Option<Format>,
    /// The same as --output-format stream-json
    #[arg(long)]
    json: bool,
    /// <provider>/<model-id>
    #[arg(long)]
    model: Option<String>,
    #[arg(long)]
    agent: Option<String>,
    #[arg(long)]
    person: Option<String>,
    /// An IANA time zone [default: this machine's]
    #[arg(long)]
    time_zone: Option<String>,
    /// This is the account's default assistant: it says what it can do and meets a new person step by step
    /// [also on when $DM_ONBOARDING is 1 or true]
    #[arg(long)]
    onboarding: bool,
    /// The agent's instructions
    #[arg(long, conflicts_with = "system_file")]
    system: Option<String>,
    /// A file holding the agent's instructions
    #[arg(long, value_parser = path)]
    system_file: Option<PathBuf>,
    #[command(flatten)]
    providers: ProvidersArg,
    /// The tools, by name, when the request has none: a file or an http(s) address [default: <home>/tools.json, else
    /// remember alone]
    #[arg(long, value_name = "FILE_OR_URL")]
    tools: Option<String>,
    /// Leave compaction and summaries for `dm jobs` instead of running them before exit
    #[arg(long)]
    no_jobs: bool,
}

#[derive(Args)]
struct ProvidersArg {
    /// A providers file in msg's models.json shape [default: <home>/providers.json]
    #[arg(long = "providers", value_parser = path)]
    path: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// Run pending compaction and summaries
    Jobs {
        /// A request whose providers the summaries use
        #[arg(long, value_parser = path)]
        request: Option<PathBuf>,
        #[command(flatten)]
        providers: ProvidersArg,
    },
    /// Print a day's messages as JSON lines
    History {
        #[arg(long, default_value = DEFAULT_AGENT)]
        agent: String,
        #[arg(long)]
        person: Option<String>,
        /// YYYY-MM-DD [default: the day they last spoke on]
        #[arg(long)]
        day: Option<String>,
    },
    /// Add turns said elsewhere to a conversation's history, without running the model. Reads
    /// {"turns":[{"role":"user"|"assistant","content":"...","at":"<RFC 3339>"}],"model":"<provider>/<id>"} on stdin
    Record {
        #[arg(long, default_value = DEFAULT_AGENT)]
        agent: String,
        #[arg(long)]
        person: Option<String>,
        /// An IANA time zone [default: this machine's]
        #[arg(long)]
        time_zone: Option<String>,
    },
    /// Print what the default assistant's prompt adds for onboarding as this person's next reply stands, exactly as `dm`
    /// would put it in its own prompt
    Onboarding {
        #[arg(long, default_value = DEFAULT_AGENT)]
        agent: String,
        #[arg(long)]
        person: Option<String>,
        /// An IANA time zone [default: this machine's]
        #[arg(long)]
        time_zone: Option<String>,
    },
}

/// A path argument, with `~` expanded even when the shell did not.
fn path(raw: &str) -> Result<PathBuf, std::convert::Infallible> {
    Ok(home::expand(Path::new(raw)))
}

fn zone_of(name: Option<String>) -> Result<chrono_tz::Tz> {
    name.as_deref()
        .map_or_else(|| day::zone(&day::system_zone()), day::zone)
}

fn dm_home(given: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(dir) =
        given.or_else(|| std::env::var_os("DM_HOME").map(|dir| home::expand(dir.as_ref())))
    {
        return Ok(dir);
    }
    let user = home::user().ok_or_else(|| anyhow!("set --home, DM_HOME or HOME"))?;
    Ok(user.join(".dm"))
}

fn read_request(path: &Path) -> Result<Request> {
    Request::parse(
        &std::fs::read_to_string(path)
            .with_context(|| format!("could not read {}", path.display()))?,
    )
}

fn read_stdin() -> Result<Request> {
    if std::io::stdin().is_terminal() {
        bail!("give the message with -p '<message>', or a request JSON on stdin or with --request");
    }
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text)?;
    Request::parse(&text)
}

impl ProvidersArg {
    /// The file named, else the home's providers.json when there is one.
    fn load(&self, home: &Path) -> Result<Option<Providers>> {
        match &self.path {
            Some(path) => read_providers(path).map(Some),
            None => {
                let default = home.join("providers.json");
                if default.exists() {
                    read_providers(&default).map(Some)
                } else {
                    Ok(None)
                }
            }
        }
    }
}

impl Ask {
    fn format(&self) -> Format {
        match self.output_format {
            Some(format) => format,
            None if self.json => Format::StreamJson,
            None if self.print.is_some() => Format::Text,
            None => Format::StreamJson,
        }
    }

    /// The tools source when the request names none: `--tools`, else the home's tools.json when there is one.
    fn tools_source(&self, home: &Path) -> Option<String> {
        self.tools.clone().or_else(|| {
            let default = home.join("tools.json");
            default.exists().then(|| default.display().to_string())
        })
    }

    /// The request, with what the flags say over it.
    fn request(&self, home: &Path) -> Result<Request> {
        let message = self.print.clone().flatten();
        let mut request = match (&self.request, &message) {
            (Some(path), _) => read_request(path)?,
            (None, Some(_)) => Request::default(),
            (None, None) => read_stdin()?,
        };
        let set = |field: &mut Option<String>, value: &Option<String>| {
            if value.is_some() {
                field.clone_from(value);
            }
        };
        set(&mut request.message, &message);
        set(&mut request.model, &self.model);
        set(&mut request.agent, &self.agent);
        set(&mut request.person, &self.person);
        set(&mut request.time_zone, &self.time_zone);
        set(&mut request.system, &self.system);
        if self.onboarding || matches!(std::env::var("DM_ONBOARDING").as_deref(), Ok("1" | "true"))
        {
            request.onboarding = true;
        }
        if let Some(path) = &self.system_file {
            request.system = Some(
                std::fs::read_to_string(path)
                    .with_context(|| format!("could not read {}", path.display()))?,
            );
        }
        if request.providers.0.is_empty() {
            request.providers = self.providers.load(home)?.ok_or_else(|| {
                anyhow!(
                    "no providers: put them in the request, pass --providers <file>, or write {}",
                    home.join("providers.json").display()
                )
            })?;
        }
        Ok(request)
    }
}

async fn run(cli: Cli, home: PathBuf) -> Result<()> {
    let http = reqwest::Client::new();
    match cli.command {
        None => {
            let ask = cli.ask;
            let mut request = ask.request(&home)?;
            if let (None, Some(source)) = (&request.tools, ask.tools_source(&home)) {
                request.tools = Some(Tools::load(&source, &http).await?);
            }
            let store = Store::open(&home)?;
            dm::respond(&store, &http, &request, sink_for(ask.format()).as_mut()).await?;
            if !ask.no_jobs {
                jobs::run_due(&store, Some(&request.providers), &http).await?;
            }
        }
        Some(Command::Jobs { request, providers }) => {
            let providers = match request {
                Some(path) => Some(read_request(&path)?.providers),
                None => providers.load(&home)?,
            };
            let store = Store::open(&home)?;
            let ran = jobs::run_due(&store, providers.as_ref(), &http).await?;
            println!("{}", serde_json::to_string(&ran)?);
        }
        Some(Command::History { agent, person, day }) => {
            let who = Who::new(&agent, person.as_deref())?;
            let store = Store::open(&home)?;
            let day = match day {
                Some(day) if day::is_day(&day) => day,
                Some(day) => bail!("`{day}` is not a day: give YYYY-MM-DD"),
                None => match store.last_day(&who)? {
                    Some(day) => day,
                    None => return Ok(()),
                },
            };
            for message in store.messages(&who, &day, true)? {
                println!("{}", serde_json::to_string(&message)?);
            }
        }
        Some(Command::Record {
            agent,
            person,
            time_zone,
        }) => {
            let who = Who::new(&agent, person.as_deref())?;
            if std::io::stdin().is_terminal() {
                bail!("give the record JSON on stdin");
            }
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text)?;
            let record = Record::parse(&text)?;
            let store = Store::open(&home)?;
            let recorded = dm::record::record(&store, &who, zone_of(time_zone)?, &record)?;
            println!("{}", serde_json::json!({ "recorded": recorded }));
        }
        Some(Command::Onboarding {
            agent,
            person,
            time_zone,
        }) => {
            let who = Who::new(&agent, person.as_deref())?;
            let store = Store::open(&home)?;
            println!(
                "{}",
                dm::onboarding_text(&store, &who, zone_of(time_zone)?)?
            );
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let mut cli = Cli::parse();
    let home = match dm_home(cli.home.take()) {
        Ok(home) => home,
        Err(err) => {
            eprintln!("dm: {err}");
            return ExitCode::FAILURE;
        }
    };
    // Key commands can name files in dm's home as `$DM_HOME`, however the home was given.
    std::env::set_var("DM_HOME", &home);
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            eprintln!("dm: {err}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(run(cli, home)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("dm: {err:#}");
            ExitCode::FAILURE
        }
    }
}
