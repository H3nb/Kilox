// SPDX-License-Identifier: MPL-2.0
//! Run with cargo run -p kilox-audio --example sf2_probe, then repeat with
//! CARGO_PROFILE_DEV_PANIC=abort. Each child must explicitly confirm its result.
#![forbid(unsafe_code)]
use kilox_audio::{AudioError, SoundBank};
use std::{env, io, process::Command};

const BANK: &[u8] = include_bytes!("../../../tests/fixtures/embedding-sine.sf2");

fn corpus() -> Vec<Vec<u8>> {
    let mut cases = vec![
        BANK.to_vec(),
        vec![],
        BANK[..7].to_vec(),
        BANK[..BANK.len() - 1].to_vec(),
    ];
    for (id, offset, value) in [
        (b"RIFF", 4, u32::MAX),
        (b"LIST", 4, 0),
        (b"smpl", 4, 1),
        (b"phdr", 4, 0),
        (b"pbag", 12, 0xffff),
        (b"pmod", 4, 9),
        (b"pgen", 8, 0xffff0029),
        (b"inst", 50, 0),
        (b"ibag", 12, u32::MAX),
        (b"imod", 4, 0),
        (b"igen", 12, 0xffff0035),
        (b"shdr", 32, u32::MAX),
    ] {
        let mut bytes = BANK.to_vec();
        let start = bytes.windows(4).position(|w| w == id).unwrap() + offset;
        bytes[start..start + 4].copy_from_slice(&value.to_le_bytes());
        cases.push(bytes);
    }
    cases
}

fn main() {
    if let Ok(strategy) = env::var("KILOX_PROBE_PANIC") {
        assert_eq!(
            strategy,
            if cfg!(panic = "abort") {
                "abort"
            } else {
                "unwind"
            }
        );
    }
    let cases = corpus();
    if let Some(arg) = env::args().nth(1) {
        let index = arg.parse::<usize>().unwrap();
        let data = cases[index].as_slice();
        for result in [
            SoundBank::from_bytes(data),
            SoundBank::from_reader(&mut &data[..]),
            SoundBank::from_seekable_reader(&mut io::Cursor::new(data)),
        ] {
            if index == 0 && cfg!(panic = "unwind") {
                assert!(result.is_ok());
            } else if cfg!(panic = "abort") {
                assert!(
                    matches!(result,Err(AudioError::Io(e)) if e.kind()==io::ErrorKind::Unsupported)
                );
            } else {
                assert!(matches!(
                    result,
                    Err(AudioError::Io(_) | AudioError::SoundFont(_))
                ));
            }
        }
        println!("checked {index}");
        return;
    }
    #[cfg(feature = "default-soundfont")]
    SoundBank::builtin().unwrap();
    for index in 0..cases.len() {
        let child = Command::new(env::current_exe().unwrap())
            .arg(index.to_string())
            .output()
            .unwrap();
        assert!(
            child.status.success() && child.stderr.is_empty(),
            "case {index}: {child:?}"
        );
        assert_eq!(
            String::from_utf8(child.stdout).unwrap().trim(),
            format!("checked {index}")
        );
    }
    println!(
        "{} isolated cases passed (abort={})",
        cases.len(),
        cfg!(panic = "abort")
    );
}
