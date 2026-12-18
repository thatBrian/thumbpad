//! HID gamepad report: 16 buttons + an 8-way hat for the D-pad.
//! Byte 0-1: buttons (bit 0 = A, 1 = B, 4 = LB, 5 = RB, 9 = Menu/Start),
//! byte 2: hat in the low nibble (0 = up, clockwise, 8 = centred).
use thumbpad_ui::Buttons;

pub const LEN: usize = 3;

#[rustfmt::skip]
pub const GAMEPAD_DESCRIPTOR: &[u8] = &[
    0x05, 0x01,       // Usage Page (Generic Desktop)
    0x09, 0x05,       // Usage (Game Pad)
    0xA1, 0x01,       // Collection (Application)
    0x05, 0x09,       //   Usage Page (Button)
    0x19, 0x01,       //   Usage Minimum (1)
    0x29, 0x10,       //   Usage Maximum (16)
    0x15, 0x00,       //   Logical Minimum (0)
    0x25, 0x01,       //   Logical Maximum (1)
    0x75, 0x01,       //   Report Size (1)
    0x95, 0x10,       //   Report Count (16)
    0x81, 0x02,       //   Input (Data, Var, Abs)
    0x05, 0x01,       //   Usage Page (Generic Desktop)
    0x09, 0x39,       //   Usage (Hat Switch)
    0x15, 0x00,       //   Logical Minimum (0)
    0x25, 0x07,       //   Logical Maximum (7)
    0x35, 0x00,       //   Physical Minimum (0)
    0x46, 0x3B, 0x01, //   Physical Maximum (315)
    0x65, 0x14,       //   Unit (Degrees)
    0x75, 0x04,       //   Report Size (4)
    0x95, 0x01,       //   Report Count (1)
    0x81, 0x42,       //   Input (Data, Var, Abs, Null State)
    0x65, 0x00,       //   Unit (None)
    0x75, 0x04,       //   Report Size (4)
    0x95, 0x01,       //   Report Count (1)
    0x81, 0x03,       //   Input (Const) padding
    0xC0,             // End Collection
];

pub fn hat(b: &Buttons) -> u8 {
    // Opposite directions cancel, so a rocking thumb never reports nonsense.
    let v = b.up as i8 - b.down as i8;
    let h = b.right as i8 - b.left as i8;
    match (v, h) {
        (1, 0) => 0,
        (1, 1) => 1,
        (0, 1) => 2,
        (-1, 1) => 3,
        (-1, 0) => 4,
        (-1, -1) => 5,
        (0, -1) => 6,
        (1, -1) => 7,
        _ => 8,
    }
}

pub fn encode(b: &Buttons) -> [u8; LEN] {
    let mut bits: u16 = 0;
    for (i, on) in [(0, b.a), (1, b.b), (4, b.lb), (5, b.rb), (9, b.menu)] {
        if on {
            bits |= 1 << i;
        }
    }
    [bits as u8, (bits >> 8) as u8, hat(b)]
}
