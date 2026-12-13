import hashlib
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
import zipfile

from fork_sources import audit, missing_branches, package_delta


class SourceAuditTests(unittest.TestCase):
    def setUp(self):
        temporary = TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.revisions = {}
        for repo, key in [('horizon', 'horizon_revision'), ('horizon-mods', 'mods_revision'),
                          ('Lunatic', 'lunatic_revision')]:
            (self.root / repo).mkdir()
            self.git(repo, 'init', '-q', '-b', 'main')
            self.revisions[key] = self.commit(repo, 'Initial', {})

    def git(self, repo, *args):
        return subprocess.check_output(
            ['git', '-C', self.root / repo, '-c', 'user.name=Fixture',
             '-c', 'user.email=fixture@example.test', *args], text=True,
        ).strip()

    def commit(self, repo, title, files):
        for name, data in files.items():
            path = self.root / repo / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(data)
        self.git(repo, 'add', '.')
        self.git(repo, 'commit', '-qm', title, '--allow-empty')
        return self.git(repo, 'rev-parse', 'HEAD')

    def package(self, mod, kind, members):
        path = self.root / f'{mod}.hmod'
        with zipfile.ZipFile(path, 'w') as archive:
            for name, data in members.items():
                archive.writestr(name, data)
        return dict(id=mod, kind=kind, path=path.name,
                    sha256=hashlib.sha256(path.read_bytes()).hexdigest())

    def verify(self, *packages):
        return audit(self.root / 'manifest.json', dict(self.revisions, packages=packages), self.root)

    def test_missing_and_stale_published_overlay_are_rejected(self):
        member = 'assets/bop/models/block/orpiment_fumarole.json'
        self.revisions['mods_revision'] = self.commit('horizon-mods', 'Fix occlusion', {
            f'content-fixes/biomesoplenty/{member}': 'fixed',
        })
        for contents in ({}, {member: 'stale'}):
            with self.subTest(contents=contents), self.assertRaisesRegex(ValueError, member):
                self.verify(self.package('biomesoplenty', 'content', contents))
        package = self.package('biomesoplenty', 'content', {member: 'fixed', 'data/base.json': '{}'})
        report = self.verify(package, self.package('untracked', 'content', {}))
        self.assertEqual(report['archive_only'], ['untracked'])
        self.assertEqual(report['source_verified']['biomesoplenty']['members'], 1)

    def test_combined_native_requires_sibling_content(self):
        block = 'data/legacy/horizon/block/bamboo.json'
        assets = 'assets/legacy/blockstates/bamboo.json'
        self.revisions['mods_revision'] = self.commit('horizon-mods', 'Split package', {
            'native/legacy/sdk/horizon-mod.toml': 'id = "legacy"',
            'native/legacy/sdk/src/lib.rs': 'register',
            'native/legacy/content/horizon-mod.toml': 'id = "legacy"',
            'native/legacy/content/' + block: '{}',
            'native/legacy/content/' + assets: '{}',
        })
        files = {'src/lib.rs': 'register', block: '{}', assets: '{}'}
        for missing in (block, assets):
            with self.assertRaisesRegex(ValueError, missing):
                self.verify(self.package('legacy', 'native',
                                         {k: v for k, v in files.items() if k != missing}))
        self.verify(self.package('legacy', 'native', files))

    def test_stale_deleted_sdk_source_is_rejected(self):
        self.revisions['lunatic_revision'] = self.commit('Lunatic', 'Retain one module', {
            'sdk/horizon-mod.toml': 'id = "lunatic"',
            'sdk/src/lib.rs': 'mod current;',
        })
        with self.assertRaisesRegex(ValueError, r'src/removed.rs \(unexpected\)'):
            self.verify(self.package('lunatic', 'native', {
                'src/lib.rs': 'mod current;', 'src/removed.rs': '// old branch',
            }))

    def test_local_branch_and_archive_changes_are_reported(self):
        self.git('horizon-mods', 'branch', 'old-branch')
        self.git('horizon-mods', 'switch', '-qc', 'feature')
        self.commit('horizon-mods', 'Pending fix', {'fix': 'new'})
        report = missing_branches(self.root, dict(self.revisions, game_revision=self.revisions['horizon_revision']))
        self.assertEqual(report['horizon-mods'][0]['branches'], ['feature'])
        self.assertTrue(report['horizon-mods'][0]['commit'].endswith('Pending fix'))
        self.assertEqual(package_delta(
            {'packages': [{'kind': 'runtime', 'id': 'engine', 'sha256': '1'},
                          {'kind': 'native', 'id': 'updated', 'sha256': '1'},
                          {'kind': 'native', 'id': 'removed', 'sha256': '1'}]},
            {'packages': [{'kind': 'native', 'id': 'updated', 'sha256': '2'},
                          {'kind': 'content', 'id': 'added', 'sha256': '1'}]},
        ), {'added': ['added'], 'updated': ['updated'], 'removed': ['removed']})
