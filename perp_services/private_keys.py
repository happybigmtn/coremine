"""The private-file signer shared by the legacy client and the installable PRRP client."""
import os
import re
import stat

from eth_account import Account


class ClientError(ValueError):
    pass


def external_signer(path):
    """Read only an explicitly supplied private, owned, single-link plain file."""
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        try:
            info = os.fstat(fd)
            if (not stat.S_ISREG(info.st_mode) or stat.S_IMODE(info.st_mode) != 0o600
                    or info.st_uid != os.geteuid() or info.st_nlink != 1 or info.st_size > 68):
                raise ClientError('Signer file must be an owned0600 single-link regular file.')
            key = os.read(fd, 69).decode('ascii').strip()
            if not re.fullmatch(r'(?:0x)?[0-9a-fA-F]{64}', key):
                raise ClientError('Signer file must contain one32-byte hex key.')
            return Account.from_key(key)
        finally:
            os.close(fd)
    except (OSError, UnicodeError, ValueError) as error:
        raise ClientError('Cannot load the explicitly supplied private signer file.') from error

