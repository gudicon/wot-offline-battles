//! Bounded newline-JSON TCP transport. One thread owns the room; socket I/O never holds it.
use crate::environment::Environment;
use crate::geometry::World;
use crate::room::{Command, Room};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const MAX_LINE: usize = 16 * 1024;
const MAX_CONNECTIONS: usize = 64;
/// Must hold the answers to everything which `room` admits from one player at once.
const MAX_RELIABLE_MESSAGES: usize = 512;
const MAX_RELIABLE_BYTES: usize = 1024 * 1024;

#[derive(Default)]
struct Outbound {
    reliable: VecDeque<Vec<u8>>,
    bytes: usize,
    snapshot: Option<Vec<u8>>,
    closing: bool,
}

struct Shared {
    output: Mutex<Outbound>,
    ready: Condvar,
    closed: AtomicBool,
}

#[derive(Clone)]
pub struct Peer(Arc<Shared>);

impl Default for Peer {
    fn default() -> Self {
        Self(Arc::new(Shared {
            output: Mutex::new(Outbound::default()),
            ready: Condvar::new(),
            closed: AtomicBool::new(false),
        }))
    }
}

impl Peer {
    pub fn send(&self, message: Value) {
        self.enqueue(message, false);
    }
    pub fn send_and_close(&self, message: Value) {
        self.enqueue(message, true);
    }

    fn enqueue(&self, message: Value, closing: bool) {
        if self.closed() {
            return;
        }
        let mut bytes = serde_json::to_vec(&message).expect("server payload is JSON");
        bytes.push(b'\n');
        let mut output = self.0.output.lock().unwrap();
        if output.closing {
            return;
        }
        if output.reliable.len() >= MAX_RELIABLE_MESSAGES
            || output.bytes + bytes.len() > MAX_RELIABLE_BYTES
        {
            drop(output);
            self.close();
            return;
        }
        output.bytes += bytes.len();
        output.reliable.push_back(bytes);
        output.closing = closing;
        self.0.ready.notify_one();
    }

    pub fn snapshot(&self, message: Value) {
        if self.closed() {
            return;
        }
        let mut bytes = serde_json::to_vec(&message).expect("snapshot is JSON");
        bytes.push(b'\n');
        let mut output = self.0.output.lock().unwrap();
        if output.closing {
            return;
        }
        output.snapshot = Some(bytes);
        self.0.ready.notify_one();
    }

    pub fn closed(&self) -> bool {
        self.0.closed.load(Ordering::Acquire)
    }
    pub fn close(&self) {
        let _output = self.0.output.lock().unwrap();
        self.0.closed.store(true, Ordering::Release);
        self.0.ready.notify_all();
    }
}

enum Event {
    Command(u64, Peer, Box<Command>),
    Disconnected(u64),
}

struct Connection {
    peer: Peer,
    reader: JoinHandle<()>,
    writer: JoinHandle<()>,
}

impl Connection {
    fn join(self) {
        self.peer.close();
        let _ = self.reader.join();
        let _ = self.writer.join();
    }
}

/// An accepted Windows socket inherits the listener's nonblocking mode, in which
/// a read never waits for its timeout and the reader spins on a whole core.
fn wait_for_input(socket: &TcpStream) -> io::Result<()> {
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(Duration::from_millis(250)))
}

fn connect(id: u64, socket: TcpStream, events: mpsc::SyncSender<Event>) -> io::Result<Connection> {
    socket.set_nodelay(true)?;
    wait_for_input(&socket)?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut writer_socket = socket.try_clone()?;
    let peer = Peer::default();
    let writer_peer = peer.clone();
    let writer = thread::spawn(move || {
        loop {
            let payload = {
                let mut output = writer_peer.0.output.lock().unwrap();
                while output.reliable.is_empty()
                    && output.snapshot.is_none()
                    && !output.closing
                    && !writer_peer.closed()
                {
                    output = writer_peer.0.ready.wait(output).unwrap();
                }
                if writer_peer.closed() {
                    break;
                }
                if let Some(bytes) = output.reliable.pop_front() {
                    output.bytes -= bytes.len();
                    Some(bytes)
                } else if output.closing {
                    None
                } else {
                    output.snapshot.take()
                }
            };
            let Some(payload) = payload else {
                break;
            };
            if writer_socket.write_all(&payload).is_err() {
                break;
            }
        }
        writer_peer.close();
        let _ = writer_socket.shutdown(Shutdown::Both);
    });
    let reader_peer = peer.clone();
    let reader = thread::spawn(move || {
        read_commands(id, socket, &reader_peer, &events);
        let closing = reader_peer.0.output.lock().unwrap().closing;
        if !closing {
            reader_peer.close();
        }
        let _ = events.try_send(Event::Disconnected(id));
    });
    Ok(Connection {
        peer,
        reader,
        writer,
    })
}

