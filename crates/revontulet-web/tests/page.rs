//! The page over real connections: who gets in, which files it touches, and that jobs run.

use std::fs;
use std::future;
use std::io::Read;
use std::io::Write;
use std::net::IpAddr;
use std::net::Ipv4Addr;
use std::net::SocketAddr;
use std::net::TcpStream;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::sync::Once;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use revontulet_web::Options;
use revontulet_web::Password;
use revontulet_workflow::Plugin;
use revontulet_workflow::PluginStep;
use revontulet_workflow::StepSetting;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

const PASSWORD: &str = "correct horse";

/// A server with a folder of its own, which goes with it.
struct Server {
    address: SocketAddr,
    folder: PathBuf,
    _runtime: Runtime,
}

struct Answer {
    status: u16,
    head: String,
    body: String,
}

/// One for all tests here, as a program adds its plugins once.
fn add_plugin() {
    static ADDED: Once = Once::new();
    ADDED.call_once(|| {
        let about = "How much of it.";
        let step = PluginStep::new("do_nothing", "It does nothing.", |clip, _| Ok(clip))
            .setting(StepSetting::number("share", about, 0.0..=1.0).default_to(0.5));
        let plugin = Plugin::new("mine").step(step);
        revontulet_workflow::add_plugins(&[plugin]).expect("it is right");
    });
}

impl Server {
    fn start(test: &str, password: Option<&str>) -> Self {
        add_plugin();
        let name = format!("revontulet-web-{test}-{}", process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).expect("a temporary folder");
        let clips = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/video");
        let clip = "h264_bframes.mkv";
        fs::copy(clips.join(clip), folder.join(clip)).expect("the test clip is there");
        let folder = folder.canonicalize().expect("it is there");
        let here = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let password = password.map(|text| Password::new(text).expect("it is long enough"));
        let options = Options::new(vec![folder.clone()], here, password).expect("they are fine");
        let runtime = Runtime::new().expect("it starts");
        let listener = runtime
            .block_on(TcpListener::bind(here))
            .expect("a free port");
        let address = listener.local_addr().expect("it has one");
        runtime.spawn(revontulet_web::serve_on(
            listener,
            options,
            future::pending(),
        ));
        Self {
            address,
            folder,
            _runtime: runtime,
        }
    }

