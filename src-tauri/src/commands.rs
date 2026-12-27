//! Thin commands around `retarget_core::batch`.

use crate::settings;
use retarget_core::batch::{
    self, Entry, Event, Found, Job, OnExisting, Options, Outcome, SourceFile, Target,
};
use retarget_core::retarget::RootMotion;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

type Answer<T = ()> = Result<T, String>;

#[derive(Default)]
pub struct Session {
    pub running: AtomicBool,
    pub cancel: AtomicBool,
    /// The window was closed during a conversion; the app exits once that has stopped.
    pub closing: AtomicBool,
}

#[derive(Serialize)]
pub struct TargetInfo {
    name: String,
    profile: String,
}

#[derive(Serialize)]
pub struct Remembered {
    target: Option<TargetInfo>,
    output: Option<PathBuf>,
    root_motion: RootMotion,
    problem: Option<String>,
}

#[tauri::command(async)]
pub fn load_settings(app: AppHandle) -> Answer<Remembered> {
    let settings = settings::load(&app)?;
    let (mut target, mut problem) = (None, None);
    if let Some(name) = settings.target_name {
        match Target::open(&settings::target_path(&app)?) {
            Ok(found) => {
                let profile = found.profile_name().into();
                target = Some(TargetInfo { name, profile });
            }
            Err(e) => problem = Some(format!("Choose the target again, {name}: {e}")),
        }
    }
    Ok(Remembered {
        target,
        output: settings.output,
        root_motion: settings.root_motion,
        problem,
    })
}

#[tauri::command(async)]
pub fn set_target(app: AppHandle, path: PathBuf) -> Answer<TargetInfo> {
    let target = settings::store_target(&app, &path)?;
    Ok(TargetInfo {
        name: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into(),
        profile: target.profile_name().into(),
    })
}

#[tauri::command(async)]
pub fn set_output(app: AppHandle, path: PathBuf) -> Answer {
    settings::change(&app, |settings| settings.output = Some(path))
}

#[tauri::command(async)]
pub fn set_root_motion(app: AppHandle, mode: RootMotion) -> Answer {
    settings::change(&app, |settings| settings.root_motion = mode)
}

#[tauri::command(async)]
pub fn collect(paths: Vec<PathBuf>, output: Option<PathBuf>) -> Found {
    batch::collect(&paths, output.as_deref())
}

fn plan(app: &AppHandle, files: &[SourceFile], output: &std::path::Path) -> Answer<Vec<Job>> {
    let target = settings::target_path(app)?;
    batch::plan(files, output, &[&target]).map_err(|e| e.to_string())
}

/// For every file, whether its output exists already. Fails when the output folder does
/// not fit the files.
#[tauri::command(async)]
pub fn check(app: AppHandle, files: Vec<SourceFile>, output: PathBuf) -> Answer<Vec<bool>> {
    let jobs = plan(&app, &files, &output)?;
    Ok(jobs.iter().map(|job| job.exists).collect())
}

/// Progress of the file with this index in the list.
#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Progress {
    Started { index: usize },
    Finished { index: usize, outcome: Outcome },
}

/// Clears the running flag however the conversion ends.
struct Running(AppHandle);

impl Drop for Running {
    fn drop(&mut self) {
        let session = self.0.state::<Session>();
        session.running.store(false, Ordering::SeqCst);
        if session.closing.load(Ordering::SeqCst) {
            self.0.exit(0);
        }
    }
}

/// Converts the files at `indices`. The whole list is needed to give every file the same
/// output name when only some are converted again.
#[tauri::command]
pub async fn convert(
    app: AppHandle,
    files: Vec<SourceFile>,
    indices: Vec<usize>,
    output: PathBuf,
    root_motion: RootMotion,
    existing: OnExisting,
    progress: Channel<Progress>,
) -> Answer<Vec<Outcome>> {
    let session = app.state::<Session>();
    if session.running.swap(true, Ordering::SeqCst) {
        return Err("a conversion is already running".into());
    }
    let running = Running(app.clone());
    session.cancel.store(false, Ordering::SeqCst);
    let work = move || {
        let app = &running.0;
        let target = Target::open(&settings::target_path(app)?).map_err(|e| e.to_string())?;
        let planned = plan(app, &files, &output)?;
        let jobs = indices.iter().map(|&i| planned.get(i).cloned());
        let jobs: Option<Vec<Job>> = jobs.collect();
        let jobs = jobs.ok_or("the file list has changed")?;
        let on_event = |event: Event| {
            let message = match event {
                Event::Started(i) => Progress::Started { index: indices[i] },
                Event::Finished(i, outcome) => Progress::Finished {
                    index: indices[i],
                    outcome: outcome.clone(),
                },
            };
            let _ = progress.send(message); // the outcomes are returned as well
        };
        let options = Options {
            root_motion,
            existing,
        };
        let workers = batch::default_workers();
        let cancel = &app.state::<Session>().cancel;
        Ok(batch::run(
            &jobs, &target, options, workers, cancel, &on_event,
        ))
    };
    let result = tauri::async_runtime::spawn_blocking(work).await;
    result.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn cancel(session: State<Session>) {
    session.cancel.store(true, Ordering::SeqCst);
}

#[tauri::command(async)]
pub fn report(entries: Vec<Entry>) -> String {
    batch::report(&entries)
}

#[tauri::command(async)]
pub fn open_output(app: AppHandle) -> Answer {
    let output = settings::load(&app)?.output;
    let output = output.ok_or("no output folder is chosen")?;
    let path = output.to_string_lossy();
    let opened = app.opener().open_path(path, None::<&str>);
    opened.map_err(|e| e.to_string())
}
