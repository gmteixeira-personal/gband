mod control;
mod remote;

use std::ffi::OsString;
use std::io::{IsTerminal, Read, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use clap::builder::NonEmptyStringValueParser;
use clap::error::ErrorKind;
use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use gband::channel;
use gband::completions::{self, Shell};
use gband::executable;
use gband::logging::{self, Role};
use gband::paths::{self, ServerName};
use gband_client::{
    Bare, ClientConfig, Configuration, Inside, Outcome, Report, SshTransport, Transport,
    UnixTransport,
};
use gband_core::geometry::Size;
use gband_core::layout::WindowId;
use gband_lua::{Config, ConfigError, LoadOptions, Locations, Side};
use gband_protocol::test;
use gband_protocol::{Operation, ServerMessage, SessionName, Target, Value};
use gband_server::{INITIAL_AREA, SUN_PATH_MAX, Scripting, ServerConfig, TestChannel};
use remote::{Destination, Host};
use tokio::sync::watch;

const PASTE_IMAGE_LIMIT: u64 = 30 * 1024 * 1024;

#[derive(Parser)]
#[command(
    version,
    about = "A scrolling terminal multiplexer",
    disable_help_subcommand = true
)]
struct Cli {
    #[command(flatten)]
    selection: Selection,
    #[arg(
        short = 's',
        long = "session",
        value_name = "NAME",
        global = true,
        help = "Select the session named NAME [default: default]"
    )]
    session: Option<SessionName>,
    #[arg(
        short = 'r',
        long = "remote",
        value_name = "DESTINATION",
        global = true,
        help = "Address a server on DESTINATION through ssh"
    )]
    remote: Option<Destination>,
    #[arg(
        long = "remote-gband",
        value_name = "COMMAND",
        global = true,
        value_parser = NonEmptyStringValueParser::new(),
        help = "Run COMMAND as gband on the remote host [default: gband]"
    )]
    remote_gband: Option<String>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Args)]
struct Selection {
    #[arg(
        short = 'S',
        long = "server",
        value_name = "NAME",
        global = true,
        help = "Address the server named NAME"
    )]
    server: Option<ServerName>,
    #[arg(
        short = 'p',
        long = "socket",
        value_name = "PATH",
        global = true,
        help = "Address the server listening on PATH"
    )]
    socket: Option<PathBuf>,
}

impl Selection {
    fn resolve(&self, runtime_dir: &Path) -> Result<PathBuf> {
        let socket = paths::resolve_socket(
            self.socket.as_deref(),
            self.server.as_ref(),
            std::env::var_os("GBAND"),
            runtime_dir,
        )?;
        if socket.as_os_str().len() > SUN_PATH_MAX {
            bail!(
                "socket path {} is longer than the {SUN_PATH_MAX} bytes a Unix socket allows",
                socket.display()
            );
        }
        Ok(socket)
    }

    fn kill_command(&self, remote: Option<&Destination>) -> String {
        let remote = remote.map_or_else(String::new, |destination| format!("-r {destination} "));
        match (&self.server, &self.socket) {
            (Some(name), _) => format!("gband {remote}-S {} kill-server", name.as_str()),
            (None, Some(socket)) => format!("gband {remote}-p {} kill-server", socket.display()),
            (None, None) => format!("gband {remote}kill-server"),
        }
    }

