use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path as FsPath, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui;
use serde_json::Value;

struct ScanUi {
    worker_exe: String,
    root: String,
    output_base: String,
    output_dir: Option<PathBuf>,
    child: Option<Child>,
    status: String,
    progress: Option<Value>,
    metrics: Option<Value>,
    error: Option<String>,
}

impl Default for ScanUi {
    fn default() -> Self {
        let experiment_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap_or(FsPath::new("."))
            .to_path_buf();
        Self {
            worker_exe: experiment_dir
                .join("target")
                .join("release")
                .join("fclones-core-json-progress.exe")
                .display()
                .to_string(),
            root: "C:\\".to_owned(),
            output_base: experiment_dir.join("runs").display().to_string(),
            output_dir: None,
            child: None,
            status: "Idle".to_owned(),
            progress: None,
            metrics: None,
            error: None,
        }
    }
}

impl ScanUi {
    fn start_scan(&mut self) {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let output_dir = PathBuf::from(&self.output_base).join(format!("ui-run-{timestamp}"));
        let child = Command::new(&self.worker_exe)
            .arg("--root")
            .arg(&self.root)
            .arg("--output-dir")
            .arg(&output_dir)
            .arg("--sample-interval-ms")
            .arg("1000")
            .arg("--hash-fn")
            .arg("blake3")
            .arg("--min")
            .arg("0")
            .arg("--hidden")
            .arg("--no-ignore")
            .arg("--match-links")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(child) => {
                self.child = Some(child);
                self.output_dir = Some(output_dir);
                self.progress = None;
                self.metrics = None;
                self.error = None;
                self.status = "Scanning".to_owned();
            }
            Err(error) => {
                self.error = Some(format!("Could not start the wrapper: {error}"));
                self.status = "Start failed".to_owned();
            }
        }
    }

    fn cancel_scan(&mut self) {
        if let Some(mut child) = self.child.take() {
            match child.kill() {
                Ok(()) => {
                    let _ = child.wait();
                    self.status = "Cancelled (read-only worker stopped)".to_owned();
                }
                Err(error) => {
                    self.error = Some(format!("Could not stop worker: {error}"));
                    self.status = "Cancel failed".to_owned();
                }
            }
        }
    }

    fn refresh_files(&mut self) {
        let Some(dir) = &self.output_dir else { return };
        self.progress = last_event(&dir.join("progress.jsonl"), "progress");
        self.metrics = last_event(&dir.join("metrics.jsonl"), "metrics");

        let Some(child) = &mut self.child else { return };
        match child.try_wait() {
            Ok(Some(code)) => {
                self.status = if code.success() {
                    "Completed".to_owned()
                } else {
                    format!("Stopped (exit {})", code.code().map_or_else(|| "unknown".to_owned(), |v| v.to_string()))
                };
                self.child = None;
            }
            Ok(None) => {}
            Err(error) => {
                self.error = Some(format!("Could not read worker status: {error}"));
                self.status = "Status unavailable".to_owned();
                self.child = None;
            }
        }
    }

    fn show_progress(&self, ui: &mut egui::Ui) {
        let Some(progress) = &self.progress else {
            ui.add(egui::ProgressBar::new(0.0).animate(true).text("Waiting for scan progress"));
            return;
        };
        let stage = progress.get("stage").and_then(Value::as_str).unwrap_or("Working");
        let label = progress.get("label").and_then(Value::as_str).unwrap_or("");
        let percent = progress.get("stage_percent").and_then(Value::as_u64);
        if let Some(percent) = percent {
            let eta = progress.get("stage_eta_seconds").and_then(Value::as_u64)
                .map(|s| format!(" · stage ETA {}s", s)).unwrap_or_default();
            ui.add(egui::ProgressBar::new(percent as f32 / 100.0)
                .text(format!("{}% · {}{}", percent, stage, eta)));
        } else {
            ui.add(egui::ProgressBar::new(0.0).animate(true).text(format!("{} · {}", stage, label)));
        }
        ui.label(label);
        ui.label("ETA is for the current FClones stage only. Whole-scan ETA is not estimated.");
    }

    fn show_metrics(&self, ui: &mut egui::Ui) {
        let Some(metrics) = &self.metrics else {
            ui.label("Resource samples will appear after the first one-second interval.");
            return;
        };
        let number = |key: &str| metrics.get(key).filter(|v| !v.is_null()).map(|v| v.to_string()).unwrap_or_else(|| "—".to_owned());
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("Process CPU: {}%", number("process_cpu_percent")));
            ui.label(format!("Process CPU / machine: {}%", number("process_cpu_percent_of_machine")));
            ui.label(format!("Working set: {} MiB", mib(metrics.get("process_working_set_bytes"))));
            ui.label(format!("Virtual memory: {} MiB", mib(metrics.get("process_virtual_bytes"))));
            ui.label(format!("System CPU: {}%", number("system_cpu_percent")));
            ui.label(format!("System memory: {} / {} MiB", mib(metrics.get("system_memory_used_bytes")), mib(metrics.get("system_memory_total_bytes"))));
            ui.label(format!("I/O read total: {} MiB", mib(metrics.get("process_io_read_bytes_total"))));
            ui.label(format!("I/O write total: {} MiB", mib(metrics.get("process_io_write_bytes_total"))));
        });
        ui.small("Windows process I/O counters are OS-reported byte counts; cached reads may not correspond to physical disk activity.");
    }
}

impl eframe::App for ScanUi {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.child.is_some() {
            self.refresh_files();
        }

        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("FClones scan experiment");
            ui.label("Separate read-only UI · no connection to the Dedup main application");
            ui.separator();

            ui.add_enabled(self.child.is_none(), egui::TextEdit::singleline(&mut self.worker_exe).hint_text("Wrapper executable"));
            ui.horizontal(|ui| {
                ui.label("Root");
                ui.add_enabled(self.child.is_none(), egui::TextEdit::singleline(&mut self.root).desired_width(540.0));
            });
            ui.horizontal(|ui| {
                ui.label("Output folder");
                ui.add_enabled(self.child.is_none(), egui::TextEdit::singleline(&mut self.output_base).desired_width(460.0));
            });

            ui.horizontal(|ui| {
                if ui.add_enabled(self.child.is_none(), egui::Button::new("Start scan")).clicked() {
                    self.start_scan();
                }
                if ui.add_enabled(self.child.is_some(), egui::Button::new("Cancel scan")).clicked() {
                    self.cancel_scan();
                }
                ui.label(format!("Status: {}", self.status));
            });

            if let Some(dir) = &self.output_dir {
                ui.small(format!("Run output: {}", dir.display()));
            }
            if let Some(error) = &self.error {
                ui.colored_label(egui::Color32::LIGHT_RED, error);
            }

            ui.separator();
            ui.heading("Progress");
            self.show_progress(ui);
            ui.separator();
            ui.heading("Resource metrics");
            self.show_metrics(ui);
        });

        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }
}

fn last_event(path: &FsPath, wanted: &str) -> Option<Value> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(64 * 1024);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|event| event.get("event").and_then(Value::as_str) == Some(wanted))
        .last()
}

fn mib(value: Option<&Value>) -> String {
    value.and_then(Value::as_u64)
        .map(|bytes| format!("{:.1}", bytes as f64 / (1024.0 * 1024.0)))
        .unwrap_or_else(|| "—".to_owned())
}

fn main() -> eframe::Result {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([900.0, 620.0]),
        ..Default::default()
    };
    eframe::run_native(
        "FClones scan experiment",
        native_options,
        Box::new(|_creation_context| Ok(Box::<ScanUi>::default())),
    )
}
