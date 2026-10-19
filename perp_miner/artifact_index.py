"""The local index of the reference miner's built artifacts (ticket 178): read it, serve it, pull from it.

`build_artifacts.py` writes an index directory:

    manifest.json               every artifact with its hash, target, arithmetic path and how it was checked
    artifacts/<name>            the programs, and the container image as one archive
    image/                      the container image as an OCI image layout (blobs by digest)

Nothing here publishes anything. The index is a directory on this machine, and `serve` answers on 127.0.0.1 only.

    python -B perp_miner/artifact_index.py serve <index directory> [--port <port>]

serves the files, and the image by the read half of the registry protocol (`/v2/coremine/miner/manifests/<tag or
digest>`, `/v2/coremine/miner/blobs/<digest>`), which is what `docker pull localhost:<port>/coremine/miner:<version>` asks.

For the package of ticket 117: `artifact_for(index, platform)` gives the file of the miner for a platform after
comparing its hash with the manifest's, and refuses a file whose hash is another. The package builds no miner of
its own.

`pull_image` is a small client of the same protocol: it fetches the manifest, the configuration and the layers,
checks every digest and size, and unpacks the layers into an empty directory. `container_program` starts what was
pulled with bubblewrap (`bwrap`), with a directory of this machine mounted where the image keeps saved values.
That is a container made from the image's own files and configuration; it is not Docker, and says so wherever it
is recorded.
"""
import argparse
import hashlib
import http.server
import io
import json
import pathlib
import shutil
import sys
import tarfile
import urllib.request

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from perp_miner.artifact_checks import Program  # noqa: E402

MANIFEST_FILE = 'manifest.json'
IMAGE_NAME = 'coremine/miner'
BUILT_NOT_RUN = 'built, not run'
PLATFORMS = ('linux-x86_64', 'linux-aarch64', 'macos-arm64', 'container-linux-amd64')
OCI_MANIFEST = 'application/vnd.oci.image.manifest.v1+json'
OCI_CONFIG = 'application/vnd.oci.image.config.v1+json'
OCI_LAYER = 'application/vnd.oci.image.layer.v1.tar'


class ArtifactRefused(Exception):
    """The index does not hold what was asked for, or holds a file that is not the one its manifest lists."""


def sha256_of(path):
    digest = hashlib.sha256()
    with open(path, 'rb') as file:
        for block in iter(lambda: file.read(1 << 20), b''):
            digest.update(block)
    return digest.hexdigest()


def load_manifest(index):
    path = pathlib.Path(index) / MANIFEST_FILE
    if not path.is_file():
        raise ArtifactRefused(f'no manifest at {path}')
    return json.loads(path.read_text())


def artifact_for(index, platform):
    """The file of the artifact for `platform` and its manifest entry, the file's hash compared with the entry's."""
    index = pathlib.Path(index)
    entries = [entry for entry in load_manifest(index)['artifacts'] if entry['platform'] == platform]
    if len(entries) != 1:
        raise ArtifactRefused(f'the manifest lists {len(entries)} artifacts for {platform}')
    (entry,) = entries
    path = index / entry['file']
    if not path.is_file():
        raise ArtifactRefused(f'{entry["file"]} is listed and is not in the index')
    found = sha256_of(path)
    if found != entry['sha256']:
        raise ArtifactRefused(f'{entry["file"]} has hash {found}, and the manifest lists {entry["sha256"]}')
    return path, entry


# ------------------------------------------------------------------ the image layout, read

def _blob(layout, digest):
    algorithm, _, value = digest.partition(':')
    if algorithm != 'sha256' or len(value) != 64 or any(c not in '0123456789abcdef' for c in value):
        return None
    path = pathlib.Path(layout) / 'blobs/sha256' / value
    return path if path.is_file() else None


def image_manifest_digest(layout, reference):
    """The digest of the image manifest a tag or a digest names in an OCI image layout, or None."""
    listed = json.loads((pathlib.Path(layout) / 'index.json').read_text())['manifests']
    for entry in listed:
        if reference in (entry['digest'], entry.get('annotations', {}).get('org.opencontainers.image.ref.name')):
            return entry['digest']
    return None


# ------------------------------------------------------------------ serve

class _Handler(http.server.BaseHTTPRequestHandler):
    index = None
    protocol_version = 'HTTP/1.1'

    def log_message(self, *arguments):
        pass

    def _answer(self, status, body=b'', content_type='application/json', digest=None):
        self.send_response(status)
        self.send_header('Content-Type', content_type)
        self.send_header('Content-Length', str(len(body)))
        self.send_header('Docker-Distribution-API-Version', 'registry/2.0')
        if digest:
            self.send_header('Docker-Content-Digest', digest)
        self.end_headers()
        if self.command != 'HEAD':
            self.wfile.write(body)

    def _missing(self, code):
        self._answer(404, json.dumps({'errors': [{'code': code}]}).encode())

    def do_HEAD(self):
        self.do_GET()

    def do_GET(self):
        index, path = pathlib.Path(self.index), self.path.split('?')[0]
        layout = index / 'image'
        if path in ('/v2', '/v2/'):
            return self._answer(200, b'{}')
        if path.startswith(f'/v2/{IMAGE_NAME}/manifests/'):
            digest = image_manifest_digest(layout, path.rsplit('/', 1)[1]) if layout.is_dir() else None
            blob = digest and _blob(layout, digest)
            if not blob:
                return self._missing('MANIFEST_UNKNOWN')
            return self._answer(200, blob.read_bytes(), OCI_MANIFEST, digest)
        if path.startswith(f'/v2/{IMAGE_NAME}/blobs/'):
            digest = path.rsplit('/', 1)[1]
            blob = _blob(layout, digest)
            if not blob:
                return self._missing('BLOB_UNKNOWN')
            return self._answer(200, blob.read_bytes(), 'application/octet-stream', digest)
        if path.startswith('/v2/'):
            return self._missing('NAME_UNKNOWN')
        name = path.lstrip('/')
        try:
            listed = {MANIFEST_FILE} | {entry['file'] for entry in load_manifest(index)['artifacts']}
        except ArtifactRefused:
            listed = set()
        if name not in listed or not (index / name).is_file():
            return self._answer(404, b'{}')
        kind = 'application/json' if name == MANIFEST_FILE else 'application/octet-stream'
        return self._answer(200, (index / name).read_bytes(), kind)


