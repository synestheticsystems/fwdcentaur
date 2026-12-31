"""What the builds of a hosted server's pages do about their builder's directories (builder_paths.sh):
each refuses the flags that Cargo would take in place of the remapping, and a bundle that still names
such a directory is refused."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parent.parent
BASH = shutil.which('bash')
BUILDS = ('build-web-cloud.sh', 'build-wallboard-cloud.sh')


def environment(**changes):
    env = {name: value for name, value in os.environ.items() if name not in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS')}
    return {**env, **changes}


class RefusedFlags(unittest.TestCase):
    def test_each_build_refuses_the_rustflags_cargo_would_take_in_place_of_the_remapping(self):
        with tempfile.TemporaryDirectory() as tools:
            # A trunk that fails, so that a build that failed to refuse stops there instead of building.
            trunk = Path(tools, 'trunk')
            trunk.write_text('#!/bin/sh\nexit 1\n')
            trunk.chmod(0o755)
            for build in BUILDS:
                for variable in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS'):
                    with self.subTest(build=build, variable=variable):
                        # Set, though empty, as Cargo still takes it.
                        env = environment(**{variable: '', 'PATH': f'{tools}:/usr/bin:/bin',
                                             'CARGO_TARGET_DIR': str(Path(tools, 'target'))})
                        result = subprocess.run([BASH, str(REPO / 'scripts' / build)], cwd=REPO, env=env,
                                                capture_output=True, text=True)
                        self.assertEqual(result.returncode, 1, result.stderr)
                        self.assertIn(f'refuses {variable}:', result.stderr)


class RefusedBundle(unittest.TestCase):
    def refuse(self, content):
        """The answer of `refuse_builder_paths` for a bundle with one file, deep in it, that holds
        `content`, built by someone at home in /home/builder from /srv/checkout."""
        with tempfile.TemporaryDirectory() as directory:
            page = Path(directory, 'snippets/page.wasm')
            page.parent.mkdir()
            page.write_bytes(b'\0asm\xff' + content + b'\0')
            return subprocess.run(
                [BASH, '-euc', 'repo=/srv/checkout; source "$1"; refuse_builder_paths "$2"', 'bash',
                 str(REPO / 'scripts/builder_paths.sh'), directory],
                env=environment(HOME='/home/builder', CARGO_HOME='/opt/cargo'), capture_output=True, text=True)

    def test_a_bundle_that_names_a_directory_of_its_builder_is_refused_with_that_directory(self):
        for directory in ('/home/builder', '/opt/cargo', '/srv/checkout'):
            with self.subTest(directory):
                result = self.refuse(f'{directory}/src/lib.rs'.encode())
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(f'still names {directory},', result.stderr)

    def test_a_bundle_whose_paths_are_remapped_is_accepted(self):
        result = self.refuse(b'home/src/lib.rs cargo/registry/lib.rs fwdcentaur/crates/fwd-web/src/main.rs')
        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == '__main__':
    unittest.main()
