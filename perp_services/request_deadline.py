"""A request handler that gives one request a time in all, not a time for each read.

`BaseHTTPRequestHandler.timeout` is put on the socket, where it bounds each read: a connection that sends one
byte every few seconds never runs out of it, and holds its thread, and one of the service's places, for as long
as it likes. `DeadlineHandler` starts a clock when it begins to wait for a request and, when the clock runs out
before the handler has said the request is wholly read (`received()`), closes the reading side of the
connection. Every read then ends at once, as at the end of the input, and the thread is given back. The writing
side is left open, so an answer that is already being made still goes out.

The relayer and the aggregator use it. Loopback only, like the services themselves; research code.
"""
from http.server import BaseHTTPRequestHandler
import socket
import threading


class DeadlineHandler(BaseHTTPRequestHandler):
    request_seconds = 10       # from the start of the wait for a request to the last byte of it

    def handle_one_request(self):
        self._clock = threading.Timer(self.request_seconds, self._cut)
        self._clock.daemon = True
        self._clock.start()
        try:
            super().handle_one_request()
        finally:
            self._clock.cancel()

    def received(self):
        """The request is wholly read: what the service does with it is not counted against the sender."""
        self._clock.cancel()

    def _cut(self):
        try:
            self.connection.shutdown(socket.SHUT_RD)
        except OSError:
            pass                # already closed
