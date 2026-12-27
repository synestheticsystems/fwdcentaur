"""The exchange of two folders, a copy that takes no name from another, and what tells whether a file changed."""

import ctypes
import hashlib
import os
import shutil

RENAME_SWAP = 0x2  # renamex_np(2): exchange the two paths in one step


def swap(a, b):
    """Exchanges two folders in one step, so the data folder's path never names nothing (a command
    would create an empty data folder there)."""
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.renamex_np(os.fsencode(a), os.fsencode(b), RENAME_SWAP) != 0:
        errno = ctypes.get_errno()
        raise OSError(errno, f"exchanging {a} and {b}: {os.strerror(errno)}")


def copy_to_a_free_name(source, target):
    """Copies a file with its mode to a name that nothing has, a link that leads nowhere included, and fails
    where something has it. A copy that breaks off leaves nothing there."""
    open(target, "xb").close()
    try:
        shutil.copy2(source, target)
    except BaseException:
        target.unlink(missing_ok=True)
        raise


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