fn read_commands(id: u64, mut socket: TcpStream, peer: &Peer, events: &mpsc::SyncSender<Event>) {
    let start = Instant::now();
    let mut hello_received = false;
    let mut line = Vec::new();
    let mut buffer = [0; 4096];
    while !peer.closed() {
        if !hello_received && start.elapsed() > Duration::from_secs(10) {
            return;
        }
        let count = match socket.read(&mut buffer) {
            Ok(0) => return,
            Ok(count) => count,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(_) => return,
        };
        for &byte in &buffer[..count] {
            if byte == b'\n' {
                let command: Command = match serde_json::from_slice(&line) {
                    Ok(command) => command,
                    Err(_) => {
                        peer.send(json!({"type":"error", "code":"invalid_message"}));
                        line.clear();
                        continue;
                    }
                };
                if matches!(command, Command::Hello { .. }) {
                    hello_received = true;
                }
                if events
                    .try_send(Event::Command(id, peer.clone(), Box::new(command)))
                    .is_err()
                {
                    return;
                }
                line.clear();
            } else {
                if line.len() >= MAX_LINE {
                    peer.send_and_close(json!({"type":"error", "code":"message_too_large"}));
                    return;
                }
                line.push(byte);
            }
        }
    }
}

/// Serve until the caller sets stop. No subprocesses, game installation or Python imports.
pub fn serve(
    listener: TcpListener,
    world: World,
    environment: Option<Environment>,
    vehicles: Option<crate::vehicle::Catalogue>,
    physics: Option<crate::physics::Parameters>,
    vehicle_geometry: Option<crate::vehicle_geometry::GeometryCatalogue>,
    stop: Arc<AtomicBool>,
) -> io::Result<()> {
    let room = Room::new(world, environment, vehicles, physics, vehicle_geometry)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    serve_room(listener, room, stop)
}

/// Serve a fully assembled room, including an optional explicit tank profile.
pub fn serve_room(listener: TcpListener, mut room: Room, stop: Arc<AtomicBool>) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    let (sender, receiver) = mpsc::sync_channel(1024);
    let mut connections: Vec<Connection> = Vec::new();
    let mut next_id = 0u64;
    let start = Instant::now();
    let mut tick = 0u64;
    let result = (|| {
        while !stop.load(Ordering::Acquire) {
            // Bound ingress work so a busy LAN cannot starve fixed simulation time.
            for _ in 0..16 {
                match listener.accept() {
                    Ok((socket, _)) => {
                        if connections.len() >= MAX_CONNECTIONS {
                            drop(socket);
                            continue;
                        }
                        next_id = next_id
                            .checked_add(1)
                            .ok_or_else(|| io::Error::other("connection id exhausted"))?;
                        connections.push(connect(next_id, socket, sender.clone())?);
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error),
                }
            }
            for _ in 0..256 {
                match receiver.try_recv() {
                    Ok(Event::Command(id, peer, command)) if !peer.closed() => {
                        room.command(id, &peer, *command)
                    }
                    Ok(Event::Disconnected(id)) => room.disconnect(id),
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
            let due = (start.elapsed().as_nanos() * crate::TICK_HZ as u128 / 1_000_000_000) as u64;
            // Every due tick is consumed. Work is interleaved with ingress in bounded batches.
            for _ in 0..(due - tick).min(8) {
                room.tick();
                tick += 1;
            }
            let mut index = 0;
            while index < connections.len() {
                if connections[index].reader.is_finished()
                    && connections[index].writer.is_finished()
                {
                    connections.swap_remove(index).join();
                } else {
                    index += 1;
                }
            }
            if tick >= due {
                thread::sleep(Duration::from_millis(1));
            }
        }
        Ok(())
    })();
    for connection in &connections {
        connection.peer.close();
    }
    for connection in connections {
        connection.join();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reader_sleeps_while_its_client_is_silent() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let _client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(error) => assert_eq!(error.kind(), io::ErrorKind::WouldBlock),
            }
        };
        wait_for_input(&socket).unwrap();
        let start = Instant::now();
        assert!(socket.read(&mut [0; 16]).is_err());
        assert!(start.elapsed() >= Duration::from_millis(200));
    }

    #[test]
    fn superseded_snapshots_never_discard_terminals() {
        let peer = Peer::default();
        peer.snapshot(json!({"revision":1}));
        peer.send(json!({"type":"projectile_terminal", "id":4}));
        peer.snapshot(json!({"revision":2}));
        let output = peer.0.output.lock().unwrap();
        assert_eq!(output.reliable.len(), 1);
        assert_eq!(
            serde_json::from_slice::<Value>(output.snapshot.as_ref().unwrap()).unwrap()["revision"],
            2
        );
    }

    #[test]
    fn slow_peer_failure_is_contained_to_its_own_outbox() {
        let slow = Peer::default();
        let healthy = Peer::default();
        for _ in 0..=MAX_RELIABLE_MESSAGES {
            slow.send(json!({"type":"event"}));
        }
        assert!(slow.closed());
        healthy.send(json!({"type":"event"}));
        assert!(!healthy.closed());
    }
}
