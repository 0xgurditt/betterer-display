//! Tiny EDID 1.x parser for the info shown in the display menu.

#[derive(Clone, Debug, Default)]
pub struct Edid {
    pub manufacturer: String,
    pub product_code: u16,
    pub serial: u32,
    pub week: u8,
    pub year: u16,
    pub version: String,
    pub name: Option<String>,
    pub serial_text: Option<String>,
    pub size_cm: (u8, u8),
    pub preferred: Option<(u32, u32)>,
}

impl Edid {
    pub fn parse(data: &[u8]) -> Option<Edid> {
        if data.len() < 128 || data[..8] != [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00] {
            return None;
        }
        let id = u16::from_be_bytes([data[8], data[9]]);
        let letter = |shift: u16| (((id >> shift) & 0x1F) as u8 + b'A' - 1) as char;
        let manufacturer: String = [letter(10), letter(5), letter(0)].iter().collect();

        let mut edid = Edid {
            manufacturer,
            product_code: u16::from_le_bytes([data[10], data[11]]),
            serial: u32::from_le_bytes([data[12], data[13], data[14], data[15]]),
            week: data[16],
            year: 1990 + data[17] as u16,
            version: format!("{}.{}", data[18], data[19]),
            size_cm: (data[21], data[22]),
            ..Default::default()
        };

        for block in data[54..126].chunks(18) {
            if block[0] == 0 && block[1] == 0 {
                let text = || {
                    String::from_utf8_lossy(&block[5..18])
                        .split('\n')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_string()
                };
                match block[3] {
                    0xFC => edid.name = Some(text()),
                    0xFF => edid.serial_text = Some(text()),
                    _ => {}
                }
            } else if edid.preferred.is_none() {
                let w = block[2] as u32 | ((block[4] as u32 & 0xF0) << 4);
                let h = block[5] as u32 | ((block[7] as u32 & 0xF0) << 4);
                edid.preferred = Some((w, h));
            }
        }
        Some(edid)
    }
}
