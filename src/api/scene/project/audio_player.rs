//! One-shot PCM audio for the project runner and editor Play sessions.
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc},
    thread,
    time::Duration,
};

use anyhow::{Context, Result, ensure};

use crate::api::audio::{AudioConfig, AudioOutput};

use super::{EntityKind, Scene, ScriptError, frame::world_transforms, model::resolve_project_file};

const MAX_WAV_BYTES: u64 = 8 * 1024 * 1024;
const MIX_FRAMES: usize = 512;

/// Plays effectively visible Audio entities with `play_on_start` set. Device and file I/O
/// stay on the worker; dropping the session stops its output.
#[must_use]
pub struct SceneAudio {
    stop: Arc<AtomicBool>,
    diagnostics: mpsc::Receiver<ScriptError>,
}

impl SceneAudio {
    pub fn start(root: &Path, scene: &Scene) -> Result<Option<Self>> {
        let voices = scene.entities.iter().zip(world_transforms(scene)?)
            .filter(|(e, pose)| pose.visible && e.kind == EntityKind::Audio)
            .filter(|(e, _)| e.properties.get("play_on_start").and_then(serde_json::Value::as_bool) == Some(true))
            .filter_map(|(e, _)| e.asset.clone().map(|path| {
                let gain = e.properties.get("gain").and_then(serde_json::Value::as_f64).unwrap_or(1.0).clamp(0.0, 1.0) as f32;
                (path, gain)
            })).collect::<Vec<_>>();
        if voices.is_empty() { return Ok(None); }
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let root = root.to_owned();
        let (send, diagnostics) = mpsc::channel();
        thread::Builder::new().name("vagus-scene-audio".into()).spawn(move || {
            let report = |path: PathBuf, error: anyhow::Error| {
                let _ = send.send(ScriptError { path, line: None, message: format!("Audio: {error:#}") });
            };
            let mut clips = Vec::new();
            // Dedicate one bounded mix to the opening scene rather than creating a device per entity.
            for (path, gain) in voices.into_iter().take(8) {
                if worker_stop.load(Ordering::Acquire) { return; }
                match load(&root, &path) {
                    Ok(clip) => clips.push((clip, gain)),
                    Err(error) => report(root.join(path), error),
                }
            }
            if !clips.is_empty() && let Err(error) = play(&clips, &worker_stop) { report(root, error); }
        }).context("starting scene audio worker")?;
        Ok(Some(Self { stop, diagnostics }))
    }

    pub fn try_recv(&self) -> Option<ScriptError> { self.diagnostics.try_recv().ok() }
}

impl Drop for SceneAudio {
    fn drop(&mut self) { self.stop.store(true, Ordering::Release); }
}

struct Clip {
    config: AudioConfig,
    samples: Vec<f32>,
}

fn load(root: &Path, path: &str) -> Result<Clip> {
    let path = resolve_project_file(root, path, Some("wav"))?;
    let mut bytes = Vec::new();
    File::open(path)?.take(MAX_WAV_BYTES + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_WAV_BYTES, "WAV file exceeds the 8 MiB limit");
    decode(&bytes)
}

fn decode(bytes: &[u8]) -> Result<Clip> {
    let u16_at = |bytes: &[u8], at: usize| u16::from_le_bytes(bytes[at..at+2].try_into().unwrap());
    let u32_at = |bytes: &[u8], at: usize| u32::from_le_bytes(bytes[at..at+4].try_into().unwrap());
    ensure!(bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WAVE", "expected a RIFF/WAVE file");
    let end = (u32_at(bytes, 4) as usize).checked_add(8).context("invalid WAV size")?;
    let mut rest = bytes.get(12..end).context("truncated WAV data")?;
    let (mut config, mut samples) = (None, None);
    while !rest.is_empty() {
        ensure!(rest.len() >= 8, "truncated WAV chunk header");
        let count = u32_at(rest, 4) as usize;
        let end = 8_usize.checked_add(count).context("invalid WAV chunk size")?;
        let chunk = rest.get(8..end).context("truncated WAV chunk")?;
        match &rest[..4] {
            b"fmt " => {
                ensure!(config.is_none() && chunk.len() >= 16, "invalid WAV format chunk");
                ensure!(u16_at(chunk, 0) == 1 && u16_at(chunk, 14) == 16, "only signed 16-bit PCM WAV is supported");
                let channels = u16_at(chunk, 2);
                let format = AudioConfig { sample_rate: u32_at(chunk, 4), channels, ..Default::default() };
                format.validate().map_err(anyhow::Error::msg)?;
                ensure!(u16_at(chunk, 12) == channels * 2, "invalid WAV frame alignment");
                config = Some(format);
            }
            b"data" => {
                ensure!(samples.is_none(), "duplicate WAV data chunk");
                samples = Some(chunk);
            }
            _ => {}
        }
        rest = rest.get(end.checked_add(count % 2).context("invalid WAV padding")?..).context("missing WAV padding")?;
    }
    let config = config.context("missing WAV format chunk")?;
    let samples = samples.context("missing WAV data chunk")?;
    ensure!(!samples.is_empty() && samples.len().is_multiple_of(usize::from(config.channels) * 2), "invalid WAV sample frame count");
    let samples = samples.chunks_exact(2).map(|s| i16::from_le_bytes([s[0],s[1]]) as f32 / 32768.0).collect();
    Ok(Clip { config, samples })
}

fn mix(clips: &[(Clip, f32)], cursor: usize, output: &mut [f32], rate: u32) -> usize {
    let mut frames = 0;
    for (index, stereo) in output.chunks_exact_mut(2).enumerate() {
        stereo.fill(0.0);
        let mut active = false;
        for (clip, gain) in clips {
            let source = ((cursor + index) as u64 * u64::from(clip.config.sample_rate) / u64::from(rate)) as usize;
            let channels = usize::from(clip.config.channels);
            if source >= clip.samples.len() / channels { continue; }
            active = true;
            stereo[0] += clip.samples[source * channels] * gain;
            stereo[1] += clip.samples[source * channels + channels - 1] * gain;
        }
        if !active { break; }
        for sample in stereo { *sample = sample.clamp(-1.0, 1.0); }
        frames += 1;
    }
    frames
}

fn play(clips: &[(Clip, f32)], stop: &AtomicBool) -> Result<()> {
    let config = AudioConfig::default();
    let mut output = AudioOutput::open(config).map_err(anyhow::Error::msg)?;
    let mut cursor = 0;
    let mut buffer = [0.0; MIX_FRAMES * 2];
    while !stop.load(Ordering::Acquire) {
        let frames = mix(clips, cursor, &mut buffer, config.sample_rate);
        if frames == 0 { return output.drain().map_err(anyhow::Error::msg); }
        let accepted = output.write_samples(&buffer[..2*frames]).map_err(anyhow::Error::msg)?;
        cursor += accepted;
        if accepted == 0 { thread::sleep(Duration::from_millis(2)); }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm16_wave_decodes_and_mixes_mono_into_stereo() {
        let bytes = b"RIFF(\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x04\0\0\0\0\x80\0@";
        let clip = decode(bytes).unwrap();
        assert_eq!(clip.config.sample_rate, 48_000);
        let mut buffer = [0.0; 6];
        assert_eq!(mix(&[(clip, 0.5)], 0, &mut buffer, 48_000), 2);
        assert_eq!(buffer, [-0.5, -0.5, 0.25, 0.25, 0.0, 0.0]);
        assert!(decode(&bytes[..bytes.len()-1]).is_err());
    }
}
