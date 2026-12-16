//! One long-lived shell (on the phone, the root shell `su` starts) that runs many commands,
//! one at a time, so a whole job costs one `su` instead of one per file operation.
//!
//! Each command runs in a subshell, with stdin from `/dev/null` and its stdout and stderr
//! in two files of a private folder. The shell then prints a header line
//! `\n<marker> <exit code> <stdout bytes> <stderr bytes>` and the bytes of both files.
//! The output is read back by those lengths, so a file's bytes (binary, or text that
//! looks like a header) are never searched for markers. The marker holds a nonce made
//! for the session.
//!
//! The same framing also runs one command per process ([`Session::oneshot`]), for an
//! `su` that doesn't pass its stdin on to the shell.

use std::io::{self, Read, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Single-quotes `s` for a POSIX shell.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// What one command gave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CmdOut {
    /// Its exit code; `None` when the shell ended without running it (`su` refused, or
    /// the shell died).
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl CmdOut {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }

    /// How it ended, for messages: `exit status: 3`, or that the shell ended first.
    pub fn status(&self) -> String {
        match self.code {
            Some(c) => format!("exit status: {c}"),
            None => "the root shell ended".into(),
        }
    }
}

/// The root shell ran but couldn't set itself up (its private folder couldn't be made):
/// root works, the shell doesn't. Carries what the shell said.
#[derive(Debug)]
pub struct InitFailed(pub String);

impl std::fmt::Display for InitFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the root shell could not start: {}", self.0)
    }
}

impl std::error::Error for InitFailed {}

/// Whether `e` is an [`InitFailed`].
pub fn is_init_failure(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|i| i.is::<InitFailed>())
}

/// What starts every header line, before the session's nonce.
const FRAME: &str = "OSRS_FRAME_";

/// Printed after the marker when [`init_line`] fails.
const INIT_FAILED: &str = "_INIT_FAILED";

/// Printed after the marker when [`init_line`] has run: the shell got its stdin and is
/// ready for commands.
const READY: &str = "_READY";

/// How old (minutes) a folder of an earlier shell must be before a new shell removes it:
/// a shell killed by a timeout may leave one; a running job's is younger.
pub const STALE_MINUTES: u32 = 10;

/// The first line sent to a new shell:
/// - removes the folders of earlier shells older than [`STALE_MINUTES`] (what is left
///   after a kill);
/// - makes a private folder (`mktemp -d` under `tmp_base`) for each command's output,
///   removed when the shell exits;
/// - if that fails, prints the marker with [`INIT_FAILED`] and exits, so the failure
///   is told apart from `su` refusing;
/// - else prints the marker with [`READY`] (see [`Session::wait_ready`]).
pub fn init_line(tmp_base: &str, marker: &str) -> String {
    let base = sh_quote(tmp_base);
    format!(
        "find {base} -maxdepth 1 -name 'osrs-sh.*' -type d -mmin +{STALE_MINUTES} -exec rm -rf -- {{}} + 2>/dev/null; \
         __osrs_d=$(mktemp -d {base}/osrs-sh.XXXXXX) || {{ printf '\\n%s\\n' {marker}{INIT_FAILED}; exit 1; }}; \
         trap 'rm -rf -- \"$__osrs_d\"' EXIT; printf '\\n%s\\n' {marker}{READY}\n"
    )
}

/// The line sent to run `script` (see the module notes). It first checks that the private
/// folder is still a folder, not a link put in its place; if not, the shell stops. It
/// touches the folder, so a long job's folder never looks stale to another shell. The
/// script goes in quoted whole, through `eval` in a subshell: an `exit` in it ends only
/// the subshell, and a script that doesn't parse fails as one command. Stdin from
/// `/dev/null` keeps it from reading the commands that follow. The header's two sizes come
/// from one `stat` (one process per command fewer than a `wc` each; on the phone each
/// process costs a few milliseconds).
pub fn command_line(script: &str, marker: &str) -> String {
    format!(
        "{{ [ -L \"$__osrs_d\" ] || [ ! -d \"$__osrs_d\" ]; }} && {{ echo 'the root shell folder was replaced; stopping' >&2; exit 1; }}; \
         touch -- \"$__osrs_d\" 2>/dev/null; ( eval {} ) </dev/null >\"$__osrs_d/o\" 2>\"$__osrs_d/e\"; __osrs_c=$?; \
         printf '\\n%s %s %s %s\\n' {marker} \"$__osrs_c\" $(stat -c %s -- \"$__osrs_d/o\" \"$__osrs_d/e\"); \
         cat -- \"$__osrs_d/o\" \"$__osrs_d/e\"\n",
        sh_quote(script)
    )
}

