"""Engine-free protocol-6 connection for the standalone development server.

Call poll from the client thread and apply returned messages there. No reader
thread invokes BigWorld, no worker is launched, and protocol 5 stays separate.
"""
from __future__ import print_function

import errno
import json
import socket

PROTOCOL_VERSION = 6
CLIENT_BUILD = 'wot-0.9.22.0.1-cn-1513'
MAX_REQUEST_BYTES = 16 * 1024
MAX_BUFFER_BYTES = 1024 * 1024
MAX_POLL_BYTES = 64 * 1024
MAX_POLL_MESSAGES = 128
PING_SECONDS = 1.0


class ProtocolError(RuntimeError):
    pass


def _would_block(error):
    return error.errno in (errno.EAGAIN, errno.EWOULDBLOCK, 10035)


def _reject_constant(value):
    raise ProtocolError('non-finite JSON number: %s' % value)


class RustConnection(object):
    """Bounded nonblocking stream with one owner and ordered delivery.

    This connection advertises no ability to run a battle. The caller must
    inspect the welcome's capabilities before using a development operation.
    Queued requests are admitted only after the exact protocol/build handshake.
    """
    def __init__(self, connection, name, observer=False):
        self._socket = connection
        self._socket.setblocking(False)
        self._incoming = b''
        self._outgoing = b''
        self._next_request = 1
        self.welcome = None
        self.closed = False
        # What the stock latency panel reads from the client of a LAN battle.
        self.rtt_ms = None
        self._ping = self._ping_sent = None
        self._queue(dict(type='hello', protocol=PROTOCOL_VERSION,
                         client_build=CLIENT_BUILD, name=name,
                         **(dict(observer=True) if observer else {})))

    @classmethod
    def connect(cls, address, name, timeout=2.0, observer=False):
        connection = socket.create_connection(address, timeout)
        try:
            connection.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            return cls(connection, name, observer)
        except Exception:
            connection.close()
            raise

    def _queue(self, message):
        raw = json.dumps(message, allow_nan=False, separators=(',', ':'))
        payload = raw.encode('utf-8') + b'\n'
        if len(payload) - 1 > MAX_REQUEST_BYTES:
            raise ProtocolError('request exceeds server line limit')
        if len(self._outgoing) + len(payload) > MAX_BUFFER_BYTES:
            raise ProtocolError('outgoing buffer capacity exceeded')
        self._outgoing += payload

    def request(self, message_type, **fields):
        if self.closed or self.welcome is None:
            raise ProtocolError('standalone handshake is not ready')
        if (message_type == 'hello' or not message_type or
                'type' in fields or 'request_id' in fields):
            raise ProtocolError('invalid request envelope')
        request_id = self._next_request
        message = dict(fields)
        message.update(type=message_type, request_id=request_id)
        self._queue(message)
        self._next_request += 1
        return request_id

    @property
    def connected(self):
        return not self.closed and self.welcome is not None

    def measure(self, now):
        """Ask for one echo a second; call it after poll with that frame's time."""
        if not self.connected:
            return
        if self._ping is True:
            sample = max(0., (now - self._ping_sent) * 1000.)
            self.rtt_ms = (sample if self.rtt_ms is None else
                           self.rtt_ms * .75 + sample * .25)
            self._ping = None
        if self._ping is None and (
                self._ping_sent is None or now - self._ping_sent >= PING_SECONDS):
            self._ping, self._ping_sent = self.request('ping'), now

    def poll(self):
        if self.closed:
            return []
        try:
            return self._poll()
        except Exception:
            self.close()
            raise

    def _poll(self):
        if self._outgoing:
            try:
                sent = self._socket.send(self._outgoing[:MAX_POLL_BYTES])
                if sent == 0:
                    raise ProtocolError('connection closed during write')
                self._outgoing = self._outgoing[sent:]
            except socket.error as error:
                if not _would_block(error):
                    raise
        remaining = MAX_POLL_BYTES
        ended = False
        while remaining:
            try:
                chunk = self._socket.recv(min(4096, remaining))
            except socket.error as error:
                if _would_block(error):
                    break
                raise
            if not chunk:
                ended = True
                break
            remaining -= len(chunk)
            self._incoming += chunk
            if len(self._incoming) > MAX_BUFFER_BYTES:
                raise ProtocolError('incoming buffer capacity exceeded')
        messages = []
        while b'\n' in self._incoming and len(messages) < MAX_POLL_MESSAGES:
            line, self._incoming = self._incoming.split(b'\n', 1)
            if not line:
                raise ProtocolError('empty server message')
            message = json.loads(line.decode('utf-8'), parse_constant=_reject_constant)
            if not isinstance(message, dict) or not isinstance(message.get('type'), type(u'')):
                raise ProtocolError('invalid server message envelope')
            if self.welcome is None:
                if message['type'] != 'welcome':
                    raise ProtocolError('standalone handshake rejected: %s' % message)
                if (message.get('protocol') != PROTOCOL_VERSION or
                        message.get('client_build') != CLIENT_BUILD or
                        message.get('simulation') != 'rust'):
                    raise ProtocolError('standalone protocol/build mismatch')
                self.welcome = message
            elif message['type'] == 'welcome':
                raise ProtocolError('duplicate standalone welcome')
            elif (message['type'] == 'reply' and self._ping is not None and
                  message.get('request_id') == self._ping):
                self._ping = True
            messages.append(message)
        if ended:
            if self._incoming:
                # Retain complete queued messages for the next bounded poll.
                if b'\n' not in self._incoming:
                    raise ProtocolError('connection closed inside a message')
            else:
                self.close()
        return messages

    def close(self):
        if not self.closed:
            self.closed = True
            self._socket.close()
            self._incoming = b''
            self._outgoing = b''