    fn send(&self, method: &str, path: &str, headers: &[String], body: &str) -> Answer {
        let mut connection = TcpStream::connect(self.address).expect("it listens");
        let headers: String = headers.iter().map(|line| format!("{line}\r\n")).collect();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n\
             Content-Type: application/x-www-form-urlencoded\r\n{headers}\r\n{body}",
            body.len()
        );
        connection.write_all(request.as_bytes()).expect("it reads");
        let mut answer = Vec::new();
        connection.read_to_end(&mut answer).expect("it answers");
        let answer = String::from_utf8_lossy(&answer);
        let (head, body) = answer.split_once("\r\n\r\n").expect("a head and a body");
        let status = head
            .split(' ')
            .nth(1)
            .and_then(|status| status.parse().ok());
        Answer {
            status: status.expect("a status"),
            head: head.to_lowercase(),
            body: body.to_owned(),
        }
    }

    fn host(&self) -> String {
        format!("Host: {}", self.address)
    }

    /// As a page of this server asks for something.
    fn get(&self, path: &str) -> Answer {
        self.send("GET", path, &[self.host()], "")
    }

    /// As a page of this server sends a form.
    fn post(&self, path: &str, fields: &[(&str, &str)]) -> Answer {
        self.post_with(path, fields, &[])
    }

    fn post_with(&self, path: &str, fields: &[(&str, &str)], more: &[String]) -> Answer {
        let mut headers = vec![self.host(), format!("Origin: http://{}", self.address)];
        headers.extend_from_slice(more);
        self.send("POST", path, &headers, &encoded(fields))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // A folder left behind in the temporary folder does no harm.
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn encoded(fields: &[(&str, &str)]) -> String {
    let encode =
        |text: &str| -> String { text.bytes().map(|byte| format!("%{byte:02X}")).collect() };
    let pairs = fields
        .iter()
        .map(|(name, value)| format!("{}={}", encode(name), encode(value)));
    pairs.collect::<Vec<_>>().join("&")
}

#[test]
fn other_sites_get_nothing() {
    let server = Server::start("sites", None);
    assert_eq!(server.get("/").status, 200, "the page itself");
    // A name of another site that leads to this machine.
    let fooled = server.send("GET", "/", &["Host: evil.example:8420".to_owned()], "");
    assert_eq!(fooled.status, 403, "{}", fooled.body);
    let text = encoded(&[("text", "open a"), ("as", "a.workflow")]);
    for origin in ["Origin: http://evil.example", "Origin: null", "X-None: 1"] {
        let sent = server.send("POST", "/save", &[server.host(), origin.to_owned()], &text);
        assert_eq!(sent.status, 403, "{origin}: {}", sent.body);
    }
    assert!(
        !server.folder.join("a.workflow").exists(),
        "nothing was saved"
    );
    let head = server.get("/").head;
    for part in ["default-src 'none'", "frame-ancestors 'none'", "nosniff"] {
        assert!(head.contains(part), "{part} is not in {head}");
    }
}

#[test]
fn a_password_lets_in() {
    let server = Server::start("password", Some(PASSWORD));
    let first = server.get("/");
    assert_eq!(first.status, 303, "to the login");
    for path in ["/jobs", "/files", "/editor.js", "/?file=a.workflow"] {
        let answer = server.get(path);
        assert!(
            [303, 401].contains(&answer.status),
            "{path}: {}",
            answer.status
        );
        assert!(!answer.body.contains("h264"), "{path}: {}", answer.body);
    }
    for path in ["/edit", "/check", "/picture", "/save", "/run", "/jobs/stop"] {
        assert_eq!(server.post(path, &[]).status, 401, "{path}");
    }
    let wrong = server.post("/login", &[("password", "correct horsf")]);
    assert_eq!(wrong.status, 401, "a wrong one");
    assert!(!wrong.head.contains("set-cookie"), "{}", wrong.head);

    let right = server.post("/login", &[("password", PASSWORD)]);
    assert_eq!(right.status, 303, "{}", right.body);
    let line = right
        .head
        .lines()
        .find(|line| line.starts_with("set-cookie"))
        .expect("a cookie");
    assert!(
        line.contains("httponly") && line.contains("samesite=strict"),
        "{line}"
    );
    let pair = line
        .trim_start_matches("set-cookie: ")
        .split(';')
        .next()
        .expect("a pair");
    let cookie = format!("Cookie: other=1; {pair}");
    let headers = [server.host(), cookie.clone()];
    assert_eq!(server.send("GET", "/", &headers, "").status, 200, "let in");
    server.post_with("/logout", &[], &[cookie]);
    assert_eq!(
        server.send("GET", "/jobs", &headers, "").status,
        401,
        "and out again"
    );
}

#[test]
fn others_need_a_password() {
    let everywhere = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 8420);
    let folders = vec![std::env::temp_dir()];
    Options::new(folders.clone(), everywhere, None).expect_err("anybody could come");
    let password = Password::new(PASSWORD).expect("it is long enough");
    Options::new(folders, everywhere, Some(password)).expect("only who knows it");
}

#[test]
fn only_the_folders_can_be_seen_and_written() {
    let server = Server::start("folders", None);
    let outside = Server::start("elsewhere", None);
    let elsewhere = outside.folder.to_string_lossy().into_owned();
    let listed = server.get("/files?kind=video");
    assert!(listed.body.contains("h264_bframes.mkv"), "{}", listed.body);
    for folder in [elsewhere.as_str(), "/", "/etc", ".."] {
        let listed = server.get(&format!("/files?{}", encoded(&[("folder", folder)])));
        let is_home = listed.body.contains(&*server.folder.to_string_lossy());
        assert!(listed.status == 422 || is_home, "{folder}: {}", listed.body);
    }
    let secret = outside.folder.join("secret.workflow");
    fs::write(&secret, "open secret.mkv").expect("it can be written");
    let secret = secret.to_string_lossy().into_owned();
    let page = server.get(&format!("/?{}", encoded(&[("file", &secret)])));
    assert_eq!(page.status, 422, "{}", page.body);
    for name in [secret.as_str(), "../a.workflow", "h264_bframes.mkv", "a.sh"] {
        let fields = [("text", "x"), ("as", name), ("replace", "yes")];
        let saved = server.post("/save", &fields);
        assert_eq!(saved.status, 422, "{name}: {}", saved.body);
    }
    assert_eq!(
        fs::read(&secret).expect("it is there"),
        b"open secret.mkv",
        "untouched"
    );
    let video = format!("open {elsewhere}/h264_bframes.mkv\nsave a.mkv");
    let checked = server.post("/check", &[("text", &video)]);
    assert!(
        checked.body.contains("no folder that may be used"),
        "{}",
        checked.body
    );
}