/// What [`parse_frame`] found at the start of the output.
#[derive(Debug, PartialEq, Eq)]
pub enum Frame {
    /// Not a whole frame yet.
    More,
    /// One command's output, and how many bytes of the buffer it used (anything before
    /// its header included).
    Done(CmdOut, usize),
    /// A header that can't be read: the session is out of step.
    Bad(String),
}

/// Reads the first frame for `marker` in `buf`. Anything before its header (the shell's
/// own noise) is skipped; the payload is taken by its lengths alone.
pub fn parse_frame(buf: &[u8], marker: &str) -> Frame {
    let head = format!("\n{marker} ");
    let Some(at) = buf.windows(head.len()).position(|w| w == head.as_bytes()) else { return Frame::More };
    let start = at + head.len();
    let Some(nl) = buf[start..].iter().position(|&b| b == b'\n') else { return Frame::More };
    let line = String::from_utf8_lossy(&buf[start..start + nl]);
    let nums: Vec<&str> = line.split_whitespace().collect();
    let parsed = match nums.as_slice() {
        [c, o, e] => c.parse::<i32>().ok().zip(o.parse::<usize>().ok()).zip(e.parse::<usize>().ok()),
        _ => None,
    };
    let Some(((code, out), err)) = parsed else { return Frame::Bad(format!("unreadable header {line:?}")) };
    let body = start + nl + 1;
    let Some(end) = body.checked_add(out).and_then(|x| x.checked_add(err)) else { return Frame::Bad(format!("header too large {line:?}")) };
    if buf.len() < end {
        return Frame::More;
    }
    Frame::Done(CmdOut { code: Some(code), stdout: buf[body..body + out].to_vec(), stderr: buf[body + out..end].to_vec() }, end)
}

/// A new marker with a unique nonce.
pub fn new_marker() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{FRAME}{t:x}{:x}{:x}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))
}

/// The process behind a session.
pub trait Proc: Send {
    /// Its exit code, if it ends within `wait` (`None` if it doesn't, or has none).
    fn wait_for(&mut self, wait: Duration) -> Option<i32>;
    /// Ends it now, and whether it is gone. `false`: the kill was refused (on KernelSU the
    /// `su` process is escalated in place to root, so the app's kill gets EPERM) or the
    /// process didn't end soon; it may still run. Never waits long.
    fn kill(&mut self) -> bool;
    /// Takes over a process that is not gone ([`Proc::kill`] gave `false`), to collect its
    /// exit whenever it comes, so it never becomes a zombie for good. Never blocks.
    fn reap(self: Box<Self>) {}
}

impl Proc for std::process::Child {
    fn wait_for(&mut self, wait: Duration) -> Option<i32> {
        let deadline = Instant::now() + wait;
        loop {
            match self.try_wait() {
                Ok(Some(s)) => return s.code(),
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
                _ => return None,
            }
        }
    }
    fn kill(&mut self) -> bool {
        std::process::Child::kill(self).is_ok() && self.wait_for(Duration::from_secs(2)).is_some()
    }
    fn reap(mut self: Box<Self>) {
        std::thread::spawn(move || {
            let _ = self.wait();
        });
    }
}

/// A started shell: its pipes and its process.
pub struct Spawned {
    pub stdin: Box<dyn Write + Send>,
    pub stdout: Box<dyn Read + Send>,
    pub stderr: Box<dyn Read + Send>,
    pub proc: Box<dyn Proc>,
}

impl Spawned {
    /// Starts `cmd` with all three pipes.
    pub fn child(cmd: &mut std::process::Command) -> io::Result<Spawned> {
        use std::process::Stdio;
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
            if !Proc::kill(&mut child) {
                Box::new(child).reap();
            }
            return Err(io::Error::other("no pipes to the shell"));
        };
        Ok(Spawned { stdin: Box::new(stdin), stdout: Box::new(stdout), stderr: Box::new(stderr), proc: Box::new(child) })
    }
}

/// The most of the shell's own stderr kept, for saying why it ended.
const STDERR_KEPT: usize = 16 * 1024;