    fn words(&self) -> Vec<OsString> {
        match (&self.server, &self.socket) {
            (Some(name), _) => vec!["-S".into(), name.as_str().into()],
            (None, Some(socket)) => vec!["-p".into(), socket.into()],
            (None, None) => Vec::new(),
        }
    }
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Run the server that hosts the windows")]
    Server {
        #[arg(
            long,
            value_name = "COLSxROWS",
            value_parser = parse_area,
            help = "Start the session at this screen area [default: 80x24]"
        )]
        size: Option<Size>,
    },
    #[command(
        about = "Attach a client to a session, starting a server if needed; runs when no command is given"
    )]
    Attach(AttachArgs),
    #[command(about = "List the sessions of the running server")]
    ListSessions,
    #[command(about = "End a session and its windows")]
    KillSession,
    #[command(about = "Stop the running server and every session")]
    KillServer,
    #[command(about = "Reload the configuration of the server and of the session's clients")]
    Reload(Output),
    #[command(about = "Print the configuration errors of the server and of the session's clients")]
    Errors(Output),
    #[command(about = "Run a Lua chunk in a client of the session, or in the server")]
    Eval(EvalArgs),
    #[command(about = "Run a command in a client of the session, or a server command")]
    Cmd(CmdArgs),
    #[command(about = "Print each event of the session as one JSON line")]
    Events,
    #[command(
        about = "Paste the image on standard input into a window of the session as a file path"
    )]
    PasteImage(PasteImageArgs),
    #[command(about = "Print the completion script for SHELL")]
    Completions {
        #[arg(value_name = "SHELL")]
        shell: Shell,
    },
    #[command(about = "Install the completion script where SHELL loads it")]
    InstallCompletions {
        #[arg(value_name = "SHELL")]
        shell: Shell,
    },
    #[command(about = "Run Lua test files against real gband clients and servers")]
    Test(TestArgs),
    #[command(hide = true)]
    Relay {
        #[arg(long, value_name = "COLSxROWS", value_parser = parse_area)]
        size: Option<Size>,
        #[arg(long = "no-start")]
        no_start: bool,
    },
}

#[derive(Args, Default)]
struct AttachArgs {
    #[arg(
        long,
        help = "Show one window over the whole terminal and pass it every key; start no server"
    )]
    bare: bool,
    #[arg(
        long,
        value_name = "N",
        requires = "bare",
        value_parser = clap::value_parser!(u32).range(1..),
        help = "Show the window numbered N [default: the focused window]"
    )]
    window: Option<u32>,
}

#[derive(Args)]
struct PasteImageArgs {
    #[arg(
        long,
        value_name = "N",
        value_parser = clap::value_parser!(u32).range(1..),
        help = "Paste into the window numbered N"
    )]
    window: u32,
    #[arg(
        long,
        value_name = "TYPE",
        value_parser = NonEmptyStringValueParser::new(),
        help = "The image's MIME type, such as image/png"
    )]
    mime: String,
}

#[derive(Args)]
struct Output {
    #[arg(long, help = "Print one JSON document instead of text")]
    json: bool,
}

#[derive(Args)]
struct Place {
    #[arg(
        long = "on-server",
        conflicts_with = "client",
        help = "Run in the server instead of a client"
    )]
    on_server: bool,
    #[arg(
        long,
        value_name = "N",
        help = "Run in the client numbered N [default: the client typed in last]"
    )]
    client: Option<u64>,
}

impl Place {
    fn target(&self) -> Target {
        match (self.on_server, self.client) {
            (true, _) => Target::Server,
            (false, Some(client)) => Target::Client(client),
            (false, None) => Target::Chosen,
        }
    }

    fn missing(&self, session: &SessionName) -> String {
        match self.client {
            Some(client) => format!("no client {client} is attached to session {session}"),
            None => format!("session {session} has no client"),
        }
    }
}

#[derive(Args)]
struct EvalArgs {
    #[command(flatten)]
    output: Output,
    #[command(flatten)]
    place: Place,
    #[arg(
        value_name = "SOURCE",
        help = "The Lua chunk to run, or - to read it from standard input"
    )]
    source: String,
    #[arg(
        value_name = "ARG",
        trailing_var_arg = true,
        allow_hyphen_values = true,
        help = "Strings passed to the chunk as ..."
    )]
    args: Vec<String>,
}

#[derive(Args)]
struct CmdArgs {
    #[command(flatten)]
    output: Output,
    #[command(flatten)]
    place: Place,
    #[arg(value_name = "NAME", help = "The command's full name")]
    name: String,
    #[arg(
        value_name = "ARGS",
        value_parser = parse_json,
        help = "The command's arguments as JSON [default: {}]"
    )]
    args: Option<serde_json::Value>,
}