#[test]
fn workflows_are_saved_checked_shown_and_run() {
    let server = Server::start("run", None);
    let text = "open h264_bframes.mkv\nresize 64 48\nsave out.mkv speed=ultrafast\n";
    let fields = [("text", text), ("as", "small.workflow"), ("replace", "no")];
    let saved = server.post("/save", &fields);
    assert_eq!(saved.status, 200, "{}", saved.body);
    assert_eq!(
        server.post("/save", &fields).status,
        409,
        "it is there already"
    );
    let file = server.folder.join("small.workflow");
    assert_eq!(
        fs::read_to_string(&file).expect("it is there"),
        text,
        "as it was sent"
    );
    let file = file.to_string_lossy().into_owned();
    let page = server.get(&format!("/?{}", encoded(&[("file", &file)])));
    assert!(
        page.body.contains("data-box=\"3\""),
        "three boxes: {}",
        page.body
    );

    assert_eq!(
        server
            .post("/check", &[("text", text), ("file", &file)])
            .status,
        204,
        "fine"
    );
    let wrong = server.post("/check", &[("text", "open h264_bframes.mkv\nresize 64")]);
    assert!(
        wrong.head.contains("x-line: 2"),
        "{} {}",
        wrong.head,
        wrong.body
    );
    let picture = server.post("/picture", &[("text", text), ("line", "2"), ("frame", "3")]);
    assert!(
        picture.head.contains("image/jpeg"),
        "{} {}",
        picture.head,
        picture.body
    );
    assert!(picture.head.contains("x-size: 64x48"), "{}", picture.head);

    let started = server.post("/run", &[("text", text), ("file", &file)]);
    assert_eq!(started.status, 200, "{}", started.body);
    let begun = Instant::now();
    while !server.get("/jobs").body.contains("done in") {
        let jobs = server.get("/jobs").body;
        assert!(begun.elapsed() < Duration::from_secs(60), "{jobs}");
        thread::sleep(Duration::from_millis(50));
    }
    assert!(server.folder.join("out.mkv").exists(), "the video is there");
    let again = server.post("/run", &[("text", text), ("file", &file)]);
    assert_eq!(again.status, 200, "{}", again.body);
    let begun = Instant::now();
    while !server.get("/jobs").body.contains("overwrite=yes") {
        assert!(
            begun.elapsed() < Duration::from_secs(60),
            "it says why it cannot"
        );
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn texts_cannot_become_html() {
    let server = Server::start("html", None);
    let text = "open \"<script>alert(1)</script>\" # </textarea><b>\nsave a.mkv\n";
    let drawn = server.post("/edit", &[("text", text), ("selected", "1")]);
    assert_eq!(drawn.status, 200, "{}", drawn.body);
    assert!(
        !drawn.body.contains("<script") && !drawn.body.contains("<b>"),
        "{}",
        drawn.body
    );
}

#[test]
fn files_that_changed_meanwhile_stay() {
    let server = Server::start("changed", None);
    let first = server.post("/save", &[("text", "open a\n"), ("as", "a.workflow")]);
    let file = first.body.clone();
    let seen = |answer: &Answer| {
        let line = answer
            .head
            .lines()
            .find_map(|line| line.strip_prefix("x-seen: "));
        line.expect("it says what it saved").to_owned()
    };
    let save = |text: &str, seen: &str, replace: &str| {
        let fields = [
            ("text", text),
            ("as", &file),
            ("file", &file),
            ("seen", seen),
            ("replace", replace),
        ];
        server.post("/save", &fields)
    };
    let second = save("open b\n", &seen(&first), "");
    assert_eq!(
        second.status, 200,
        "nobody else changed it: {}",
        second.body
    );
    fs::write(&file, "mine\n").expect("somebody else can write");
    let third = save("open c\n", &seen(&second), "");
    assert_eq!(third.status, 409, "{}", third.body);
    assert_eq!(
        fs::read(&file).expect("it is there"),
        b"mine\n",
        "untouched"
    );
    assert_eq!(save("open c\n", "", "yes").status, 200, "after asking");
    assert_eq!(
        fs::read(&file).expect("it is there"),
        b"open c\n",
        "replaced"
    );
    let names = fs::read_dir(&server.folder).expect("it is there").count();
    assert_eq!(names, 2, "nothing unfinished is left");
}

/// A wrong guess costs its second, also for who does not wait for the answer.
#[test]
fn guesses_are_slow_for_those_who_hang_up_too() {
    let server = Server::start("guesses", Some(PASSWORD));
    let body = encoded(&[("password", "wrong")]);
    // What checking a password takes by itself, which is much without optimisation.
    let costs = [(); 2].map(|()| {
        let begun = Instant::now();
        let right = server.post("/login", &[("password", PASSWORD)]);
        assert_eq!(right.status, 303, "the right one: {}", right.body);
        begun.elapsed()
    });
    let cost = costs[0].min(costs[1]);
    let begun = Instant::now();
    for _ in 0..3 {
        let mut connection = TcpStream::connect(server.address).expect("it listens");
        let request = format!(
            "POST /login HTTP/1.1\r\n{}\r\nOrigin: http://{}\r\nContent-Length: {}\r\n\
             Content-Type: application/x-www-form-urlencoded\r\n\r\n{body}",
            server.host(),
            server.address,
            body.len()
        );
        connection.write_all(request.as_bytes()).expect("it reads");
        thread::sleep(Duration::from_millis(100));
    }
    let now = server.post("/login", &[("password", PASSWORD)]);
    assert_eq!(now.status, 429, "the first guess still waits: {}", now.body);
    let later = loop {
        let later = server.post("/login", &[("password", PASSWORD)]);
        if later.status != 429 {
            break later;
        }
        assert!(begun.elapsed() < Duration::from_secs(60), "it never ends");
        thread::sleep(Duration::from_millis(20));
    };
    // Each of those who hung up had its second, or was sent away as the first one still waited.
    let took = begun.elapsed();
    assert!(
        took >= Duration::from_secs(1) + cost,
        "{took:?}, of which twice {cost:?}"
    );
    assert_eq!(later.status, 303, "the right one: {}", later.body);
}

/// A proxy on this machine tells who asks, so that one visitor cannot keep out the others.
#[test]
fn visitors_of_a_proxy_are_told_apart() {
    let server = Server::start("proxy", Some(PASSWORD));
    let (address, host) = (server.address, server.host());
    let wrong = thread::spawn(move || {
        let mut connection = TcpStream::connect(address).expect("it listens");
        let request = format!(
            "POST /login HTTP/1.1\r\n{host}\r\nOrigin: http://{address}\r\nContent-Length: 10\r\n\
             X-Forwarded-For: 192.0.2.9, 192.0.2.1\r\nConnection: close\r\n\
             Content-Type: application/x-www-form-urlencoded\r\n\r\npassword=x"
        );
        connection.write_all(request.as_bytes()).expect("it reads");
        let mut answer = String::new();
        connection.read_to_string(&mut answer).expect("it answers");
        assert!(answer.contains(" 401 "), "{answer}");
    });
    thread::sleep(Duration::from_millis(200));
    let guess = |from: &str| {
        let from = [format!("X-Forwarded-For: {from}")];
        server
            .post_with("/login", &[("password", PASSWORD)], &from)
            .status
    };
    assert_eq!(guess("192.0.2.1"), 429, "the one that waits already");
    assert_eq!(
        guess("192.0.2.1, 192.0.2.2"),
        303,
        "another, whom the proxy names last"
    );
    wrong.join().expect("it was refused");
}

#[test]
fn leading_empty_lines_stay() {
    let server = Server::start("lines", None);
    let drawn = server.post("/edit", &[("text", "\n\nopen a\n"), ("action", "")]);
    assert!(
        drawn.body.contains(">\n\n\nopen a\n</textarea>"),
        "{}",
        drawn.body
    );
    assert!(drawn.body.contains("data-line=\"3\""), "{}", drawn.body);
}

#[test]
fn steps_of_plugins_are_on_the_page() {
    let server = Server::start("plugins", None);
    let page = server.get("/").body;
    assert!(page.contains("plugin mine"), "its group");
    assert!(page.contains("data-step=\"mine.do_nothing\""), "its step");
    let text = "open h264_bframes.mkv\nmine.do_nothing share=0.25\n";
    let drawn = server.post("/edit", &[("text", text), ("selected", "2")]);
    assert_eq!(drawn.status, 200, "{}", drawn.body);
    assert!(drawn.body.contains("0.25"), "its setting: {}", drawn.body);
    assert!(drawn.body.contains("from 0 to 1"), "its limits");
    let picture = server.post("/picture", &[("text", text), ("line", "2"), ("frame", "0")]);
    assert_eq!(picture.status, 200, "{}", picture.body);
}
