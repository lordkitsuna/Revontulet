//! `Connections`: accepts connections, but not without end.

use std::collections::BTreeMap;
use std::future::Future;
use std::io;
use std::net::IpAddr;
use std::net::Ipv6Addr;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex;
use std::task::Context;
use std::task::Poll;
use std::time::Duration;

use axum::extract::connect_info::Connected;
use axum::serve::IncomingStream;
use axum::serve::Listener;
use tokio::io::AsyncRead;
use tokio::io::AsyncWrite;
use tokio::io::ReadBuf;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::sync::OwnedSemaphorePermit;
use tokio::sync::Semaphore;
use tokio::time;
use tokio::time::Instant;
use tokio::time::Sleep;

/// All that are open at once. More wait.
const MOST: usize = 256;

/// Those of one address, except for this machine, where a proxy may run.
const MOST_OF_ONE: usize = 32;

/// How long the beginning of a request may take, also of the first one.
const MOST_WAIT: Duration = Duration::from_secs(30);

/// How long a slow network may take for each part of an answer.
const MOST_WRITE: Duration = Duration::from_secs(60);

/// Until when a connection may stay. Requests put it off, and not bytes, as somebody could send
/// those one by one for ever.
#[derive(Clone, Debug)]
pub(crate) struct Deadline(Arc<Mutex<Instant>>);

impl Deadline {
    fn new(wait: Duration) -> Self {
        Self(Arc::new(Mutex::new(Instant::now() + wait)))
    }

    fn get(&self) -> Instant {
        *self.0.lock().expect("nothing panics while it is locked")
    }

    /// Never makes it earlier, except at the end of a request.
    fn put_off(&self, time: Duration) {
        let mut until = self.0.lock().expect("nothing panics while it is locked");
        *until = (*until).max(Instant::now() + time);
    }

    /// A request is there, which takes this long at most.
    pub(crate) fn begin(&self, limit: Duration) {
        self.put_off(limit + MOST_WRITE);
    }

    /// Its answer is ready to be sent.
    pub(crate) fn end(&self) {
        *self.0.lock().expect("nothing panics while it is locked") = Instant::now() + MOST_WRITE;
    }
}

/// Who is at the other end.
#[derive(Clone, Debug)]
pub(crate) struct Peer {
    pub(crate) address: IpAddr,
    pub(crate) deadline: Deadline,
}

/// What listens.
pub(crate) struct Connections {
    listener: TcpListener,
    turns: Arc<Semaphore>,
    open: Arc<Mutex<BTreeMap<IpAddr, usize>>>,
}

/// A connection, which counts as long as it is there.
pub(crate) struct Connection {
    stream: TcpStream,
    deadline: Deadline,
    /// Wakes at the deadline, or at what it was.
    alarm: Pin<Box<Sleep>>,
    place: Place,
    _turn: OwnedSemaphorePermit,
}

struct Place {
    peer: IpAddr,
    open: Arc<Mutex<BTreeMap<IpAddr, usize>>>,
}

impl Connections {
    pub(crate) fn new(listener: TcpListener) -> Self {
        Self {
            listener,
            turns: Arc::new(Semaphore::new(MOST)),
            open: Arc::default(),
        }
    }
}

impl Listener for Connections {
    type Io = Connection;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Connection, SocketAddr) {
        loop {
            let turn = Arc::clone(&self.turns).acquire_owned().await;
            let turn = turn.expect("nobody closes it");
            // This one waits after an error, such as too many open files.
            let (stream, address) = Listener::accept(&mut self.listener).await;
            let Some(place) = Place::take(&self.open, whose(address.ip())) else {
                continue;
            };
            let connection = Connection::new(stream, place, turn, MOST_WAIT);
            return (connection, address);
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }
}

/// One home or machine has a whole block of the long addresses, and counts as one.
pub(crate) fn whose(address: IpAddr) -> IpAddr {
    const BLOCK: u128 = u128::MAX << 64;
    match address.to_canonical() {
        IpAddr::V6(long) if !long.is_loopback() => {
            IpAddr::V6(Ipv6Addr::from_bits(long.to_bits() & BLOCK))
        }
        address => address,
    }
}

impl Place {
    fn take(open: &Arc<Mutex<BTreeMap<IpAddr, usize>>>, peer: IpAddr) -> Option<Self> {
        let mut counts = open.lock().expect("nothing panics while it is locked");
        let count = counts.entry(peer).or_default();
        if *count >= MOST_OF_ONE && !peer.is_loopback() {
            return None;
        }
        *count += 1;
        Some(Self {
            peer,
            open: Arc::clone(open),
        })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut counts = self.open.lock().expect("nothing panics while it is locked");
        if let Some(count) = counts.get_mut(&self.peer) {
            *count -= 1;
            if *count == 0 {
                counts.remove(&self.peer);
            }
        }
    }
}

impl Connected<IncomingStream<'_, Connections>> for Peer {
    fn connect_info(stream: IncomingStream<'_, Connections>) -> Self {
        let connection = stream.io();
        Self {
            address: connection.place.peer,
            deadline: connection.deadline.clone(),
        }
    }
}

