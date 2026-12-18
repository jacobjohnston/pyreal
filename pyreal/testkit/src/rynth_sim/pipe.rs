//! The sim server as a child process, and its pipe (the frames are `empyrean-sim`'s: `S` steps
//! with the client's datagrams, `R` answers with the server's and its facts).

use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// The server, started and greeted.
#[derive(Debug)]
pub struct Server {
    child: Child,
    to: BufWriter<ChildStdin>,
    from: BufReader<ChildStdout>,
    /// What it said at start: the account, the character and the items it made.
    pub hello: serde_json::Value,
}

/// One step's answer.
#[derive(Debug, Default)]
pub struct Reply {
    pub seconds: f64,
    pub datagrams: Vec<(u8, Vec<u8>)>,
    pub facts: Vec<serde_json::Value>,
}

fn read_u32(r: &mut impl Read) -> std::io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_bytes(r: &mut impl Read) -> std::io::Result<Vec<u8>> {
    let n = read_u32(r)? as usize;
    let mut b = vec![0u8; n];
    r.read_exact(&mut b)?;
    Ok(b)
}

impl Server {
    /// Start `binary` with `args` (and a `--console` for each of `console`) and read its hello.
    ///
    /// # Errors
    /// A server that does not start, or says why it cannot.
    pub fn start(binary: &Path, args: &[String], console: &[String]) -> Result<Self, String> {
        let mut cmd = Command::new(binary);
        cmd.args(args);
        for line in console {
            cmd.arg("--console").arg(line);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("{}: {e}", binary.display()))?;
        let to = BufWriter::new(child.stdin.take().ok_or("no pipe to the server")?);
        let from = BufReader::new(child.stdout.take().ok_or("no pipe from the server")?);
        let mut s = Self {
            child,
            to,
            from,
            hello: serde_json::Value::Null,
        };
        let mut tag = [0u8; 1];
        s.from
            .read_exact(&mut tag)
            .map_err(|e| format!("the server said nothing: {e}"))?;
        let body = read_bytes(&mut s.from).map_err(|e| e.to_string())?;
        match tag[0] {
            b'H' => {
                s.hello = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
                Ok(s)
            }
            b'E' => Err(format!(
                "the server stopped: {}",
                String::from_utf8_lossy(&body)
            )),
            other => Err(format!("the server began with {other}")),
        }
    }

    /// Ask for `ticks` server ticks, handing over the client's datagrams and console lines to run
    /// first.
    ///
    /// # Errors
    /// A pipe that will not take it.
    pub fn send_step(
        &mut self,
        ticks: u32,
        datagrams: &[(u8, Vec<u8>)],
        console: &[String],
    ) -> Result<(), String> {
        let mut frame =
            Vec::with_capacity(9 + datagrams.iter().map(|d| d.1.len() + 5).sum::<usize>());
        frame.push(b'S');
        frame.extend_from_slice(&ticks.to_le_bytes());
        let n = u32::try_from(datagrams.len()).map_err(|_| "too many datagrams")?;
        frame.extend_from_slice(&n.to_le_bytes());
        for (port, bytes) in datagrams {
            frame.push(*port);
            let len = u32::try_from(bytes.len()).map_err(|_| "a datagram too long")?;
            frame.extend_from_slice(&len.to_le_bytes());
            frame.extend_from_slice(bytes);
        }
        let n = u32::try_from(console.len()).map_err(|_| "too many console lines")?;
        frame.extend_from_slice(&n.to_le_bytes());
        for line in console {
            let len = u32::try_from(line.len()).map_err(|_| "a console line too long")?;
            frame.extend_from_slice(&len.to_le_bytes());
            frame.extend_from_slice(line.as_bytes());
        }
        self.to
            .write_all(&frame)
            .and_then(|()| self.to.flush())
            .map_err(|e| format!("the server is gone: {e}"))
    }

    /// The answer to the last step.
    ///
    /// # Errors
    /// A server that stopped or answered with something else.
    pub fn read_reply(&mut self) -> Result<Reply, String> {
        let r = &mut self.from;
        let mut tag = [0u8; 1];
        r.read_exact(&mut tag)
            .map_err(|e| format!("the server is gone: {e}"))?;
        if tag[0] == b'E' {
            let body = read_bytes(r).map_err(|e| e.to_string())?;
            return Err(format!(
                "the server stopped: {}",
                String::from_utf8_lossy(&body)
            ));
        }
        if tag[0] != b'R' {
            return Err(format!("the server answered with {}", tag[0]));
        }
        let io = |e: std::io::Error| e.to_string();
        let mut secs = [0u8; 8];
        r.read_exact(&mut secs).map_err(io)?;
        let mut reply = Reply {
            seconds: f64::from_le_bytes(secs),
            ..Reply::default()
        };
        for _ in 0..read_u32(r).map_err(io)? {
            let mut port = [0u8; 1];
            r.read_exact(&mut port).map_err(io)?;
            reply.datagrams.push((port[0], read_bytes(r).map_err(io)?));
        }
        for _ in 0..read_u32(r).map_err(io)? {
            let body = read_bytes(r).map_err(io)?;
            if let Ok(v) = serde_json::from_slice(&body) {
                reply.facts.push(v);
            }
        }
        Ok(reply)
    }

    /// End the run and wait for the server to go.
    pub fn quit(mut self) {
        let _ = self.to.write_all(b"Q").and_then(|()| self.to.flush());
        drop(self.to);
        let _ = self.child.wait();
    }
}
