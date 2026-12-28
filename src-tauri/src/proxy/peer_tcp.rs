//! Resolve the process that owns the peer side of an accepted TCP connection.
//!
//! Unix-domain `LOCAL_PEERPID` / `SO_PEERCRED` do **not** work on TCP sockets.
//! Match the Windows `GetExtendedTcpTable` pattern: look up the client 4-tuple
//! `(peer_addr → local_addr)` in the OS connection table and return its PID.

use crate::error::{AppError, AppResult};
use std::net::SocketAddr;

/// Address accessors needed for TCP table lookup (accepted server socket).
pub trait PeerAddrs {
    fn local_addr(&self) -> std::io::Result<SocketAddr>;
    fn peer_addr(&self) -> std::io::Result<SocketAddr>;
}

impl PeerAddrs for tokio::net::TcpStream {
    fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.local_addr()
    }

    fn peer_addr(&self) -> std::io::Result<SocketAddr> {
        self.peer_addr()
    }
}

/// PID of the process that opened the TCP connection to this accepted stream.
pub fn peer_pid_from_stream<S>(stream: &S) -> AppResult<u32>
where
    S: PeerAddrs,
{
    let local = stream
        .local_addr()
        .map_err(|e| AppError::message("PEER_RESOLVE", e.to_string()))?;
    let remote = stream
        .peer_addr()
        .map_err(|e| AppError::message("PEER_RESOLVE", e.to_string()))?;
    // Accepted server socket: local=proxy, remote=client ephemeral.
    // Client-owned PCB row has swapped endpoints.
    lookup_owner_pid(remote, local)
}

