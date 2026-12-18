//! Minimal async driver for the Thumby Color's 128x128 ST7735S-type panel.
//! Only standard MIPI DCS commands from the controller datasheet; the panel
//! facts (BGR, inverted, rotated 180°, RAM offset 2,3) are the hardware's.
use embassy_rp::gpio::Output;
use embassy_rp::peripherals::SPI0;
use embassy_rp::spi::{Async, Spi};
use embassy_time::Timer;

const SWRESET: u8 = 0x01;
const SLPOUT: u8 = 0x11;
const INVON: u8 = 0x21;
const DISPON: u8 = 0x29;
const CASET: u8 = 0x2A;
const RASET: u8 = 0x2B;
const RAMWR: u8 = 0x2C;
const MADCTL: u8 = 0x36;
const COLMOD: u8 = 0x3A;

/// MY | MX (rotate 180°) | BGR.
const MADCTL_VALUE: u8 = 0xC8;
const X_OFFSET: u16 = 2;
/// Measured on real hardware with the edge test (hold B at power-on): 1 puts
/// all four 1 px border lines on the glass. TinyCircuits' engine uses 3, which
/// left an unwritten row visible at the top.
const Y_OFFSET: u16 = 1;
/// The controller's RAM is larger than the glass (132x162 on this family);
/// clear all of it so no power-on noise can show at any edge.
const RAM_W: u16 = 132;
const RAM_H: u16 = 162;

pub struct Lcd<'d> {
    pub spi: Spi<'d, SPI0, Async>,
    pub dc: Output<'d>,
    pub cs: Output<'d>,
    pub rst: Output<'d>,
}

impl Lcd<'_> {
    async fn cmd(&mut self, cmd: u8, data: &[u8]) {
        self.cs.set_low();
        self.dc.set_low();
        let _ = self.spi.write(&[cmd]).await;
        self.dc.set_high();
        if !data.is_empty() {
            let _ = self.spi.write(data).await;
        }
        self.cs.set_high();
    }

    pub async fn init(&mut self) {
        self.cs.set_high();
        self.rst.set_high();
        Timer::after_millis(10).await;
        self.rst.set_low();
        Timer::after_millis(10).await;
        self.rst.set_high();
        Timer::after_millis(120).await;

        self.cmd(SWRESET, &[]).await;
        Timer::after_millis(150).await;
        self.cmd(SLPOUT, &[]).await;
        Timer::after_millis(120).await;
        self.cmd(COLMOD, &[0x05]).await; // 16-bit RGB565
        self.cmd(MADCTL, &[MADCTL_VALUE]).await;
        self.cmd(INVON, &[]).await;
        self.clear_ram().await;
        self.cmd(DISPON, &[]).await;
        Timer::after_millis(10).await;
    }

    async fn clear_ram(&mut self) {
        let (x1, y1) = (RAM_W - 1, RAM_H - 1);
        self.cmd(CASET, &[0, 0, (x1 >> 8) as u8, x1 as u8]).await;
        self.cmd(RASET, &[0, 0, (y1 >> 8) as u8, y1 as u8]).await;
        let zeros = [0u8; 1024];
        self.cs.set_low();
        self.dc.set_low();
        let _ = self.spi.write(&[RAMWR]).await;
        self.dc.set_high();
        let mut left = RAM_W as usize * RAM_H as usize * 2;
        while left > 0 {
            let n = left.min(zeros.len());
            let _ = self.spi.write(&zeros[..n]).await;
            left -= n;
        }
        self.cs.set_high();
    }

    /// Send a full 128x128 big-endian RGB565 frame.
    pub async fn blit(&mut self, frame: &[u8]) {
        let (x0, x1) = (X_OFFSET, X_OFFSET + 127);
        let (y0, y1) = (Y_OFFSET, Y_OFFSET + 127);
        self.cmd(CASET, &[(x0 >> 8) as u8, x0 as u8, (x1 >> 8) as u8, x1 as u8]).await;
        self.cmd(RASET, &[(y0 >> 8) as u8, y0 as u8, (y1 >> 8) as u8, y1 as u8]).await;
        self.cmd(RAMWR, frame).await;
    }
}
