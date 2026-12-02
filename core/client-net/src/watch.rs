//! A thread that waits on the game socket and calls a wake when a datagram is waiting, so a frame
//! slowed in Low-Power Mode ends its wait at once. It reads nothing: the frame reads the socket as
//! every frame does, then re-arms the watch ([`crate::watch::PacketWatch::arm`]).

use std::io;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};

const KEY: usize = 7;

/// The watch on one socket. Dropping it stops the thread.
#[derive(Debug)]
pub struct PacketWatch {
    poller: Arc<polling::Poller>,
    rearm: Option<mpsc::Sender<()>>,
    stop: Arc<AtomicBool>,
    armed: Arc<AtomicBool>,
    woken: Arc<AtomicU64>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl PacketWatch {
    /// Watch `socket` (a clone of the game's, non-blocking) and call `wake` when a datagram waits
    /// on it, once until the next [`Self::arm`].
    ///
    /// # Errors
    /// The system's poller would not open or would not take the socket.
    pub fn start(socket: UdpSocket, wake: Box<dyn Fn() + Send>) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        let poller = Arc::new(polling::Poller::new()?);
        // SAFETY: the socket moves into the thread below, which deletes it from the poller
        // before it drops it, so the poller never holds a closed socket.
        #[allow(unsafe_code)]
        unsafe {
            poller.add(&socket, polling::Event::readable(KEY))?;
        }
        let (rearm, rearmed) = mpsc::channel::<()>();
        let stop = Arc::new(AtomicBool::new(false));
        let armed = Arc::new(AtomicBool::new(true));
        let woken = Arc::new(AtomicU64::new(0));
        let thread = {
            let (poller, stop, armed, woken) = (
                Arc::clone(&poller),
                Arc::clone(&stop),
                Arc::clone(&armed),
                Arc::clone(&woken),
            );
            std::thread::Builder::new()
                .name("packet-watch".into())
                .spawn(move || {
                    let mut events = polling::Events::new();
                    while !stop.load(Ordering::Acquire) {
                        events.clear();
                        if let Err(e) = poller.wait(&mut events, None) {
                            tracing::debug!("the packet watch's wait failed: {e}");
                            break;
                        }
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        if !events.iter().any(|e| e.key == KEY) {
                            continue;
                        }
                        armed.store(false, Ordering::Release);
                        woken.fetch_add(1, Ordering::Relaxed);
                        wake();
                        if rearmed.recv().is_err() || stop.load(Ordering::Acquire) {
                            break;
                        }
                        if let Err(e) = poller.modify(&socket, polling::Event::readable(KEY)) {
                            tracing::debug!("the packet watch would not re-arm: {e}");
                            break;
                        }
                    }
                    let _ = poller.delete(&socket);
                })?
        };
        Ok(Self {
            poller,
            rearm: Some(rearm),
            stop,
            armed,
            woken,
            thread: Some(thread),
        })
    }

    /// Watch again after the frame read the socket. A datagram still waiting wakes at once.
    pub fn arm(&self) {
        if !self.armed.swap(true, Ordering::AcqRel) {
            if let Some(tx) = &self.rearm {
                let _ = tx.send(());
            }
        }
    }

    /// How many times a datagram woke the watch.
    #[must_use]
    pub fn woken(&self) -> u64 {
        self.woken.load(Ordering::Relaxed)
    }
}

impl Drop for PacketWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.poller.notify();
        drop(self.rearm.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A datagram wakes the watch once; it stays quiet until re-armed, wakes again at once while
    /// the datagram is unread, and after a read waits for the next one. Dropped, it stops.
    #[test]
    fn a_datagram_wakes_the_watch_once_until_it_is_armed_again() {
        let me = UdpSocket::bind("127.0.0.1:0").unwrap();
        me.set_nonblocking(true).unwrap();
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let (tx, rx) = mpsc::channel();
        let watch = PacketWatch::start(
            me.try_clone().unwrap(),
            Box::new(move || {
                let _ = tx.send(());
            }),
        )
        .unwrap();
        let quiet = Duration::from_millis(150);
        assert!(rx.recv_timeout(quiet).is_err(), "nothing sent, no wake");

        peer.send_to(b"tell", me.local_addr().unwrap()).unwrap();
        rx.recv_timeout(Duration::from_secs(2)).expect("woken");
        assert!(rx.recv_timeout(quiet).is_err(), "once until armed");

        watch.arm();
        rx.recv_timeout(Duration::from_secs(2))
            .expect("still unread, woken again");

        let mut buf = [0u8; 64];
        assert_eq!(me.recv_from(&mut buf).unwrap().0, 4);
        watch.arm();
        assert!(rx.recv_timeout(quiet).is_err(), "read, no wake");

        peer.send_to(b"another", me.local_addr().unwrap()).unwrap();
        rx.recv_timeout(Duration::from_secs(2))
            .expect("the next one");
        assert_eq!(watch.woken(), 3);
        drop(watch);
        assert_eq!(
            me.recv_from(&mut buf).unwrap().0,
            7,
            "the watch read nothing"
        );
    }
}
