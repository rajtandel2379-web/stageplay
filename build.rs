use std::{env, fs, path::PathBuf};

// Build a small native Windows icon resource without requiring the SDK resource compiler.
fn word(b: &mut Vec<u8>, v: u16) {
    b.extend(v.to_le_bytes());
}
fn dword(b: &mut Vec<u8>, v: u32) {
    b.extend(v.to_le_bytes());
}
fn align(b: &mut Vec<u8>) {
    while b.len() % 4 != 0 {
        b.push(0);
    }
}
fn resource(b: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    dword(b, data.len() as u32);
    dword(b, 32);
    word(b, 0xffff);
    word(b, kind);
    word(b, 0xffff);
    word(b, id);
    dword(b, 0);
    word(b, 0x1030);
    word(b, 0x409);
    dword(b, 0);
    dword(b, 0);
    b.extend(data);
    align(b);
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let mut dib = Vec::new();
    dword(&mut dib, 40);
    dword(&mut dib, 32);
    dword(&mut dib, 64);
    word(&mut dib, 1);
    word(&mut dib, 32);
    for v in [0, 4096, 0, 0, 0, 0] {
        dword(&mut dib, v);
    }
    let s = [
        0b11111, 0b10000, 0b10000, 0b11111, 0b00001, 0b00001, 0b11111,
    ];
    let p = [
        0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
    ];
    for y in (0..32).rev() {
        for x in 0..32 {
            let mut color = [24u8, 28, 32, 255];
            if (25..28).contains(&y) && (3..29).contains(&x) {
                color = [140, 219, 180, 255];
            }
            if (4..25).contains(&y) {
                let row = (y - 4) / 3;
                if (2..17).contains(&x) && (s[row] & (1 << (4 - (x - 2) / 3))) != 0 {
                    color = [140, 219, 180, 255];
                }
                if (17..32).contains(&x) && (p[row] & (1 << (4 - (x - 17) / 3))) != 0 {
                    color = [228, 232, 236, 255];
                }
                // A play triangle inside the P.
                if (19..23).contains(&x)
                    && (7..15).contains(&y)
                    && (y as i32 - 11).abs() <= 4 - (x as i32 - 19)
                {
                    color = [24, 28, 32, 255];
                }
            }
            dib.extend(color);
        }
    }
    dib.extend([0u8; 128]); // 1-bit transparency mask
    let mut group = Vec::new();
    word(&mut group, 0);
    word(&mut group, 1);
    word(&mut group, 1);
    group.extend([32, 32, 0, 0]);
    word(&mut group, 1);
    word(&mut group, 32);
    dword(&mut group, dib.len() as u32);
    word(&mut group, 1);
    let mut res = Vec::new();
    resource(&mut res, 0, 0, &[]);
    resource(&mut res, 3, 1, &dib);
    resource(&mut res, 14, 1, &group);
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("stageplay.res");
    fs::write(&out, res).unwrap();
    let mut ico = Vec::new();
    word(&mut ico, 0);
    word(&mut ico, 1);
    word(&mut ico, 1);
    ico.extend([32, 32, 0, 0]);
    word(&mut ico, 1);
    word(&mut ico, 32);
    dword(&mut ico, dib.len() as u32);
    dword(&mut ico, 22);
    ico.extend(&dib);
    fs::write(out.with_file_name("stageplay.ico"), ico).unwrap();
    println!("cargo:rustc-link-arg={}", out.display());
}

