#!/usr/bin/env python3
"""Remote half of fork_workflow deploy; sent to Python over SSH, never installed."""
import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
import tomllib
import zipfile


def sha(path):
    with open(path,'rb')as f:return hashlib.file_digest(f,'sha256').hexdigest()


def allowed(name):
    fixed = {'bin/engine', 'bin/server', 'bin/horizon-engine', 'bin/horizon-server', 'bin/horizon-wasm-std.wasm',
             'bin/native-mods.json', 'native-mods.json'}
    if name in fixed:
        return True
    if re.fullmatch(r'bin/[A-Za-z0-9_+.-]+\.so(?:\.[0-9]+)*', name):
        return True
    if re.fullmatch(r'horizon-(?:native-mods|mods)/[a-z0-9_]{1,64}\.hmod', name):
        return True
    parts = name.split('/')
    return (len(parts) >= 4 and parts[:2] == ['bin', 'horizon-native-mods']
            and re.fullmatch(r'[a-z0-9_]{1,64}', parts[2]) is not None
            and not any(part in {'', '.', '..'} or '\\' in part or '\0' in part for part in parts[3:]))


def stale_files(root, files):
    """Compare the expanded runtime too, including removed files in retained mods."""
    native = root / 'bin/horizon-native-mods'
    if native.parent.is_symlink() or native.is_symlink():
        raise ValueError('Refusing linked native runtime')
    if native.exists() and not any(n.startswith('bin/horizon-native-mods/') for n in files):
        raise ValueError('Missing native runtime inventory')
    stale = []
    for folder, pattern in [(native, '**/*'), (root/'horizon-native-mods', '*.hmod'),
                            (root/'horizon-mods', '*.hmod')]:
        if folder.is_symlink():
            raise ValueError('Refusing linked package folder')
        for path in folder.glob(pattern):
            if path.is_symlink():
                raise ValueError('Refusing symlink in managed packages')
            name = path.relative_to(root).as_posix()
            if path.is_file() and allowed(name) and name not in files:
                stale.append(name)
    return sorted(stale)


def players(status):
    game=(status.get('sample')or{}).get('game')
    if status.get('phase')!='running' or not isinstance(game,dict) or not isinstance(game.get('players'),list):
        raise RuntimeError('Cannot safely determine online players')
    return game['players']


def content_defaults(settings, packages):
    """Enable newly installed server content while honoring explicit switches."""
    current = settings.read_bytes() if settings.exists() else b''
    configured = {line.partition(b':')[0].strip() for line in current.splitlines() if b':' in line}
    additions = []
    for package in sorted(packages):
        with zipfile.ZipFile(package) as archive:
            info = tomllib.loads(archive.read('horizon-mod.toml').decode())
        if info.get('side') == 'client':
            continue
        mod_id = info['id']
        if not re.fullmatch(r'[a-z0-9_]+', mod_id):
            raise ValueError('Invalid content mod ID: '+mod_id)
        key = ('mod.'+mod_id).encode()
        if key not in configured:
            configured.add(key)
            additions.append(key+b':true\n')
    if not additions:
        return current, []
    return current + (b'\n' if current and not current.endswith(b'\n') else b'') + b''.join(additions), [
        row.removeprefix(b'mod.').split(b':',1)[0].decode() for row in additions
    ]

def install_mod_settings(path, contents):
    import tempfile
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as stream:
        temp = Path(stream.name)
        try:
            stream.write(contents)
            stream.flush()
            os.fsync(stream.fileno())
            if path.exists():
                shutil.copymode(path, temp)
            os.replace(temp, path)
        finally:
            temp.unlink(missing_ok=True)


def pinned_worldgen_inputs(root, engine_revision, packages):
    """Backfill the worldgen inputs dropped by the pinned content loader."""
    if engine_revision != '1db5e591ac6d5dad91bd32cc7050ce58fddbaa31':
        return {}
    config = root / 'server.toml'
    server = tomllib.loads(config.read_text(encoding='utf-8')) if config.exists() else {}
    resources = root / (server.get('engine', {}).get('resources') or 'resources')
    worldgen = resources / 'worldgen'
    if not (worldgen / 'biomes.json').is_file():
        raise ValueError(f'Cannot find the prepared worldgen resources at {worldgen}')
    optional = ('biome_placements.json', 'generation_extensions.json')
    updates = {worldgen / name: b'{}\n' for name in optional if not (worldgen / name).exists()}

    noise_path = worldgen / 'noises.json'
    noises = json.loads(noise_path.read_bytes())
    added = {}
    for package in packages:
        if not package.is_file():
            continue
        with zipfile.ZipFile(package) as archive:
            for name in archive.namelist():
                match = re.fullmatch(r'data/([a-z0-9_.-]+)/worldgen/noise/(.+)\.json', name)
                if match and match[1] != 'minecraft':
                    added[f'{match[1]}:{match[2]}'] = archive.read(name).decode('utf-8')
    if any(noises.get(key) != value for key, value in added.items()):
        updates[noise_path] = (json.dumps(noises | added, sort_keys=True) + '\n').encode()
    return updates