#[derive(Args)]
struct TestArgs {
    #[arg(
        value_name = "FILE",
        help = "Run these test files, or - to read one from standard input [default: tests/**/*_spec.lua]"
    )]
    files: Vec<PathBuf>,
    #[arg(long, help = "Write every screenshot reference the run compares")]
    update: bool,
    #[arg(long, help = "Print every screenshot the run takes")]
    show: bool,
    #[arg(
        long,
        value_name = "PATTERN",
        help = "Run only the cases whose name holds PATTERN"
    )]
    filter: Option<String>,
    #[arg(
        long = "plugin",
        value_name = "PATH",
        help = "Install the plugin at PATH in every case"
    )]
    plugins: Vec<PathBuf>,
}

impl Command {
    fn role(&self) -> Option<Role> {
        match self {
            Command::Server { .. } => Some(Role::Server),
            Command::Attach(_)
            | Command::ListSessions
            | Command::KillSession
            | Command::KillServer
            | Command::Reload(_)
            | Command::Errors(_)
            | Command::Eval(_)
            | Command::Cmd(_)
            | Command::Events
            | Command::PasteImage(_)
            | Command::Relay { .. } => Some(Role::Client),
            Command::Completions { .. } | Command::InstallCompletions { .. } | Command::Test(_) => {
                None
            }
        }
    }

    fn ignores_session(&self) -> Option<&'static str> {
        match self {
            Command::ListSessions => Some("list-sessions"),
            Command::KillServer => Some("kill-server"),
            Command::Server { .. }
            | Command::Attach(_)
            | Command::KillSession
            | Command::Reload(_)
            | Command::Errors(_)
            | Command::Eval(_)
            | Command::Cmd(_)
            | Command::Events
            | Command::PasteImage(_)
            | Command::Completions { .. }
            | Command::InstallCompletions { .. }
            | Command::Test(_)
            | Command::Relay { .. } => None,
        }
    }

    fn is_standalone(&self) -> Option<&'static str> {
        match self {
            Command::Completions { .. } => Some("completions"),
            Command::InstallCompletions { .. } => Some("install-completions"),
            Command::Test(_) => Some("test"),
            Command::Server { .. }
            | Command::Attach(_)
            | Command::ListSessions
            | Command::KillSession
            | Command::KillServer
            | Command::Reload(_)
            | Command::Errors(_)
            | Command::Eval(_)
            | Command::Cmd(_)
            | Command::Events
            | Command::PasteImage(_)
            | Command::Relay { .. } => None,
        }
    }

    fn refuses_remote(&self) -> Option<&'static str> {
        match self {
            Command::Server { .. } => Some("server"),
            Command::Relay { .. } => Some("relay"),
            Command::Test(_) => Some("test"),
            Command::Completions { .. } => Some("completions"),
            Command::InstallCompletions { .. } => Some("install-completions"),
            Command::Attach(_)
            | Command::ListSessions
            | Command::KillSession
            | Command::KillServer
            | Command::Reload(_)
            | Command::Errors(_)
            | Command::Eval(_)
            | Command::Cmd(_)
            | Command::Events
            | Command::PasteImage(_) => None,
        }
    }

    fn reads_stdin(&self) -> bool {
        matches!(self, Command::PasteImage(_))
            || matches!(self, Command::Eval(args) if args.source == "-")
    }

    fn follows_the_window(&self) -> bool {
        matches!(
            self,
            Command::Reload(_)
                | Command::Errors(_)
                | Command::Eval(_)
                | Command::Cmd(_)
                | Command::Events
                | Command::PasteImage(_)
        )
    }
}

