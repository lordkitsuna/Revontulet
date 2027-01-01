//! `serve`: what answers the browser.

use std::ffi::OsStr;
use std::fs;
use std::future::IntoFuture;
use std::hash::DefaultHasher;
use std::hash::Hash;
use std::hash::Hasher;
use std::io;
use std::net::IpAddr;
use std::net::SocketAddr;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use axum::Router;
use axum::extract::ConnectInfo;
use axum::extract::DefaultBodyLimit;
use axum::extract::Form;
use axum::extract::Query;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header;
use axum::middleware;
use axum::response::AppendHeaders;
use axum::response::Html;
use axum::response::IntoResponse;
use axum::response::Redirect;
use axum::response::Response;
use axum::routing::get;
use axum::routing::post;
use revontulet_workflow::ENDING;
use revontulet_workflow::Files;
use revontulet_workflow::Workflow;
use tokio::net::TcpListener;
use tokio::signal;
use tokio::sync::Semaphore;
use tokio::task;

use crate::connections;
use crate::connections::Connections;
use crate::connections::Peer;
use crate::edit::Drawing;
use crate::edit::Fields;
use crate::guard;
use crate::guard::COOKIE;
use crate::jobs::Jobs;
use crate::pages;
use crate::pages::Entry;
use crate::password::Password;
use crate::sessions;
use crate::sessions::Sessions;
use crate::state;
use crate::state::Shared;
use crate::work;

/// The longest request: a workflow of 1 MiB, of which each letter may take three.
const MOST_BYTES: usize = 4 * 1024 * 1024;

/// The same for those who are not let in yet.
const MOST_LOGIN_BYTES: usize = 8 * 1024;

/// What to serve, and to whom.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Options {
    /// The folders that may be used.
    pub folders: Vec<PathBuf>,
    /// Where to listen.
    pub address: SocketAddr,
    /// Who is let in from elsewhere. Without one, only this machine is.
    pub password: Option<Password>,
}

impl Options {
    /// What to serve.
    ///
    /// # Errors
    /// If there is no folder, or others could reach the page without a password.
    pub fn new(
        folders: Vec<PathBuf>,
        address: SocketAddr,
        password: Option<Password>,
    ) -> Result<Self, String> {
        if folders.is_empty() {
            return Err("name a folder with videos that the page may use".to_owned());
        }
        if password.is_none() && !address.ip().is_loopback() {
            let reason = "others could reach the page there, so it needs a password first: \
                          `revontulet-web password`";
            return Err(reason.to_owned());
        }
        Ok(Self {
            folders,
            address,
            password,
        })
    }
}

/// Serves the page until the program is told to end, and then stops its jobs.
///
/// # Errors
/// If a folder is not there, or the address cannot be used.
pub async fn serve(options: Options) -> Result<(), String> {
    let address = options.address;
    let listener = TcpListener::bind(address)
        .await
        .map_err(|error| format!("{address}: {error}"))?;
    if address.ip().is_unspecified() {
        eprintln!(
            "Revontulet is at port {} of all addresses of this machine",
            address.port()
        );
    } else {
        eprintln!("Revontulet is at http://{address}/");
    }
    serve_on(listener, options, end_is_near()).await
}

/// The same on a listener that is there already, until `end` is done.
///
/// # Errors
/// If a folder is not there.
pub async fn serve_on(
    listener: TcpListener,
    options: Options,
    end: impl Future<Output = ()>,
) -> Result<(), String> {
    let state = state(options)?;
    let jobs = Arc::clone(&state.jobs);
    let service = routes(state).into_make_service_with_connect_info::<Peer>();
    let serving = axum::serve(Connections::new(listener), service);
    // Answers that are still on their way are for pages that are of no use without the server.
    tokio::select! {
        served = serving.into_future() => served.map_err(|error| error.to_string())?,
        () = end => {}
    }
    let ended = task::spawn_blocking(move || jobs.end()).await;
    ended.map_err(|error| error.to_string())
}

