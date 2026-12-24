//! Starts a program that no handle of this process can reach: the background update (`butler update --background`).
//! A child that inherits the caller's output pipe would keep it open, and `butler status | more`, a script or a
//! subprocess would wait for the end of the download. So the child gets nothing but the null device for its standard
//! streams, and no other handle or file descriptor, and it has its own session.
use std::path::Path;

/// True when the program was started. Never waits for it.
#[cfg(windows)]
pub fn spawn(exe: &Path, args: &[&str]) -> bool {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    #[repr(C)]
    struct StartupInfoW {
        cb: u32,
        reserved: *mut u16,
        desktop: *mut u16,
        title: *mut u16,
        x: u32,
        y: u32,
        x_size: u32,
        y_size: u32,
        x_chars: u32,
        y_chars: u32,
        fill: u32,
        flags: u32,
        show: u16,
        reserved2_len: u16,
        reserved2: *mut u8,
        std_in: isize,
        std_out: isize,
        std_err: isize,
    }
    #[repr(C)]
    struct StartupInfoExW {
        info: StartupInfoW,
        attrs: *mut c_void,
    }
    #[repr(C)]
    struct ProcessInformation {
        process: isize,
        thread: isize,
        pid: u32,
        tid: u32,
    }
    #[repr(C)]
    struct SecurityAttributes {
        len: u32,
        descriptor: *mut c_void,
        inherit: i32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            sa: *const SecurityAttributes,
            disposition: u32,
            flags: u32,
            template: isize,
        ) -> isize;
        fn CloseHandle(h: isize) -> i32;
        fn InitializeProcThreadAttributeList(
            list: *mut c_void,
            count: u32,
            flags: u32,
            size: *mut usize,
        ) -> i32;
        fn UpdateProcThreadAttribute(
            list: *mut c_void,
            flags: u32,
            attribute: usize,
            value: *mut c_void,
            size: usize,
            previous: *mut c_void,
            return_size: *mut usize,
        ) -> i32;
        fn DeleteProcThreadAttributeList(list: *mut c_void);
        fn CreateProcessW(
            app: *const u16,
            command: *mut u16,
            process_sa: *const SecurityAttributes,
            thread_sa: *const SecurityAttributes,
            inherit: i32,
            flags: u32,
            env: *const c_void,
            dir: *const u16,
            info: *const StartupInfoExW,
            out: *mut ProcessInformation,
        ) -> i32;
    }
    const GENERIC_READ_WRITE: u32 = 0xC000_0000;
    const SHARE_READ_WRITE: u32 = 3;
    const OPEN_EXISTING: u32 = 3;
    const STARTF_USESTDHANDLES: u32 = 0x100;
    const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const HANDLE_LIST: usize = 0x0002_0002;
    let wide = |s: &std::ffi::OsStr| -> Vec<u16> { s.encode_wide().chain(Some(0)).collect() };
    let mut cmd = format!("\"{}\"", exe.display());
    for a in args {
        cmd.push(' ');
        cmd.push_str(a); // fixed words and a mode name: nothing to quote
    }
    let mut cmd = wide(std::ffi::OsStr::new(&cmd));
    let sa = SecurityAttributes {
        len: std::mem::size_of::<SecurityAttributes>() as u32,
        descriptor: std::ptr::null_mut(),
        inherit: 1,
    };
    // SAFETY: plain Win32 calls; every pointer passed lives until its call returns, the attribute list lives in
    // `list` until it is deleted, and the null device handle is closed on every path.
    unsafe {
        let nul = CreateFileW(
            wide(std::ffi::OsStr::new("NUL")).as_ptr(),
            GENERIC_READ_WRITE,
            SHARE_READ_WRITE,
            &sa,
            OPEN_EXISTING,
            0,
            0,
        );
        if nul == -1 {
            return false;
        }
        let mut size = 0usize;
        InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size); // asks for the size
        let mut list = vec![0u64; size.div_ceil(8)]; // 8-byte aligned
        let list_ptr = list.as_mut_ptr().cast::<c_void>();
        let mut started = false;
        if InitializeProcThreadAttributeList(list_ptr, 1, 0, &mut size) != 0 {
            let mut only = [nul]; // the one handle the child may inherit
            if UpdateProcThreadAttribute(
                list_ptr,
                0,
                HANDLE_LIST,
                only.as_mut_ptr().cast(),
                std::mem::size_of_val(&only),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ) != 0
            {
                let mut info: StartupInfoExW = std::mem::zeroed();
                info.info.cb = std::mem::size_of::<StartupInfoExW>() as u32;
                info.info.flags = STARTF_USESTDHANDLES;
                info.info.std_in = nul;
                info.info.std_out = nul;
                info.info.std_err = nul;
                info.attrs = list_ptr;
                let mut pi: ProcessInformation = std::mem::zeroed();
                let app = wide(exe.as_os_str());
                if CreateProcessW(
                    app.as_ptr(),
                    cmd.as_mut_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    1,
                    EXTENDED_STARTUPINFO_PRESENT | DETACHED_PROCESS | CREATE_NO_WINDOW,
                    std::ptr::null(),
                    std::ptr::null(),
                    &info,
                    &mut pi,
                ) != 0
                {
                    CloseHandle(pi.process);
                    CloseHandle(pi.thread);
                    started = true;
                }
            }
            DeleteProcThreadAttributeList(list_ptr);
        }
        CloseHandle(nul);
        started
    }
}

/// True when the program was started. Never waits for it. Own session, the three standard streams on the null
/// device, and every other file descriptor marked close-on-exec, so a failed start is still reported by std.
#[cfg(unix)]
pub fn spawn(exe: &Path, args: &[&str]) -> bool {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    let mut c = std::process::Command::new(exe);
    c.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: only setsid, syscall, getrlimit and fcntl run between fork and exec; all are async-signal-safe.
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            #[cfg(target_os = "linux")]
            {
                // CLOSE_RANGE_CLOEXEC (4): every descriptor from 3 up, whatever its number
                if libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 4u32) == 0 {
                    return Ok(());
                }
            }
            let mut lim = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            let top = if libc::getrlimit(libc::RLIMIT_NOFILE, &mut lim) == 0 {
                lim.rlim_cur.min(65_536) as i32 // shortcut: a higher descriptor stays open, no known case
            } else {
                1024
            };
            for fd in 3..top {
                libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC); // EBADF for a closed one: ignored
            }
            Ok(())
        });
    }
    c.spawn().is_ok()
}