fn main() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().collect();
    let matches = Cli::command().get_matches_from(&arguments);
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    let command = cli
        .command
        .unwrap_or_else(|| Command::Attach(AttachArgs::default()));
    if cli.remote_gband.is_some() && cli.remote.is_none() {
        Cli::command()
            .error(
                ErrorKind::MissingRequiredArgument,
                "the argument '--remote-gband <COMMAND>' requires '--remote <DESTINATION>'",
            )
            .exit();
    }
    if cli.remote.is_some()
        && let Some(subcommand) = command.refuses_remote()
    {
        Cli::command()
            .error(
                ErrorKind::ArgumentConflict,
                format!("the option '-r' does not apply to '{subcommand}'"),
            )
            .exit();
    }
    if cli.selection.server.is_some() && cli.selection.socket.is_some() {
        Cli::command()
            .error(
                ErrorKind::ArgumentConflict,
                "the argument '--server <NAME>' cannot be used with '--socket <PATH>'",
            )
            .exit();
    }
    if cli.session.is_some()
        && let Some(subcommand) = command.ignores_session()
    {
        Cli::command()
            .error(
                ErrorKind::ArgumentConflict,
                format!(
                    "the option '-s' does not apply to '{subcommand}', which selects no session"
                ),
            )
            .exit();
    }
    if let Some(subcommand) = command.is_standalone() {
        let flag = [
            (cli.session.is_some(), "-s"),
            (cli.selection.server.is_some(), "-S"),
            (cli.selection.socket.is_some(), "-p"),
        ]
        .into_iter()
        .find_map(|(set, flag)| set.then_some(flag));
        if let Some(flag) = flag {
            Cli::command()
                .error(
                    ErrorKind::ArgumentConflict,
                    format!(
                        "the option '{flag}' does not apply to '{subcommand}', which addresses no \
                         server"
                    ),
                )
                .exit();
        }
    }
    let Some(role) = command.role() else {
        return standalone(command).unwrap_or_else(|error| {
            eprintln!("gband: {error:#}");
            ExitCode::FAILURE
        });
    };
    let _guard = match logging::init(role) {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("gband: {error:#}");
            return ExitCode::FAILURE;
        }
    };

    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        pid = std::process::id(),
        "{} started",
        role.as_str()
    );
    if let Some(destination) = cli.remote {
        let _span = tracing::error_span!("gband", remote = %destination).entered();
        let host = Host {
            destination,
            gband: cli.remote_gband,
        };
        return finish(match command {
            Command::Attach(args) => {
                attach_remote(host, cli.session.unwrap_or_default(), &cli.selection, &args)
            }
            command => remote::forwarded(&arguments, &Cli::command())
                .and_then(|forwarded| host.run(&forwarded, command.reads_stdin())),
        });
    }
    let session = cli
        .session
        .or_else(|| command.follows_the_window().then(window_session).flatten())
        .unwrap_or_default();
    let runtime_dir = paths::runtime_dir();
    let socket = match cli.selection.resolve(&runtime_dir) {
        Ok(socket) => socket,
        Err(error) => return finish(Err(error)),
    };
    let _span = tracing::error_span!("gband", socket = %socket.display()).entered();
    finish(local(
        command,
        session,
        socket,
        &cli.selection,
        &runtime_dir,
    ))
}

fn finish(result: Result<ExitCode>) -> ExitCode {
    result.unwrap_or_else(|error| {
        tracing::error!("{error:#}");
        eprintln!("gband: {error:#}");
        ExitCode::FAILURE
    })
}

fn local(
    command: Command,
    session: SessionName,
    socket: PathBuf,
    selection: &Selection,
    runtime_dir: &Path,
) -> Result<ExitCode> {
    match command {
        Command::Server { size } => server(socket, session, size, runtime_dir),
        Command::Attach(args) => attach(socket, session, selection, &args),
        Command::ListSessions => list_sessions(socket, selection),
        Command::KillSession => kill_session(socket, session, selection),
        Command::KillServer => kill_server(&socket),
        Command::Reload(output) => {
            let remote = Remote::new(socket, session, selection);
            remote.run(Target::All, Operation::Reload, |entries| {
                control::reload(entries, output.json)
            })
        }
        Command::Errors(output) => {
            let remote = Remote::new(socket, session, selection);
            remote.run(Target::All, Operation::Errors, |entries| {
                control::errors(entries, output.json)
            })
        }
        Command::Eval(args) => eval(Remote::new(socket, session, selection), args),
        Command::Cmd(args) => cmd(Remote::new(socket, session, selection), args),
        Command::Events => events(socket, session, selection),
        Command::PasteImage(args) => paste_image(socket, session, selection, args),
        Command::Relay { size, no_start } => relay(socket, session, size, no_start),
        Command::Completions { .. } | Command::InstallCompletions { .. } | Command::Test(_) => {
            unreachable!("standalone subcommands return before logging starts")
        }
    }
}