/// A running shell that commands are sent to one at a time (see the module notes).
pub struct Session {
    stdin: Option<Box<dyn Write + Send>>,
    /// The shell's stdout, in chunks as they come; closed when it ends.
    out: Receiver<Vec<u8>>,
    /// The end of the shell's own stderr (commands' stderr goes to their files).
    err: Arc<Mutex<Vec<u8>>>,
    /// Closed once all of the shell's stderr is in `err`.
    err_done: Receiver<()>,
    /// `None` once it was killed or handed to a reaper.
    proc: Option<Box<dyn Proc>>,
    buf: Vec<u8>,
    marker: String,
    /// Whether the shell said its [`init_line`] ran ([`READY`]).
    ready: bool,
    /// How many commands it has answered.
    answered: usize,
    /// Set once the shell has ended: what every command then gives.
    ended: Option<CmdOut>,
    /// Set when the shell said its [`init_line`] failed.
    init_failed: Option<String>,
}

impl Session {
    /// Reads `sp`'s output on threads of its own, so a full pipe never stalls the shell.
    ///
    /// After a kill, a process that kept the pipes open (on the phone, the root daemon's
    /// shell finishing its command) keeps a reader thread blocked until it exits; the
    /// thread holds nothing but its pipe, and ends then.
    fn attach(sp: Spawned, marker: String) -> Session {
        let Spawned { stdin, mut stdout, mut stderr, proc } = sp;
        let (tx, out) = mpsc::channel();
        std::thread::spawn(move || {
            let mut chunk = vec![0u8; 64 * 1024];
            loop {
                match stdout.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx.send(chunk[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        let err = Arc::new(Mutex::new(Vec::new()));
        let kept = err.clone();
        let (err_tx, err_done) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            let _done = err_tx;
            let mut chunk = [0u8; 4096];
            while let Ok(n @ 1..) = stderr.read(&mut chunk) {
                let mut k = kept.lock().unwrap_or_else(|e| e.into_inner());
                k.extend_from_slice(&chunk[..n]);
                let extra = k.len().saturating_sub(STDERR_KEPT);
                k.drain(..extra);
            }
        });
        Session {
            stdin: Some(stdin),
            out,
            err,
            err_done,
            proc: Some(proc),
            buf: Vec::new(),
            marker,
            ready: false,
            answered: 0,
            ended: None,
            init_failed: None,
        }
    }

    /// Starts using the shell `sp` and sends it [`init_line`].
    pub fn start(sp: Spawned, tmp_base: &str) -> Session {
        let mut s = Session::attach(sp, new_marker());
        let init = init_line(tmp_base, &s.marker);
        // A shell that already ended (su refused) shows when the first command is read.
        s.send(&init);
        s
    }

    /// Uses `sp`, a process already given one framed command with `marker` (as
    /// `init_line` and `command_line` in its arguments): its stdin is closed, and
    /// [`Session::answer`] reads the one answer.
    pub fn oneshot(sp: Spawned, marker: String) -> Session {
        let mut s = Session::attach(sp, marker);
        s.stdin = None;
        s
    }

    /// Whether the shell has ended: it runs nothing more.
    pub fn ended(&self) -> bool {
        self.ended.is_some()
    }

    /// Whether the shell said its set-up ran: it gets its stdin.
    pub fn ready(&self) -> bool {
        self.ready
    }

    /// Takes the [`READY`] line out of the output, if it is there.
    fn take_ready(&mut self) -> bool {
        let line = format!("\n{}{READY}\n", self.marker);
        if let Some(at) = self.buf.windows(line.len()).position(|w| w == line.as_bytes()) {
            self.buf.drain(..at + line.len());
            self.ready = true;
        }
        self.ready
    }

    /// Waits up to `wait` for the shell to say its set-up ran. `Ok(true)`: ready.
    /// `Ok(false)`: the shell ended first (su refused; the next command says so). An
    /// [`InitFailed`] error if its set-up failed. Not ready in time: the shell is killed
    /// and the error is `TimedOut`; no command was sent to it, so none ran.
    pub fn wait_ready(&mut self, wait: Duration) -> io::Result<bool> {
        let deadline = Instant::now() + wait;
        loop {
            if self.ended.is_some() || self.init_failed.is_some() {
                return self.answer(wait).map(|_| false);
            }
            if self.take_ready() {
                return Ok(true);
            }
            match self.out.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(chunk) => self.buf.extend_from_slice(&chunk),
                Err(RecvTimeoutError::Timeout) => {
                    self.kill();
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "the root shell did not start in time"));
                }
                Err(RecvTimeoutError::Disconnected) => return self.end().map(|_| false),
            }
        }
    }

    fn send(&mut self, text: &str) {
        if let Some(stdin) = &mut self.stdin {
            if stdin.write_all(text.as_bytes()).and_then(|_| stdin.flush()).is_err() {
                // The shell is gone; its stdout closing says so.
                self.stdin = None;
            }
        }
    }

