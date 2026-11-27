use std::path::PathBuf;
#[cfg(feature = "python")]
use std::{collections::HashMap, fs, path::Path};
#[cfg(feature = "python")]
use anyhow::{Context, Result};
#[cfg(feature = "python")]
use pyo3::{prelude::*, types::{PyDict, PyList, PyModule}};

use super::{Scene, physics::Simulation};
#[cfg(feature = "python")]
use super::{Entity, model::resolve_project_file};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptError {
    /// Project-relative script path; runtime failures use `<simulation>`.
    pub path: PathBuf,
    pub message: String,
    pub line: Option<usize>,
}

pub struct Runtime {
    pub scene: Scene,
    elapsed: f64,
    #[cfg(feature = "python")]
    root: PathBuf,
    #[cfg(feature = "python")]
    scripts: HashMap<u64, ScriptSlot>,
    simulation: Simulation,
}

#[cfg(feature = "python")]
struct ScriptSlot {
    path: String,
    callbacks: Option<Callbacks>,
}

#[cfg(feature = "python")]
struct Callbacks {
    start: Option<Py<PyAny>>,
    update: Option<Py<PyAny>>,
}

impl Runtime {
    pub fn new(scene: Scene, root: PathBuf) -> Self {
        #[cfg(not(feature = "python"))]
        let _ = root;
        Self {
            scene, elapsed: 0.,
            #[cfg(feature = "python")]
            root,
            #[cfg(feature = "python")]
            scripts: HashMap::new(),
            simulation: Simulation::default(),
        }
    }

    /// Simulated seconds since Play or standalone startup.
    pub fn elapsed(&self) -> f32 { self.elapsed as f32 }

    /// Loads newly attached scripts, runs their callbacks in scene order, then steps physics.
    /// A failing script is disabled until reattached or until a new runtime is created.
    pub fn step(&mut self, dt: f32) -> Vec<ScriptError> {
        if !dt.is_finite() || dt < 0. {
            return vec![simulation_error("time step must be finite and nonnegative")];
        }
        if dt == 0. { return Vec::new(); }
        let hierarchy = match self.scene.hierarchy() {
            Ok(h) => h,
            Err(e) => return vec![simulation_error(e)],
        };
        #[cfg(feature = "python")]
        self.scripts.retain(|id, slot| hierarchy.indices.get(id).is_some_and(|&index| self.scene.entities[index].script.as_deref() == Some(slot.path.as_str())));
        let mut errors = Vec::new();
        #[cfg(feature = "python")]
        if self.scene.entities.iter().any(|entity| entity.script.is_some()) {
            Python::attach(|py| {
                for entity in &mut self.scene.entities {
                    let Some(path) = entity.script.clone() else { continue; };
                    let id = entity.id;
                    let slot = self.scripts.entry(id).or_insert_with(|| {
                        let callbacks = match load_script(py, &self.root, &path) {
                            Ok(callbacks) => Some(callbacks),
                            Err(error) => { errors.push(error); None }
                        };
                        ScriptSlot { path: path.clone(), callbacks }
                    });
                    let Some(callbacks) = slot.callbacks.as_mut() else { continue; };
                    if let Err(error) = invoke(py, callbacks, entity, dt) {
                        errors.push(python_error(py, &path, &error));
                        slot.callbacks = None;
                    }
                }
            });
        }
        if let Err(error) = self.simulation.step(&mut self.scene, &hierarchy, dt) {
            errors.push(simulation_error(error));
        } else {
            self.elapsed += f64::from(dt);
        }
        errors
    }
}

#[cfg(feature = "python")]
fn load_script(py: Python<'_>, root: &Path, path: &str) -> Result<Callbacks, ScriptError> {
    let source = resolve_project_file(root, path, Some("py"))
        .and_then(|file| fs::read_to_string(&file).with_context(|| format!("reading {}", file.display())))
        .map_err(|error| ScriptError { path: path.into(), message: format!("{error:#}"), line: None })?;
    let setup = || -> PyResult<Callbacks> {
        let builtins = PyModule::import(py, "builtins")?;
        let globals = PyDict::new(py);
        globals.set_item("__file__", path)?;
        globals.set_item("__name__", "__vagus_script__")?;
        let compiled = builtins.getattr("compile")?.call1((source, path, "exec"))?;
        builtins.getattr("exec")?.call1((compiled, &globals))?;
        Ok(Callbacks {
            start: callback(&globals, "start", "on_start")?,
            update: callback(&globals, "update", "on_update")?,
        })
    };
    setup().map_err(|error| python_error(py, path, &error))
}

