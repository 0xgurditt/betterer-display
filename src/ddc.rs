//! DDC/CI over the Apple Silicon IOAVService I²C transport.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crate::ffi;

/// VESA MCCS VCP codes we use.
pub mod vcp {
    pub const BRIGHTNESS: u8 = 0x10;
    pub const CONTRAST: u8 = 0x12;
    pub const INPUT_SOURCE: u8 = 0x60;
    pub const VOLUME: u8 = 0x62;
    pub const MUTE: u8 = 0x8D;
    pub const POWER_MODE: u8 = 0xD6;
}

/// Common input source values (VCP 0x60).
pub const INPUT_SOURCES: &[(u16, &str)] = &[
    (0x0F, "DisplayPort 1"),
    (0x10, "DisplayPort 2"),
    (0x11, "HDMI 1"),
    (0x12, "HDMI 2"),
    (0x13, "HDMI 3"),
    (0x1B, "USB-C 1"),
    (0x19, "USB-C 2"),
    (0x03, "DVI 1"),
    (0x04, "DVI 2"),
    (0x01, "VGA 1"),
];

pub fn input_name(value: u16) -> String {
    INPUT_SOURCES
        .iter()
        .find(|(v, _)| *v == value & 0xFF)
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| format!("Input 0x{:02X}", value))
}

const CHIP: u32 = 0x37;
const OFFSET: u32 = 0x51;

fn checksum(seed: u8, data: &[u8]) -> u8 {
    data.iter().fold(seed, |acc, b| acc ^ b)
}

fn communicate(handle: u64, send: &[u8], mut reply: Option<&mut [u8]>) -> bool {
    let mut packet = vec![0x80 | (send.len() as u8 + 1), send.len() as u8];
    packet.extend_from_slice(send);
    let seed = if send.len() == 1 { 0x6E } else { 0x6E ^ 0x51 };
    packet.push(checksum(seed, &packet));

    for _ in 0..4 {
        let mut ok = false;
        for _ in 0..2 {
            thread::sleep(Duration::from_millis(10));
            ok |= ffi::av_write(handle, CHIP, OFFSET, &packet);
        }
        if let Some(buf) = reply.as_deref_mut() {
            thread::sleep(Duration::from_millis(50));
            ok = ffi::av_read(handle, CHIP, OFFSET, buf) && checksum(0x50, &buf[..buf.len() - 1]) == buf[buf.len() - 1];
        }
        if ok {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadResult {
    /// Current and maximum value.
    Value(u16, u16),
    /// The monitor answered but does not support this code.
    Unsupported,
    /// No valid answer.
    Failed,
}

pub fn read(handle: u64, code: u8) -> ReadResult {
    let mut reply = [0u8; 11];
    if !communicate(handle, &[code], Some(&mut reply)) {
        return ReadResult::Failed;
    }
    // reply: [src, len, 0x02 opcode, result, code, type, max_hi, max_lo, cur_hi, cur_lo, chk]
    if reply[2] != 0x02 || reply[4] != code {
        return ReadResult::Failed;
    }
    if reply[3] != 0 {
        return ReadResult::Unsupported;
    }
    let max = u16::from_be_bytes([reply[6], reply[7]]);
    let current = u16::from_be_bytes([reply[8], reply[9]]);
    ReadResult::Value(current, max)
}

pub fn write(handle: u64, code: u8, value: u16) -> bool {
    let [hi, lo] = value.to_be_bytes();
    communicate(handle, &[code, hi, lo], None)
}

enum Job {
    Read(u8),
    Write(u8, u16),
}

fn coalesce(jobs: Vec<Job>) -> (Vec<u8>, Vec<(u8, u16)>) {
    let mut reads: Vec<u8> = Vec::new();
    let mut writes: Vec<(u8, u16)> = Vec::new();
    for job in jobs {
        match job {
            Job::Read(code) => {
                if !reads.contains(&code) {
                    reads.push(code)
                }
            }
            Job::Write(code, value) => {
                writes.retain(|(c, _)| *c != code);
                writes.push((code, value));
            }
        }
    }
    (reads, writes)
}

/// A background thread that serializes DDC traffic for one display and
/// coalesces rapid writes (e.g. dragging a slider) to the latest value.
pub struct Worker {
    tx: mpsc::Sender<Job>,
}

impl Worker {
    pub fn spawn(handle: u64, on_read: impl Fn(u8, ReadResult) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        thread::Builder::new()
            .name(format!("ddc-{handle:x}"))
            .spawn(move || {
                while let Ok(first) = rx.recv() {
                    let mut jobs = vec![first];
                    while let Ok(job) = rx.try_recv() {
                        jobs.push(job);
                    }
                    let (reads, writes) = coalesce(jobs);
                    for (code, value) in writes {
                        write(handle, code, value);
                    }
                    for code in reads {
                        on_read(code, read(handle, code));
                    }
                }
            })
            .expect("spawn ddc worker");
        Self { tx }
    }

    pub fn read(&self, code: u8) {
        let _ = self.tx.send(Job::Read(code));
    }

    pub fn write(&self, code: u8, value: u16) {
        let _ = self.tx.send(Job::Write(code, value));
    }
}

#[cfg(test)]
mod tests {
    use super::{Job::*, coalesce, vcp::*};

    #[test]
    fn rapid_slider_writes_keep_last_value_per_control_and_one_readback() {
        let (reads, writes) = coalesce(vec![
            Write(BRIGHTNESS, 10),
            Read(BRIGHTNESS),
            Write(VOLUME, 30),
            Write(BRIGHTNESS, 65),
            Write(BRIGHTNESS, 0),
            Read(BRIGHTNESS),
        ]);
        assert_eq!(reads, [BRIGHTNESS]);
        assert_eq!(writes, [(VOLUME, 30), (BRIGHTNESS, 0)]);
    }
}