fn lookup_owner_pid(client_local: SocketAddr, client_remote: SocketAddr) -> AppResult<u32> {
    #[cfg(target_os = "macos")]
    {
        return macos::lookup_owner_pid(client_local, client_remote);
    }
    #[cfg(target_os = "linux")]
    {
        return linux::lookup_owner_pid(client_local, client_remote);
    }
    #[cfg(windows)]
    {
        return windows::lookup_owner_pid(client_local, client_remote);
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = (client_local, client_remote);
        Err(AppError::message(
            "PEER_RESOLVE",
            "TCP peer pid not supported on this platform",
        ))
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::mem;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

    use crate::error::{AppError, AppResult};

    const PROC_ALL_PIDS: u32 = 1;
    const PROC_PIDFDSOCKETINFO: i32 = 3;
    const SOCKINFO_TCP: i32 = 2;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct InSockInfo {
        insi_fport: i32,
        insi_lport: i32,
        insi_gencnt: u64,
        insi_flags: u32,
        insi_flow: u32,
        insi_vflag: u8,
        insi_ip_ttl: u8,
        _rfu_1: u32,
        insi_faddr: [u8; 16],
        insi_laddr: [u8; 16],
        _tail: [u8; 16],
    }

    const _: () = assert!(mem::size_of::<InSockInfo>() == 80);

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct TcpSockInfo {
        tcpsi_ini: InSockInfo,
        tcpsi_state: i32,
        tcpsi_timer: [i32; 4],
        tcpsi_mss: i32,
        tcpsi_flags: u32,
        _rfu_1: u32,
        tcpsi_tp: u64,
    }

    const _: () = assert!(mem::size_of::<TcpSockInfo>() == 120);

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SockbufInfo {
        sbi_cc: u32,
        sbi_hiwat: u32,
        sbi_mbcnt: u32,
        sbi_mbmax: u32,
        sbi_lowat: u32,
        sbi_flags: i16,
        sbi_timeo: i16,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SocketInfo {
        _soi_stat: [u8; 136],
        soi_so: u64,
        soi_pcb: u64,
        soi_type: i32,
        soi_protocol: i32,
        soi_family: i32,
        soi_options: i16,
        soi_linger: i16,
        soi_state: i16,
        soi_qlen: i16,
        soi_incqlen: i16,
        soi_qlimit: i16,
        soi_timeo: i16,
        soi_error: u16,
        soi_oobmark: u32,
        soi_rcv: SockbufInfo,
        soi_snd: SockbufInfo,
        soi_kind: i32,
        _rfu_1: u32,
        soi_proto: [u8; 528],
    }

    const _: () = assert!(mem::size_of::<SocketInfo>() == 768);

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct ProcFileInfo {
        fi_openflags: u32,
        fi_status: u32,
        fi_offset: i64,
        fi_type: i32,
        fi_guardflags: u32,
    }

    const _: () = assert!(mem::size_of::<ProcFileInfo>() == 24);

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SocketFdInfo {
        _pfi: ProcFileInfo,
        psi: SocketInfo,
    }

    const _: () = assert!(mem::size_of::<SocketFdInfo>() == 792);

    pub(super) fn lookup_owner_pid(
        client_local: SocketAddr,
        client_remote: SocketAddr,
    ) -> AppResult<u32> {
        let pids = list_pids()?;
        for pid in pids {
            if pid <= 0 {
                continue;
            }
            if pid_owns_tuple(pid, client_local, client_remote) {
                return Ok(pid as u32);
            }
        }
        Err(AppError::message(
            "PEER_RESOLVE",
            "could not resolve TCP connection owner pid",
        ))
    }

    fn list_pids() -> AppResult<Vec<i32>> {
        let mut buf_size = 4096 * mem::size_of::<i32>();
        loop {
            let mut buffer = vec![0i32; buf_size / mem::size_of::<i32>()];
            let ret = unsafe {
                libc::proc_listpids(
                    PROC_ALL_PIDS,
                    0,
                    buffer.as_mut_ptr().cast(),
                    buf_size as i32,
                )
            };
            if ret <= 0 {
                return Err(AppError::message(
                    "PEER_RESOLVE",
                    "proc_listpids failed",
                ));
            }
            let bytes = ret as usize;
            let count = bytes / mem::size_of::<i32>();
            if count >= buffer.len() {
                buf_size *= 2;
                continue;
            }
            buffer.truncate(count);
            return Ok(buffer);
        }
    }

    fn pid_owns_tuple(pid: i32, want_local: SocketAddr, want_remote: SocketAddr) -> bool {
        let fds = list_fds(pid).unwrap_or_default();
        for fd in fds {
            if fd.proc_fdtype != libc::PROX_FDTYPE_SOCKET as u32 {
                continue;
            }
            let Some(info) = socket_fdinfo(pid, fd.proc_fd) else {
                continue;
            };
            if info.psi.soi_kind != SOCKINFO_TCP {
                continue;
            }
            let family = info.psi.soi_family;
            if family != libc::AF_INET && family != libc::AF_INET6 {
                continue;
            }
            let tcp: TcpSockInfo =
                unsafe { std::ptr::read(info.psi.soi_proto.as_ptr().cast()) };
            let Some(local) = endpoint(&tcp.tcpsi_ini, family, true) else {
                continue;
            };
            let Some(remote) = endpoint(&tcp.tcpsi_ini, family, false) else {
                continue;
            };
            if addrs_equal(local, want_local) && addrs_equal(remote, want_remote) {
                return true;
            }
        }
        false
    }

    fn list_fds(pid: i32) -> AppResult<Vec<libc::proc_fdinfo>> {
        let mut size = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDLISTFDS,
                0,
                std::ptr::null_mut(),
                0,
            )
        };
        if size <= 0 {
            return Ok(Vec::new());
        }
        // Grow once in case fds open between size query and read.
        size = size.saturating_mul(2).max(libc::PROC_PIDLISTFD_SIZE * 64);
        let mut buf = vec![0u8; size as usize];
        let got = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDLISTFDS,
                0,
                buf.as_mut_ptr().cast(),
                size,
            )
        };
        if got <= 0 {
            return Ok(Vec::new());
        }
        let count = (got as usize) / mem::size_of::<libc::proc_fdinfo>();
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let offset = i * mem::size_of::<libc::proc_fdinfo>();
            let fd = unsafe {
                std::ptr::read(buf[offset..].as_ptr().cast::<libc::proc_fdinfo>())
            };
            out.push(fd);
        }
        Ok(out)
    }

    fn socket_fdinfo(pid: i32, fd: i32) -> Option<SocketFdInfo> {
        let mut info = unsafe { mem::zeroed::<SocketFdInfo>() };
        let expected = mem::size_of::<SocketFdInfo>() as i32;
        let got = unsafe {
            libc::proc_pidfdinfo(
                pid,
                fd,
                PROC_PIDFDSOCKETINFO,
                &mut info as *mut SocketFdInfo as *mut libc::c_void,
                expected,
            )
        };
        if got != expected {
            return None;
        }
        Some(info)
    }

    fn endpoint(inp: &InSockInfo, family: i32, is_local: bool) -> Option<SocketAddr> {
        let port_be = if is_local {
            inp.insi_lport
        } else {
            inp.insi_fport
        };
        let port = (port_be as u16).to_be();
        let bytes = if is_local {
            &inp.insi_laddr
        } else {
            &inp.insi_faddr
        };
        let ip = if family == libc::AF_INET {
            IpAddr::V4(Ipv4Addr::new(bytes[12], bytes[13], bytes[14], bytes[15]))
        } else if family == libc::AF_INET6 {
            let mut b = [0u8; 16];
            b.copy_from_slice(bytes);
            IpAddr::V6(Ipv6Addr::from(b))
        } else {
            return None;
        };
        Some(SocketAddr::new(ip, port))
    }

    fn addrs_equal(a: SocketAddr, b: SocketAddr) -> bool {
        match (a, b) {
            (SocketAddr::V4(a), SocketAddr::V4(b)) => a == b,
            (SocketAddr::V6(a), SocketAddr::V6(b)) => a == b,
            // Treat IPv4-mapped IPv6 as equal to IPv4 when ports match.
            (SocketAddr::V4(v4), SocketAddr::V6(v6)) | (SocketAddr::V6(v6), SocketAddr::V4(v4)) => {
                v4.port() == v6.port() && v6.ip().to_ipv4_mapped() == Some(*v4.ip())
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::path::PathBuf;

    use crate::error::{AppError, AppResult};

    pub(super) fn lookup_owner_pid(
        client_local: SocketAddr,
        client_remote: SocketAddr,
    ) -> AppResult<u32> {
        let SocketAddr::V4(local) = client_local else {
            return Err(AppError::message(
                "PEER_RESOLVE",
                "IPv6 proxy peer lookup is not supported",
            ));
        };
        let SocketAddr::V4(remote) = client_remote else {
            return Err(AppError::message(
                "PEER_RESOLVE",
                "IPv6 proxy peer lookup is not supported",
            ));
        };

        let inode = find_inode(*local.ip(), local.port(), *remote.ip(), remote.port())?
            .ok_or_else(|| {
                AppError::message(
                    "PEER_RESOLVE",
                    "could not resolve TCP connection owner pid",
                )
            })?;
        find_pid_for_inode(inode).ok_or_else(|| {
            AppError::message(
                "PEER_RESOLVE",
                "could not resolve TCP connection owner pid",
            )
        })
    }

    fn find_inode(
        local_ip: Ipv4Addr,
        local_port: u16,
        remote_ip: Ipv4Addr,
        remote_port: u16,
    ) -> AppResult<Option<u64>> {
        let want_local = format_hex_endpoint(local_ip, local_port);
        let want_remote = format_hex_endpoint(remote_ip, remote_port);
        let data = fs::read_to_string("/proc/net/tcp")
            .map_err(|e| AppError::message("PEER_RESOLVE", e.to_string()))?;
        for line in data.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            // local rem st ... uid timeout inode
            if cols.len() < 10 {
                continue;
            }
            if cols[1].eq_ignore_ascii_case(&want_local)
                && cols[2].eq_ignore_ascii_case(&want_remote)
            {
                if let Ok(inode) = cols[9].parse::<u64>() {
                    if inode != 0 {
                        return Ok(Some(inode));
                    }
                }
            }
        }
        Ok(None)
    }

    fn format_hex_endpoint(ip: Ipv4Addr, port: u16) -> String {
        // /proc/net/tcp: IPv4 address little-endian hex, port big-endian hex.
        let o = ip.octets();
        format!(
            "{:02X}{:02X}{:02X}{:02X}:{:04X}",
            o[3], o[2], o[1], o[0], port
        )
    }

    fn find_pid_for_inode(inode: u64) -> Option<u32> {
        let needle = format!("socket:[{inode}]");
        let proc = fs::read_dir("/proc").ok()?;
        for entry in proc.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let pid: u32 = name.parse().ok()?;
            let fd_dir = PathBuf::from(format!("/proc/{pid}/fd"));
            let Ok(fds) = fs::read_dir(fd_dir) else {
                continue;
            };
            for fd in fds.flatten() {
                let Ok(link) = fs::read_link(fd.path()) else {
                    continue;
                };
                if link.to_string_lossy() == needle {
                    return Some(pid);
                }
            }
        }
        None
    }
}