    /// Runs `script` and gives its output (see [`Session::answer`]).
    pub fn run(&mut self, script: &str, timeout: Duration) -> io::Result<CmdOut> {
        if self.ended.is_none() {
            let line = command_line(script, &self.marker);
            self.send(&line);
        }
        self.answer(timeout)
    }

    /// The next answer. If the shell has ended (or ends now) without one, the result has
    /// no exit code and carries what the shell said, or is an [`InitFailed`] error when
    /// its set-up failed. If none comes within `timeout`, the shell is killed and the
    /// error is `TimedOut`.
    pub fn answer(&mut self, timeout: Duration) -> io::Result<CmdOut> {
        if let Some(why) = &self.init_failed {
            return Err(io::Error::other(InitFailed(why.clone())));
        }
        if let Some(out) = &self.ended {
            return Ok(out.clone());
        }
        let deadline = Instant::now() + timeout;
        loop {
            match parse_frame(&self.buf, &self.marker) {
                Frame::Done(out, used) => {
                    self.buf.drain(..used);
                    self.answered += 1;
                    return Ok(out);
                }
                Frame::Bad(why) => {
                    self.kill();
                    return Err(io::Error::new(io::ErrorKind::InvalidData, format!("root shell out of step: {why}")));
                }
                Frame::More => {}
            }
            match self.out.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(chunk) => self.buf.extend_from_slice(&chunk),
                Err(RecvTimeoutError::Timeout) => {
                    self.kill();
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!("su did not answer within {} s", timeout.as_secs_f32()),
                    ));
                }
                Err(RecvTimeoutError::Disconnected) => return self.end(),
            }
        }
    }

    /// The shell ended by itself: what it said (stdout noise, its stderr), no exit code;
    /// or the [`InitFailed`] error if it said its set-up failed.
    fn end(&mut self) -> io::Result<CmdOut> {
        self.stdin = None;
        let code = self.proc.as_mut().and_then(|p| p.wait_for(Duration::from_secs(2)));
        if code.is_none() {
            self.stop_proc();
        }
        let _ = self.err_done.recv_timeout(Duration::from_secs(1));
        let mut stderr = std::mem::take(&mut *self.err.lock().unwrap_or_else(|e| e.into_inner()));
        let failed = format!("\n{}{INIT_FAILED}\n", self.marker);
        if self.buf.windows(failed.len()).any(|w| w == failed.as_bytes()) {
            let why = String::from_utf8_lossy(&stderr).trim().to_string();
            let why = if why.is_empty() { "its private folder could not be made".to_string() } else { why };
            self.init_failed = Some(why.clone());
            self.ended = Some(CmdOut::default());
            return Err(io::Error::other(InitFailed(why)));
        }
        if String::from_utf8_lossy(&stderr).trim().is_empty() {
            stderr = format!("su ended without running the command (exit {})", code.map_or("unknown".into(), |c| c.to_string())).into_bytes();
        }
        let out = CmdOut { code: None, stdout: std::mem::take(&mut self.buf), stderr };
        self.ended = Some(out.clone());
        Ok(out)
    }

    fn kill(&mut self) {
        self.stdin = None;
        self.stop_proc();
        self.ended = Some(CmdOut { code: None, stdout: Vec::new(), stderr: b"the root shell was stopped".to_vec() });
    }

    /// Kills the process; one that can't be killed goes to a reaper. Never waits on it long:
    /// a job must end after its timeout even when the root shell stays.
    fn stop_proc(&mut self) {
        if let Some(mut p) = self.proc.take() {
            if !p.kill() {
                p.reap();
            }
        }
    }
}

impl Drop for Session {
    /// Closing stdin ends the shell (its trap removes its folder); one that doesn't end
    /// soon is killed.
    fn drop(&mut self) {
        self.stdin = None;
        if self.proc.as_mut().is_some_and(|p| p.wait_for(Duration::from_millis(500)).is_none()) {
            self.stop_proc();
        }
    }
}

/// A pretend shell for tests, driven through real pipes.
#[cfg(test)]
pub(crate) mod fake {
    use super::*;
    use std::io::BufRead;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// The script inside a [`command_line`], and its marker.
    pub fn parse_command(line: &str) -> Option<(String, String)> {
        let rest = &line[line.find("( eval '")? + "( eval '".len()..];
        let end = rest.find("' ) </dev/null")?;
        let script = rest[..end].replace(r"'\''", "'");
        let after = &rest[end..];
        let m = after.find(FRAME)?;
        let marker: String = after[m..].chars().take_while(|c| !c.is_whitespace()).collect();
        Some((script, marker))
    }

