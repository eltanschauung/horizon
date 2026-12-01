//! Only known local lock implementations are accepted; remote/process-owned emulations are not.
use super::Error;
use cap_std::fs::Dir;

pub(super) fn local(directory: &Dir) -> Result<(), Error> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use std::{mem::MaybeUninit, os::fd::AsRawFd};
        let mut status = MaybeUninit::<libc::statfs>::zeroed();
        // SAFETY: directory owns the fd and status provides writable statfs storage.
        if unsafe { libc::fstatfs(directory.as_raw_fd(), status.as_mut_ptr()) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: a successful fstatfs initialized the result.
        let status = unsafe { status.assume_init() };
        #[cfg(target_os = "linux")]
        let supported = match status.f_type as u64 {
            // FUSE shares a magic number across local disks and network remotes.
            // Inspect the mount attached to this open descriptor, never its path.
            0x65735546 => linux_local_fuse(directory.as_raw_fd()),
            kind => supported_linux(kind),
        };
        #[cfg(target_os = "macos")]
        let supported = status.f_flags & libc::MNT_LOCAL as u32 != 0 && {
            // SAFETY: the kernel's fixed f_fstypename is NUL-terminated.
            let kind = unsafe { std::ffi::CStr::from_ptr(status.f_fstypename.as_ptr()) };
            matches!(kind.to_bytes(), b"apfs" | b"hfs" | b"msdos" | b"exfat")
        };
        if supported {
            Ok(())
        } else {
            Err(Error::UnsupportedFilesystem)
        }
    }
    #[cfg(windows)]
    {
        use std::{
            os::windows::{
                ffi::{OsStrExt, OsStringExt},
                io::AsRawHandle,
            },
            path::PathBuf,
        };
        use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetFinalPathNameByHandleW};
        let mut name = vec![0u16; 256];
        loop {
            // SAFETY: the directory handle is owned and name is writable for this length.
            let length = unsafe {
                GetFinalPathNameByHandleW(
                    directory.as_raw_handle(),
                    name.as_mut_ptr(),
                    name.len() as u32,
                    0,
                )
            };
            if length == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            if length as usize >= name.len() {
                name.resize(length as usize + 1, 0);
                continue;
            }
            name.truncate(length as usize);
            break;
        }
        let path = PathBuf::from(std::ffi::OsString::from_wide(&name));
        let root = path
            .ancestors()
            .last()
            .ok_or(Error::UnsupportedFilesystem)?;
        let root: Vec<_> = root.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: root is a NUL-terminated volume path from the owned directory handle.
        if matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6) {
            Ok(())
        } else {
            Err(Error::UnsupportedFilesystem)
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = directory;
        Err(Error::UnsupportedFilesystem)
    }
}

#[cfg(target_os = "linux")]
fn supported_linux(kind: u64) -> bool {
    matches!(
        kind,
        0xef53
            | 0x01021994
            | 0x794c7630
            | 0x58465342
            | 0x9123683e
            | 0x2fc12fc1
            | 0x858458f6
            | 0xf2f52010
            | 0x4d44
            | 0x2011bab0
            | 0x7366746e // in-kernel NTFS / NTFS3
    )
}

#[cfg(target_os = "linux")]
fn linux_local_fuse(fd: std::os::fd::RawFd) -> bool {
    use std::os::unix::fs::FileTypeExt;
    let Ok(info) = std::fs::read_to_string(format!("/proc/self/fdinfo/{fd}")) else {
        return false;
    };
    let Some(id) = info.lines().find_map(|line| line.strip_prefix("mnt_id:")) else {
        return false;
    };
    let Ok(mounts) = std::fs::read_to_string("/proc/self/mountinfo") else {
        return false;
    };
    fuse_block_source(&mounts, id.trim()).is_some_and(|device| {
        std::fs::metadata(device).is_ok_and(|meta| meta.file_type().is_block_device())
    })
}

#[cfg(target_os = "linux")]
fn fuse_block_source<'a>(mounts: &'a str, id: &str) -> Option<&'a str> {
    let entry = mounts
        .lines()
        .find(|line| line.split_whitespace().next() == Some(id))?;
    let (_, filesystem) = entry.split_once(" - ")?;
    let mut fields = filesystem.split_whitespace();
    if fields.next()? != "fuseblk" {
        return None;
    }
    let source = fields.next()?;
    // Local NTFS-3G/exFAT mounts use a device node. Do not infer locality from
    // a mountpoint name, a FUSE subtype display name or an arbitrary image path.
    if !source.starts_with("/dev/") || source.contains('\\') {
        return None;
    }
    Some(source)
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn local_filesystem_contract() {
    for kind in [
        0xef53, 0x01021994, 0x794c7630, 0x58465342, 0x9123683e, 0x7366746e,
    ] {
        assert!(supported_linux(kind));
    }
    for kind in [
        0x6969, 0xff534d42, 0x517b, 0x65735546, 0x01021997, 0x9fa0, 0,
    ] {
        assert!(!supported_linux(kind), "unsafe filesystem {kind:x}");
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn only_the_open_block_fuse_mount_supplies_a_device() {
    let mounts = concat!(
        "7 1 8:1 / /media/disk rw - fuseblk /dev/sdb1 rw\n",
        "8 7 0:42 / /media/disk/remote rw - fuse.sshfs host:/dev/sdb1 rw\n",
        "9 1 0:43 / /image rw - fuseblk /some/image rw\n",
        "10 1 0:44 / /alias rw - fuse.rclone /dev/sdb1 rw\n",
        "11 1 0:45 / /another rw - fuseblk /dev/disk\\040name rw\n",
    );
    assert_eq!(fuse_block_source(mounts, "7"), Some("/dev/sdb1"));
    for id in ["8", "9", "10", "11", "12"] {
        assert_eq!(fuse_block_source(mounts, id), None);
    }
}