fn standalone(command: Command) -> Result<ExitCode> {
    match command {
        Command::Completions { shell } => print_completions(shell),
        Command::InstallCompletions { shell } => install_completions(shell),
        Command::Test(args) => test(args),
        _ => unreachable!("only standalone subcommands have no role"),
    }
}

fn test(args: TestArgs) -> Result<ExitCode> {
    let options = gband_harness::runner::Options {
        executable: std::env::current_exe().context("cannot locate the gband executable")?,
        files: args.files,
        update: args.update,
        show: args.show,
        filter: args.filter,
        plugins: args.plugins,
    };
    Ok(ExitCode::from(gband_harness::runner::run(options)))
}

fn print_completions(shell: Shell) -> Result<ExitCode> {
    let mut script = Vec::new();
    completions::generate(shell, &mut Cli::command(), &mut script);
    std::io::stdout()
        .write_all(&script)
        .context("cannot write the completion script to standard output")?;
    Ok(ExitCode::SUCCESS)
}

fn install_completions(shell: Shell) -> Result<ExitCode> {
    let path = completions::install_path(shell, |name| std::env::var_os(name))?;
    completions::install(shell, &mut Cli::command(), &path)?;
    println!("{}", path.display());
    if shell == Shell::Zsh
        && let Some(directory) = path.parent()
    {
        println!(
            "add fpath=({} $fpath) to ~/.zshrc before compinit runs",
            directory.display()
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn parse_json(text: &str) -> Result<serde_json::Value, String> {
    serde_json::from_str(text).map_err(|error| format!("`{text}` is not JSON: {error}"))
}

fn window_session() -> Option<SessionName> {
    std::env::var("GBAND_SESSION").ok()?.parse().ok()
}

fn parse_area(text: &str) -> Result<Size, String> {
    let invalid = || format!("`{text}` is not a size of the form COLSxROWS with both above 0");
    let (cols, rows) = text.split_once('x').ok_or_else(invalid)?;
    let cols: u16 = cols.parse().map_err(|_| invalid())?;
    let rows: u16 = rows.parse().map_err(|_| invalid())?;
    if cols == 0 || rows == 0 {
        return Err(invalid());
    }
    Ok(Size::new(cols, rows))
}

fn server(
    socket: PathBuf,
    session: SessionName,
    size: Option<Size>,
    runtime_dir: &Path,
) -> Result<ExitCode> {
    match socket.parent() {
        Some(parent) if parent == runtime_dir => paths::prepare(runtime_dir)?,
        Some(parent) if !parent.is_dir() => {
            bail!("socket directory {} does not exist", parent.display())
        }
        _ => {}
    }
    let joined = channel::requested()
        .map(|path| channel::join(&path, test::Role::Server))
        .transpose()?;
    let loaded = configuration(Side::Server);
    let (options_tx, options) = watch::channel(loaded.config.options.layout.clone());
    let clipboard_image_dir = loaded.config.options.clipboard_image_dir.clone();
    let locations = loaded.locations.clone();
    let loader: gband_server::Loader = Arc::new(move || {
        let result = reload(locations.as_ref(), Side::Server);
        if let Ok(config) = &result {
            options_tx.send_replace(config.options.layout.clone());
        }
        result
    });
    let (scripting, reloader) = Scripting::new(loaded.config, loaded.error);
    let scripting = scripting.with_loader(Arc::clone(&loader));
    let channel = joined.map(|stream| TestChannel { stream });
    let _watcher = loaded
        .locations
        .map(|locations| gband_lua::watch(locations.config, move || reloader.reload(loader())));
    let config = ServerConfig {
        socket,
        session,
        program: vec![gband_server::user_shell()],
        cwd: std::env::current_dir().context("cannot read the current directory")?,
        area: size.unwrap_or(INITIAL_AREA),
        executable: executable::identity().context("cannot identify the gband executable")?,
        options,
        clipboard_image_dir,
        scripting: Some(scripting),
        channel,
    };
    tokio::runtime::Runtime::new()
        .context("cannot start the async runtime")?
        .block_on(gband_server::run(config))?;
    Ok(ExitCode::SUCCESS)
}

fn reload(locations: Option<&Locations>, side: Side) -> Result<Config, ConfigError> {
    match locations {
        Some(locations) => gband_lua::load(locations, side, &LoadOptions::default()),
        None => Ok(gband_lua::defaults(side)),
    }
}

struct Loaded {
    config: Config,
    error: Option<ConfigError>,
    locations: Option<Locations>,
}

fn log_errors(loaded: &Loaded) {
    for error in loaded.error.iter().chain(&loaded.config.errors) {
        tracing::warn!("configuration error: {error}");
    }
}

fn configuration(side: Side) -> Loaded {
    let Some(locations) = Locations::from_env() else {
        tracing::info!("no configuration directory, using the defaults");
        return Loaded {
            config: gband_lua::defaults(side),
            error: None,
            locations: None,
        };
    };
    if let Err(error) = gband_lua::prepare(&locations.config) {
        tracing::warn!(
            "cannot prepare the configuration directory {}: {error}",
            locations.config.display()
        );
    }
    let options = LoadOptions::default();
    let (config, error) = match gband_lua::load(&locations, side, &options) {
        Ok(config) => (config, None),
        Err(error) => {
            let config =
                gband_lua::load_defaults(&locations, side, &options).unwrap_or_else(|error| {
                    tracing::warn!("configuration error: {error}");
                    gband_lua::defaults(side)
                });
            (config, Some(error))
        }
    };
    Loaded {
        config,
        error,
        locations: Some(locations),
    }
}

fn client(
    socket: PathBuf,
    session: SessionName,
    selection: &Selection,
    attaching: bool,
) -> Result<(ClientConfig, UnixTransport)> {
    let transport = UnixTransport {
        socket,
        executable_path: std::env::current_exe().context("cannot locate the gband executable")?,
        session: session.clone(),
        start_server: attaching,
        log_dir: logging::log_directory()?,
    };
    let config = ClientConfig {
        session,
        identity: executable::identity().context("cannot identify the gband executable")?,
        replace_mismatched: attaching && cfg!(debug_assertions),
        kill_command: selection.kill_command(None),
    };
    Ok((config, transport))
}

fn attach(
    socket: PathBuf,
    session: SessionName,
    selection: &Selection,
    args: &AttachArgs,
) -> Result<ExitCode> {
    let inside = std::env::var_os("GBAND").is_some_and(|window| Path::new(&window) == socket);
    if args.bare {
        require_terminal()?;
        let (config, transport) = client(socket, session, selection, false)?;
        let bare = Bare {
            window: args.window.map(WindowId),
            inside: inside.then(inside_window).flatten(),
        };
        return run_bare(config, transport, bare);
    }
    if inside {
        bail!(
            "already inside a gband window of the server on {}; attaching here would feed the \
             session into itself",
            socket.display()
        );
    }
    require_terminal()?;
    let (config, transport) = client(socket, session, selection, true)?;
    run_client(config, transport)
}

fn inside_window() -> Option<Inside> {
    Some(Inside {
        session: window_session()?,
        window: WindowId(std::env::var("GBAND_WINDOW").ok()?.parse().ok()?),
    })
}

fn attach_remote(
    host: Host,
    session: SessionName,
    selection: &Selection,
    args: &AttachArgs,
) -> Result<ExitCode> {
    require_terminal()?;
    let config = ClientConfig {
        session: session.clone(),
        identity: executable::identity().context("cannot identify the gband executable")?,
        replace_mismatched: false,
        kill_command: selection.kill_command(Some(&host.destination)),
    };
    let words = selection.words();
    let gband = host.gband().to_owned();
    let destination = host.destination.to_string();
    let bare = args.bare;
    let relayed = session.clone();
    let transport = SshTransport::new(
        destination.into(),
        gband,
        Box::new(move |size| host.relay_command(&words, &relayed, size, bare)),
    );
    if bare {
        let bare = Bare {
            window: args.window.map(WindowId),
            inside: None,
        };
        return run_bare(config, transport, bare);
    }
    run_client(config, transport)
}

fn require_terminal() -> Result<()> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        bail!("gband attach needs a terminal on standard input and standard output");
    }
    Ok(())
}

fn run_client(config: ClientConfig, transport: impl Transport) -> Result<ExitCode> {
    let joined = channel::requested()
        .map(|path| channel::join(&path, test::Role::Client))
        .transpose()?;
    let kill_command = config.kill_command.clone();
    let loaded = configuration(Side::Client);
    log_errors(&loaded);
    let channel = joined.map(|stream| gband_client::TestChannel { stream });
    let locations = loaded.locations.clone();
    let loader: gband_client::Loader = Arc::new(move || reload(locations.as_ref(), Side::Client));
    let (reloads_tx, reloads) = tokio::sync::mpsc::unbounded_channel();
    let _watcher = loaded.locations.map(|locations| {
        let loader = Arc::clone(&loader);
        gband_lua::watch(locations.config, move || {
            let _ = reloads_tx.send(loader());
        })
    });
    let configuration = Configuration {
        config: loaded.config,
        error: loaded.error,
        loader,
        reloads,
        channel,
    };
    let report = gband_client::run(config, transport, configuration)?;
    Ok(print_report(report, &kill_command))
}

fn run_bare(config: ClientConfig, transport: impl Transport, bare: Bare) -> Result<ExitCode> {
    let kill_command = config.kill_command.clone();
    let report = gband_client::run_bare(config, transport, bare)?;
    Ok(print_report(report, &kill_command))
}

fn print_report(report: Report, kill_command: &str) -> ExitCode {
    let (line, status) = match report.outcome {
        Outcome::Detached => ("[detached]", ExitCode::SUCCESS),
        Outcome::Exited => ("[exited]", ExitCode::SUCCESS),
        Outcome::LostServer => ("[lost server]", ExitCode::FAILURE),
    };
    println!("{line}");
    if report.stale_server {
        eprintln!(
            "gband: the server runs a different gband build; stop it with {kill_command} and \
             attach again"
        );
    }
    status
}

fn relay(
    socket: PathBuf,
    session: SessionName,
    size: Option<Size>,
    no_start: bool,
) -> Result<ExitCode> {
    let transport = UnixTransport {
        socket,
        executable_path: std::env::current_exe().context("cannot locate the gband executable")?,
        session,
        start_server: !no_start,
        log_dir: logging::log_directory()?,
    };
    gband_client::run_relay(transport, size.unwrap_or(INITIAL_AREA))?;
    Ok(ExitCode::SUCCESS)
}

fn list_sessions(socket: PathBuf, selection: &Selection) -> Result<ExitCode> {
    let (config, transport) = client(socket, SessionName::default(), selection, false)?;
    let mut listing = String::new();
    for session in gband_client::list_sessions(&config, &transport)? {
        listing.push_str(&format!(
            "{}\t{}\t{}\n",
            session.name, session.windows, session.clients
        ));
    }
    print!("{listing}");
    Ok(ExitCode::SUCCESS)
}

fn kill_session(socket: PathBuf, session: SessionName, selection: &Selection) -> Result<ExitCode> {
    let (config, transport) = client(socket, session, selection, false)?;
    gband_client::kill_session(&config, &transport)?;
    Ok(ExitCode::SUCCESS)
}

struct Remote<'a> {
    socket: PathBuf,
    session: SessionName,
    selection: &'a Selection,
}

