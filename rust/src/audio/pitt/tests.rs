//! Equivalence harness: renders WAVs through the Rust port so they can be
//! compared with the C++ (Astra) renders. Run with
//!   PITT_IN=in.wav PITT_OUT=out.wav PITT_MODE=fet cargo test --lib pitt::tests::render -- --nocapture
use super::*;

fn read_wav_f32(path: &str) -> (u32, usize, Vec<f32>) {
    let b = std::fs::read(path).expect("read wav");
    let mut pos = 12;
    let (mut sr, mut ch, mut fmt, mut bits) = (44100u32, 2usize, 1u16, 16u16);
    let (mut off, mut len) = (0usize, 0usize);
    while pos + 8 <= b.len() {
        let l = u32::from_le_bytes(b[pos + 4..pos + 8].try_into().unwrap()) as usize;
        match &b[pos..pos + 4] {
            b"fmt " => {
                fmt = u16::from_le_bytes([b[pos + 8], b[pos + 9]]);
                ch = u16::from_le_bytes([b[pos + 10], b[pos + 11]]) as usize;
                sr = u32::from_le_bytes(b[pos + 12..pos + 16].try_into().unwrap());
                bits = u16::from_le_bytes([b[pos + 22], b[pos + 23]]);
            }
            b"data" => {
                off = pos + 8;
                len = l.min(b.len() - off);
            }
            _ => {}
        }
        pos += 8 + l + (l & 1);
    }
    assert!((fmt == 3 || fmt == 0xFFFE) && bits == 32, "expects float32 WAV");
    let v = b[off..off + len].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
    (sr, ch, v)
}

fn write_wav_f32(path: &str, sr: u32, ch: usize, data: &[f32]) {
    let mut o = Vec::new();
    let d = (data.len() * 4) as u32;
    o.extend_from_slice(b"RIFF");
    o.extend_from_slice(&(36 + d).to_le_bytes());
    o.extend_from_slice(b"WAVEfmt ");
    o.extend_from_slice(&16u32.to_le_bytes());
    o.extend_from_slice(&3u16.to_le_bytes());
    o.extend_from_slice(&(ch as u16).to_le_bytes());
    o.extend_from_slice(&sr.to_le_bytes());
    o.extend_from_slice(&(sr * ch as u32 * 4).to_le_bytes());
    o.extend_from_slice(&((ch * 4) as u16).to_le_bytes());
    o.extend_from_slice(&32u16.to_le_bytes());
    o.extend_from_slice(b"data");
    o.extend_from_slice(&d.to_le_bytes());
    for s in data {
        o.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, o).expect("write wav");
}

#[test]
fn render() {
    let (Ok(inp), Ok(out)) = (std::env::var("PITT_IN"), std::env::var("PITT_OUT")) else {
        return; // only runs when asked to
    };
    let mode = std::env::var("PITT_MODE").unwrap_or_else(|_| "fet".into());
    let block: usize = std::env::var("PITT_BLOCK").ok().and_then(|v| v.parse().ok()).unwrap_or(512);
    let (sr, ch, mut data) = read_wav_f32(&inp);
    let mut s = PittSettings { protection_enabled: false, ..PittSettings::default() };
    match mode.as_str() {
        "fet" => s.fet_enabled = true,
        "bass" => s.bass_enabled = true,
        "snare" => s.snare_enabled = true,
        "limiter" => s.protection_enabled = true,
        "width" => {
            s.width_enabled = true;
            s.width_percent = 150.0;
        }
        _ => panic!("unknown mode"),
    }
    let mut chain = PittChain::new(sr, ch, s);
    let mut hits = 0;
    for chunk in data.chunks_mut(block * ch) {
        chain.process_pre(chunk, ch);
        chain.process_post(chunk, ch);
        hits = chain.meters().snare_hits;
    }
    let m = chain.meters();
    println!("rendered {mode}: snare hits {hits}, ring {:.1} Hz, body {:.1} Hz", m.snare_ring_hz, m.snare_body_hz);
    write_wav_f32(&out, sr, ch, &data);
}

#[test]
fn passes_through_when_everything_is_off() {
    let s = PittSettings { protection_enabled: false, ..PittSettings::default() };
    let mut chain = PittChain::new(48000, 2, s);
    let mut buf: Vec<f32> = (0..4800).map(|i| ((i as f32) * 0.01).sin() * 0.5).collect();
    let orig = buf.clone();
    chain.process_pre(&mut buf, 2);
    chain.process_post(&mut buf, 2);
    assert_eq!(buf, orig);
    assert!(!chain.has_pre() && !chain.has_post());
}

