//! Renders the generated fountain sound to a wav, for listening and for setting its levels:
//! `fountain_wav OUT.wav [LEVEL] [NEAR] [PAN] [SECONDS]`, or `fountain_wav OUT.wav walk [SECONDS]`
//! for a walk from 45 m off to its rim (16 bit stereo at 48 kHz).

use pyreal_audio::{FountainSound, WeatherBed, WeatherSound};

const RATE: u32 = 48_000;

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let num = |k: usize, or: f32| args.get(k).and_then(|a| a.parse().ok()).unwrap_or(or);
    let Some(path) = args.get(1) else {
        eprintln!("fountain_wav OUT.wav [LEVEL] [NEAR] [PAN] [SECONDS] | OUT.wav walk [SECONDS]");
        return Ok(());
    };
    let mut bed = WeatherBed::new(RATE);
    let walk = args.get(2).is_some_and(|a| a == "walk");
    let seconds = num(if walk { 3 } else { 5 }, if walk { 30.0 } else { 12.0 });
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a few seconds
    let frames = (seconds * RATE as f32) as usize;
    let mut out = vec![0.0f32; frames * 2];
    // A twentieth of a second at a time, as the game's frames set it.
    for (k, block) in out.chunks_mut(RATE as usize / 10).enumerate() {
        #[allow(clippy::cast_precision_loss)] // a few hundred blocks
        let t = (k * RATE as usize / 20) as f32 / frames as f32;
        // A walk from 45 m off to the rim, heard as the engine's `fountains::heard` has it.
        let d = 45.0 * (1.0 - t / 0.85).max(0.0);
        let fountains = if walk {
            FountainSound {
                level: 5.0 / (5.0 + d),
                near: (1.0 - d / 9.0).max(0.0),
                pan: 0.0,
                gain: 1.0,
            }
        } else {
            FountainSound {
                level: num(2, 1.0),
                near: num(3, 1.0),
                pan: num(4, 0.0),
                gain: 1.0,
            }
        };
        bed.set(WeatherSound {
            fountains,
            ..WeatherSound::default()
        });
        bed.add_to(block, 2);
    }
    let rms = (out.iter().map(|s| s * s).sum::<f32>() / out.len().max(1) as f32).sqrt();
    let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    println!("rms {rms:.4} peak {peak:.4}");
    let data = u32::try_from(out.len() * 2).unwrap_or(u32::MAX);
    let mut wav = Vec::with_capacity(44 + out.len() * 2);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    for s in out {
        #[allow(clippy::cast_possible_truncation)] // clamped to 16 bits
        let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        wav.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(path, wav)
}
