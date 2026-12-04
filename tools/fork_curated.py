"""Source-controlled defaults, used to freeze and install the fork distribution."""
from pathlib import Path, PurePosixPath
import json
import shutil
import subprocess
import tempfile
import tomllib
import urllib.request
import zipfile
def published_main(checkout):
    remote = subprocess.check_output(
        ['git', '-C', checkout, 'ls-remote', 'origin', 'refs/heads/main'], text=True,
    ).split()
    if len(remote) != 2 or remote[1] != 'refs/heads/main':
        raise ValueError(f'Cannot resolve published main for {checkout.name}')
    return remote[0]


def content_packages(root):
    from fork_workflow import digest
    path = root.parent / 'horizon-mods/native/gravestone-core/gravestone.hmod'
    if digest(path) != '2695c4885fedfe252271229cc33e771720c44b3c9b5f9230cb10b0b20e9da78f':
        raise ValueError('Gravestone assets differ from the pinned registry release')
    ports = [compatible_content(p) for p in release_packages(root, "content")]
    return [content_with_companion(root, package) for package in [path, *ports]]


def content_with_companion(root, package):
    with zipfile.ZipFile(package) as archive:
        original = tomllib.loads(archive.read("horizon-mod.toml").decode())
    mod_id = original["id"]
    patch = root.parent / "horizon-mods" / "content-fixes" / mod_id
    override = patch / "horizon-mod.toml"
    if not override.is_file():
        return package
    repaired = tomllib.loads(override.read_text())
    if (repaired["id"], repaired["version"]) != (mod_id, original["version"]):
        raise ValueError(f"Companion manifest does not match the pinned {mod_id} package")
    files = package_files(package)
    files["horizon-mod.toml"] = override.read_bytes()
    replacements = patch / "overrides"
    for path in sorted(replacements.rglob("*")):
        if path.is_file():
            name = path.relative_to(replacements).as_posix()
            is_content = name.startswith(("data/", "assets/"))
            owns_namespace = name.startswith((f"data/{mod_id}/", f"assets/{mod_id}/"))
            if not is_content or (name not in files and not owns_namespace):
                raise ValueError(f"Override does not match an existing {mod_id} asset: {name}")
            files[name] = path.read_bytes()
    destination = root / ".local" / "distribution-packages" / "companions" / (mod_id + ".hmod")
    return write_package(destination, files)


def release_packages(root, kind):
    from fork_workflow import digest
    entries = json.loads((root.parent / "horizon-mods/default-release-packages.json").read_text())
    cache = root / ".local" / "distribution-packages"
    paths = []
    for entry in entries:
        if entry["kind"] != kind:
            continue
        url, expected = entry["url"], entry["sha256"]
        folder = cache / expected
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / url.rsplit("/", 1)[-1]
        if not path.is_file() or digest(path) != expected:
            with tempfile.NamedTemporaryFile(dir=folder, delete=False) as download:
                temp = Path(download.name)
                try:
                    with urllib.request.urlopen(url, timeout=60) as response:
                        shutil.copyfileobj(response, download)
                    download.flush()
                    if digest(temp) != expected:
                        raise ValueError(f"Checksum mismatch for {url}")
                    temp.replace(path)
                finally:
                    temp.unlink(missing_ok=True)
        paths.append(path)
    return paths


def package_files(path):
    with zipfile.ZipFile(path) as source:
        files = {}
        for entry in source.infolist():
            name = PurePosixPath(entry.filename)
            if name.is_absolute() or ".." in name.parts or entry.filename in files:
                raise ValueError(f"Unsafe package member: {entry.filename}")
            if not entry.is_dir():
                files[entry.filename] = source.read(entry)
    return files


def write_package(output, files):
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=output.parent, delete=False) as temp:
        path = Path(temp.name)
        try:
            with zipfile.ZipFile(temp, "w") as dest:
                for name, data in sorted(files.items()):
                    dest.writestr(zipfile.ZipInfo(name), data)
            temp.flush()
            path.replace(output)
        finally:
            path.unlink(missing_ok=True)
    return output


def compatible_content(path):
    if path.stem not in {"bibliocraft", "yungsextras"}:
        return path
    files = package_files(path)
    original = files["horizon-mod.toml"].decode()
    # The two data-only releases carry SDK metadata our content manifest rejects.
    # Keep the exact records and assets, and remove only the unused manifest keys.
    header, _, _ = original.partition("\n[native]\n")
    manifest = "\n".join(line for line in header.splitlines()
        if not line.startswith(("license = ", "homepage = ", "issues = ")))
    expected = tomllib.loads(original)
    for key in ("native", "license", "homepage", "issues"):
        expected.pop(key, None)
    if tomllib.loads(manifest) != expected or "mod.wasm" in files:
        raise ValueError(f"Unexpected content manifest changes: {path.name}")
    files["horizon-mod.toml"] = (manifest + "\n").encode()
    # Both projects ship an empty runtime hook and a Rust model used by their
    # tests. The content distribution only needs their declarations and assets.
    for name in tuple(files):
        if name in {"Cargo.toml", "Cargo.lock", "uses.json"} or name.startswith("src/"):
            del files[name]
    return write_package(path.parent / "compatible" / path.name, files)


def patch_content(root,source,destination,mod_id):
    patch=root.parent/'horizon-mods/content-fixes'/mod_id
    if not patch.is_dir():return
    with zipfile.ZipFile(source) as z:files={n:z.read(n) for n in z.namelist() if not n.endswith('/')}
    for p in sorted(patch.rglob('*')):
        if p.is_file():files[p.relative_to(patch).as_posix()]=p.read_bytes()
    with zipfile.ZipFile(destination,'w',zipfile.ZIP_DEFLATED) as z:
        for n,b in sorted(files.items()):
            info=zipfile.ZipInfo(n,(2020,1,1,0,0,0));info.compress_type=zipfile.ZIP_DEFLATED;z.writestr(info,b)
