use super::ProcessTreeError;

pub(super) fn direct_children(pid: u32) -> Result<Vec<u32>, ProcessTreeError> {
    let mut out = Vec::new();
    let entries = std::fs::read_dir("/proc").map_err(|e| ProcessTreeError::Walk(e.to_string()))?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Ok(child_pid) = name.to_string_lossy().parse::<u32>() else {
            continue;
        };
        let stat_path = entry.path().join("stat");
        let Ok(stat) = std::fs::read_to_string(&stat_path) else {
            continue;
        };
        let rparen = stat
            .rfind(')')
            .ok_or_else(|| ProcessTreeError::Walk("bad stat".into()))?;
        let rest = stat[rparen + 2..].split_whitespace().collect::<Vec<_>>();
        if rest.len() < 2 {
            continue;
        }
        if rest[1].parse::<u32>().ok() == Some(pid) {
            out.push(child_pid);
        }
    }
    Ok(out)
}
