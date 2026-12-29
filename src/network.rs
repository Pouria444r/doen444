use socket2::{Domain, Protocol, Socket, Type};
use std::{
    io::{Read, Write},
    net::{IpAddr, SocketAddr, TcpStream},
    os::windows::io::AsRawSocket,
    ptr::null_mut,
    sync::Arc,
    time::Duration,
};
use ureq::{
    config::Config,
    http::Uri,
    tls::{RootCerts, TlsConfig, TlsProvider},
    unversioned::{
        resolver::{ResolvedSocketAddrs, Resolver},
        transport::*,
    },
    Agent, Error,
};
use windows_sys::Win32::{
    NetworkManagement::{Dns::*, IpHelper::*},
    Networking::WinSock::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Adapter {
    pub ip: IpAddr,
    pub index: u32,
    pub luid: u64,
    pub physical: bool,
    pub direct: bool,
}
pub fn connections() -> Vec<(String, Adapter)> {
    let mut list = Vec::new();
    let mut size = 16384;
    for _ in 0..3 {
        if size > 1024 * 1024 {
            break;
        }
        let mut storage = vec![0u64; (size as usize).div_ceil(8)];
        let mut head = storage.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        unsafe {
            match GetAdaptersAddresses(0, 14, std::ptr::null(), head, &mut size) {
                111 => continue,
                0 => (),
                _ => break,
            }
            while let Some(a) = head.as_ref() {
                head = a.Next;
                if a.OperStatus != 1 || a.IfType == 24 || a.FriendlyName.is_null() {
                    continue;
                }
                let mut row = MIB_IF_ROW2 {
                    InterfaceLuid: a.Luid,
                    ..Default::default()
                };
                let physical = GetIfEntry2(&mut row) == 0
                    && row.InterfaceAndOperStatusFlags._bitfield & 1 != 0
                    && matches!(a.IfType, 6 | 71 | 243 | 244)
                    && a.TunnelType == 0;
                let label = String::from_utf16_lossy(std::slice::from_raw_parts(
                    a.FriendlyName,
                    (0..256)
                        .take_while(|i| *a.FriendlyName.add(*i) != 0)
                        .count(),
                ));
                let mut cursor = a.FirstUnicastAddress;
                while let Some(addr) = cursor.as_ref() {
                    cursor = addr.Next;
                    let raw = addr.Address;
                    if raw.lpSockaddr.is_null() || raw.iSockaddrLength < 8 {
                        continue;
                    }
                    let bytes = std::slice::from_raw_parts(
                        raw.lpSockaddr.cast::<u8>(),
                        raw.iSockaddrLength as usize,
                    );
                    let (ip, index) = match u16::from_ne_bytes([bytes[0], bytes[1]]) {
                        2 => (
                            IpAddr::from(<[u8; 4]>::try_from(&bytes[4..8]).unwrap()),
                            a.Anonymous1.Anonymous.IfIndex,
                        ),
                        23 if bytes.len() >= 24 => (
                            IpAddr::from(<[u8; 16]>::try_from(&bytes[8..24]).unwrap()),
                            a.Ipv6IfIndex,
                        ),
                        _ => continue,
                    };
                    if index == 0
                        || ip.is_loopback()
                        || ip.is_unspecified()
                        || matches!(ip,IpAddr::V4(v) if v.is_link_local())
                        || matches!(ip,IpAddr::V6(v) if v.is_unicast_link_local())
                    {
                        continue;
                    }
                    list.push((
                        label.clone(),
                        Adapter {
                            ip,
                            index,
                            luid: a.Luid.Value,
                            physical,
                            direct: false,
                        },
                    ));
                }
            }
        }
        break;
    }
    list
}
impl Adapter {
    pub fn validate(self) -> std::io::Result<()> {
        if self.direct && !self.physical {
            return Err(std::io::Error::other("NoVPN requires a physical adapter"));
        }
        if !connections().iter().any(|(_, a)| {
            a.ip == self.ip
                && a.index == self.index
                && a.luid == self.luid
                && (!self.direct || a.physical)
        }) {
            return Err(std::io::Error::other("Selected network unavailable"));
        }
        Ok(())
    }
    fn bind(self, socket: &Socket) -> std::io::Result<()> {
        let (level, option, index) = if self.ip.is_ipv4() {
            (IPPROTO_IP, IP_UNICAST_IF, self.index.to_be())
        } else {
            (IPPROTO_IPV6, IPV6_UNICAST_IF, self.index)
        };
        if unsafe {
            setsockopt(
                socket.as_raw_socket() as usize,
                level,
                option,
                (&index as *const u32).cast(),
                4,
            )
        } != 0
        {
            return Err(std::io::Error::from_raw_os_error(unsafe {
                WSAGetLastError()
            }));
        }
        socket.bind(&SocketAddr::new(self.ip, 0).into())
    }
}
impl Resolver for Adapter {
    fn resolve(&self, uri: &Uri, _: &Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        self.validate()?;
        let host = uri
            .host()
            .ok_or(Error::HostNotFound)?
            .trim_matches(['[', ']']);
        let port = uri
            .port_u16()
            .unwrap_or(if uri.scheme_str() == Some("https") {
                443
            } else {
                80
            });
        let mut out = self.empty();
        if let Ok(ip) = host.parse::<IpAddr>() {
            if self.ip.is_ipv4() == ip.is_ipv4() {
                out.push(SocketAddr::new(ip, port));
            }
        } else {
            let name = crate::wide(host);
            let request = DNS_QUERY_REQUEST {
                Version: 1,
                QueryName: name.as_ptr(),
                QueryType: if self.ip.is_ipv4() { 1 } else { 28 },
                InterfaceIndex: self.index,
                QueryOptions: (DNS_QUERY_WIRE_ONLY
                    | DNS_QUERY_NO_MULTICAST
                    | DNS_QUERY_NO_NETBT
                    | DNS_QUERY_TREAT_AS_FQDN
                    | DNS_QUERY_BYPASS_CACHE) as u64,
                ..Default::default()
            };
            let mut answer = DNS_QUERY_RESULT {
                Version: 1,
                ..Default::default()
            };
            unsafe {
                let status = DnsQueryEx(&request, &mut answer, null_mut());
                if status == 0 && answer.QueryStatus == 0 {
                    let mut record = answer.pQueryRecords;
                    while let Some(r) = record.as_ref() {
                        if r.wType == request.QueryType && out.len() < 16 {
                            let ip = if r.wType == 1 {
                                IpAddr::from(r.Data.A.IpAddress.to_ne_bytes())
                            } else {
                                IpAddr::from(r.Data.AAAA.Ip6Address.IP6Byte)
                            };
                            out.push(SocketAddr::new(ip, port));
                        }
                        record = r.pNext;
                    }
                }
                if !answer.pQueryRecords.is_null() {
                    DnsFree(answer.pQueryRecords.cast(), DnsFreeRecordList);
                }
            }
        }
        if out.is_empty() {
            Err(Error::HostNotFound)
        } else {
            Ok(out)
        }
    }
}
#[derive(Debug)]
pub struct BoundStream {
    stream: Arc<TcpStream>,
    buffers: LazyBuffers,
}
impl Transport for BoundStream {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }
    fn transmit_output(&mut self, n: usize, t: NextTimeout) -> Result<(), Error> {
        self.stream
            .set_write_timeout(t.for_write().not_zero().map(|d| *d))?;
        (&*self.stream).write_all(&self.buffers.output()[..n])?;
        Ok(())
    }
    fn await_input(&mut self, t: NextTimeout) -> Result<bool, Error> {
        self.stream
            .set_read_timeout(t.for_read().not_zero().map(|d| *d))?;
        let n = (&*self.stream).read(self.buffers.input_append_buf())?;
        self.buffers.input_appended(n);
        Ok(n != 0)
    }
    fn is_open(&mut self) -> bool {
        false
    }
}
impl Connector for Adapter {
    type Out = BoundStream;
    fn connect(
        &self,
        details: &ConnectionDetails,
        _: Option<()>,
    ) -> Result<Option<Self::Out>, Error> {
        self.validate()?;
        for remote in details.addrs.iter() {
            let socket = Socket::new(
                Domain::for_address(*remote),
                Type::STREAM,
                Some(Protocol::TCP),
            )?;
            self.bind(&socket)?;
            if socket
                .connect_timeout(&(*remote).into(), Duration::from_secs(8))
                .is_err()
            {
                continue;
            }
            let stream = Arc::new(TcpStream::from(socket));
            if stream.local_addr()?.ip() != self.ip {
                return Err(std::io::Error::other("Unexpected source address").into());
            }
            let handle: Arc<dyn ShutdownHandle> = stream.clone();
            (details.register_shutdown)(Arc::downgrade(&handle))?;
            return Ok(Some(BoundStream {
                stream,
                buffers: LazyBuffers::new(32768, 8192),
            }));
        }
        Err(std::io::Error::other("No route on selected network").into())
    }
}
pub fn agent(network: Option<Adapter>) -> Agent {
    let config = Config::builder()
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(15)))
        .timeout_per_write(Some(Duration::from_secs(15)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build();
    match network {
        Some(adapter) => Agent::with_parts(
            config,
            adapter.chain(NativeTlsConnector::default()),
            adapter,
        ),
        None => Agent::new_with_config(config),
    }
}
pub enum Reply {
    Response(ureq::http::Response<ureq::Body>, String),
    HttpRedirect { target: String, code: u16 },
}
pub fn request(
    url: &str,
    network: Option<Adapter>,
    head: bool,
) -> Result<ureq::http::Response<ureq::Body>, String> {
    match perform(
        url,
        network,
        if head { Method::Head } else { Method::Download },
    )? {
        Reply::Response(response, _) => Ok(response),
        Reply::HttpRedirect { .. } => {
            Err("Server redirected to unencrypted HTTP. Review the link first.".into())
        }
    }
}
pub fn check(url: &str, network: Option<Adapter>, range: bool) -> Result<Reply, String> {
    perform(
        url,
        network,
        if range { Method::Probe } else { Method::Head },
    )
}
fn redirect(current: &str, location: &str) -> Result<String, String> {
    if location.chars().any(|c| c.is_control() || c == '\\') {
        return Err("Invalid redirect".into());
    }
    let mut target = url::Url::parse(current)
        .and_then(|base| base.join(location))
        .map_err(|_| "Invalid redirect")?;
    target.set_fragment(None);
    if !target.username().is_empty()
        || target.password().is_some()
        || !crate::valid_url(target.as_str())
    {
        return Err("Redirect address is not supported".into());
    }
    Ok(target.into())
}
enum Method {
    Head,
    Probe,
    Download,
}
fn perform(url: &str, network: Option<Adapter>, method: Method) -> Result<Reply, String> {
    let agent = agent(network);
    let mut url = url.to_owned();
    let mut visited = std::collections::HashSet::new();
    for _ in 0..=5 {
        if crate::CANCEL.load(std::sync::atomic::Ordering::Acquire) {
            return Err("Cancelled".into());
        }
        if !visited.insert(url.clone()) {
            return Err("Redirect loop detected".into());
        }
        let result = match method {
            Method::Head => agent.head(&url).call(),
            Method::Probe => agent.get(&url).header("Range", "bytes=0-0").call(),
            Method::Download => agent.get(&url).call(),
        };
        let response = result.map_err(|error| match error {
            Error::HostNotFound => "DNS lookup failed".to_string(),
            Error::Timeout(_) => "Connection timed out".to_string(),
            Error::NativeTls(_) => "TLS certificate or handshake failed".to_string(),
            Error::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                "Server refused connection".to_string()
            }
            _ if network.is_some() => "Connection failed on selected adapter".to_string(),
            _ => "Connection failed".to_string(),
        })?;
        if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            return Ok(Reply::Response(response, url));
        }
        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .ok_or("Invalid redirect")?;
        let next = redirect(&url, location)?;
        if next.starts_with("http://") {
            return Ok(Reply::HttpRedirect {
                target: next,
                code: response.status().as_u16(),
            });
        }
        url = next;
    }
    Err("Too many redirects".into())
}
#[test]
fn no_fallback_on_missing_adapter() {
    let adapter = Adapter {
        ip: "127.0.0.1".parse().unwrap(),
        index: u32::MAX,
        luid: 0,
        direct: true,
        physical: true,
    };
    assert!(request("http://127.0.0.1:1/file", Some(adapter), true).is_err());
    let mut virtual_adapter = adapter;
    virtual_adapter.physical = false;
    assert!(virtual_adapter.validate().is_err());
}
#[test]
fn bind_on_local_interface() {
    let Some((_, adapter)) = connections().into_iter().find(|(_, a)| a.ip.is_ipv4()) else {
        return;
    };
    let address = SocketAddr::new(adapter.ip, 0);
    let listener = std::net::TcpListener::bind(address).unwrap();
    let target = listener.local_addr().unwrap();
    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP)).unwrap();
    adapter.bind(&socket).unwrap();
    socket
        .connect_timeout(&target.into(), Duration::from_secs(2))
        .unwrap();
    let (_, source) = listener.accept().unwrap();
    assert_eq!(source.ip(), adapter.ip);
}
#[test]
fn redirect_paths_and_schemes() {
    let base = "https://files.example.org/archive/a.zip";
    assert_eq!(
        redirect(base, "../new/a.zip").unwrap(),
        "https://files.example.org/new/a.zip"
    );
    assert_eq!(
        redirect(base, "//cdn.example.org/a.zip").unwrap(),
        "https://cdn.example.org/a.zip"
    );
    assert!(redirect(base, "file:///C:/Windows/a").is_err());
    assert!(redirect(base, "http://user:pass@example.org/a.zip").is_err());
    assert_eq!(
        redirect(base, "http://cdn.example.org/a.zip").unwrap(),
        "http://cdn.example.org/a.zip"
    );
}