impl<'a> Remote<'a> {
    fn new(socket: PathBuf, session: SessionName, selection: &'a Selection) -> Self {
        Self {
            socket,
            session,
            selection,
        }
    }

    fn run(
        self,
        target: Target,
        operation: Operation,
        report: impl FnOnce(&[gband_protocol::Entry]) -> control::Report,
    ) -> Result<ExitCode> {
        let (config, transport) = client(self.socket, self.session, self.selection, false)?;
        let entries = gband_client::control(&config, &transport, target, operation)?;
        let report = report(&entries);
        std::io::stdout()
            .write_all(&report.stdout)
            .context("cannot write to standard output")?;
        if let Some(reason) = &report.stderr {
            tracing::warn!("{reason}");
            eprintln!("gband: {reason}");
        }
        Ok(if report.success {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        })
    }
}

fn eval(remote: Remote, args: EvalArgs) -> Result<ExitCode> {
    let source = if args.source == "-" {
        let mut source = String::new();
        std::io::stdin()
            .read_to_string(&mut source)
            .context("cannot read the chunk from standard input")?;
        source
    } else {
        args.source
    };
    let missing = args.place.missing(&remote.session);
    let operation = Operation::Eval {
        source,
        args: args.args.into_iter().map(Value::string).collect(),
    };
    remote.run(args.place.target(), operation, |entries| {
        control::eval(entries, &missing, args.output.json)
    })
}

