"""The protocol-6 development adapter never imports an engine or v5 client."""
import importlib.util
import json
from pathlib import Path
import socket
import unittest


PATH = Path(__file__).resolve().parents[1] / 'src/res/scripts/client/gui/mods/offline_lan_0922/rust_client.py'
SPEC = importlib.util.spec_from_file_location('rust_connection_under_test', PATH)
client = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(client)


def encoded(message):
    return json.dumps(message).encode('utf-8') + b'\n'


def welcome(**changes):
    result = dict(type='welcome', protocol=6, client_build=client.CLIENT_BUILD,
                  simulation='rust', gameplay_ready=False, player_id=1,
                  capabilities=['room_v1'])
    result.update(changes)
    return result


class ConnectionTests(unittest.TestCase):
    def setUp(self):
        self.local, self.remote = socket.socketpair()
        self.remote.settimeout(1)
        self.connection = client.RustConnection(self.local, 'Driver')
        self.addCleanup(self.connection.close)
        self.addCleanup(self.remote.close)

    def handshake(self):
        self.connection.poll()
        request = json.loads(self.remote.recv(4096))
        self.assertEqual(request['protocol'], 6)
        self.assertEqual(request['client_build'], client.CLIENT_BUILD)
        self.remote.sendall(encoded(welcome()))
        self.assertEqual(self.connection.poll()[0]['type'], 'welcome')

    def test_split_welcome_admits_requests_only_after_complete_build_handshake(self):
        with self.assertRaises(client.ProtocolError):
            self.connection.request('ping')
        self.connection.poll()
        self.remote.recv(4096)
        payload = encoded(welcome())
        self.remote.sendall(payload[:15])
        self.assertEqual(self.connection.poll(), [])
        self.assertIsNone(self.connection.welcome)
        self.remote.sendall(payload[15:])
        self.connection.poll()
        request_id = self.connection.request('ping')
        self.connection.poll()
        self.assertEqual(json.loads(self.remote.recv(4096)),
                         dict(type='ping', request_id=request_id))

    def test_the_latency_panel_gets_one_echo_a_second(self):
        self.assertFalse(self.connection.connected)
        self.connection.measure(5.)
        self.handshake()
        self.assertTrue(self.connection.connected)
        for sent, answered, expected in ((10., 10.02, 20.), (11.1, 11.2, 40.)):
            self.connection.measure(sent)
            self.connection.poll()
            request = json.loads(self.remote.recv(4096))
            self.assertEqual(request['type'], 'ping')
            self.connection.measure(sent + .01)
            self.remote.sendall(encoded(dict(type='reply', request_id=request['request_id'], ok=True)))
            self.connection.poll()
            self.connection.measure(answered)
            self.assertAlmostEqual(self.connection.rtt_ms, expected)
        self.connection.close()
        self.assertFalse(self.connection.connected)

    def test_replies_and_terminal_events_survive_bounded_polls_in_order(self):
        self.handshake()
        expected = [dict(type='reply', request_id=i, ok=True)
                    for i in range(client.MAX_POLL_MESSAGES + 5)]
        expected += [dict(type='projectile_terminal', terminal=dict(id=1))]
        self.remote.sendall(b''.join(encoded(message) for message in expected))
        first = self.connection.poll()
        self.assertEqual(len(first), client.MAX_POLL_MESSAGES)
        self.assertEqual(first + self.connection.poll(), expected)

    def test_v5_welcome_closes_without_accepting_gameplay_messages(self):
        self.connection.poll()
        self.remote.recv(4096)
        self.remote.sendall(encoded(welcome(protocol=5)))
        with self.assertRaisesRegex(client.ProtocolError, 'mismatch'):
            self.connection.poll()
        self.assertTrue(self.connection.closed)
        self.assertIsNone(self.connection.welcome)

    def test_nonfinite_json_fails_explicitly(self):
        self.handshake()
        self.remote.sendall(b'{"type":"snapshot","value":NaN}\n')
        with self.assertRaises(client.ProtocolError):
            self.connection.poll()
        self.assertTrue(self.connection.closed)

    def test_complete_final_reply_is_delivered_before_eof(self):
        self.handshake()
        response = dict(type='reply', request_id=1, ok=True)
        self.remote.sendall(encoded(response))
        self.remote.shutdown(socket.SHUT_WR)
        self.assertEqual(self.connection.poll(), [response])
        self.assertTrue(self.connection.closed)

    def test_invalid_or_oversized_requests_preserve_request_identity(self):
        self.handshake()
        for fields in [dict(value=float('inf')), dict(value='x' * (16 * 1024))]:
            with self.assertRaises((ValueError, client.ProtocolError)):
                self.connection.request('ping', **fields)
        self.assertEqual(self.connection.request('ping'), 1)


if __name__ == '__main__':
    unittest.main()
