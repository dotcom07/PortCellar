use super::trace::{parse_wine_trace_file, WineTraceReport};
use super::window::{find_pids_for_prefix, observe_windows_for_pids, WindowObservation};
use crate::{
    discover_graphics_layers, read_local_d3dmetal, CellarSpace, GraphicsBackend,
    ManagedInstallation, PortCellarError, Result,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceRunOptions {
    pub channels: String,
    pub timeout_seconds: u64,
    pub capture_window: bool,
    pub extra_env: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backend: Option<GraphicsBackend>,
}

impl Default for TraceRunOptions {
    fn default() -> Self {
        Self {
            channels: "err+all,+loaddll,+seh,+process,+winediag".into(),
            timeout_seconds: 25,
            capture_window: false,
            extra_env: BTreeMap::new(),
            backend: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TracedRunResult {
    pub label: String,
    pub backend: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub duration_ms: u64,
    pub trace_log: PathBuf,
    pub trace: WineTraceReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowObservation>,
    pub score: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatrixCell {
    pub label: String,
    pub backend: GraphicsBackend,
    pub msync: bool,
    pub simulate_writecopy: bool,
    pub extra_env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatrixReport {
    pub installation_root: PathBuf,
    pub cells: Vec<TracedRunResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub best_label: Option<String>,
}

pub fn default_matrix_cells(backends: &[GraphicsBackend]) -> Vec<MatrixCell> {
    let mut cells = Vec::new();
    for &backend in backends {
        cells.push(MatrixCell {
            label: format!("{backend:?}-msync1").to_ascii_lowercase(),
            backend,
            msync: true,
            simulate_writecopy: false,
            extra_env: BTreeMap::new(),
        });
    }
    if let Some(&first) = backends.first() {
        cells.push(MatrixCell {
            label: format!("{first:?}-msync0").to_ascii_lowercase(),
            backend: first,
            msync: false,
            simulate_writecopy: false,
            extra_env: BTreeMap::new(),
        });
        cells.push(MatrixCell {
            label: format!("{first:?}-writecopy1").to_ascii_lowercase(),
            backend: first,
            msync: true,
            simulate_writecopy: true,
            extra_env: BTreeMap::new(),
        });
    }
    cells
}

pub fn run_traced_installation(
    installation_root: &Path,
    label: &str,
    options: &TraceRunOptions,
    artifact_dir: &Path,
) -> Result<TracedRunResult> {
    let mut installation = ManagedInstallation::load(installation_root)?;
    if let Some(backend) = options.backend {
        let cellar = CellarSpace::open_default();
        let layers = discover_graphics_layers(&cellar);
        let d3dmetal = read_local_d3dmetal(&cellar).map(|b| b.path);
        installation = installation.set_backend(
            backend,
            layers.dxmt_root.as_deref(),
            layers.dxvk_root.as_deref(),
            d3dmetal.as_deref(),
        )?;
    }
    let _lock = installation.acquire_installation_lock()?;
    installation.ensure_installation_idle()?;
    let plan = installation.launch_plan()?;
    let mut envs = plan.envs.clone();
    envs.insert("WINEDEBUG".into(), options.channels.clone());
    for (k, v) in &options.extra_env {
        envs.insert(k.clone(), v.clone());
    }

    fs::create_dir_all(artifact_dir)?;
    let log_path = artifact_dir.join(format!("trace-{label}.log"));
    let out_file = File::create(&log_path)?;
    let err_file = out_file.try_clone()?;

    let mut cmd = Command::new(&plan.program);
    cmd.args(&plan.args)
        .env_clear()
        .envs(&envs)
        .stdin(Stdio::null())
        .stdout(Stdio::from(out_file))
        .stderr(Stdio::from(err_file));
    if let Some(dir) = &plan.current_dir {
        cmd.current_dir(dir);
    }

    let started = Instant::now();
    let mut child = cmd
        .spawn()
        .map_err(|e| PortCellarError::Message(format!("spawn failed: {e}")))?;
    let timeout = Duration::from_secs(options.timeout_seconds.max(3));
    let mut exit_code = None;
    let mut timed_out = false;
    let mut window = None;
    let prefix_dir = installation.root().join("prefix");

    loop {
        if let Some(status) = child.try_wait()? {
            exit_code = status.code();
            break;
        }
        if started.elapsed() >= timeout {
            timed_out = true;
            if options.capture_window {
                let mut pids = find_pids_for_prefix(&prefix_dir);
                pids.push(child.id() as i32);
                window = Some(observe_windows_for_pids(&pids, Some(artifact_dir), label));
            }
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }

    kill_wineserver(installation.wine_path(), &envs);
    let duration_ms = started.elapsed().as_millis() as u64;
    let search_dirs = vec![
        installation.root().join("stage/game"),
        prefix_dir.join("drive_c"),
    ];
    let trace = parse_wine_trace_file(&log_path, &search_dirs)?;
    let score = score_run(exit_code, timed_out, &trace, window.as_ref());
    let backend_label = format!("{:?}", installation.graphics_backend());

    Ok(TracedRunResult {
        label: label.to_string(),
        backend: backend_label,
        exit_code,
        timed_out,
        duration_ms,
        trace_log: log_path,
        trace,
        window,
        score,
    })
}

pub fn run_backend_matrix(
    installation_root: &Path,
    cells: &[MatrixCell],
    timeout_seconds: u64,
    capture_window: bool,
    artifact_dir: &Path,
) -> Result<MatrixReport> {
    let original = ManagedInstallation::load(installation_root)?;
    let original_backend = original.graphics_backend();
    let cellar = CellarSpace::open_default();
    let layers = discover_graphics_layers(&cellar);
    let d3dmetal = read_local_d3dmetal(&cellar).map(|b| b.path);
    let mut results = Vec::with_capacity(cells.len());

    for cell in cells {
        let mut extra_env = cell.extra_env.clone();
        extra_env.insert(
            "WINEMSYNC".into(),
            if cell.msync { "1" } else { "0" }.into(),
        );
        if cell.simulate_writecopy {
            extra_env.insert("WINE_SIMULATE_WRITECOPY".into(), "1".into());
        }
        let opts = TraceRunOptions {
            channels: "err+all,+loaddll,+seh,+process,+winediag".into(),
            timeout_seconds,
            capture_window,
            extra_env,
            backend: Some(cell.backend),
        };
        results.push(run_traced_installation(
            installation_root,
            &cell.label,
            &opts,
            artifact_dir,
        )?);
    }

    if let Ok(restore) = ManagedInstallation::load(installation_root) {
        let _ = restore.set_backend(
            original_backend,
            layers.dxmt_root.as_deref(),
            layers.dxvk_root.as_deref(),
            d3dmetal.as_deref(),
        );
    }

    let best_label = results
        .iter()
        .max_by_key(|r| r.score)
        .map(|r| r.label.clone());

    Ok(MatrixReport {
        installation_root: installation_root.to_path_buf(),
        cells: results,
        best_label,
    })
}

pub(crate) fn score_run(
    exit_code: Option<i32>,
    timed_out: bool,
    trace: &WineTraceReport,
    window: Option<&WindowObservation>,
) -> i32 {
    let mut score = 0i32;
    if let Some(w) = window {
        if !w.windows.is_empty() {
            score += 40;
        }
        if let Some(frame) = &w.primary_frame {
            match frame.classification.as_str() {
                "rendered-content" => score += 60,
                "solid-color" => score += 10,
                "blank-black" | "blank-white" => score -= 10,
                _ => {}
            }
        }
    }
    if timed_out && trace.exceptions.is_empty() && trace.hot_loops.is_empty() {
        score += 20;
    }
    if exit_code == Some(0) {
        score += 15;
    }
    score -= (trace.missing_dlls.len() as i32) * 25;
    score -= (trace.exceptions.len() as i32) * 30;
    score -= (trace.hot_loops.len() as i32) * 35;
    if trace
        .signals
        .iter()
        .any(|s| s == "vulkan-or-d3d-init-failed")
    {
        score -= 25;
    }
    score
}

fn kill_wineserver(wine: &Path, envs: &BTreeMap<String, String>) {
    if let Some(server) = wine
        .parent()
        .map(|d| d.join("wineserver"))
        .filter(|p| p.is_file())
    {
        let _ = Command::new(server)
            .arg("-k")
            .env_clear()
            .envs(envs)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}
