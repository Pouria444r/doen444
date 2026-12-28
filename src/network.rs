use std::{ffi::c_void, net::IpAddr};
#[repr(C)]
struct Adapter {
    header: u64,
    next: *const Adapter,
    name: *const u8,
    first: *const Address,
    anycast: *const c_void,
    multicast: *const c_void,
    dns: *const c_void,
    suffix: *const u16,
    description: *const u16,
    label: *const u16,
    physical: [u8; 8],
    physical_len: u32,
    flags: u32,
    mtu: u32,
    kind: u32,
    status: u32,
}
#[repr(C)]
struct Address {
    header: u64,
    next: *const Address,
    socket: *const u8,
    size: i32,
}
#[link(name = "iphlpapi")]
extern "system" {
    fn GetAdaptersAddresses(
        family: u32,
        flags: u32,
        reserved: usize,
        out: *mut Adapter,
        len: *mut u32,
    ) -> u32;
}
pub fn connections() -> Vec<(String, IpAddr)> {
    let mut list = Vec::new();
    let mut len = 16384;
    for _ in 0..3 {
        if len > 1024 * 1024 {
            break;
        }
        let mut buf = vec![0u64; (len as usize + 7) / 8];
        let first = buf.as_mut_ptr().cast::<Adapter>();
        unsafe {
            match GetAdaptersAddresses(0, 14, 0, first, &mut len) {
                111 => continue,
                0 => (),
                _ => break,
            }
            let mut adapter = first as *const Adapter;
            while let Some(a) = adapter.as_ref() {
                adapter = a.next;
                if a.status != 1 || a.kind == 24 || a.label.is_null() {
                    continue;
                }
                let count = (0..256).take_while(|i| *a.label.add(*i) != 0).count();
                let label = String::from_utf16_lossy(std::slice::from_raw_parts(a.label, count));
                let mut address = a.first;
                while let Some(item) = address.as_ref() {
                    address = item.next;
                    if item.socket.is_null() || item.size < 8 {
                        continue;
                    }
                    let bytes = std::slice::from_raw_parts(item.socket, item.size as usize);
                    let ip = match u16::from_ne_bytes([bytes[0], bytes[1]]) {
                        2 => IpAddr::from(<[u8; 4]>::try_from(&bytes[4..8]).unwrap()),
                        23 if bytes.len() >= 24 => {
                            IpAddr::from(<[u8; 16]>::try_from(&bytes[8..24]).unwrap())
                        }
                        _ => continue,
                    };
                    if ip.is_loopback()
                        || ip.is_unspecified()
                        || matches!(ip,IpAddr::V4(v) if v.is_link_local())
                        || matches!(ip,IpAddr::V6(v) if v.is_unicast_link_local())
                    {
                        continue;
                    }
                    list.push((label.clone(), ip));
                }
            }
        }
        break;
    }
    list
}
