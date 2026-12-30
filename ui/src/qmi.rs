//! WDS needs a single QRTR client for the lifetime of a mobile data session.
//! All raw pointers are confined to this module and the GLib main thread.
use super::{Lease, Result};
use std::{
    ffi::{c_char, c_void, CString},
    ptr::null_mut as nil,
};
type Ptr = *mut c_void;
type Ready = unsafe extern "C" fn(Ptr, Ptr, Ptr);
type Release = unsafe extern "C" fn(Ptr);
#[link(name = "gobject-2.0")]
extern "C" {
    fn g_object_ref(p: Ptr) -> Ptr;
    fn g_object_unref(p: Ptr);
}
#[link(name = "qrtr-glib")]
extern "C" {
    fn qrtr_bus_new(ms: u32, cancel: Ptr, cb: Ready, state: Ptr);
    fn qrtr_bus_new_finish(res: Ptr, err: Ptr) -> Ptr;
    fn qrtr_bus_get_node(bus: Ptr, node: u32) -> Ptr;
}
#[link(name = "qmi-glib")]
extern "C" {
    fn qmi_device_new_from_node(node: Ptr, cancel: Ptr, cb: Ready, state: Ptr);
    fn qmi_device_new_from_node_finish(res: Ptr, err: Ptr) -> Ptr;
    fn qmi_device_open(dev: Ptr, flags: u32, t: u32, cancel: Ptr, cb: Ready, state: Ptr);
    fn qmi_device_open_finish(dev: Ptr, res: Ptr, err: Ptr) -> i32;
    fn qmi_device_allocate_client(
        dev: Ptr,
        service: i32,
        cid: u8,
        t: u32,
        cancel: Ptr,
        cb: Ready,
        state: Ptr,
    );
    fn qmi_device_allocate_client_finish(dev: Ptr, res: Ptr, err: Ptr) -> Ptr;
    fn qmi_device_release_client(
        dev: Ptr,
        client: Ptr,
        flags: u32,
        t: u32,
        cancel: Ptr,
        cb: Ready,
        state: Ptr,
    );
    fn qmi_device_release_client_finish(dev: Ptr, res: Ptr, err: Ptr) -> i32;
    fn qmi_message_wds_bind_mux_data_port_input_set_endpoint_info(
        p: Ptr,
        kind: i32,
        id: u32,
        err: Ptr,
    ) -> i32;
    fn qmi_message_wds_bind_mux_data_port_input_set_mux_id(p: Ptr, id: u8, err: Ptr) -> i32;
    fn qmi_message_wds_set_ip_family_input_set_preference(p: Ptr, family: i32, err: Ptr) -> i32;
    fn qmi_message_wds_start_network_input_set_ip_family_preference(
        p: Ptr,
        family: i32,
        err: Ptr,
    ) -> i32;
    fn qmi_message_wds_start_network_input_set_apn(p: Ptr, apn: *const c_char, err: Ptr) -> i32;
    fn qmi_message_wds_start_network_output_get_packet_data_handle(
        p: Ptr,
        value: *mut u32,
        err: Ptr,
    ) -> i32;
    fn qmi_message_wds_stop_network_input_set_packet_data_handle(
        p: Ptr,
        value: u32,
        err: Ptr,
    ) -> i32;
    fn qmi_message_wds_get_current_settings_input_set_requested_settings(
        p: Ptr,
        mask: u32,
        err: Ptr,
    ) -> i32;
    fn qmi_message_wds_get_current_settings_output_get_ipv4_address(
        p: Ptr,
        v: *mut u32,
        err: Ptr,
    ) -> i32;
    fn qmi_message_wds_get_current_settings_output_get_ipv4_gateway_address(
        p: Ptr,
        v: *mut u32,
        err: Ptr,
    ) -> i32;
    fn qmi_message_wds_get_current_settings_output_get_ipv4_gateway_subnet_mask(
        p: Ptr,
        v: *mut u32,
        err: Ptr,
    ) -> i32;
    fn qmi_message_wds_get_current_settings_output_get_primary_ipv4_dns_address(
        p: Ptr,
        v: *mut u32,
        err: Ptr,
    ) -> i32;
    fn qmi_message_wds_get_current_settings_output_get_secondary_ipv4_dns_address(
        p: Ptr,
        v: *mut u32,
        err: Ptr,
    ) -> i32;

    fn qmi_message_wds_bind_mux_data_port_input_new() -> Ptr;
    fn qmi_message_wds_bind_mux_data_port_input_unref(p: Ptr);
    fn qmi_message_wds_bind_mux_data_port_output_unref(p: Ptr);
    fn qmi_message_wds_bind_mux_data_port_output_get_result(p: Ptr, err: Ptr) -> i32;
    fn qmi_client_wds_bind_mux_data_port(
        client: Ptr,
        input: Ptr,
        t: u32,
        cancel: Ptr,
        cb: Ready,
        state: Ptr,
    );
    fn qmi_client_wds_bind_mux_data_port_finish(client: Ptr, res: Ptr, err: Ptr) -> Ptr;

    fn qmi_message_wds_set_ip_family_input_new() -> Ptr;
    fn qmi_message_wds_set_ip_family_input_unref(p: Ptr);
    fn qmi_message_wds_set_ip_family_output_unref(p: Ptr);
    fn qmi_message_wds_set_ip_family_output_get_result(p: Ptr, err: Ptr) -> i32;
    fn qmi_client_wds_set_ip_family(
        client: Ptr,
        input: Ptr,
        t: u32,
        cancel: Ptr,
        cb: Ready,
        state: Ptr,
    );
    fn qmi_client_wds_set_ip_family_finish(client: Ptr, res: Ptr, err: Ptr) -> Ptr;

    fn qmi_message_wds_start_network_input_new() -> Ptr;
    fn qmi_message_wds_start_network_input_unref(p: Ptr);
    fn qmi_message_wds_start_network_output_unref(p: Ptr);
    fn qmi_message_wds_start_network_output_get_result(p: Ptr, err: Ptr) -> i32;
    fn qmi_client_wds_start_network(
        client: Ptr,
        input: Ptr,
        t: u32,
        cancel: Ptr,
        cb: Ready,
        state: Ptr,
    );
    fn qmi_client_wds_start_network_finish(client: Ptr, res: Ptr, err: Ptr) -> Ptr;

    fn qmi_message_wds_get_current_settings_input_new() -> Ptr;
    fn qmi_message_wds_get_current_settings_input_unref(p: Ptr);
    fn qmi_message_wds_get_current_settings_output_unref(p: Ptr);
    fn qmi_message_wds_get_current_settings_output_get_result(p: Ptr, err: Ptr) -> i32;
    fn qmi_client_wds_get_current_settings(
        client: Ptr,
        input: Ptr,
        t: u32,
        cancel: Ptr,
        cb: Ready,
        state: Ptr,
    );
    fn qmi_client_wds_get_current_settings_finish(client: Ptr, res: Ptr, err: Ptr) -> Ptr;

    fn qmi_message_wds_stop_network_input_new() -> Ptr;
    fn qmi_message_wds_stop_network_input_unref(p: Ptr);
    fn qmi_message_wds_stop_network_output_unref(p: Ptr);
    fn qmi_message_wds_stop_network_output_get_result(p: Ptr, err: Ptr) -> i32;
    fn qmi_client_wds_stop_network(
        client: Ptr,
        input: Ptr,
        t: u32,
        cancel: Ptr,
        cb: Ready,
        state: Ptr,
    );
    fn qmi_client_wds_stop_network_finish(client: Ptr, res: Ptr, err: Ptr) -> Ptr;
}
struct Owned(Ptr, Release);
impl Owned {
    fn take(p: Ptr, release: Release, what: &str) -> Result<Self> {
        if p.is_null() {
            return Err(format!("QMI {what} failed").into());
        }
        Ok(Self(p, release))
    }
    fn object(p: Ptr, what: &str) -> Result<Self> {
        Self::take(p, g_object_unref, what)
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
fn check(ok: i32, what: &str) -> Result<()> {
    if ok == 0 {
        Err(format!("QMI {what} failed").into())
    } else {
        Ok(())
    }
}
struct Pending {
    events: glib::MainLoop,
    result: Ptr,
}
unsafe extern "C" fn complete(_: Ptr, result: Ptr, state: Ptr) {
    // GAsyncResult is borrowed only during this callback. Hold until finish.
    let job = &mut *state.cast::<Pending>();
    job.result = g_object_ref(result);
    job.events.quit();
}
fn wait(start: impl FnOnce(Ready, Ptr)) -> Result<Owned> {
    let events = glib::MainLoop::new(None, false);
    let mut p = Pending {
        events: events.clone(),
        result: nil(),
    };
    // Every operation has a library timeout and invokes exactly one callback
    // on this thread. Do not return while the callback can reference p.
    start(complete, (&mut p as *mut Pending).cast());
    if p.result.is_null() {
        events.run()
    }
    Owned::object(p.result, "async completion")
}
struct Operation {
    new: unsafe extern "C" fn() -> Ptr,
    drop_input: Release,
    drop_output: Release,
    check: unsafe extern "C" fn(Ptr, Ptr) -> i32,
    call: unsafe extern "C" fn(Ptr, Ptr, u32, Ptr, Ready, Ptr),
    finish: unsafe extern "C" fn(Ptr, Ptr, Ptr) -> Ptr,
    name: &'static str,
}
impl Operation {
    fn run(&self, client: Ptr, t: u32, fill: impl FnOnce(Ptr) -> Result<()>) -> Result<Owned> {
        unsafe {
            let data = Owned::take((self.new)(), self.drop_input, self.name)?;
            fill(data.0)?;
            let r = wait(|cb, s| (self.call)(client, data.0, t, nil(), cb, s))?;
            let out = Owned::take(
                (self.finish)(client, r.0, nil()),
                self.drop_output,
                self.name,
            )?;
            check((self.check)(out.0, nil()), self.name)?;
            Ok(out)
        }
    }
}
const BIND_MUX_DATA_PORT: Operation = Operation {
    new: qmi_message_wds_bind_mux_data_port_input_new,
    drop_input: qmi_message_wds_bind_mux_data_port_input_unref,
    drop_output: qmi_message_wds_bind_mux_data_port_output_unref,
    check: qmi_message_wds_bind_mux_data_port_output_get_result,
    call: qmi_client_wds_bind_mux_data_port,
    finish: qmi_client_wds_bind_mux_data_port_finish,
    name: "bind_mux_data_port",
};
const SET_IP_FAMILY: Operation = Operation {
    new: qmi_message_wds_set_ip_family_input_new,
    drop_input: qmi_message_wds_set_ip_family_input_unref,
    drop_output: qmi_message_wds_set_ip_family_output_unref,
    check: qmi_message_wds_set_ip_family_output_get_result,
    call: qmi_client_wds_set_ip_family,
    finish: qmi_client_wds_set_ip_family_finish,
    name: "set_ip_family",
};
const START_NETWORK: Operation = Operation {
    new: qmi_message_wds_start_network_input_new,
    drop_input: qmi_message_wds_start_network_input_unref,
    drop_output: qmi_message_wds_start_network_output_unref,
    check: qmi_message_wds_start_network_output_get_result,
    call: qmi_client_wds_start_network,
    finish: qmi_client_wds_start_network_finish,
    name: "start_network",
};
const GET_CURRENT_SETTINGS: Operation = Operation {
    new: qmi_message_wds_get_current_settings_input_new,
    drop_input: qmi_message_wds_get_current_settings_input_unref,
    drop_output: qmi_message_wds_get_current_settings_output_unref,
    check: qmi_message_wds_get_current_settings_output_get_result,
    call: qmi_client_wds_get_current_settings,
    finish: qmi_client_wds_get_current_settings_finish,
    name: "get_current_settings",
};
const STOP_NETWORK: Operation = Operation {
    new: qmi_message_wds_stop_network_input_new,
    drop_input: qmi_message_wds_stop_network_input_unref,
    drop_output: qmi_message_wds_stop_network_output_unref,
    check: qmi_message_wds_stop_network_output_get_result,
    call: qmi_client_wds_stop_network,
    finish: qmi_client_wds_stop_network_finish,
    name: "stop_network",
};
const IPV4: i32 = 4;
const EMBEDDED: i32 = 4;
const WDS: i32 = 1;
fn settings(client: Ptr) -> Result<Lease> {
    unsafe {
        // QMI_WDS_REQUESTED_SETTINGS: IP address, gateway, MTU and DNS.
        let reply = GET_CURRENT_SETTINGS.run(client, 12, |p| {
            check(
                qmi_message_wds_get_current_settings_input_set_requested_settings(
                    p,
                    0x100 | 0x200 | 0x2000 | 0x10,
                    nil(),
                ),
                "settings",
            )
        })?;
        let get = |getter: unsafe extern "C" fn(Ptr, *mut u32, Ptr) -> i32| {
            let mut value = 0;
            (getter(reply.0, &mut value, nil()) != 0).then_some(value)
        };
        Lease::new(
            get(qmi_message_wds_get_current_settings_output_get_ipv4_address).ok_or("No IPv4")?,
            get(qmi_message_wds_get_current_settings_output_get_ipv4_gateway_subnet_mask)
                .ok_or("No subnet")?,
            get(qmi_message_wds_get_current_settings_output_get_ipv4_gateway_address)
                .ok_or("No gateway")?,
            [
                get(qmi_message_wds_get_current_settings_output_get_primary_ipv4_dns_address),
                get(qmi_message_wds_get_current_settings_output_get_secondary_ipv4_dns_address),
            ],
        )
    }
}
fn session(client: Ptr, apn: &str, use_link: impl FnOnce(Lease) -> Result<()>) -> Result<()> {
    let apn = CString::new(apn)?;
    unsafe {
        BIND_MUX_DATA_PORT.run(client, 12, |p| {
            check(
                qmi_message_wds_bind_mux_data_port_input_set_endpoint_info(p, EMBEDDED, 1, nil()),
                "endpoint",
            )?;
            check(
                qmi_message_wds_bind_mux_data_port_input_set_mux_id(p, 1, nil()),
                "mux",
            )
        })?;
        SET_IP_FAMILY.run(client, 12, |p| {
            check(
                qmi_message_wds_set_ip_family_input_set_preference(p, IPV4, nil()),
                "family",
            )
        })?;
        let started = START_NETWORK.run(client, 45, |p| {
            check(
                qmi_message_wds_start_network_input_set_apn(p, apn.as_ptr(), nil()),
                "APN",
            )?;
            check(
                qmi_message_wds_start_network_input_set_ip_family_preference(p, IPV4, nil()),
                "IPv4",
            )
        })?;
        let mut handle = 0;
        check(
            qmi_message_wds_start_network_output_get_packet_data_handle(
                started.0,
                &mut handle,
                nil(),
            ),
            "handle",
        )?;
        let result = settings(client).and_then(use_link);
        let stopped = STOP_NETWORK.run(client, 12, |p| {
            check(
                qmi_message_wds_stop_network_input_set_packet_data_handle(p, handle, nil()),
                "stop",
            )
        });
        result.and(stopped.map(|_| ()))
    }
}
pub fn with_link(apn: &str, use_link: impl FnOnce(Lease) -> Result<()>) -> Result<()> {
    unsafe {
        let res = wait(|cb, s| qrtr_bus_new(1200, nil(), cb, s))?;
        let bus = Owned::object(qrtr_bus_new_finish(res.0, nil()), "QRTR")?;
        let node = Owned::object(qrtr_bus_get_node(bus.0, 0), "modem node")?;
        let res = wait(|cb, s| qmi_device_new_from_node(node.0, nil(), cb, s))?;
        let dev = Owned::object(qmi_device_new_from_node_finish(res.0, nil()), "device")?;
        let res = wait(|cb, s| qmi_device_open(dev.0, 0, 10, nil(), cb, s))?;
        check(qmi_device_open_finish(dev.0, res.0, nil()), "open")?;
        let res = wait(|cb, s| qmi_device_allocate_client(dev.0, WDS, 0, 10, nil(), cb, s))?;
        let client = Owned::object(
            qmi_device_allocate_client_finish(dev.0, res.0, nil()),
            "WDS client",
        )?;
        let result = session(client.0, apn, use_link);
        let res = wait(|cb, s| qmi_device_release_client(dev.0, client.0, 1, 8, nil(), cb, s))?;
        let _ = qmi_device_release_client_finish(dev.0, res.0, nil());
        result
    }
}
