//! embassy-rp's USB driver with one fix: a control transfer the host gives
//! up on must not hang the device.
//!
//! In embassy-rp 0.10 `data_out`, `data_in` and `accept` wait for their
//! packet forever. If the host abandons the transfer, that packet never
//! comes, and because embassy-usb does not look at the bus while a control
//! transfer is open, even a USB reset goes unseen: only the power switch
//! helps. (embassy fixed the same thing for STM32 in PR 7347.) Here those
//! waits end when the host starts something new, or after a second.
use embassy_futures::select::{select, Either};
use embassy_rp::pac;
use embassy_rp::peripherals::USB;
use embassy_rp::usb::Driver as RpDriver;
use embassy_time::{Instant, Timer};
use embassy_usb::driver::{
    ControlPipe, Driver, EndpointAddress, EndpointAllocError, EndpointError, EndpointType,
};

const GIVE_UP_MS: u64 = 1000;

pub struct Patient<'d>(pub RpDriver<'d, USB>);

pub struct Pipe<C>(C);

impl<'d> Driver<'d> for Patient<'d> {
    type EndpointOut = <RpDriver<'d, USB> as Driver<'d>>::EndpointOut;
    type EndpointIn = <RpDriver<'d, USB> as Driver<'d>>::EndpointIn;
    type ControlPipe = Pipe<<RpDriver<'d, USB> as Driver<'d>>::ControlPipe>;
    type Bus = <RpDriver<'d, USB> as Driver<'d>>::Bus;

    fn alloc_endpoint_out(
        &mut self,
        ep_type: EndpointType,
        ep_addr: Option<EndpointAddress>,
        max_packet_size: u16,
        interval_ms: u8,
    ) -> Result<Self::EndpointOut, EndpointAllocError> {
        self.0.alloc_endpoint_out(ep_type, ep_addr, max_packet_size, interval_ms)
    }

    fn alloc_endpoint_in(
        &mut self,
        ep_type: EndpointType,
        ep_addr: Option<EndpointAddress>,
        max_packet_size: u16,
        interval_ms: u8,
    ) -> Result<Self::EndpointIn, EndpointAllocError> {
        self.0.alloc_endpoint_in(ep_type, ep_addr, max_packet_size, interval_ms)
    }

    fn start(self, control_max_packet_size: u16) -> (Self::Bus, Self::ControlPipe) {
        let (bus, pipe) = self.0.start(control_max_packet_size);
        (bus, Pipe(pipe))
    }
}

/// Resolves once the transfer in progress is dead: the host sent a new
/// SETUP, reset the bus, or has been silent for `GIVE_UP_MS`. Both flags
/// stay set until `setup()` and the bus poll handle them.
async fn abandoned() {
    let start = Instant::now();
    loop {
        Timer::after_millis(1).await;
        let s = pac::USB.sie_status().read();
        if s.setup_rec() || s.bus_reset() || start.elapsed().as_millis() > GIVE_UP_MS {
            return;
        }
    }
}

/// `None` when the host abandoned the transfer. A finished transfer wins:
/// `select` polls it first.
async fn unless_abandoned<T>(f: impl core::future::Future<Output = T>) -> Option<T> {
    match select(f, abandoned()).await {
        Either::First(t) => Some(t),
        Either::Second(()) => None,
    }
}

impl<C: ControlPipe> ControlPipe for Pipe<C> {
    fn max_packet_size(&self) -> usize {
        self.0.max_packet_size()
    }
    async fn setup(&mut self) -> [u8; 8] {
        self.0.setup().await
    }
    async fn data_out(&mut self, buf: &mut [u8], first: bool, last: bool) -> Result<usize, EndpointError> {
        unless_abandoned(self.0.data_out(buf, first, last)).await.unwrap_or(Err(EndpointError::Disabled))
    }
    async fn data_in(&mut self, data: &[u8], first: bool, last: bool) -> Result<(), EndpointError> {
        unless_abandoned(self.0.data_in(data, first, last)).await.unwrap_or(Err(EndpointError::Disabled))
    }
    async fn accept(&mut self) {
        unless_abandoned(self.0.accept()).await;
    }
    async fn reject(&mut self) {
        self.0.reject().await
    }
    async fn accept_set_address(&mut self, addr: u8) {
        unless_abandoned(self.0.accept_set_address(addr)).await;
    }
}
