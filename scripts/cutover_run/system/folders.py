"""The exchange of two folders, and what tells whether the files in one changed."""

import ctypes
import hashlib
import os
from pathlib import Path

RENAME_SWAP = 0x2  # renamex_np(2): exchange the two paths in one step


def swap(a, b):
    """Exchanges two folders in one step, so the data folder's path never names nothing (a command
    would create an empty data folder there)."""
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.renamex_np(os.fsencode(a), os.fsencode(b), RENAME_SWAP) != 0:
        errno = ctypes.get_errno()
        raise OSError(errno, f"exchanging {a} and {b}: {os.strerror(errno)}")


def files_beside_stores(folder):
    """Every file in the data folder but the stores, which only a daemon writes, by its SHA-256:
    each project's own store in the per-project layout, else the one store, by the name each format
    gives it."""

    def store(path):
        relative = path.relative_to(folder)
        one_store = relative in (Path("store.sqlite"), Path("store-0.10.sqlite"))
        return one_store or (path.name == "project.sqlite" and path.parent.parent == folder / "projects")

    return {
        path.relative_to(folder): sha256(path)
        for path in sorted(folder.rglob("*"))
        if path.is_file() and not store(path)
    }


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