    /// One frame as the shell prints it.
    pub fn frame(marker: &str, code: i32, out: &[u8], err: &[u8]) -> Vec<u8> {
        let mut v = format!("\n{marker} {code} {} {}\n", out.len(), err.len()).into_bytes();
        v.extend_from_slice(out);
        v.extend_from_slice(err);
        v
    }

    /// What the pretend shell does with one script.
    pub enum Answer {
        /// Exit code, stdout, stderr.
        Out(i32, Vec<u8>, Vec<u8>),
        /// Never answers (until killed).
        Hang,
        /// Answers as `Out`, after a while.
        After(Duration, i32, Vec<u8>, Vec<u8>),
    }

    /// The marker in an init or command line.
    fn marker_in(line: &str) -> Option<String> {
        let m = line.find(FRAME)?;
        let nonce: String = line[m + FRAME.len()..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        Some(format!("{FRAME}{nonce}"))
    }

    struct FakeProc {
        stop: Option<mpsc::Sender<()>>,
        done: mpsc::Receiver<i32>,
        code: Option<i32>,
    }

    impl Proc for FakeProc {
        fn wait_for(&mut self, wait: Duration) -> Option<i32> {
            if self.code.is_none() {
                self.code = self.done.recv_timeout(wait).ok();
            }
            self.code
        }
        fn kill(&mut self) -> bool {
            self.stop = None;
            self.wait_for(Duration::from_secs(5)).is_some()
        }
    }

    /// A shell that prints `noise` first, then answers each command with `answer`.
    pub fn shell(noise: &'static [u8], answer: impl Fn(&str) -> Answer + Send + 'static) -> Spawned {
        let (in_r, in_w) = io::pipe().unwrap();
        let (out_r, mut out_w) = io::pipe().unwrap();
        let (err_r, _err_w) = io::pipe().unwrap();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (done_tx, done) = mpsc::channel();
        std::thread::spawn(move || {
            let _err_w = _err_w;
            let _ = out_w.write_all(noise);
            for line in io::BufReader::new(in_r).lines() {
                let Ok(line) = line else { break };
                let Some((script, marker)) = parse_command(&line) else {
                    // The init line: say it ran.
                    if let Some(m) = marker_in(&line) {
                        if out_w.write_all(format!("\n{m}{READY}\n").as_bytes()).is_err() {
                            break;
                        }
                    }
                    continue;
                };
                match answer(&script) {
                    Answer::After(wait, code, out, err) => {
                        std::thread::sleep(wait);
                        if out_w.write_all(&frame(&marker, code, &out, &err)).is_err() {
                            break;
                        }
                    }
                    Answer::Out(code, out, err) => {
                        if out_w.write_all(&frame(&marker, code, &out, &err)).is_err() {
                            break;
                        }
                    }
                    Answer::Hang => {
                        let _ = stop_rx.recv();
                        let _ = done_tx.send(137);
                        return;
                    }
                }
            }
            let _ = done_tx.send(0);
        });
        Spawned { stdin: Box::new(in_w), stdout: Box::new(out_r), stderr: Box::new(err_r), proc: Box::new(FakeProc { stop: Some(stop_tx), done, code: None }) }
    }

    /// An `su` whose shell never gets its stdin: it runs, but says nothing, until killed.
    pub fn deaf() -> Spawned {
        let (_in_r, in_w) = io::pipe().unwrap();
        let (out_r, out_w) = io::pipe().unwrap();
        let (err_r, err_w) = io::pipe().unwrap();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (done_tx, done) = mpsc::channel();
        std::thread::spawn(move || {
            let _keep = (out_w, err_w, _in_r);
            let _ = stop_rx.recv();
            let _ = done_tx.send(137);
        });
        Spawned { stdin: Box::new(in_w), stdout: Box::new(out_r), stderr: Box::new(err_r), proc: Box::new(FakeProc { stop: Some(stop_tx), done, code: None }) }
    }

    /// An `su -c <program>` running one framed command (`program` holds `init_line` and
    /// `command_line`): answers it with `answer` and exits.
    pub fn oneshot(program: &str, answer: impl Fn(&str) -> Answer) -> Spawned {
        let (_in_r, in_w) = io::pipe().unwrap();
        let (out_r, mut out_w) = io::pipe().unwrap();
        let (err_r, err_w) = io::pipe().unwrap();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (done_tx, done) = mpsc::channel();
        let (script, marker) = parse_command(program).expect("a framed command");
        match answer(&script) {
            Answer::Out(code, out, err) | Answer::After(_, code, out, err) => {
                let _ = out_w.write_all(&frame(&marker, code, &out, &err));
                drop((out_w, err_w, _in_r));
                let _ = done_tx.send(0);
            }
            Answer::Hang => {
                std::thread::spawn(move || {
                    let _keep = (out_w, err_w, _in_r);
                    let _ = stop_rx.recv();
                    let _ = done_tx.send(137);
                });
            }
        }
        Spawned { stdin: Box::new(in_w), stdout: Box::new(out_r), stderr: Box::new(err_r), proc: Box::new(FakeProc { stop: Some(stop_tx), done, code: None }) }
    }

    /// A shell that can't be killed (KernelSU: the escalated `su` is root, the app's kill
    /// is refused) and that never answers. With `close_output`, its pipes close at once. The
    /// flag says it was handed to a reaper.
    pub fn unkillable(close_output: bool) -> (Spawned, Arc<AtomicBool>) {
        /// Set when it is handed to a reaper.
        struct Unkillable(Arc<AtomicBool>);
        impl Proc for Unkillable {
            fn wait_for(&mut self, wait: Duration) -> Option<i32> {
                std::thread::sleep(wait);
                None
            }
            fn kill(&mut self) -> bool {
                false
            }
            fn reap(self: Box<Self>) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let (_in_r, in_w) = io::pipe().unwrap();
        let (out_r, out_w) = io::pipe().unwrap();
        let (err_r, err_w) = io::pipe().unwrap();
        if !close_output {
            std::mem::forget((out_w, err_w, _in_r));
        }
        let reaped = Arc::new(AtomicBool::new(false));
        (Spawned { stdin: Box::new(in_w), stdout: Box::new(out_r), stderr: Box::new(err_r), proc: Box::new(Unkillable(reaped.clone())) }, reaped)
    }

    /// A shell whose set-up fails: `mktemp` complains, and the shell says so and exits.
    pub fn init_fails() -> Spawned {
        let (in_r, in_w) = io::pipe().unwrap();
        let (out_r, mut out_w) = io::pipe().unwrap();
        let (err_r, mut err_w) = io::pipe().unwrap();
        let (done_tx, done) = mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = io::BufReader::new(in_r).read_line(&mut line);
            let marker = marker_in(&line).expect("the marker is in the init line");
            let _ = err_w.write_all(b"mktemp: Read-only file system\n");
            let _ = out_w.write_all(format!("\n{marker}{INIT_FAILED}\n").as_bytes());
            drop((out_w, err_w));
            let _ = done_tx.send(1);
        });
        Spawned { stdin: Box::new(in_w), stdout: Box::new(out_r), stderr: Box::new(err_r), proc: Box::new(FakeProc { stop: None, done, code: None }) }
    }

