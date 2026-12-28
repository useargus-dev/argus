pub(super) fn read_boot_id(pid: u32) -> Option<String> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after_comm = stat.rsplit(')').next()?.trim();
    let fields: Vec<&str> = after_comm.split_whitespace().collect();
    // Field 22 (1-indexed) in proc(5) is starttime; first token after comm is field 3.
    fields.get(19).map(|s| s.to_string())
}

pub(super) fn probe_alive(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists()
}
