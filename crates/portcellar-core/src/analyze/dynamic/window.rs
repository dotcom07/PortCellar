use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedWindow {
    pub window_id: u32,
    pub pid: i32,
    pub owner: String,
    pub title: String,
    pub width: i32,
    pub height: i32,
    pub layer: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameAnalysis {
    pub capture_path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub mean_luma: f32,
    pub distinct_buckets: u32,
    pub classification: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WindowObservation {
    pub windows: Vec<ObservedWindow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_frame: Option<FrameAnalysis>,
}

pub fn observe_windows_for_pids(
    pids: &[i32],
    capture_dir: Option<&Path>,
    capture_stem: &str,
) -> WindowObservation {
    let windows = query_cg_windows(pids);
    let primary_frame = capture_dir.and_then(|dir| {
        let target = windows
            .iter()
            .filter(|w| w.layer == 0 && w.width >= 100 && w.height >= 100)
            .max_by_key(|w| (w.width as i64) * (w.height as i64))?;
        let _ = std::fs::create_dir_all(dir);
        let out_path = dir.join(format!("{capture_stem}-{}.png", target.window_id));
        capture_and_classify_window(target.window_id, &out_path)
    });
    WindowObservation {
        windows,
        primary_frame,
    }
}

pub fn find_pids_for_prefix(prefix: &Path) -> Vec<i32> {
    let needle = prefix.to_string_lossy();
    let Ok(out) = Command::new("/bin/ps")
        .args(["-axo", "pid=,command="])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut pids = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let Some((pid_s, cmd)) = trimmed.split_once(' ') else {
            continue;
        };
        if cmd.contains(needle.as_ref()) || cmd.contains("wine") || cmd.contains(".exe") {
            if let Ok(pid) = pid_s.trim().parse::<i32>() {
                pids.push(pid);
            }
        }
    }
    pids
}

fn query_cg_windows(pids: &[i32]) -> Vec<ObservedWindow> {
    if pids.is_empty() {
        return Vec::new();
    }
    let pid_csv = pids
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let swift_src = r#"
import Foundation
import CoreGraphics
let wanted = Set((ProcessInfo.processInfo.environment["PC_PIDS"] ?? "").split(separator: ",").compactMap { Int32($0) })
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
for w in list {
    guard let pid = w[kCGWindowOwnerPID as String] as? Int32, wanted.contains(pid) else { continue }
    let wid = (w[kCGWindowNumber as String] as? NSNumber)?.uint32Value ?? 0
    let layer = (w[kCGWindowLayer as String] as? NSNumber)?.int32Value ?? 0
    let owner = (w[kCGWindowOwnerName as String] as? String ?? "").replacingOccurrences(of: "\t", with: " ")
    let title = (w[kCGWindowName as String] as? String ?? "").replacingOccurrences(of: "\t", with: " ")
    let bounds = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
    let width = Int32((bounds["Width"] as? NSNumber)?.doubleValue ?? 0)
    let height = Int32((bounds["Height"] as? NSNumber)?.doubleValue ?? 0)
    print("\(wid)\t\(pid)\t\(layer)\t\(width)\t\(height)\t\(owner)\t\(title)")
}
"#;
    let Ok(out) = Command::new("/usr/bin/swift")
        .args(["-e", swift_src])
        .env("PC_PIDS", pid_csv)
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let mut windows = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let parts: Vec<&str> = line.splitn(7, '\t').collect();
        if parts.len() < 7 {
            continue;
        }
        if let (Ok(window_id), Ok(pid), Ok(layer), Ok(width), Ok(height)) = (
            parts[0].parse::<u32>(),
            parts[1].parse::<i32>(),
            parts[2].parse::<i32>(),
            parts[3].parse::<i32>(),
            parts[4].parse::<i32>(),
        ) {
            windows.push(ObservedWindow {
                window_id,
                pid,
                owner: parts[5].to_string(),
                title: parts[6].to_string(),
                width,
                height,
                layer,
            });
        }
    }
    windows
}

fn capture_and_classify_window(window_id: u32, path: &Path) -> Option<FrameAnalysis> {
    let status = Command::new("/usr/sbin/screencapture")
        .args(["-x", "-o", "-l", &window_id.to_string()])
        .arg(path)
        .status()
        .ok()?;
    if !status.success() || !path.is_file() {
        return None;
    }
    let swift_src = r#"
import Foundation
import CoreGraphics
import ImageIO
guard let p = ProcessInfo.processInfo.environment["PC_IMG"],
      let src = CGImageSourceCreateWithURL(URL(fileURLWithPath: p) as CFURL, nil),
      let img = CGImageSourceCreateImageAtIndex(src, 0, nil) else { exit(1) }
let w = 32, h = 32
var buf = [UInt8](repeating: 0, count: w * h * 4)
let cs = CGColorSpaceCreateDeviceRGB()
guard let ctx = CGContext(data: &buf, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: cs, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { exit(2) }
ctx.draw(img, in: CGRect(x: 0, y: 0, width: w, height: h))
var sumLuma: Double = 0
var buckets = Set<UInt32>()
for i in stride(from: 0, to: buf.count, by: 4) {
    let r = Double(buf[i]), g = Double(buf[i+1]), b = Double(buf[i+2])
    sumLuma += 0.299 * r + 0.587 * g + 0.114 * b
    let key = (UInt32(buf[i] >> 4) << 8) | (UInt32(buf[i+1] >> 4) << 4) | UInt32(buf[i+2] >> 4)
    buckets.insert(key)
}
let mean = sumLuma / Double(w * h)
print("\(img.width)\t\(img.height)\t\(String(format: "%.2f", mean))\t\(buckets.count)")
"#;
    let out = Command::new("/usr/bin/swift")
        .args(["-e", swift_src])
        .env("PC_IMG", path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let line = String::from_utf8_lossy(&out.stdout);
    let parts: Vec<&str> = line.trim().split('\t').collect();
    if parts.len() < 4 {
        return None;
    }
    let width = parts[0].parse::<u32>().ok()?;
    let height = parts[1].parse::<u32>().ok()?;
    let mean_luma = parts[2].parse::<f32>().ok()?;
    let distinct_buckets = parts[3].parse::<u32>().ok()?;
    let classification = classify_frame(mean_luma, distinct_buckets).to_string();
    Some(FrameAnalysis {
        capture_path: path.to_path_buf(),
        width,
        height,
        mean_luma,
        distinct_buckets,
        classification,
    })
}

pub(crate) fn classify_frame(mean_luma: f32, distinct_buckets: u32) -> &'static str {
    if distinct_buckets <= 3 {
        if mean_luma < 12.0 {
            "blank-black"
        } else if mean_luma > 243.0 {
            "blank-white"
        } else {
            "solid-color"
        }
    } else {
        "rendered-content"
    }
}