def server(index, port=0):
    """An HTTP server of the index on 127.0.0.1; port 0 takes a free one (`.server_address[1]` says which)."""
    handler = type('Handler', (_Handler,), {'index': str(index)})
    return http.server.ThreadingHTTPServer(('127.0.0.1', port), handler)


# ------------------------------------------------------------------ pull

def _fetch(url, accept=None):
    request = urllib.request.Request(url, headers={'Accept': accept} if accept else {})
    with urllib.request.urlopen(request, timeout=60) as answer:
        return answer.read()


def _checked(body, descriptor):
    digest = 'sha256:' + hashlib.sha256(body).hexdigest()
    if digest != descriptor['digest'] or len(body) != descriptor['size']:
        raise ArtifactRefused(f'a blob is not the one named: {descriptor["digest"]} was asked for, {digest} came')
    return body


def pull_image(registry, reference, into, name=IMAGE_NAME):
    """Pull `name:reference` from a registry into the directory `into`, which must not exist or be empty.

    Returns the digest of the image manifest, the image's configuration and the directory its layers were
    unpacked into. Every blob is compared with the digest and the size the manifest gives for it; a manifest asked
    for by digest is compared with that digest.
    """
    into = pathlib.Path(into)
    if into.exists() and any(into.iterdir()):
        raise ArtifactRefused(f'{into} is not empty: a clean pull needs an empty directory')
    body = _fetch(f'{registry}/v2/{name}/manifests/{reference}', OCI_MANIFEST)
    digest = 'sha256:' + hashlib.sha256(body).hexdigest()
    if reference.startswith('sha256:') and reference != digest:
        raise ArtifactRefused(f'the manifest is not the one named: {reference} was asked for, {digest} came')
    manifest = json.loads(body)
    if manifest.get('mediaType') != OCI_MANIFEST:
        raise ArtifactRefused(f'not an image manifest: {manifest.get("mediaType")}')
    config = json.loads(_checked(_fetch(f'{registry}/v2/{name}/blobs/{manifest["config"]["digest"]}'),
                                 manifest['config']))
    rootfs = into / 'rootfs'
    rootfs.mkdir(parents=True)
    unpacked = []
    for layer in manifest['layers']:
        if layer['mediaType'] != OCI_LAYER:
            raise ArtifactRefused(f'a layer of a kind this client does not unpack: {layer["mediaType"]}')
        data = _checked(_fetch(f'{registry}/v2/{name}/blobs/{layer["digest"]}'), layer)
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            archive.extractall(rootfs, filter='tar')
        unpacked.append(layer['digest'])
    if config['rootfs']['diff_ids'] != unpacked:
        raise ArtifactRefused('the layers are not the ones the configuration names')
    return dict(manifest_digest=digest, config=config, rootfs=rootfs, layers=unpacked)


def container_runtime():
    """The program this module starts a pulled image with, or None if this machine does not have it."""
    return shutil.which('bwrap')


def container_program(pulled, values):
    """How the pulled image is started with the directory `values` of this machine mounted at its volume.

    The root is the image's unpacked layers, read-only; nothing else of this machine is visible, the network
    included. The entry point, the working directory and the environment are the image configuration's.
    """
    config = pulled['config'].get('config', {})
    (volume,) = config['Volumes']
    command = [container_runtime(), '--unshare-all', '--die-with-parent', '--clearenv',
               '--ro-bind', pulled['rootfs'], '/', '--bind', values, volume]
    for setting in config.get('Env', []):
        key, _, value = setting.partition('=')
        command += ['--setenv', key, value]
    command += ['--chdir', config.get('WorkingDir') or '/', *config['Entrypoint']]
    return Program(command, volume)


def main(arguments=None):
    parser = argparse.ArgumentParser(description='Serve the local index of the reference miner\'s artifacts.')
    commands = parser.add_subparsers(dest='command', required=True)
    serve = commands.add_parser('serve', help='answer on 127.0.0.1 until interrupted')
    serve.add_argument('index', help='the index directory build_artifacts.py wrote')
    serve.add_argument('--port', type=int, default=0, help='0 takes a free port')
    options = parser.parse_args(arguments)
    try:
        version = load_manifest(options.index)['version']
    except ArtifactRefused as refused:
        print(f'refused: {refused}')
        return 2
    listening = server(options.index, options.port)
    port = listening.server_address[1]
    print(f'serving {options.index} on http://127.0.0.1:{port}', flush=True)
    print(f'the image is localhost:{port}/{IMAGE_NAME}:{version}', flush=True)
    print('This is a local index. Nothing is published, and serving it authorizes no deployment, signing or use '
          'of capital.', flush=True)
    try:
        listening.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        listening.server_close()
    return 0


if __name__ == '__main__':
    sys.exit(main())
