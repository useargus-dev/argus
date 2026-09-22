pub(super) fn read_boot_id(pid: u32) -> Option<String> {
    let info = macos_bsdinfo(pid)?;
    Some(format!("{}:{}", info.pbi_start_tvsec, info.pbi_start_tvusec))
}

pub(super) fn probe_alive(pid: u32) -> bool {
    match macos_bsdinfo(pid) {
        Some(info) => info.pbi_status != 5, // SZOMB
        None => false,
    }
}

fn macos_bsdinfo(pid: u32) -> Option<libc::proc_bsdinfo> {
    unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let expected = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        let got = libc::proc_pidinfo(
            pid as i32,
            libc::PROC_PIDTBSDINFO,
            0,
            &mut info as *mut _ as *mut libc::c_void,
            expected,
        );
        if got != expected {
            return None;
        }
        Some(info)
    }
}