fn cmd(remote: Remote, args: CmdArgs) -> Result<ExitCode> {
    let missing = args.place.missing(&remote.session);
    let operation = Operation::Command {
        name: args.name,
        args: args
            .args
            .as_ref()
            .map_or_else(|| Value::Table(Vec::new()), control::from_json),
    };
    remote.run(args.place.target(), operation, |entries| {
        control::cmd(entries, &missing, args.output.json)
    })
}

fn events(socket: PathBuf, session: SessionName, selection: &Selection) -> Result<ExitCode> {
    let (config, transport) = client(socket, session, selection, false)?;
    let mut stdout = std::io::stdout().lock();
    gband_client::events(&config, &transport, |message| {
        let line = match &message {
            ServerMessage::Watching { session, windows } => {
                control::snapshot_line(session, windows)
            }
            ServerMessage::Streamed(event) => control::event_line(event),
            _ => return Ok(ControlFlow::Continue(())),
        };
        match writeln!(stdout, "{line}").and_then(|()| stdout.flush()) {
            Ok(()) => Ok(ControlFlow::Continue(())),
            Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => {
                Ok(ControlFlow::Break(()))
            }
            Err(error) => Err(error).context("cannot write to standard output"),
        }
    })?;
    Ok(ExitCode::SUCCESS)
}

fn paste_image(
    socket: PathBuf,
    session: SessionName,
    selection: &Selection,
    args: PasteImageArgs,
) -> Result<ExitCode> {
    let mut data = Vec::new();
    std::io::stdin()
        .take(PASTE_IMAGE_LIMIT + 1)
        .read_to_end(&mut data)
        .context("cannot read the image from standard input")?;
    if data.is_empty() {
        bail!("standard input holds no image");
    }
    if data.len() as u64 > PASTE_IMAGE_LIMIT {
        bail!("the image on standard input is larger than 30 MiB");
    }
    let (config, transport) = client(socket, session, selection, false)?;
    gband_client::paste_image(&config, &transport, WindowId(args.window), args.mime, data)?;
    Ok(ExitCode::SUCCESS)
}

fn kill_server(socket: &Path) -> Result<ExitCode> {
    gband_server::kill(socket)?;
    Ok(ExitCode::SUCCESS)
}