fn state(options: Options) -> Result<Shared, String> {
    const MOST_SMALL: usize = 8;
    let files = Arc::new(Files::within(&options.folders)?);
    let folders: Result<Vec<PathBuf>, String> = options
        .folders
        .iter()
        .map(|folder| files.existing(folder))
        .collect();
    Ok(Arc::new(state::State {
        folders: folders?,
        jobs: Jobs::start(Arc::clone(&files)),
        files,
        password: options.password,
        sessions: Sessions::default(),
        guesses: Arc::new(Semaphore::new(1)),
        guessing: Mutex::default(),
        checks: Arc::new(Semaphore::new(1)),
        pictures: Arc::new(Semaphore::new(1)),
        small: Arc::new(Semaphore::new(MOST_SMALL)),
    }))
}

fn routes(state: Shared) -> Router {
    let script = (
        [(header::CONTENT_TYPE, "text/javascript")],
        include_str!("assets/editor.js"),
    );
    let icon = (
        [(header::CONTENT_TYPE, "image/svg+xml")],
        include_str!("assets/icon.svg"),
    );
    let style = (
        [(header::CONTENT_TYPE, "text/css")],
        include_str!("assets/style.css"),
    );
    Router::new()
        .route("/", get(page))
        .route("/edit", post(edit))
        .route("/check", post(check))
        .route("/picture", post(picture))
        .route("/files", get(files))
        .route("/save", post(save))
        .route("/run", post(run))
        .route("/jobs", get(job_list))
        .route("/jobs/stop", post(stop))
        .route(
            "/login",
            get(ask_password)
                .post(log_in)
                .layer(DefaultBodyLimit::max(MOST_LOGIN_BYTES)),
        )
        .route("/logout", post(log_out))
        .route("/editor.js", get(move || async move { script }))
        .route("/icon.svg", get(move || async move { icon }))
        .route("/style.css", get(move || async move { style }))
        .layer(DefaultBodyLimit::max(MOST_BYTES))
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            guard::guard,
        ))
        .with_state(state)
}

