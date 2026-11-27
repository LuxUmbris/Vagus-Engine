//! Reloads a standalone renderer's configured SPIR-V shaders without reading files on the frame loop.
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use anyhow::{Context, Result, ensure};

use crate::api::{
    render::Renderer,
    shader::{Shader, ShaderStage},
};

use super::{EntityKind, Scene, frame::WorldTransform, model::resolve_project_file};

pub(crate) fn shader_sources<'a>(
    scene: &'a Scene,
    poses: &[WorldTransform],
) -> [Option<&'a str>; 2] {
    let camera = scene
        .entities
        .iter()
        .zip(poses)
        .find(|(entity, pose)| pose.visible && entity.kind == EntityKind::Camera)
        .map(|(entity, _)| entity);
    ["vertex_shader", "fragment_shader"].map(|key| camera?.properties.get(key)?.as_str())
}

const POLL: Duration = Duration::from_millis(350);
const MAX_BYTES: u64 = 4 * 1024 * 1024;

pub(crate) struct LiveShaders {
    updates: mpsc::Receiver<(PathBuf, Result<Shader>)>,
    stop: Arc<AtomicBool>,
    worker: JoinHandle<()>,
}

impl LiveShaders {
    pub fn start(root: &Path, sources: [Option<&str>; 2]) -> Result<Option<Self>> {
        let sources = sources
            .into_iter()
            .zip([ShaderStage::Vertex, ShaderStage::Fragment])
            .filter_map(|(path, stage)| path.map(|path| (path.to_owned(), stage)))
            .collect::<Vec<_>>();
        if sources.is_empty() {
            return Ok(None);
        }
        let root = root.to_owned();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_worker = Arc::clone(&stop);
        let (send, updates) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("vagus-live-shaders".into())
            .spawn(move || {
                let mut sources: Vec<_> = sources
                    .into_iter()
                    .map(|(path, stage)| (path, stage, None))
                    .collect();
                while !stop_worker.load(Ordering::Acquire) {
                    for (path, stage, last) in &mut sources {
                        let source = read_shader(&root, path).map_err(|err| format!("{err:#}"));
                        if last.as_ref() == Some(&source) {
                            continue;
                        }
                        let result = source
                            .as_ref()
                            .map_err(|error| anyhow::anyhow!("{error}"))
                            .and_then(|bytes| {
                                Shader::from_spirv_bytes(*stage, bytes, "main")
                                    .map_err(anyhow::Error::msg)
                            });
                        *last = Some(source);
                        if send.send((root.join(path.as_str()), result)).is_err() {
                            return;
                        }
                    }
                    thread::park_timeout(POLL);
                }
            })
            .context("starting shader watcher")?;
        Ok(Some(Self {
            updates,
            stop,
            worker,
        }))
    }

    pub fn apply(&self, renderer: &mut Renderer<'_>) {
        for (path, update) in self.updates.try_iter().take(8) {
            let result = update.and_then(|shader| {
                let module = renderer
                    .shader_device()
                    .load(&shader)
                    .map_err(anyhow::Error::msg)?;
                match shader.stage() {
                    ShaderStage::Vertex => renderer.set_vertex_shader(&module),
                    ShaderStage::Fragment => renderer.set_fragment_shader(&module),
                    _ => unreachable!("watcher only loads graphics shaders"),
                }
                .map_err(anyhow::Error::msg)
            });
            match result {
                Ok(()) => println!("Reloaded shader {}", path.display()),
                Err(error) => eprintln!("{}: shader reload failed: {error:#}", path.display()),
            }
        }
    }
}

impl Drop for LiveShaders {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.worker.thread().unpark();
    }
}

fn read_shader(root: &Path, path: &str) -> Result<Vec<u8>> {
    let file = resolve_project_file(root, path, Some("spv"))?;
    let mut bytes = Vec::new();
    File::open(file)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "shader exceeds the 4 MiB limit"
    );
    Ok(bytes)
}
