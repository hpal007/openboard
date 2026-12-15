//! The encrypted exchange between two devices: the channel, the hello, and one sync each way.

use super::*;

/// An encrypted connection. Each message is a length and a sealed body; a wrong key fails the
/// first message. Until the other side's first message proves it has the key, messages are small
/// and the whole handshake must finish within `HANDSHAKE`, so a stranger that trickles bytes is cut
/// off; after that each message has `MESSAGE_TIME`.
pub(super) struct Channel {
    pub(super) stream: TcpStream,
    pub(super) send: ChaCha20Poly1305,
    pub(super) recv: ChaCha20Poly1305,
    pub(super) sent: u64,
    pub(super) received: u64,
    pub(super) deadline: Instant,
    pub(super) limit: usize,
    /// Once trusted, the time each message gets.
    pub(super) per_message: Option<Duration>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub(super) struct Hello {
    pub(super) device: String,
    pub(super) name: String,
    /// Missing in builds from before the field, which spoke version 1.
    #[serde(default = "first_protocol")]
    pub(super) protocol: u32,
    /// A hash of the machine this device runs on, so two machines with one device id (a data file
    /// copied before copies were detected) can be told apart from a device finding itself.
    #[serde(default)]
    pub(super) host: Option<String>,
    /// How many migrations the store has had. A change line can hold anything the sender's schema
    /// allows, so both devices need the same one.
    #[serde(default)]
    pub(super) schema: usize,
}

pub(super) fn first_protocol() -> u32 {
    1
}

impl Hello {
    pub(super) fn mine(engine: &Engine, name: &str) -> Result<Self, CoreError> {
        Ok(Self::new(engine.device()?, name))
    }

    pub(super) fn new(device: String, name: &str) -> Self {
        Self { device, name: name.to_string(), protocol: PROTOCOL, host: host_id(), schema: db::MIGRATIONS.len() }
    }

    /// An error to show when another machine has this device's id: its data file is a copy of this
    /// one made before copies were told apart.
    pub(super) fn same_id(&self, me: &Hello) -> Option<String> {
        (self.device == me.device && self.host.is_some() && me.host.is_some() && self.host != me.host).then(|| {
            format!(
                "{} has this device's id: one data file is a copy of the other. Run `openboard sync reset` on one of them.",
                self.name
            )
        })
    }

