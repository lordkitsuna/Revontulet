//! `State`: what all requests share.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;

use revontulet_workflow::Files;
use tokio::sync::Semaphore;

use crate::jobs::Jobs;
use crate::password::Password;
use crate::sessions::Sessions;

pub(crate) type Shared = Arc<State>;

pub(crate) struct State {
    /// True paths of the folders that may be used.
    pub(crate) folders: Vec<PathBuf>,
    pub(crate) files: Arc<Files>,
    pub(crate) jobs: Arc<Jobs>,
    /// `None` if only this machine gets in.
    pub(crate) password: Option<Password>,
    pub(crate) sessions: Sessions,
    /// One password at a time, as each takes memory, and as guessing is to be slow.
    pub(crate) guesses: Arc<Semaphore>,
    /// The addresses whose guess waits for its turn. Each has one, so that a single one cannot
    /// keep everybody else out.
    pub(crate) guessing: Mutex<BTreeSet<IpAddr>>,
    /// One check at a time, as each uses the whole machine.
    pub(crate) checks: Arc<Semaphore>,
    /// One picture at a time. Not the same turns, so that a slow check keeps no picture waiting.
    pub(crate) pictures: Arc<Semaphore>,
    /// Small work with files and texts, which is not to wait for those.
    pub(crate) small: Arc<Semaphore>,
}
