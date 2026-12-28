"""The exchange of two folders, and what tells whether a file changed."""

import ctypes
import hashlib
import os

RENAME_SWAP = 0x2  # renamex_np(2): exchange the two paths in one step


def swap(a, b):
    """Exchanges two folders in one step, so the data folder's path never names nothing (a command
    would create an empty data folder there)."""
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.renamex_np(os.fsencode(a), os.fsencode(b), RENAME_SWAP) != 0:
        errno = ctypes.get_errno()
        raise OSError(errno, f"exchanging {a} and {b}: {os.strerror(errno)}")


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