def execute(payload):
    root=Path(payload['root']);stage=Path(payload['stage']);service=payload['service']
    if not root.is_absolute()or not stage.is_relative_to(root/'.workflow-stage')or not re.fullmatch(r'[a-zA-Z0-9_.@-]+\.service',service):raise ValueError('Invalid deployment destination')
    if payload.get('schema') != 2 or not all(allowed(n) for n in payload['files']):
        raise ValueError('Invalid SDK deployment payload')
    def status():return json.loads(subprocess.check_output([root/'bin/server','--dir',root,'status','--json']))
    restart_occupied = payload.get('restart_occupied') is True
    before=status();online=players(before)
    matches={n:(root/n).is_file()and sha(root/n)==value for n,value in payload['files'].items()}
    report={'apply':payload['apply'],'players':len(online),'artifacts_match':all(matches.values()),'packages_match':all(v for n,v in matches.items()if n.startswith(('horizon-mods/','horizon-native-mods/'))),'changed':[n for n,same in matches.items()if not same],'phase':before['phase']}
    extras = stale_files(root, payload['files'])
    if extras:
        report.update(artifacts_match=False, packages_match=False, removed=extras)
    packages = [n for n in payload['files'] if n.startswith(('horizon-mods/', 'horizon-native-mods/'))]
    if not payload['apply']:
        report['worldgen_bundles'] = [str(path) for path in
            pinned_worldgen_inputs(root, payload.get('revision'), (root / n for n in packages))]
        return report
    if online and not restart_occupied:return dict(report,skipped='players_online')
    for name,value in payload['files'].items():
        if (stage/name).is_symlink()or sha(stage/name)!=value:raise ValueError('Uploaded artifact mismatch: '+name)
        if (root/name).is_symlink():raise ValueError('Refusing symlink destination: '+name)
    bundles = pinned_worldgen_inputs(root, payload.get('revision'), (stage / n for n in packages))
    report['worldgen_bundles'] = [str(path) for path in bundles]
    # Check loader/library compatibility before stopping the working service.
    env=dict(os.environ,HORIZON_HOME=str(stage/'probe'),HORIZON_NO_AUDIO='1')
    for name,flag in [('engine','--help'),('server','--version')]:
        path=stage/'bin'/name;path.chmod(0o755)
        cmd=[str(path)]
        subprocess.run(cmd+[flag],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE,check=True,timeout=30)
    backup=root/'backups'/('workflow-'+datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%dT%H%M%S%fZ'))
    config=root/'horizon-mods.txt'
    if config.is_symlink():raise ValueError('Refusing symlink mod settings')
    settings, enabled = content_defaults(config, (stage/n for n in payload['files'] if n.startswith(('horizon-mods/', 'horizon-native-mods/'))))
    names=list(payload['files'])+extras+([config.name] if enabled else [])
    existed={name:(root/name).exists()for name in names}
    for name in names:
        if existed[name]:
            dest=backup/name;dest.parent.mkdir(parents=True,exist_ok=True);shutil.copy2(root/name,dest)
    # Recheck immediately before stopping: someone may have joined during the upload/probes.
    if players(status()) and not restart_occupied:return dict(report,skipped='players_online')
    def control(verb):subprocess.run(['sudo','-n','systemctl',verb,service],check=True,stdout=subprocess.DEVNULL)
    control('stop')
    written_bundles = {}
    cache = root / '.horizon-cache' / 'mod-content'
    saved_cache = backup / 'mod-content'
    try:
        for path, contents in bundles.items():
            saved = backup / 'worldgen' / path.name
            if path.exists():
                saved.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(path, saved)
                written_bundles[path] = saved
            else:
                written_bundles[path] = None
            install_mod_settings(path, contents)
        if (bundles or extras) and cache.exists():
            backup.mkdir(parents=True, exist_ok=True)
            # The pinned loader does not include these inputs in its cache key.
            cache.rename(saved_cache)
        for name in payload['files']:
            dest=root/name;dest.parent.mkdir(parents=True,exist_ok=True);os.replace(stage/name,dest)
        for name in extras:(root/name).unlink()
        if enabled:install_mod_settings(config, settings)
        control('start')
        deadline=time.monotonic()+120
        while time.monotonic()<deadline:
            current=status()
            if current.get('crashes',0):raise RuntimeError('Updated engine crashed')
            game=(current.get('sample')or{}).get('game')or{}
            if current.get('phase')=='running'and game.get('tps',0)>=18:
                if any(sha(root/n)!=v for n,v in payload['files'].items()):raise RuntimeError('Post-deploy package mismatch')
                if stale_files(root, payload['files']):
                    raise RuntimeError('Unexpected deployed package files')
                return dict(report,phase='running',packages_match=True,artifacts_match=True,tps=game['tps'],crashes=current['crashes'],backup=str(backup),enabled_content=enabled)
            time.sleep(2)
        raise RuntimeError('Updated server did not become healthy within 120 seconds')
    except Exception as error:
        control('stop')
        for path, previous in written_bundles.items():
            if previous is None:
                path.unlink(missing_ok=True)
            else:
                install_mod_settings(path, previous.read_bytes())
        if cache.exists() and (saved_cache.exists() or written_bundles):
            backup.mkdir(parents=True, exist_ok=True)
            cache.rename(backup / 'failed-mod-content')
        if saved_cache.exists():
            saved_cache.rename(cache)
        for name in names:
            if existed[name]:shutil.copy2(backup/name,root/name)
            else:(root/name).unlink(missing_ok=True)
        control('reset-failed')
        control('start')
        raise RuntimeError('Deployment rolled back: '+str(error))from error


if __name__=='__main__':
    try:print(json.dumps(execute(json.loads(sys.argv[1])),sort_keys=True))
    except Exception as error:
        print(json.dumps({'ok':False,'error':str(error)}),file=sys.stderr);sys.exit(1)