    /// An error to show when the two devices speak different versions.
    pub(super) fn mismatch(&self) -> Option<String> {
        let (theirs, mine) = ((self.protocol, self.schema), (PROTOCOL, db::MIGRATIONS.len()));
        (theirs != mine).then(|| {
            let older = if theirs > mine { "this device" } else { &self.name };
            format!("{} has a different version of OpenBoard. Update it on {older}.", self.name)
        })
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub(super) struct Want {
    pub(super) since: i64,
}

pub(super) fn nonce(counter: u64) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[4..].copy_from_slice(&counter.to_le_bytes());
    nonce
}

pub(super) fn io_error(message: impl Into<String>) -> std::io::Error {
    std::io::Error::other(message.into())
}

/// Reads exactly `buf.len()` bytes before `deadline`, however slowly they come.
pub(super) fn read_by(stream: &mut TcpStream, buf: &mut [u8], deadline: Instant) -> std::io::Result<()> {
    let mut filled = 0;
    while filled < buf.len() {
        stream.set_read_timeout(Some(time_left(deadline)?))?;
        match stream.read(&mut buf[filled..]) {
            Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub(super) fn write_by(stream: &mut TcpStream, mut buf: &[u8], deadline: Instant) -> std::io::Result<()> {
    while !buf.is_empty() {
        stream.set_write_timeout(Some(time_left(deadline)?))?;
        match stream.write(buf) {
            Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
            Ok(n) => buf = &buf[n..],
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub(super) fn time_left(deadline: Instant) -> std::io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() { Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "took too long")) } else { Ok(left) }
}

impl Channel {
    pub(super) fn client(stream: TcpStream, key: &SyncKey) -> std::io::Result<Self> {
        Self::client_within(stream, key, HANDSHAKE)
    }

    pub(super) fn client_within(mut stream: TcpStream, key: &SyncKey, handshake: Duration) -> std::io::Result<Self> {
        let deadline = Instant::now() + handshake;
        let mut mine = [0u8; 16];
        getrandom::fill(&mut mine).map_err(|e| io_error(e.to_string()))?;
        let mut hello = Vec::with_capacity(32);
        hello.extend_from_slice(MAGIC);
        hello.extend_from_slice(key.group().as_bytes());
        hello.extend_from_slice(&mine);
        write_by(&mut stream, &hello, deadline)?;
        let mut answer = [0u8; 24];
        read_by(&mut stream, &mut answer, deadline)?;
        if &answer[..8] != MAGIC {
            return Err(io_error("not OpenBoard"));
        }
        let theirs = &answer[8..];
        Ok(Self {
            send: key.session_key(b"openboard c2s", &mine, theirs),
            recv: key.session_key(b"openboard s2c", &mine, theirs),
            stream,
            sent: 0,
            received: 0,
            deadline,
            limit: HELLO_FRAME,
            per_message: None,
        })
    }

    pub(super) fn server(stream: TcpStream, key: &SyncKey) -> std::io::Result<Self> {
        Self::server_within(stream, key, HANDSHAKE)
    }

    pub(super) fn server_within(mut stream: TcpStream, key: &SyncKey, handshake: Duration) -> std::io::Result<Self> {
        let deadline = Instant::now() + handshake;
        let mut hello = [0u8; 32];
        read_by(&mut stream, &mut hello, deadline)?;
        if &hello[..8] != MAGIC || hello[8..16] != *key.group().as_bytes() {
            return Err(io_error("not in this sync group"));
        }
        let theirs = &hello[16..];
        let mut mine = [0u8; 16];
        getrandom::fill(&mut mine).map_err(|e| io_error(e.to_string()))?;
        let mut answer = Vec::with_capacity(24);
        answer.extend_from_slice(MAGIC);
        answer.extend_from_slice(&mine);
        write_by(&mut stream, &answer, deadline)?;
        Ok(Self {
            send: key.session_key(b"openboard s2c", theirs, &mine),
            recv: key.session_key(b"openboard c2s", theirs, &mine),
            stream,
            sent: 0,
            received: 0,
            deadline,
            limit: HELLO_FRAME,
            per_message: None,
        })
    }

    /// The other device's hello decrypted, so it has the key: allow full-size messages and give
    /// each one its own time.
    pub(super) fn trusted(&mut self) {
        self.limit = MAX_FRAME;
        self.per_message = Some(MESSAGE_TIME);
    }

    fn start_message(&mut self) {
        if let Some(time) = self.per_message {
            self.deadline = Instant::now() + time;
        }
    }

    pub(super) fn write<T: Serialize>(&mut self, message: &T) -> std::io::Result<()> {
        let body = serde_json::to_vec(message).map_err(|e| io_error(e.to_string()))?;
        self.write_raw(&body)
    }

    fn write_raw(&mut self, body: &[u8]) -> std::io::Result<()> {
        self.start_message();
        let sealed =
            self.send.encrypt(Nonce::from_slice(&nonce(self.sent)), body).map_err(|_| io_error("could not encrypt"))?;
        self.sent += 1;
        let mut frame = Vec::with_capacity(4 + sealed.len());
        frame.extend_from_slice(&(sealed.len() as u32).to_be_bytes());
        frame.extend_from_slice(&sealed);
        write_by(&mut self.stream, &frame, self.deadline)?;
        self.stream.flush()
    }

    pub(super) fn read<T: DeserializeOwned>(&mut self) -> std::io::Result<T> {
        let body = self.read_raw()?;
        serde_json::from_slice(&body).map_err(|e| io_error(e.to_string()))
    }

    fn read_raw(&mut self) -> std::io::Result<Vec<u8>> {
        self.start_message();
        let mut length = [0u8; 4];
        read_by(&mut self.stream, &mut length, self.deadline)?;
        let length = u32::from_be_bytes(length) as usize;
        if length > self.limit {
            return Err(io_error("message too large"));
        }
        let mut sealed = vec![0u8; length];
        read_by(&mut self.stream, &mut sealed, self.deadline)?;
        let body = self
            .recv
            .decrypt(Nonce::from_slice(&nonce(self.received)), sealed.as_slice())
            .map_err(|_| io_error("the other device has a different sync key"))?;
        self.received += 1;
        Ok(body)
    }

    /// Sends a batch as raw pieces of `CHUNK_BYTES` after a header, so neither a big catch-up nor
    /// one big value (a long note) needs a message larger than a piece.
    pub(super) fn write_batch(&mut self, batch: Batch) -> std::io::Result<()> {
        let body = serde_json::to_vec(&batch).map_err(|e| io_error(e.to_string()))?;
        if body.len() > MAX_BATCH {
            return Err(io_error("too much to send at once"));
        }
        let pieces: Vec<&[u8]> = body.chunks(CHUNK_BYTES).collect();
        self.write(&Pieces { bytes: body.len(), pieces: pieces.len() })?;
        pieces.into_iter().try_for_each(|piece| self.write_raw(piece))
    }

    pub(super) fn read_batch(&mut self) -> std::io::Result<Batch> {
        let header: Pieces = self.read()?;
        if header.bytes > MAX_BATCH || header.pieces > header.bytes.div_ceil(CHUNK_BYTES).max(1) {
            return Err(io_error("too much at once"));
        }
        let mut body = Vec::with_capacity(header.bytes);
        for _ in 0..header.pieces {
            body.extend(self.read_raw()?);
            if body.len() > header.bytes {
                return Err(io_error("more than announced"));
            }
        }
        serde_json::from_slice(&body).map_err(|e| io_error(e.to_string()))
    }
}

/// Why an exchange failed, with the other device's hello once it arrived.
pub(super) type Failure = (Option<Hello>, String);

pub(super) enum Outcome {
    /// The other device, and whether it has more to send.
    Synced(Hello, bool),
    AlreadyDone,
    Myself,
}

/// Syncs with the device at `address`: introduce, ask for what's new on both sides, swap, merge.
pub(super) fn sync_as_client(
    engine: &Engine,
    key: &SyncKey,
    name: &str,
    address: SocketAddr,
    done: &HashSet<String>,
) -> Result<Outcome, Failure> {
    let failed = |e: std::io::Error| (None, e.to_string());
    let stream = TcpStream::connect_timeout(&address, Duration::from_millis(1500)).map_err(failed)?;
    let mut channel = Channel::client(stream, key).map_err(failed)?;
    let me = Hello::mine(engine, name).map_err(|e| (None, e.to_string()))?;
    channel.write(&me).map_err(failed)?;
    let them: Hello = channel.read().map_err(failed)?;
    channel.trusted();
    if let Some(error) = them.same_id(&me) {
        return Err((Some(them), error));
    }
    if them.device == me.device {
        return Ok(Outcome::Myself);
    }
    if let Some(error) = them.mismatch() {
        return Err((Some(them), error));
    }
    if done.contains(&them.device) {
        return Ok(Outcome::AlreadyDone);
    }
    let fail = |e: String| (Some(them.clone()), e);
    let want: Want = channel.read().map_err(|e| fail(e.to_string()))?;
    let since = engine.watermark(&them.device).map_err(|e| fail(e.to_string()))?;
    channel.write(&Want { since }).map_err(|e| fail(e.to_string()))?;
    let batch = engine.export(key, want.since, &them.device).map_err(|e| fail(e.to_string()))?;
    channel.write_batch(batch).map_err(|e| fail(e.to_string()))?;
    let theirs = channel.read_batch().map_err(|e| fail(e.to_string()))?;
    let taken = engine.take_in(key, &them.device, theirs).map_err(|e| fail(e.to_string()))?;
    if let Some(problem) = taken.problem {
        return Err(fail(problem));
    }
    Ok(Outcome::Synced(them, taken.more))
}

/// Answers a device that connected to this one. The store is opened only once the other device has
/// proven it has the key. The error carries the other device's hello once it has arrived, so
/// Settings can show what went wrong beside its name.
pub(super) fn sync_as_server(
    open: impl FnOnce() -> Result<Engine, CoreError>,
    key: &SyncKey,
    me: &Hello,
    stream: TcpStream,
) -> Result<Option<(Hello, Taken)>, Failure> {
    let failed = |e: std::io::Error| (None, e.to_string());
    let mut channel = Channel::server(stream, key).map_err(failed)?;
    let them: Hello = channel.read().map_err(failed)?;
    channel.trusted();
    channel.write(me).map_err(failed)?;
    if let Some(error) = them.same_id(me) {
        return Err((Some(them), error));
    }
    if them.device == me.device {
        return Ok(None);
    }
    if let Some(error) = them.mismatch() {
        return Err((Some(them), error));
    }
    let fail = |e: String| (Some(them.clone()), e);
    let engine = open().map_err(|e| fail(e.to_string()))?;
    let since = engine.watermark(&them.device).map_err(|e| fail(e.to_string()))?;
    channel.write(&Want { since }).map_err(|e| fail(e.to_string()))?;
    let want: Want = channel.read().map_err(|e| fail(e.to_string()))?;
    let theirs = channel.read_batch().map_err(|e| fail(e.to_string()))?;
    let batch = engine.export(key, want.since, &them.device).map_err(|e| fail(e.to_string()))?;
    channel.write_batch(batch).map_err(|e| fail(e.to_string()))?;
    let taken = engine.take_in(key, &them.device, theirs).map_err(|e| fail(e.to_string()))?;
    if let Some(problem) = taken.problem {
        return Err(fail(problem));
    }
    Ok(Some((them, taken)))
}
