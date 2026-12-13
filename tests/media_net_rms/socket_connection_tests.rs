// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room regression tests for host-neutral optional `SocketTransport` /
//! `SocketConnection` (`socket://host:port`), default-deny, half-close, options,
//! URL validation, and `https://` honest non-support.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use kilox::{
    execution::{SchedulerRunStop, Value, MAX_RUN_STEPS},
    host::{
        SocketHandle, SocketOpenRequest, SocketOption, SocketPermission, SocketTransport,
        SocketTransportError,
    },
    session::{MidletLimits, MidletRuntime, MidletState},
    snapshot::crc32_ieee,
    surface::Surface,
};

const PROBE_CLASS: &[u8] = include_bytes!("../fixtures/compiled/SocketConnectionProbe.class");
const CLASS: &[u8] = b"net/SocketConnectionProbe";

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32_ieee(data);
        let len = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn probe_jar(mode: &str) -> Vec<u8> {
    let manifest = format!(
        "Manifest-Version: 1.0\r\nMIDlet-1: SockProbe, , net.SocketConnectionProbe\r\n\
         MicroEdition-Configuration: CLDC-1.1\r\nMicroEdition-Profile: MIDP-2.0\r\n\
         Probe-Mode: {mode}\r\n\r\n"
    );
    build_stored_zip(&[
        ("META-INF/MANIFEST.MF", manifest.as_bytes()),
        ("net/SocketConnectionProbe.class", PROBE_CLASS),
    ])
}

fn int_field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    match vm
        .session()
        .scheduler()
        .static_field_for_class(CLASS, name, b"I")
    {
        Some(Value::Int(v)) => v,
        other => panic!("missing int field {name:?}: {other:?}"),
    }
}

fn run_to_complete(vm: &mut MidletRuntime) {
    for _ in 0..32 {
        match vm.run(MAX_RUN_STEPS).unwrap() {
            SchedulerRunStop::Complete | SchedulerRunStop::Quiescent => return,
            SchedulerRunStop::BudgetExhausted => {}
            other => panic!("unexpected stop: {other:?}"),
        }
    }
    panic!("probe did not complete");
}

struct MockSocket {
    port: u16,
    inbound: Vec<u8>,
    inbound_pos: usize,
    outbound: Vec<u8>,
    input_shutdown: bool,
    output_shutdown: bool,
    closed: bool,
    options: BTreeMap<u8, i32>,
}

#[derive(Default)]
struct MockSocketState {
    next_id: u64,
    sockets: BTreeMap<u64, MockSocket>,
    opened_ports: Vec<u16>,
    direct_out_payload: Vec<u8>,
}

#[derive(Clone, Default)]
struct MockSocketTransport {
    state: Arc<Mutex<MockSocketState>>,
}

impl SocketTransport for MockSocketTransport {
    fn permission(&self) -> SocketPermission {
        SocketPermission::Allowed
    }

    fn open(&mut self, request: &SocketOpenRequest) -> Result<SocketHandle, SocketTransportError> {
        let mut st = self.state.lock().unwrap();
        st.next_id += 1;
        let id = st.next_id;
        st.opened_ports.push(request.port);
        let inbound = if request.port == 7005 {
            vec![0x5A, 0x5B]
        } else {
            Vec::new()
        };
        st.sockets.insert(
            id,
            MockSocket {
                port: request.port,
                inbound,
                inbound_pos: 0,
                outbound: Vec::new(),
                input_shutdown: false,
                output_shutdown: false,
                closed: false,
                options: BTreeMap::new(),
            },
        );
        Ok(SocketHandle(id))
    }

    fn read(
        &mut self,
        handle: SocketHandle,
        buf: &mut [u8],
    ) -> Result<usize, SocketTransportError> {
        let mut st = self.state.lock().unwrap();
        let sock = st
            .sockets
            .get_mut(&handle.0)
            .ok_or(SocketTransportError::Closed)?;
        if sock.closed || sock.input_shutdown {
            return Err(SocketTransportError::Closed);
        }
        let rem = sock.inbound.len().saturating_sub(sock.inbound_pos);
        if rem == 0 {
            return Ok(0);
        }
        let n = rem.min(buf.len());
        buf[..n].copy_from_slice(&sock.inbound[sock.inbound_pos..sock.inbound_pos + n]);
        sock.inbound_pos += n;
        Ok(n)
    }

    fn write(&mut self, handle: SocketHandle, data: &[u8]) -> Result<usize, SocketTransportError> {
        let mut st = self.state.lock().unwrap();
        let sock = st
            .sockets
            .get_mut(&handle.0)
            .ok_or(SocketTransportError::Closed)?;
        if sock.closed || sock.output_shutdown {
            return Err(SocketTransportError::Closed);
        }
        sock.outbound.extend_from_slice(data);
        if sock.port == 7000 {
            // Loopback echo socket
            sock.inbound.extend_from_slice(data);
        }
        if sock.port == 7004 {
            st.direct_out_payload.extend_from_slice(data);
        }
        Ok(data.len())
    }

    fn available(&mut self, handle: SocketHandle) -> Result<usize, SocketTransportError> {
        let st = self.state.lock().unwrap();
        let sock = st
            .sockets
            .get(&handle.0)
            .ok_or(SocketTransportError::Closed)?;
        if sock.closed || sock.input_shutdown {
            return Err(SocketTransportError::Closed);
        }
        Ok(sock.inbound.len().saturating_sub(sock.inbound_pos))
    }

