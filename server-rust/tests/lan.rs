use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use wot_offline_server::{
    CLIENT_BUILD,
    geometry::{Triangle, Vec3, World},
    transport,
};

struct Server {
    address: std::net::SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let world = World::new(vec![Triangle {
            vertices: [
                Vec3([-5.0, -5.0, 5.0]),
                Vec3([5.0, -5.0, 5.0]),
                Vec3([0.0, 5.0, 5.0]),
            ],
            instance_id: 12,
            material_index: 3,
        }])
        .unwrap();
        let thread = thread::spawn(move || transport::serve(listener, world, stopping).unwrap());
        Self {
            address,
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.thread.take().unwrap().join().unwrap();
    }
}

struct Client(BufReader<TcpStream>);

impl Client {
    fn connect(server: &Server, name: &str) -> (Self, Value) {
        let socket = TcpStream::connect(server.address).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        socket
            .set_write_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut client = Self(BufReader::new(socket));
        client.send(json!({"type":"hello","protocol":6,"client_build":CLIENT_BUILD,"name":name}));
        let welcome = client.until(|v| v["type"] == "welcome");
        (client, welcome)
    }

    fn send(&mut self, message: Value) {
        let mut bytes = serde_json::to_vec(&message).unwrap();
        bytes.push(b'\n');
        self.0.get_mut().write_all(&bytes).unwrap();
    }

    fn until(&mut self, predicate: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for server transition"
            );
            let mut line = String::new();
            assert!(
                self.0.read_line(&mut line).unwrap() > 0,
                "connection closed before acknowledgement"
            );
            let message: Value = serde_json::from_str(&line).unwrap();
            if predicate(&message) {
                return message;
            }
        }
    }
}

#[test]
fn two_clients_share_room_projectile_terminal_and_host_handoff() {
    let server = Server::start();
    let (mut host, host_welcome) = Client::connect(&server, "Host");
    let (mut guest, guest_welcome) = Client::connect(&server, "Guest");
    assert_eq!(host_welcome["simulation"], "rust");
    assert_eq!(host_welcome["gameplay_ready"], false);
    let lobby = host.until(|v| v["type"] == "lobby" && v["players"].as_array().unwrap().len() == 2);
    assert_eq!(lobby["host_player_id"], host_welcome["player_id"]);
    assert_eq!(lobby["players"][0]["team"], 1);
    assert_eq!(lobby["players"][1]["team"], 2);

    host.send(json!({"type":"raycast","request_id":1,"start":[0,0,0],"end":[0,0,10]}));
    let ray = host.until(|v| v["type"] == "reply" && v["request_id"] == 1);
    assert_eq!(ray["hit"]["instance_id"], 12);
    assert_eq!(ray["hit"]["fraction"], 0.5);

    let launch = json!({"type":"launch_query","request_id":2,"position":[0,0,0],"velocity":[0,0,10],"acceleration":[0,0,0],"lifetime_us":1_000_000});
    host.send(launch.clone());
    let admitted = host.until(|v| v["type"] == "reply" && v["request_id"] == 2);
    // A retry must acknowledge the same projectile, rather than fire a second one.
    host.send(launch);
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 2),
        admitted
    );
    let guest_launch = guest.until(|v| v["type"] == "projectile_launch");
    assert_eq!(guest_launch["projectile"]["id"], admitted["projectile_id"]);

    // Accepted flight survives disconnection. The guest receives its terminal result.
    host.send(json!({"type":"leave","request_id":3}));
    assert_eq!(
        host.until(|v| v["type"] == "reply" && v["request_id"] == 3)["ok"],
        true
    );
    let lobby =
        guest.until(|v| v["type"] == "lobby" && v["players"].as_array().unwrap().len() == 1);
    assert_eq!(lobby["host_player_id"], guest_welcome["player_id"]);
    let terminal = guest.until(|v| v["type"] == "projectile_terminal");
    assert_eq!(terminal["terminal"]["id"], admitted["projectile_id"]);
    assert_eq!(terminal["terminal"]["outcome"], "hit");
    assert_eq!(terminal["terminal"]["hit"]["instance_id"], 12);
    let age = terminal["terminal"]["age_us"].as_f64().unwrap();
    assert!((age - 500_000.0).abs() < 1e-6);
}

#[test]
fn bad_peer_and_old_protocol_do_not_break_a_healthy_room() {
    let server = Server::start();
    let (mut healthy, _) = Client::connect(&server, "Healthy");
    let mut old = Client(BufReader::new(TcpStream::connect(server.address).unwrap()));
    old.0
        .get_mut()
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    old.send(json!({"type":"hello","protocol":5,"client_build":CLIENT_BUILD,"name":"Old"}));
    assert_eq!(
        old.until(|v| v["type"] == "error")["code"],
        "protocol_mismatch"
    );
    let mut line = String::new();
    assert_eq!(old.0.read_line(&mut line).unwrap(), 0);

    healthy.0.get_mut().write_all(b"{bad json}\n").unwrap();
    assert_eq!(
        healthy.until(|v| v["type"] == "error")["code"],
        "invalid_message"
    );
    healthy.send(json!({"type":"ping","request_id":1}));
    assert_eq!(healthy.until(|v| v["type"] == "reply")["ok"], true);
    healthy.send(json!({"type":"set_team","request_id":1,"team":2}));
    assert_eq!(
        healthy.until(|v| v["type"] == "reply")["code"],
        "request_id_reused"
    );
    healthy.send(json!({"type":"ping","request_id":2}));
    assert_eq!(healthy.until(|v| v["type"] == "reply")["ok"], true);
}
