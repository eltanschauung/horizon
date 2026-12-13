"""Bind frozen archives to the selected Git trees and report release differences."""
from collections import defaultdict
import hashlib
import json
from pathlib import PurePosixPath
import subprocess
import tomllib
import zipfile


def git(repo, *args):
    return subprocess.check_output(['git', '-C', repo, *args])


def published(repo, branch='main'):
    ref = 'refs/heads/' + branch
    commit, _, name = git(repo, 'ls-remote', '--exit-code', 'origin', ref).decode().strip().partition('	')
    if name != ref or len(commit) != 40:
        raise ValueError(f'Cannot resolve published {branch} for {repo.name}')
    if subprocess.run(['git', '-C', repo, 'cat-file', '-e', commit + '^{commit}'],
                      stderr=subprocess.DEVNULL).returncode:
        git(repo, 'fetch', '--quiet', 'origin', commit)
    return commit


def tree(repo, revision):
    for entry in git(repo, 'ls-tree', '-rz', '--full-tree', revision).split(b'\0'):
        if entry:
            meta, path = entry.decode().split('\t', 1)
            mode, kind, oid = meta.split()
            if kind == 'blob' and mode != '120000':
                yield PurePosixPath(path), oid


def source_members(repo, revision, ids):
    """Return the tracked package payload. Curated overlays supersede base files."""
    tracked = dict(tree(repo, revision))
    roots = {}
    for path in tracked:
        if path.name != 'horizon-mod.toml' or path.parent.name not in ('sdk', 'content'):
            continue
        meta = tomllib.loads(git(repo, 'show', f'{revision}:{path}').decode())
        kind = 'native' if path.parent.name == 'sdk' else 'content'
        if (meta['id'], kind) in ids:
            roots[path.parent] = (meta['id'], kind)

    # Combined native mods keep data and assets in a sibling content project.
    # Bind only matching sibling IDs, leaving separate dependency packs alone.
    for root, package in list(roots.items()):
        if root.name != 'sdk':
            continue
        content = root.parent / 'content'
        metadata = content / 'horizon-mod.toml'
        if metadata in tracked:
            sibling = tomllib.loads(git(repo, 'show', f'{revision}:{metadata}').decode())
            if sibling['id'] == package[0]:
                roots[content] = package

    files = defaultdict(dict)
    complete = {package: ('src/',) if package[1] == 'native' else ('assets/', 'data/')
                for package in roots.values()}
    overlays = defaultdict(dict)
    for path, oid in tracked.items():
        parts = path.parts
        if len(parts) > 2 and parts[0] == 'content-fixes':
            member = PurePosixPath(*parts[2:])
            if member.parts[0] == 'overrides':
                member = PurePosixPath(*member.parts[1:])
            if member.parts and member.parts[0] in ('assets', 'data'):
                overlays[parts[1]][str(member)] = oid
        else:
            for root in path.parents:
                if root in roots:
                    member = path.relative_to(root)
                    if member.parts[0] in ('src', 'assets', 'data'):
                        files[roots[root]][str(member)] = oid
                    break
    return files, overlays, complete


def blob_hash(data, oid):
    # Match the repository's Git object format without launching Git per asset.
    algorithm = 'sha256' if len(oid) == 64 else 'sha1'
    return hashlib.new(algorithm, b'blob %d\0' % len(data) + data).hexdigest()


def audit(path, manifest, workspace, archives=None):
    rows = manifest['packages']
    ids = {(row['id'], row['kind']) for row in rows}
    expected = defaultdict(dict)
    sources = defaultdict(list)
    complete = {}
    for repo_name, key in [('horizon-mods', 'mods_revision'), ('Lunatic', 'lunatic_revision')]:
        revision = manifest[key]
        members, overlays, roots = source_members(workspace / repo_name, revision, ids)
        complete.update(roots)
        for package in ids:
            files = members.get(package, {}) | overlays.get(package[0], {})
            if files:
                expected[package].update(files)
                sources[package].append({'repository': repo_name, 'revision': revision})

    verified = {}
    opaque = []
    failures = []
    for row in rows:
        package = (row['id'], row['kind'])
        files = expected[package]
        if not files:
            opaque.append(row['id'])
            continue
        mismatches = []
        archive_path = archives[row['id']] if archives is not None else path.parent / row['path']
        with zipfile.ZipFile(archive_path) as archive:
            names = {member.filename for member in archive.infolist() if not member.is_dir()}
            for name, oid in sorted(files.items()):
                if name not in names or blob_hash(archive.read(name), oid) != oid:
                    mismatches.append(name)
            prefixes = complete.get(package, ())
            mismatches.extend(f'{name} (unexpected)' for name in sorted(names - files.keys())
                              if name.startswith(prefixes))
        if mismatches:
            failures.append(f"{row['id']} ({len(mismatches)}): " + ', '.join(mismatches[:4]))
        source_hash = hashlib.sha256(json.dumps(files, sort_keys=True).encode()).hexdigest()
        verified[row['id']] = {
            'sources': sources[package], 'members': len(files), 'source_members_sha256': source_hash,
            'archive_sha256': row['sha256'],
        }
    if failures:
        raise ValueError('Packages differ from the selected Git sources: ' + '; '.join(failures))
    return {'source_verified': verified, 'archive_only': sorted(opaque)}


def missing_branches(workspace, manifest):
    result = {}
    for repo_name, key in [('horizon', 'game_revision'),
                           ('horizon-mods', 'mods_revision'), ('Lunatic', 'lunatic_revision')]:
        repo = workspace / repo_name
        # Compare Horizon against current published source, not against the older signed SDK.
        release = manifest.get('horizon_revision', manifest[key]) if repo_name == 'horizon' else manifest[key]
        branches = defaultdict(list)
        refs = git(repo, 'for-each-ref', '--no-merged', release, '--format=%(refname:short)',
                   'refs/heads').decode().splitlines()
        for ref in refs:
            commit = git(repo, 'log', '-1', '--format=%h %s', '--right-only', '--cherry-pick',
                         '--no-merges', f'{release}...refs/heads/{ref}').decode().strip()
            if commit:
                branches[commit].append(ref)
        if branches:
            result[repo_name] = [{'commit': commit, 'branches': names}
                                 for commit, names in sorted(branches.items())]
    return result


def package_delta(previous, current):
    old = {item['id']: item['sha256'] for item in previous['packages'] if item['kind'] != 'runtime'}
    now = {item['id']: item['sha256'] for item in current['packages']}
    return {
        'added': sorted(now.keys() - old.keys()),
        'updated': sorted(name for name in now.keys() & old.keys() if now[name] != old[name]),
        'removed': sorted(old.keys() - now.keys()),
    }
