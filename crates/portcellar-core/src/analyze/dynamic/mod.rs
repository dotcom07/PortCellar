pub mod matrix;
pub mod minidump;
pub mod trace;
pub mod window;

pub use matrix::{
    default_matrix_cells, run_backend_matrix, run_traced_installation, MatrixCell, MatrixReport,
    TraceRunOptions, TracedRunResult,
};
pub use minidump::{
    parse_minidump_bytes, parse_minidump_file, MinidumpException, MinidumpModule, MinidumpReport,
};
pub use trace::{
    parse_wine_trace_file, parse_wine_trace_text, ChannelCount, ChildProcessEvent, HotLoop,
    LoadedDll, MissingDll, WineException, WineTraceReport,
};
pub use window::{
    find_pids_for_prefix, observe_windows_for_pids, FrameAnalysis, ObservedWindow,
    WindowObservation,
};
