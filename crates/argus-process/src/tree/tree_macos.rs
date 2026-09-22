use super::ProcessTreeError;

pub(super) fn direct_children(pid: u32) -> Result<Vec<u32>, ProcessTreeError> {
    const PROC_ALL_PIDS: u32 = 1;

    unsafe {
        let buf_size = libc::proc_listpids(PROC_ALL_PIDS, 0, std::ptr::null_mut(), 0);
        if buf_size <= 0 {
            return Err(ProcessTreeError::Walk(
                "proc_listpids size query failed".into(),
            ));
        }
        let capacity = (buf_size as usize) / std::mem::size_of::<libc::pid_t>();
        let mut pids = vec![0i32; capacity];
        let got = libc::proc_listpids(
            PROC_ALL_PIDS,
            0,
            pids.as_mut_ptr() as *mut libc::c_void,
            buf_size,
        );
        if got <= 0 {
            return Err(ProcessTreeError::Walk("proc_listpids failed".into()));
        }
        let count = (got as usize) / std::mem::size_of::<libc::pid_t>();
        let mut out = Vec::new();
        let expected = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        for &candidate in &pids[..count] {
            if candidate <= 0 {
                continue;
            }
            let mut info: libc::proc_bsdinfo = std::mem::zeroed();
            let n = libc::proc_pidinfo(
                candidate,
                libc::PROC_PIDTBSDINFO,
                0,
                &mut info as *mut _ as *mut libc::c_void,
                expected,
            );
            if n != expected {
                continue;
            }
            if info.pbi_ppid == pid {
                out.push(candidate as u32);
            }
        }
        Ok(out)
    }
}