#[test]
fn protection_holds_the_ceiling() {
    let s = PittSettings { fet_enabled: true, ..PittSettings::default() };
    let mut chain = PittChain::new(44100, 2, s);
    let mut buf: Vec<f32> = (0..88200).map(|i| ((i as f32) * 0.05).sin() * 1.8).collect();
    for c in buf.chunks_mut(256) {
        chain.process_post(c, 2);
    }
    let peak = buf.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak <= 10f32.powf(-1.0 / 20.0) + 1e-6, "peak {peak}");
}

#[test]
fn settings_apply_without_rebuild_except_oversampling() {
    let s = PittSettings::default();
    let chain = PittChain::new(44100, 2, s);
    assert!(!chain.needs_rebuild_for(&PittSettings { fet_ratio: 3, snare_q: 9.0, ..s }));
    assert!(chain.needs_rebuild_for(&PittSettings { fet_oversample: 4, ..s }));
}

#[test]
fn more_than_two_channels_is_left_alone() {
    let s = PittSettings { fet_enabled: true, bass_enabled: true, ..PittSettings::default() };
    let mut chain = PittChain::new(48000, 6, s);
    let mut buf: Vec<f32> = (0..6000).map(|i| (i as f32 * 0.001).sin()).collect();
    let orig = buf.clone();
    chain.process_pre(&mut buf, 6);
    chain.process_post(&mut buf, 6);
    assert_eq!(buf, orig);
}

#[test]
fn every_effect_keeps_the_signal_audible() {
    let fs = 48_000u32;
    let src: Vec<f32> = (0..fs as usize * 2 * 2)
        .map(|i| ((i / 2) as f32 * 2.0 * std::f32::consts::PI * 220.0 / fs as f32).sin() * 0.5)
        .collect();
    let rms = |b: &[f32]| (b.iter().map(|v| v * v).sum::<f32>() / b.len() as f32).sqrt();
    let base = PittSettings::default();
    let cases = [
        ("protection only", PittSettings { ..base }),
        ("bass", PittSettings { bass_enabled: true, ..base }),
        ("fet", PittSettings { fet_enabled: true, ..base }),
        ("snare", PittSettings { snare_enabled: true, ..base }),
        ("width", PittSettings { width_enabled: true, ..base }),
    ];
    for (name, s) in cases {
        let mut chain = PittChain::new(fs, 2, s);
        let mut buf = src.clone();
        for c in buf.chunks_mut(480) {
            chain.process_pre(c, 2);
            chain.process_post(c, 2);
        }
        let tail = &buf[buf.len() / 2..];
        let r = rms(tail);
        println!("{name}: rms {r:.4} (in {:.4})", rms(&src));
        assert!(r.is_finite() && r > 0.05, "{name} went silent: rms {r}");
    }
}

#[test]
fn survives_leading_silence_and_odd_blocks() {
    let rms = |b: &[f32]| (b.iter().map(|v| v * v).sum::<f32>() / b.len() as f32).sqrt();
    for fs in [44_100u32, 48_000, 96_000] {
        let n = fs as usize * 3;
        let mut src = vec![0.0f32; n * 2];
        for i in fs as usize..n {
            let v = (i as f32 * 2.0 * std::f32::consts::PI * 180.0 / fs as f32).sin() * 0.5
                * if (i / 4000) % 2 == 0 { 1.0 } else { 0.2 };
            src[2 * i] = v;
            src[2 * i + 1] = v;
        }
        let base = PittSettings::default();
        for (name, s) in [
            ("protection", base),
            ("bass", PittSettings { bass_enabled: true, ..base }),
            ("fet", PittSettings { fet_enabled: true, ..base }),
            ("snare", PittSettings { snare_enabled: true, ..base }),
            ("width", PittSettings { width_enabled: true, ..base }),
        ] {
            let mut chain = PittChain::new(fs, 2, s);
            let mut buf = src.clone();
            let sizes = [1usize, 7, 96, 192, 241, 1024, 3];
            let (mut pos, mut k) = (0, 0);
            while pos < buf.len() / 2 {
                let f = sizes[k % sizes.len()].min(buf.len() / 2 - pos);
                let c = &mut buf[pos * 2..(pos + f) * 2];
                chain.process_pre(c, 2);
                chain.process_post(c, 2);
                pos += f;
                k += 1;
            }
            let tail = &buf[buf.len() * 2 / 3..];
            let bad = buf.iter().filter(|v| !v.is_finite()).count();
            println!("{fs} {name}: tail rms {:.4} non-finite {bad} meters {:?}", rms(tail), chain.meters());
            assert!(bad == 0 && rms(tail) > 0.05, "{fs} {name} broke");
        }
    }
}