    /// An `su` that refuses: says so on stderr and exits 1 without reading anything.
    pub fn refusing() -> Spawned {
        let (_in_r, in_w) = io::pipe().unwrap();
        let (out_r, out_w) = io::pipe().unwrap();
        let (err_r, mut err_w) = io::pipe().unwrap();
        let (done_tx, done) = mpsc::channel();
        let _ = err_w.write_all(b"su: permission denied\n");
        drop((err_w, out_w, _in_r));
        let _ = done_tx.send(1);
        Spawned { stdin: Box::new(in_w), stdout: Box::new(out_r), stderr: Box::new(err_r), proc: Box::new(FakeProc { stop: None, done, code: None }) }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::{frame, Answer};
    use super::*;
    use std::sync::atomic::Ordering;

    const M: &str = "OSRS_FRAME_abc123";

    /// Every byte value, a line that looks like a header, and a stray marker.
    fn nasty() -> Vec<u8> {
        let mut v: Vec<u8> = (0..=255u8).collect();
        v.extend_from_slice(format!("\n{M} 0 0 0\n{M} 1 2 3\n\r\n").as_bytes());
        v
    }

    /// A frame is read by its lengths: binary bytes and marker-like text inside a file
    /// come back exactly; noise before the header is skipped; nothing is taken before
    /// the whole frame is there.
    #[test]
    fn frames_are_read_by_length() {
        let data = nasty();
        let mut buf = b"some shell noise without newline".to_vec();
        buf.extend(frame(M, 0, &data, b"warn\n"));
        buf.extend(frame(M, 3, b"", &nasty()));
        let first_len = buf.len() - frame(M, 3, b"", &nasty()).len();
        // Byte by byte: nothing until the first frame is whole.
        for n in 0..first_len {
            assert_eq!(parse_frame(&buf[..n], M), Frame::More, "at {n}");
        }
        let Frame::Done(out, used) = parse_frame(&buf, M) else { panic!("no frame") };
        assert_eq!(used, first_len);
        assert_eq!(out, CmdOut { code: Some(0), stdout: data, stderr: b"warn\n".to_vec() });
        let Frame::Done(out, used) = parse_frame(&buf[first_len..], M) else { panic!("no second frame") };
        assert_eq!(used, buf.len() - first_len);
        assert_eq!(out, CmdOut { code: Some(3), stdout: Vec::new(), stderr: nasty() });
        // Another session's marker is not ours; a broken header is an error.
        assert_eq!(parse_frame(&frame("OSRS_FRAME_other", 0, b"x", b""), M), Frame::More);
        assert!(matches!(parse_frame(format!("\n{M} zero 1 2\n").as_bytes(), M), Frame::Bad(_)));
        assert!(matches!(parse_frame(format!("\n{M} 0 1\n").as_bytes(), M), Frame::Bad(_)));
        // `wc -c` may pad its numbers.
        let Frame::Done(out, _) = parse_frame(format!("\n{M} 4    2       0\nhi").as_bytes(), M) else { panic!() };
        assert_eq!((out.code, out.stdout), (Some(4), b"hi".to_vec()));
    }

    /// The script goes to the shell whole and quoted, in a subshell with no stdin, its
    /// output in files, then the header and both files.
    #[test]
    fn command_line_wraps_the_script() {
        let line = command_line("cat -- '/a b/it'\\''s'", M);
        assert!(line.starts_with(r#"{ [ -L "$__osrs_d" ] || [ ! -d "$__osrs_d" ]; } && { echo 'the root shell folder was replaced; stopping' >&2; exit 1; }; touch -- "$__osrs_d" 2>/dev/null; "#), "{line}");
        assert!(line.contains(r#"; ( eval 'cat -- '\''/a b/it'\''\'\'''\''s'\''' ) </dev/null >"$__osrs_d/o" 2>"$__osrs_d/e"; __osrs_c=$?; "#), "{line}");
        assert!(line.contains(&format!("printf '\\n%s %s %s %s\\n' {M} \"$__osrs_c\" ")), "{line}");
        assert!(line.ends_with("cat -- \"$__osrs_d/o\" \"$__osrs_d/e\"\n"), "{line}");
        // Ends in its only newline (a script holding newlines inside quotes keeps them).
        assert_eq!(line.matches('\n').count(), 1);
        assert_eq!(fake::parse_command(&line).unwrap().0, "cat -- '/a b/it'\\''s'");
        let init = init_line("/data/a b", M);
        assert!(init.starts_with("find '/data/a b' -maxdepth 1 -name 'osrs-sh.*' -type d -mmin +10 -exec rm -rf -- {} + 2>/dev/null; "), "{init}");
        assert!(init.contains(&format!("__osrs_d=$(mktemp -d '/data/a b'/osrs-sh.XXXXXX) || {{ printf '\\n%s\\n' {M}_INIT_FAILED; exit 1; }}; ")), "{init}");
        assert!(init.ends_with(&format!("EXIT; printf '\\n%s\\n' {M}_READY\n")), "{init}");
    }

    /// The frame costs as few processes as it can: the sizes of both output files come from
    /// one `stat`, not a command substitution and a `wc` each.
    #[test]
    fn the_frame_sizes_both_files_with_one_command() {
        let line = command_line("true", M);
        assert!(!line.contains("wc -c"), "{line}");
        assert_eq!(line.matches("$(").count(), 1, "{line}");
        assert!(line.contains(r#"$(stat -c %s -- "$__osrs_d/o" "$__osrs_d/e")"#), "{line}");
    }

    /// Many commands go through one shell, each with its own exit code, stdout and
    /// stderr; binary output comes back exactly.
    #[test]
    fn one_session_runs_many_commands() {
        let sp = fake::shell(b"Welcome to the shell\n", |s| match s {
            "ok" => Answer::Out(0, nasty(), Vec::new()),
            "missing" => Answer::Out(3, Vec::new(), b"OSRS_NOT_FOUND\n".to_vec()),
            "symlink" => Answer::Out(4, b"partial".to_vec(), b"OSRS_SYMLINK\n".to_vec()),
            _ => Answer::Out(127, Vec::new(), b"not found\n".to_vec()),
        });
        let mut s = Session::start(sp, "/tmp");
        let t = Duration::from_secs(10);
        assert_eq!(s.run("ok", t).unwrap(), CmdOut { code: Some(0), stdout: nasty(), stderr: Vec::new() });
        let out = s.run("missing", t).unwrap();
        assert_eq!((out.code, out.stderr_text().as_str()), (Some(3), "OSRS_NOT_FOUND\n"));
        assert!(!out.success());
        let out = s.run("symlink", t).unwrap();
        assert_eq!((out.code, out.stdout.as_slice()), (Some(4), b"partial".as_slice()));
        assert_eq!(s.run("what", t).unwrap().code, Some(127));
        assert!(s.run("ok", t).unwrap().success());
        assert!(!s.ended());
    }

    /// A command that doesn't answer in time kills the shell: `TimedOut`, and the
    /// session runs nothing more.
    #[test]
    fn a_hung_command_kills_the_session() {
        let sp = fake::shell(b"", |s| if s == "hang" { Answer::Hang } else { Answer::Out(0, b"y".to_vec(), Vec::new()) });
        let mut s = Session::start(sp, "/tmp");
        assert!(s.run("quick", Duration::from_secs(10)).unwrap().success());
        let start = Instant::now();
        let e = s.run("hang", Duration::from_millis(200)).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(e.kind(), io::ErrorKind::TimedOut);
        assert!(e.to_string().contains("did not answer within"), "{e}");
        assert!(s.ended());
        assert!(!s.run("quick", Duration::from_secs(10)).unwrap().success(), "a killed shell runs nothing");
    }

    /// Runs `f` on a thread; panics if it takes longer than `limit`.
    fn bounded<T: Send + 'static>(limit: Duration, f: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        rx.recv_timeout(limit).expect("blocked: waited on a process that can't be killed")
    }

    /// A kill that is refused (KernelSU) must not hang the command that timed out.
    #[test]
    fn answer_times_out_when_kill_fails() {
        let (sp, reaped) = fake::unkillable(false);
        let mut s = Session::start(sp, "/tmp");
        let timeout = Duration::from_millis(300);
        let (s, e) = bounded(timeout + Duration::from_secs(1), move || {
            let e = s.run("hang", timeout).unwrap_err();
            (s, e)
        });
        assert_eq!(e.kind(), io::ErrorKind::TimedOut);
        assert!(s.ended());
        assert!(reaped.load(Ordering::SeqCst), "the child goes to a reaper");
    }

    /// Nor may ending or dropping a session whose shell can't be killed wait on it.
    #[test]
    fn end_and_drop_dont_block_when_kill_fails() {
        // `end`: the shell closed its pipes but the process stays (2 s grace, 1 s for stderr).
        let (sp, reaped) = fake::unkillable(true);
        let mut s = Session::start(sp, "/tmp");
        let out = bounded(Duration::from_secs(4), move || {
            let out = s.answer(Duration::from_secs(10)).unwrap();
            assert!(s.ended());
            out
        });
        assert_eq!(out.code, None);
        assert!(reaped.load(Ordering::SeqCst));
        // `drop`: 0.5 s grace.
        let (sp, reaped) = fake::unkillable(false);
        let s = Session::start(sp, "/tmp");
        bounded(Duration::from_millis(1500), move || drop(s));
        assert!(reaped.load(Ordering::SeqCst));
    }

    /// A shell whose set-up fails says so: an `InitFailed` error carrying the shell's
    /// words, for this and every later command, never a plain failed command.
    #[test]
    fn a_failed_init_is_an_error_with_its_words() {
        let mut s = Session::start(fake::init_fails(), "/tmp");
        for _ in 0..2 {
            let e = s.run("true", Duration::from_secs(10)).unwrap_err();
            assert!(is_init_failure(&e), "{e}");
            assert!(e.to_string().contains("mktemp: Read-only file system"), "{e}");
            assert!(e.to_string().contains("could not start"), "{e}");
        }
        assert!(s.ended());
    }

    /// An `su` that refuses ends at once: every command fails with no exit code (never a
    /// command's own code, so `pidof`'s 1 can't read as "not running") and su's words.
    #[test]
    fn a_refused_shell_fails_every_command() {
        let mut s = Session::start(fake::refusing(), "/tmp");
        let out = s.run("true", Duration::from_secs(10)).unwrap();
        assert_eq!(out.code, None);
        assert!(out.stderr_text().contains("su: permission denied"), "{}", out.stderr_text());
        assert!(s.ended());
        assert_eq!(s.run("true", Duration::from_secs(10)).unwrap(), out);
        assert_eq!(out.status(), "the root shell ended");
    }
}
