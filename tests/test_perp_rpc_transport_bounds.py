"""The plain JSON-RPC transport (upstreamed from PRRP by Coremine ticket 10) against an endpoint that answers with something other than JSON-RPC.

A proxy error page or an answer larger than any JSON-RPC result the services read is an endpoint failure:
it is raised as OSError, which every service loop already treats as an endpoint that did not answer, and
an oversized body is not read into memory beyond the stated limit.
"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import threading
import unittest
from unittest import mock

from perp_services import chain_view


def endpoint(test, body, status=200, content_type='text/html'):
    served = dict(bytes=0)

    class Handler(BaseHTTPRequestHandler):
        def do_POST(self):
            self.rfile.read(int(self.headers.get('Content-Length', 0)))
            self.send_response(status)
            self.send_header('Content-Type', content_type)
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            try:
                self.wfile.write(body)
                served['bytes'] += len(body)
            except OSError:
                pass

        def log_message(self, *args):
            pass
    server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    test.addCleanup(lambda: (server.shutdown(), thread.join(5), server.server_close()))
    return f'http://127.0.0.1:{server.server_address[1]}/', served


class PlainTransportTests(unittest.TestCase):
    def test_a_proxy_error_page_is_an_endpoint_failure_and_not_a_value_error(self):
        url, _ = endpoint(self, b'<html><body>502 Bad Gateway</body></html>')
        with self.assertRaises(OSError):
            chain_view.http_rpc(url)('eth_blockNumber', [])

    def test_an_answer_above_the_limit_is_refused_as_an_endpoint_failure(self):
        body = b'{"jsonrpc":"2.0","id":1,"result":"0x' + b'0' * 4096 + b'"}'
        url, _ = endpoint(self, body, content_type='application/json')
        with mock.patch.object(chain_view, 'RESPONSE_LIMIT_BYTES', 1024):
            with self.assertRaises(OSError):
                chain_view.http_rpc(url)('eth_blockNumber', [])

    def test_an_answer_within_the_limit_is_returned(self):
        url, _ = endpoint(self, b'{"jsonrpc":"2.0","id":1,"result":"0x10"}', content_type='application/json')
        self.assertEqual(chain_view.http_rpc(url)('eth_blockNumber', []), '0x10')

    def test_a_json_rpc_error_is_still_an_rpc_error(self):
        url, _ = endpoint(self, b'{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"no"}}',
                          content_type='application/json')
        with self.assertRaises(chain_view.RpcError):
            chain_view.http_rpc(url)('eth_blockNumber', [])


if __name__ == '__main__':
    unittest.main()