impl Connection {
    fn new(stream: TcpStream, place: Place, turn: OwnedSemaphorePermit, wait: Duration) -> Self {
        let deadline = Deadline::new(wait);
        Self {
            stream,
            alarm: Box::pin(time::sleep_until(deadline.get())),
            deadline,
            place,
            _turn: turn,
        }
    }

    /// Ready with an error once the time is over.
    fn poll_deadline<T>(&mut self, context: &mut Context<'_>) -> Poll<io::Result<T>> {
        while self.alarm.as_mut().poll(context).is_ready() {
            let until = self.deadline.get();
            if until <= Instant::now() {
                return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
            }
            self.alarm.as_mut().reset(until);
        }
        Poll::Pending
    }
}

impl AsyncRead for Connection {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match Pin::new(&mut self.stream).poll_read(context, buffer) {
            // Also for who sends without end, but never a whole request.
            Poll::Ready(_) if self.deadline.get() <= Instant::now() => {
                Poll::Ready(Err(io::ErrorKind::TimedOut.into()))
            }
            Poll::Ready(result) => Poll::Ready(result),
            Poll::Pending => self.poll_deadline(context),
        }
    }
}

impl AsyncWrite for Connection {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        match Pin::new(&mut self.stream).poll_write(context, bytes) {
            Poll::Ready(written) => {
                self.deadline.put_off(MOST_WRITE);
                Poll::Ready(written)
            }
            Poll::Pending => self.poll_deadline(context),
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(context)
    }
}

#[cfg(test)]
mod tests {
    use std::future::poll_fn;
    use std::io::Write;
    use std::thread;

    use tokio::runtime::Runtime;

    use super::*;

    #[test]
    fn one_address_cannot_take_all_places() {
        let open = Arc::default();
        let far = IpAddr::from([192, 0, 2, 1]);
        let places: Vec<Place> = (0..MOST_OF_ONE)
            .map(|_| Place::take(&open, far).expect("there is room"))
            .collect();
        assert!(Place::take(&open, far).is_none(), "one too many");
        assert!(
            Place::take(&open, IpAddr::from([192, 0, 2, 2])).is_some(),
            "another"
        );
        drop(places);
        assert!(Place::take(&open, far).is_some(), "there is room again");
        assert!(open.lock().expect("it is free").is_empty(), "nothing stays");
    }

    #[test]
    fn long_addresses_count_by_their_block() {
        let whose = |text: &str| whose(text.parse().expect("an address"));
        assert_eq!(whose("2001:db8::1"), whose("2001:db8::ffff:2"), "one home");
        assert_ne!(whose("2001:db8::1"), whose("2001:db8:0:1::1"), "two");
        assert_eq!(
            whose("::ffff:192.0.2.1"),
            IpAddr::from([192, 0, 2, 1]),
            "a short one"
        );
        assert!(whose("::1").is_loopback(), "this machine");
    }

    /// Reads until the connection ends, and says how long that took.
    async fn read_all(connection: &mut Connection) -> (io::ErrorKind, Duration) {
        let begun = Instant::now();
        loop {
            let mut bytes = [0; 16];
            let mut buffer = ReadBuf::new(&mut bytes);
            let read =
                poll_fn(|context| Pin::new(&mut *connection).poll_read(context, &mut buffer));
            if let Err(error) = read.await {
                return (error.kind(), begun.elapsed());
            }
        }
    }

    #[test]
    fn bytes_alone_keep_no_connection() {
        let runtime = Runtime::new().expect("it starts");
        runtime.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
            let address = listener.local_addr().expect("it has one");
            let sending = thread::spawn(move || {
                let mut stream = std::net::TcpStream::connect(address).expect("it listens");
                // More than a request has, a little at a time, until the other end had enough.
                while stream.write_all(b"GET / HTTP/1.1 and so on").is_ok() {
                    thread::sleep(Duration::from_millis(10));
                }
            });
            let (stream, address) = listener.accept().await.expect("somebody came");
            let place = Place::take(&Arc::default(), address.ip()).expect("there is room");
            let turn = Arc::new(Semaphore::new(1))
                .acquire_owned()
                .await
                .expect("it is free");
            let wait = Duration::from_millis(300);
            let mut connection = Connection::new(stream, place, turn, wait);
            let (kind, took) = read_all(&mut connection).await;
            assert_eq!(kind, io::ErrorKind::TimedOut, "not for another reason");
            assert!(took < Duration::from_secs(5), "{took:?}");

            // Nor do bytes that are there already.
            time::sleep(Duration::from_millis(100)).await;
            let mut bytes = [0; 16];
            let mut buffer = ReadBuf::new(&mut bytes);
            let read = poll_fn(|context| Pin::new(&mut connection).poll_read(context, &mut buffer));
            assert!(read.await.is_err(), "its time is over");

            // A request puts it off.
            connection.deadline.begin(Duration::ZERO);
            assert!(
                connection.deadline.get() > Instant::now(),
                "it has time again"
            );
            drop(connection);
            sending.join().expect("it noticed");
        });
    }
}
