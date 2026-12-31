# shellcheck shell=bash
# Keeps the directories of whoever builds a page out of its WebAssembly, where rustc would write them
# into the panic messages. The scripts that build a hosted server's pages source this with `repo` set to
# the checkout, call `remap_builder_paths` before trunk builds, and `refuse_builder_paths` on the bundle
# it built.

# The last prefix that matches wins, so the narrower ones come after $HOME.
builder_paths=("$HOME" "${CARGO_HOME:-$HOME/.cargo}" "$repo")

# Has rustc write `home`, `cargo` and `fwdcentaur` for the builder's home, Cargo's and the checkout.
remap_builder_paths() {
    local variable path
    # Cargo takes either of these in place of the target's flags, and would drop the remapping and
    # .cargo/config.toml's flags with them.
    for variable in RUSTFLAGS CARGO_ENCODED_RUSTFLAGS; do
        if [ -n "${!variable+set}" ]; then
            echo "this build refuses $variable: Cargo would take it in place of the remapping and of .cargo/config.toml's flags" >&2
            return 1
        fi
    done
    # Cargo splits these flags on whitespace, and joins them to .cargo/config.toml's for the target.
    for path in "${builder_paths[@]}"; do
        if [[ "$path" =~ [[:space:]] ]]; then
            echo "this build cannot remap a path with whitespace in it: $path" >&2
            return 1
        fi
    done
    export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="--remap-path-prefix=${builder_paths[0]}=home --remap-path-prefix=${builder_paths[1]}=cargo --remap-path-prefix=${builder_paths[2]}=fwdcentaur"
}

# Fails if a file of the bundle in the directory `$1` still names one of those directories.
refuse_builder_paths() {
    local path found
    for path in "${builder_paths[@]}"; do
        # grep exits 1 when it finds none, and 2 when it cannot read a file.
        LC_ALL=C grep -raqF -- "$path/" "$1" && found=0 || found=$?
        case $found in
            0) echo "the bundle in $1 still names $path, a directory of its builder" >&2; return 1 ;;
            1) ;;
            *) return "$found" ;;
        esac
    done
}