    fn shutdown_input(&mut self, handle: SocketHandle) -> Result<(), SocketTransportError> {
        let mut st = self.state.lock().unwrap();
        let sock = st
            .sockets
            .get_mut(&handle.0)
            .ok_or(SocketTransportError::Closed)?;
        sock.input_shutdown = true;
        Ok(())
    }

    fn shutdown_output(&mut self, handle: SocketHandle) -> Result<(), SocketTransportError> {
        let mut st = self.state.lock().unwrap();
        let sock = st
            .sockets
            .get_mut(&handle.0)
            .ok_or(SocketTransportError::Closed)?;
        sock.output_shutdown = true;
        Ok(())
    }

    fn close(&mut self, handle: SocketHandle) -> Result<(), SocketTransportError> {
        let mut st = self.state.lock().unwrap();
        let sock = st
            .sockets
            .get_mut(&handle.0)
            .ok_or(SocketTransportError::Closed)?;
        sock.closed = true;
        Ok(())
    }

    fn set_option(
        &mut self,
        handle: SocketHandle,
        option: SocketOption,
        value: i32,
    ) -> Result<(), SocketTransportError> {
        let mut st = self.state.lock().unwrap();
        let sock = st
            .sockets
            .get_mut(&handle.0)
            .ok_or(SocketTransportError::Closed)?;
        if sock.closed {
            return Err(SocketTransportError::Closed);
        }
        if option == SocketOption::SndBuf {
            return Err(SocketTransportError::UnsupportedOption);
        }
        let key = match option {
            SocketOption::Delay => 0,
            SocketOption::Linger => 1,
            SocketOption::KeepAlive => 2,
            SocketOption::RcvBuf => 3,
            _ => return Err(SocketTransportError::UnsupportedOption),
        };
        sock.options.insert(key, value);
        Ok(())
    }

    fn get_option(
        &mut self,
        handle: SocketHandle,
        option: SocketOption,
    ) -> Result<Option<i32>, SocketTransportError> {
        let st = self.state.lock().unwrap();
        let sock = st
            .sockets
            .get(&handle.0)
            .ok_or(SocketTransportError::Closed)?;
        if sock.closed {
            return Err(SocketTransportError::Closed);
        }
        let key = match option {
            SocketOption::Delay => 0,
            SocketOption::Linger => 1,
            SocketOption::KeepAlive => 2,
            SocketOption::RcvBuf => 3,
            _ => return Ok(None),
        };
        Ok(sock.options.get(&key).copied())
    }

    fn remote_address(&self, handle: SocketHandle) -> Result<String, SocketTransportError> {
        let st = self.state.lock().unwrap();
        let sock = st
            .sockets
            .get(&handle.0)
            .ok_or(SocketTransportError::Closed)?;
        if sock.closed {
            return Err(SocketTransportError::Closed);
        }
        Ok("10.0.0.7".to_owned())
    }

    fn remote_port(&self, handle: SocketHandle) -> Result<u16, SocketTransportError> {
        let st = self.state.lock().unwrap();
        let sock = st
            .sockets
            .get(&handle.0)
            .ok_or(SocketTransportError::Closed)?;
        if sock.closed {
            return Err(SocketTransportError::Closed);
        }
        Ok(sock.port)
    }

    fn local_address(&self, handle: SocketHandle) -> Result<String, SocketTransportError> {
        let st = self.state.lock().unwrap();
        let sock = st
            .sockets
            .get(&handle.0)
            .ok_or(SocketTransportError::Closed)?;
        if sock.closed {
            return Err(SocketTransportError::Closed);
        }
        Ok("127.0.0.1".to_owned())
    }

    fn local_port(&self, handle: SocketHandle) -> Result<u16, SocketTransportError> {
        let st = self.state.lock().unwrap();
        let sock = st
            .sockets
            .get(&handle.0)
            .ok_or(SocketTransportError::Closed)?;
        if sock.closed {
            return Err(SocketTransportError::Closed);
        }
        Ok(45_001)
    }
}

#[test]
fn socket_connection_is_default_deny_and_https_remains_unsupported() {
    let jar = probe_jar("default-deny");
    let mut vm = MidletRuntime::new_from_package_with_limits(
        &jar,
        None,
        1,
        Surface::new(16, 16, 0).unwrap(),
        MidletLimits::frontend_defaults(),
    )
    .unwrap();
    run_to_complete(&mut vm);
    vm.request_start().unwrap();
    run_to_complete(&mut vm);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(int_field(&vm, b"defaultDenyOk"), 1);
}

#[test]
fn socket_connection_duplex_options_half_close_modes_and_shorthands() {
    let jar = probe_jar("full");
    let transport = MockSocketTransport::default();
    let state = Arc::clone(&transport.state);
    let mut vm = MidletRuntime::new_from_package_with_limits(
        &jar,
        None,
        1,
        Surface::new(16, 16, 0).unwrap(),
        MidletLimits::frontend_defaults(),
    )
    .unwrap();
    vm.set_socket_transport(transport);
    run_to_complete(&mut vm);
    vm.request_start().unwrap();
    run_to_complete(&mut vm);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(int_field(&vm, b"socketDuplexOk"), 1);
    assert_eq!(int_field(&vm, b"optionsAndUrlsOk"), 1);
    assert_eq!(int_field(&vm, b"modesAndShorthandsOk"), 1);

    let st = state.lock().unwrap();
    assert_eq!(st.opened_ports, vec![7000, 7001, 7002, 7003, 7004, 7005]);
    assert_eq!(st.direct_out_payload, vec![7, 8, 9]);
    assert!(st.sockets.values().all(|sock| sock.closed));
}