#[cfg(feature = "python")]
fn callback(globals: &Bound<'_, PyDict>, name: &str, alternate: &str) -> PyResult<Option<Py<PyAny>>> {
    let callback = globals.get_item(name)?.or(globals.get_item(alternate)?);
    if let Some(value) = callback {
        if !value.is_callable() {
            return Err(pyo3::exceptions::PyTypeError::new_err(format!("{name} is not callable")));
        }
        return Ok(Some(value.unbind()));
    }
    Ok(None)
}

#[cfg(feature = "python")]
fn invoke(py: Python<'_>, callbacks: &mut Callbacks, entity: &mut Entity, dt: f32) -> PyResult<()> {
    if callbacks.start.is_none() && callbacks.update.is_none() { return Ok(()); }
    let json = PyModule::import(py, "json")?;
    let object = PyModule::import(py, "types")?.getattr("SimpleNamespace")?.call0()?;
    object.setattr("id", entity.id)?;
    object.setattr("name", &entity.name)?;
    object.setattr("position", PyList::new(py, entity.position)?)?;
    object.setattr("rotation", PyList::new(py, entity.rotation)?)?;
    object.setattr("velocity", PyList::new(py, entity.velocity)?)?;
    object.setattr("size", PyList::new(py, entity.size)?)?;
    object.setattr("color", PyList::new(py, entity.color)?)?;
    object.setattr("visible", entity.visible)?;
    object.setattr("gravity", entity.gravity)?;
    let json_error = |error: serde_json::Error| pyo3::exceptions::PyValueError::new_err(error.to_string());
    let props_json = serde_json::to_string(&entity.properties).map_err(json_error)?;
    object.setattr("properties", json.getattr("loads")?.call1((props_json,))?)?;
    if let Some(start) = callbacks.start.take() { start.call1(py, (&object,))?; }
    if let Some(update) = &callbacks.update { update.call1(py, (&object, dt))?; }

    // Convert and validate the complete writeback before touching the Rust entity.
    let numbers = |name: &str| -> PyResult<[f32; 3]> {
        let result: [f32; 3] = object.getattr(name)?.extract()?;
        if !result.iter().all(|n| n.is_finite()) {
            return Err(pyo3::exceptions::PyValueError::new_err(format!("{name} must contain finite numbers")));
        }
        Ok(result)
    };
    let position = numbers("position")?;
    let rotation = numbers("rotation")?;
    let velocity = numbers("velocity")?;
    let size = numbers("size")?;
    let color = object.getattr("color")?.extract()?;
    let visible = object.getattr("visible")?.extract()?;
    let gravity = object.getattr("gravity")?.extract()?;
    let options = PyDict::new(py);
    options.set_item("allow_nan", false)?;
    let properties: String = json.getattr("dumps")?.call((object.getattr("properties")?,), Some(&options))?.extract()?;
    let properties = serde_json::from_str(&properties).map_err(json_error)?;
    entity.position = position;
    entity.rotation = rotation;
    entity.velocity = velocity;
    entity.size = size;
    entity.color = color;
    entity.visible = visible;
    entity.gravity = gravity;
    entity.properties = properties;
    Ok(())
}

#[cfg(feature = "python")]
fn python_error(py: Python<'_>, path: &str, error: &PyErr) -> ScriptError {
    let mut line = error.value(py).getattr("lineno").ok().and_then(|value| value.extract::<usize>().ok());
    if let Some(traceback) = error.traceback(py) {
        let mut frame = traceback.into_any();
        loop {
            let filename = frame.getattr("tb_frame").and_then(|value| value.getattr("f_code")).and_then(|value| value.getattr("co_filename")).and_then(|value| value.extract::<String>());
            if filename.is_ok_and(|filename| filename == path) {
                line = frame.getattr("tb_lineno").ok().and_then(|value| value.extract::<usize>().ok()).or(line);
            }
            match frame.getattr("tb_next") {
                Ok(next) if !next.is_none() => frame = next,
                _ => break,
            }
        }
    }
    ScriptError { path: path.into(), message: error.to_string(), line }
}

pub(crate) fn simulation_error(error: impl std::fmt::Display) -> ScriptError {
    ScriptError { path: "<simulation>".into(), message: error.to_string(), line: None }
}