#[cfg(windows)]
mod windows {
    use std::mem;
    use std::net::{Ipv4Addr, SocketAddr};

    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
        TCP_TABLE_OWNER_PID_ALL,
    };

    use crate::error::{AppError, AppResult};

    fn ipv4_to_dw(ip: Ipv4Addr) -> u32 {
        u32::from_le_bytes(ip.octets())
    }

    /// Windows `MIB_TCPROW_OWNER_PID` stores ports in network byte order (see `ntohs`).
    fn port_to_dw(port: u16) -> u32 {
        u32::from(port.swap_bytes())
    }

    pub(super) fn lookup_owner_pid(
        client_local: SocketAddr,
        client_remote: SocketAddr,
    ) -> AppResult<u32> {
        let (local_addr, local_port) = match client_local {
            SocketAddr::V4(v4) => (ipv4_to_dw(*v4.ip()), port_to_dw(v4.port())),
            _ => {
                return Err(AppError::message(
                    "PEER_RESOLVE",
                    "IPv6 proxy peer lookup is not supported",
                ))
            }
        };
        let (remote_addr, remote_port) = match client_remote {
            SocketAddr::V4(v4) => (ipv4_to_dw(*v4.ip()), port_to_dw(v4.port())),
            _ => {
                return Err(AppError::message(
                    "PEER_RESOLVE",
                    "IPv6 proxy peer lookup is not supported",
                ))
            }
        };

        let mut size: u32 = 0;
        let ret = unsafe {
            GetExtendedTcpTable(
                std::ptr::null_mut(),
                &mut size,
                0,
                windows_sys::Win32::Networking::WinSock::AF_INET as u32,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        };
        if ret != ERROR_INSUFFICIENT_BUFFER && ret != NO_ERROR {
            return Err(AppError::message(
                "PEER_RESOLVE",
                format!("GetExtendedTcpTable size query failed: {ret}"),
            ));
        }

        let mut buf = vec![0u8; size as usize];
        let ret = unsafe {
            GetExtendedTcpTable(
                buf.as_mut_ptr().cast(),
                &mut size,
                0,
                windows_sys::Win32::Networking::WinSock::AF_INET as u32,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        };
        if ret != NO_ERROR {
            return Err(AppError::message(
                "PEER_RESOLVE",
                format!("GetExtendedTcpTable failed: {ret}"),
            ));
        }

        let table = unsafe { &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID) };
        let row_count = table.dwNumEntries as usize;
        let row_size = mem::size_of::<MIB_TCPROW_OWNER_PID>();
        let base = unsafe { buf.as_ptr().add(mem::size_of::<MIB_TCPTABLE_OWNER_PID>()) };

        for i in 0..row_count {
            let row = unsafe { &*(base.add(i * row_size) as *const MIB_TCPROW_OWNER_PID) };
            if row.dwLocalAddr == local_addr
                && row.dwLocalPort == local_port
                && row.dwRemoteAddr == remote_addr
                && row.dwRemotePort == remote_port
                && row.dwOwningPid != 0
            {
                return Ok(row.dwOwningPid);
            }
        }

        Err(AppError::message(
            "PEER_RESOLVE",
            "could not resolve TCP connection owner pid",
        ))
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::peer_pid_from_stream;
    use std::net::SocketAddr;
    use tokio::net::{TcpListener, TcpStream};

    #[tokio::test]
    async fn loopback_peer_pid_matches_self() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr: SocketAddr = listener.local_addr().expect("local_addr");
        let connect = TcpStream::connect(addr);
        let accept = listener.accept();
        let (client, accepted) = tokio::join!(connect, accept);
        let client = client.expect("connect");
        let (server, _) = accepted.expect("accept");
        // Keep client alive so the PCB remains visible during lookup.
        let _keep = client;
        let pid = peer_pid_from_stream(&server).expect("peer pid");
        assert_eq!(pid, std::process::id());
    }
}
