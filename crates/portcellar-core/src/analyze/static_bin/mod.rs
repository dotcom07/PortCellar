pub mod disasm;
pub mod graph;
pub mod pe_deep;
pub mod strings;

pub use disasm::{
    disassemble_pe_rva, scan_pe_isa_hazards, DisasmLine, DisasmResult, IsaHazardSummary,
};
pub use graph::{analyze_binary_file, analyze_game_directory, BinaryNode, StaticGameReport};
pub use pe_deep::{
    parse_pe_bytes, parse_pe_file, resolve_pdata_function, resolve_rva, ApiHazard, ClrSummary,
    DebugEntry, DeepPeReport, ExportSummary, ImportModule, ManifestSummary, PdataFunction,
    PeCharacteristics, RichEntry, RichHeader, SectionInfo, TlsSummary,
};
pub use strings::{scan_bytes_strings, scan_file_strings, ExtractedStrings};