async fn end_is_near() {
    let interrupted = signal::ctrl_c();
    #[cfg(unix)]
    {
        let told = async {
            match signal::unix::signal(signal::unix::SignalKind::terminate()) {
                Ok(mut signal) => drop(signal.recv().await),
                Err(_) => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = interrupted => {}
            () = told => {}
        }
    }
    #[cfg(not(unix))]
    drop(interrupted.await);
}

type Pairs = Vec<(String, String)>;

/// A text for the user about what went wrong.
type Refusal = (StatusCode, String);

fn refused(text: impl Into<String>) -> Refusal {
    (StatusCode::UNPROCESSABLE_ENTITY, text.into())
}

async fn page(
    State(state): State<Shared>,
    Query(query): Query<Pairs>,
) -> Result<Html<String>, Refusal> {
    let shown = work::in_turn(&state.small, {
        let state = Arc::clone(&state);
        move || open(&state, Fields(query).text("file"))
    });
    shown.await.map(Html).map_err(refused)
}

fn open(state: &Shared, file: &str) -> Result<String, String> {
    let text = if file.is_empty() {
        String::new()
    } else {
        let path = state.files.existing(workflow_file(file)?)?;
        revontulet_workflow::read_file(&path).map_err(|error| format!("{file}: {error}"))?
    };
    let seen = fingerprint(&text);
    let drawing = Drawing::of(text, None);
    Ok(pages::shell(file, &seen, &drawing, state.password.is_some()).into_string())
}

/// Tells whether a file is still what the page showed.
fn fingerprint(text: &str) -> String {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

async fn edit(
    State(state): State<Shared>,
    Form(form): Form<Pairs>,
) -> Result<Html<String>, Refusal> {
    let edited = work::in_turn(&state.small, move || {
        Ok(pages::editor(&Drawing::edited(&Fields(form))).into_string())
    });
    edited.await.map(Html).map_err(refused)
}

/// What is wrong with the workflow: the line and the text, or nothing.
async fn check(State(state): State<Shared>, Form(form): Form<Pairs>) -> Result<Response, Refusal> {
    let (workflow, folder) = given(&state, &Fields(form))?;
    let files = Arc::clone(&state.files);
    let checked = work::in_turn(&state.checks, move || {
        let problem = revontulet_workflow::check(&workflow, &folder, &files).err();
        Ok(problem.map(|problem| (problem.line, problem.text)))
    });
    Ok(match checked.await.map_err(refused)? {
        Some((line, text)) => (AppendHeaders([("x-line", line.to_string())]), text).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

async fn picture(
    State(state): State<Shared>,
    Form(form): Form<Pairs>,
) -> Result<Response, Refusal> {
    let fields = Fields(form);
    let line = fields
        .number("line")
        .ok_or_else(|| refused("which step?"))?;
    let frame = fields.number("frame").unwrap_or(0);
    let (workflow, folder) = given(&state, &fields)?;
    let files = Arc::clone(&state.files);
    let preview = work::in_turn(&state.pictures, move || {
        revontulet_workflow::preview(&workflow, &folder, &files, line, frame)
            .map_err(|problem| problem.to_string())
    });
    let preview = preview.await.map_err(refused)?;
    let headers = AppendHeaders([
        ("content-type", "image/jpeg".to_owned()),
        ("x-frame", preview.frame.to_string()),
        ("x-frame-count", preview.frame_count.to_string()),
        ("x-size", format!("{}x{}", preview.width, preview.height)),
    ]);
    Ok((headers, preview.jpeg).into_response())
}

/// The workflow of a form, and the folder from which the names in it count.
fn given(state: &Shared, fields: &Fields) -> Result<(Workflow, PathBuf), Refusal> {
    let workflow = fields.text("text").parse::<Workflow>();
    let workflow = workflow.map_err(|problem| refused(problem.to_string()))?;
    let folder = folder_of(state, fields.text("file")).map_err(refused)?;
    Ok((workflow, folder))
}

/// That of the workflow file, or the first one for a workflow without a file.
fn folder_of(state: &Shared, file: &str) -> Result<PathBuf, String> {
    match Path::new(file).parent() {
        Some(folder) if !file.is_empty() => state.files.existing(folder),
        _ => state
            .folders
            .first()
            .cloned()
            .ok_or_else(|| "there is no folder".to_owned()),
    }
}

fn workflow_file(file: &str) -> Result<&Path, String> {
    let path = Path::new(file);
    if path.extension() == Some(OsStr::new(ENDING)) {
        Ok(path)
    } else {
        Err(format!("names of workflows end in .{ENDING}"))
    }
}

async fn files(
    State(state): State<Shared>,
    Query(query): Query<Pairs>,
) -> Result<Html<String>, Refusal> {
    let listed = work::in_turn(&state.small, {
        let state = Arc::clone(&state);
        move || list(&state, &Fields(query))
    });
    listed.await.map(Html).map_err(refused)
}

/// Lists a folder: with its workflows if `kind` is that, and all other files if not.
fn list(state: &Shared, query: &Fields) -> Result<String, String> {
    const MOST: usize = 5000;
    let wants_workflows = query.text("kind") == ENDING;
    let (folder, file) = (query.text("folder"), query.text("file"));
    let home = folder_of(state, file)?;
    let named = |path: &Path| Entry {
        name: path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned(),
        path: path.to_string_lossy().into_owned(),
    };
    if folder == "/" && state.folders.len() > 1 {
        let all: Vec<Entry> = state
            .folders
            .iter()
            .map(|folder| Entry {
                name: folder.to_string_lossy().into_owned(),
                ..named(folder)
            })
            .collect();
        return Ok(pages::files("", None, &all, &[], false).into_string());
    }
    let start = match folder {
        "" | "/" => home.clone(),
        folder => state.files.existing(Path::new(folder))?,
    };
    let (mut folders, mut files) = (Vec::new(), Vec::new());
    let worded = |error: io::Error| format!("{}: {error}", start.display());
    let mut is_cut = false;
    for (number, entry) in fs::read_dir(&start).map_err(worded)?.enumerate() {
        if number == MOST {
            is_cut = true;
            break;
        }
        let path = entry.map_err(worded)?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // The second are left by a program that was ended while it saved.
        let is_hidden = name.starts_with('.') || name.ends_with(".part.workflow");
        // Links out of the folders, and names that no workflow could say.
        if is_hidden || path.to_str().is_none() || state.files.existing(&path).is_err() {
            continue;
        }
        let is_workflow = path.extension() == Some(OsStr::new(ENDING));
        if path.is_dir() {
            folders.push(named(&path));
        } else if is_workflow == wants_workflows {
            let mut entry = named(&path);
            // What lies beside the workflow or below it can move along with it. One without a
            // file has no place yet.
            if !wants_workflows
                && !file.is_empty()
                && let Ok(inside) = path.strip_prefix(&home)
            {
                entry.path = inside.to_string_lossy().into_owned();
            }
            files.push(entry);
        }
    }
    for entries in [&mut folders, &mut files] {
        entries.sort_by_key(|entry| entry.name.to_lowercase());
    }
    let above = if state.folders.contains(&start) {
        (state.folders.len() > 1).then(|| "/".to_owned())
    } else {
        start
            .parent()
            .map(|above| above.to_string_lossy().into_owned())
    };
    let title = start.to_string_lossy();
    Ok(pages::files(&title, above.as_deref(), &folders, &files, is_cut).into_string())
}

/// How saving went.
enum Saved {
    As {
        file: PathBuf,
        /// Whether names of files count from another folder now.
        is_elsewhere: bool,
    },
    /// Nothing was written. The reason is a question whether to do it all the same.
    Not(String),
}

/// Saves the text as it is, also with mistakes, and gives the name of the file.
async fn save(State(state): State<Shared>, Form(form): Form<Pairs>) -> Result<Response, Refusal> {
    let fields = Fields(form);
    let seen = fingerprint(fields.text("text"));
    let saved = work::in_turn(&state.small, {
        let state = Arc::clone(&state);
        move || write(&state, &fields)
    });
    match saved.await.map_err(refused)? {
        Saved::As { file, is_elsewhere } => {
            let elsewhere = if is_elsewhere { "yes" } else { "no" };
            let headers = [("x-seen", seen), ("x-elsewhere", elsewhere.to_owned())];
            let name = file.to_string_lossy().into_owned();
            Ok((AppendHeaders(headers), name).into_response())
        }
        Saved::Not(question) => Err((StatusCode::CONFLICT, question)),
    }
}

fn write(state: &Shared, fields: &Fields) -> Result<Saved, String> {
    let (wanted, before) = (workflow_file(fields.text("as"))?, fields.text("file"));
    let home = folder_of(state, before)?;
    let file = state.files.new_file(&home.join(wanted))?;
    let is_same = !before.is_empty() && state.files.new_file(Path::new(before))? == file;
    if is_same && fields.text("replace") != "yes" {
        // One that is gone by now can be made again.
        let is_seen = match revontulet_workflow::read_file(&file) {
            Ok(now) => fingerprint(&now) == fields.text("seen"),
            Err(error) => error.kind() == io::ErrorKind::NotFound,
        };
        if !is_seen {
            return Ok(Saved::Not(format!(
                "{} was changed since you opened it. Replace it all the same?",
                file.display()
            )));
        }
    }
    let may_replace = is_same || fields.text("replace") == "yes";
    match revontulet_workflow::write_file(&file, fields.text("text"), may_replace) {
        Ok(()) => Ok(Saved::As {
            is_elsewhere: file.parent() != Some(&home),
            file,
        }),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(Saved::Not(format!(
            "{} is there already. Replace it?",
            file.display()
        ))),
        Err(error) => Err(format!("{}: {error}", file.display())),
    }
}

async fn run(
    State(state): State<Shared>,
    Form(form): Form<Pairs>,
) -> Result<Html<String>, Refusal> {
    let fields = Fields(form);
    let (workflow, folder) = given(&state, &fields)?;
    let name = Path::new(fields.text("file")).file_stem();
    let name = name.map_or("New workflow".into(), |name| name.to_string_lossy());
    state
        .jobs
        .add(name.into_owned(), workflow, folder)
        .map_err(refused)?;
    Ok(job_list(State(state)).await)
}

async fn job_list(State(state): State<Shared>) -> Html<String> {
    Html(pages::job_list(&state.jobs.all()).into_string())
}

async fn stop(State(state): State<Shared>, Form(form): Form<Pairs>) -> Html<String> {
    if let Some(number) = Fields(form).number("job") {
        state.jobs.stop(number);
    }
    job_list(State(state)).await
}

async fn ask_password(State(state): State<Shared>) -> Response {
    if state.password.is_none() {
        return Redirect::to("/").into_response();
    }
    Html(pages::login(false).into_string()).into_response()
}

/// Where somebody is. A proxy on this machine says so in a header, with its own word last.
fn visitor(peer: IpAddr, headers: &HeaderMap) -> IpAddr {
    if !peer.is_loopback() {
        return peer;
    }
    let told = headers.get_all("x-forwarded-for").iter().next_back();
    let told = told.and_then(|line| line.to_str().ok()?.rsplit(',').next()?.trim().parse().ok());
    told.map_or(peer, connections::whose)
}

/// An address whose guess waits.
struct Guessing {
    state: Shared,
    peer: IpAddr,
}

impl Guessing {
    fn begin(state: &Shared, peer: IpAddr) -> Option<Self> {
        let mut guessing = state
            .guessing
            .lock()
            .expect("nothing panics while it is locked");
        guessing.insert(peer).then(|| Self {
            state: Arc::clone(state),
            peer,
        })
    }
}

impl Drop for Guessing {
    fn drop(&mut self) {
        let guessing = self.state.guessing.lock();
        guessing
            .expect("nothing panics while it is locked")
            .remove(&self.peer);
    }
}

async fn log_in(
    State(state): State<Shared>,
    ConnectInfo(peer): ConnectInfo<Peer>,
    headers: HeaderMap,
    Form(form): Form<Pairs>,
) -> Result<Response, Refusal> {
    /// What a wrong one costs, for everybody.
    const PAUSE: Duration = Duration::from_secs(1);
    let Some(password) = state.password.clone() else {
        return Ok(Redirect::to("/").into_response());
    };
    let Some(guessing) = Guessing::begin(&state, visitor(peer.address, &headers)) else {
        let text = "somebody at your address tries a password right now. Try again";
        return Err((StatusCode::TOO_MANY_REQUESTS, text.to_owned()));
    };
    let is_right = work::in_turn(&state.guesses, move || {
        let is_right = password.is(Fields(form).text("password"));
        if !is_right {
            // Here, so that hanging up early does not save anybody the wait.
            thread::sleep(PAUSE);
        }
        drop(guessing);
        Ok(is_right)
    });
    if !is_right.await.map_err(refused)? {
        let page = Html(pages::login(true).into_string());
        return Ok((StatusCode::UNAUTHORIZED, page).into_response());
    }
    let key = state.sessions.begin().map_err(refused)?;
    let seconds = sessions::LENGTH.as_secs();
    // A proxy may speak HTTPS for this server. Then the cookie is to go over nothing else.
    let origin = headers.get(header::ORIGIN).map(HeaderValue::as_bytes);
    let is_secret = origin.is_some_and(|origin| origin.starts_with(b"https://"));
    let secure = if is_secret { "; Secure" } else { "" };
    let cookie =
        format!("{COOKIE}={key}; Path=/; HttpOnly; SameSite=Strict; Max-Age={seconds}{secure}");
    Ok(([(header::SET_COOKIE, cookie)], Redirect::to("/")).into_response())
}

async fn log_out(State(state): State<Shared>, headers: HeaderMap) -> Response {
    if let Some(key) = guard::key(&headers) {
        state.sessions.end(key);
    }
    let cookie = format!("{COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0");
    ([(header::SET_COOKIE, cookie)], Redirect::to("/login")).into_response()
}
