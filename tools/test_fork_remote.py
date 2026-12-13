from pathlib import Path
import tempfile
import unittest

from fork_remote import stale_files


class RuntimeInventoryTests(unittest.TestCase):
    def test_retired_and_retained_mod_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            keep = 'bin/horizon-native-mods/lunatic/horizon-mod.toml'
            stale = ['bin/horizon-native-mods/lunatic/data/lunatic/horizon/item/gourd_projectile.json',
                     'bin/horizon-native-mods/retired/src/lib.rs', 'horizon-mods/old.hmod']
            for name in [keep, 'config/changelog.json', 'bin/server', *stale]:
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.touch()
            self.assertEqual(stale_files(root, {keep}), stale)
            with self.assertRaises(ValueError):
                stale_files(root, set())
            (root / keep).with_name('link').symlink_to(root / 'config')
            with self.assertRaises(ValueError):
                stale_files(root, {keep})
