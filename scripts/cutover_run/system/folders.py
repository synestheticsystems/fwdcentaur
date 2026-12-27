"""The exchange of two folders, a copy that takes no name from another, what has the disk hold either, and what
tells whether a file changed."""

import ctypes
import fcntl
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


def sync(path):
    """Returns once the disk holds a file, or a folder with all that is below it. Without this a loss of power
    can leave the names that a rename gave, and behind them files that are empty or cut short."""
    for name in (*(below for below in path.rglob("*") if below.is_file() or below.is_dir()), path):
        fd = os.open(name, os.O_RDONLY)
        try:
            os.fsync(fd)
            if name == path:
                # `fsync` hands the drive what is to be written, and the drive can keep that in its memory for a while.
                fcntl.fcntl(fd, fcntl.F_FULLFSYNC)
        finally:
            os.close(fd)


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
