use crate::cleaner::{
    DriveSizeEntry, DuplicateCategory, DuplicateGroup, DuplicateScanResult, FolderSizeEntry,
    LargeFileItem,
};
use crate::clipboard::ClipEntry;
use crate::index::{DirSpan, FileEntry, FileKind, IndexStore, OwnedStoreData};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub struct DemoDataset {
    pub store: Arc<IndexStore>,
    pub drives: Vec<String>,
    pub kind_counts: [usize; FileKind::COUNT],
    pub recent_queries: Vec<String>,
    pub clipboard: Vec<ClipEntry>,
    pub largest_files: Vec<LargeFileItem>,
    pub drive_summaries: Vec<DriveSizeEntry>,
    pub folder_cache: HashMap<String, Vec<FolderSizeEntry>>,
    pub dup_result: DuplicateScanResult,
    pub dup_expanded: HashSet<String>,
}

const GB: u64 = 1024 * 1024 * 1024;
const MB: u64 = 1024 * 1024;
const KB: u64 = 1024;

pub fn build_demo_dataset() -> DemoDataset {
    let mut name_arena = String::new();
    let mut dir_arena = String::new();
    let mut dir_spans = Vec::new();
    let mut dir_map: HashMap<&'static str, u32> = HashMap::new();
    let mut entries = Vec::new();

    let mut intern_dir = |dir: &'static str| -> u32 {
        if let Some(&idx) = dir_map.get(dir) {
            return idx;
        }
        let off = dir_arena.len() as u32;
        dir_arena.push_str(dir);
        let idx = dir_spans.len() as u32;
        dir_spans.push(DirSpan {
            off,
            len: dir.len() as u32,
        });
        dir_map.insert(dir, idx);
        idx
    };

    let now_ts: i64 = 1_766_260_000; // Clean recent timestamp (Dec 2026)
    let sample_rows: &[(&'static str, &'static str, u64, bool, i64)] = &[
        (r"C:\Users\Demo\Documents\Reports", "Quarterly_Report_2026.pdf", 4 * MB + 210 * KB, false, now_ts - 1800),
        (r"C:\Users\Demo\Documents\Reports", "Budget_Forecast_2027.xlsx", 1 * MB + 840 * KB, false, now_ts - 5400),
        (r"C:\Users\Demo\Documents\Notes", "Architecture_Overview.md", 128 * KB, false, now_ts - 9200),
        (r"D:\Media\Studio", "Product_Launch_Demo.mp4", 412 * MB, false, now_ts - 3600),
        (r"D:\Media\Studio", "Studio_Hero_4K.png", 18 * MB + 600 * KB, false, now_ts - 7200),
        (r"D:\Media\Studio", "Brand_Showcase_Teaser.mov", 684 * MB, false, now_ts - 14400),
        (r"D:\Media\Audio", "Podcast_Episode_12.wav", 142 * MB, false, now_ts - 21600),
        (r"D:\Projects\DesignSystem", "Component_Tokens.json", 64 * KB, false, now_ts - 10800),
        (r"D:\Projects\DesignSystem\src", "search_engine.rs", 92 * KB, false, now_ts - 2800),
        (r"D:\Projects\DesignSystem", "Design_System_v3.svg", 2 * MB + 300 * KB, false, now_ts - 16200),
        (r"D:\Projects\WebApp", "Release_Notes_2026.docx", 890 * KB, false, now_ts - 28800),
        (r"E:\Backups\2026", "Workspace_Snapshot_2026.zip", 1 * GB + 240 * MB, false, now_ts - 86400),
        (r"D:\Projects", "DesignSystem", 0, true, now_ts - 3600),
        (r"D:\Media", "Studio", 0, true, now_ts - 7200),
    ];

    for (dir, name, size, is_dir, modified) in sample_rows {
        let dir_idx = intern_dir(dir);
        let name_off = name_arena.len() as u32;
        name_arena.push_str(name);
        let ext = if *is_dir {
            ""
        } else {
            name.rsplit('.').next().unwrap_or("")
        };
        let ext_len = if *is_dir || ext.len() == name.len() {
            0
        } else {
            ext.len().min(255) as u8
        };
        let kind = FileKind::from_ext(ext, *is_dir);
        entries.push(FileEntry {
            name_off,
            name_len: name.len() as u16,
            ext_len,
            flags: FileEntry::pack_flags(*is_dir, kind),
            dir_idx,
            size: *size,
            modified: *modified,
        });
    }

    let store = Arc::new(IndexStore::from_owned(OwnedStoreData {
        entries,
        name_arena,
        dir_arena,
        dir_spans,
    }));

    let kind_counts = [
        18_420, // Folder
        42_150, // Image
        1_280,  // Video
        6_430,  // Audio
        11_290, // Document
        28_410, // Code
        1_460,  // Archive
        194,    // Executable
        520,    // Other
    ];

    let largest_files = vec![
        LargeFileItem {
            path: r"D:\Media\Studio\Documentary_4K_Master.mp4".into(),
            name: "Documentary_4K_Master.mp4".into(),
            dir: r"D:\Media\Studio".into(),
            size: 18 * GB + 420 * MB,
            kind: FileKind::Video,
        },
        LargeFileItem {
            path: r"E:\Backups\2026\Studio_Archive_2026.zip".into(),
            name: "Studio_Archive_2026.zip".into(),
            dir: r"E:\Backups\2026".into(),
            size: 14 * GB + 150 * MB,
            kind: FileKind::Archive,
        },
        LargeFileItem {
            path: r"D:\Projects\SceneDemo\City_Environment.pak".into(),
            name: "City_Environment.pak".into(),
            dir: r"D:\Projects\SceneDemo".into(),
            size: 11 * GB + 800 * MB,
            kind: FileKind::Other,
        },
        LargeFileItem {
            path: r"D:\Media\Audio\Podcast_Season_02_Raw.wav".into(),
            name: "Podcast_Season_02_Raw.wav".into(),
            dir: r"D:\Media\Audio".into(),
            size: 6 * GB + 450 * MB,
            kind: FileKind::Audio,
        },
        LargeFileItem {
            path: r"D:\Datasets\OpenTransit_2026.parquet".into(),
            name: "OpenTransit_2026.parquet".into(),
            dir: r"D:\Datasets".into(),
            size: 4 * GB + 920 * MB,
            kind: FileKind::Other,
        },
        LargeFileItem {
            path: r"E:\Backups\DevEnv\VM_Snapshot_Clean.vhdx".into(),
            name: "VM_Snapshot_Clean.vhdx".into(),
            dir: r"E:\Backups\DevEnv".into(),
            size: 4 * GB + 100 * MB,
            kind: FileKind::Other,
        },
        LargeFileItem {
            path: r"C:\Users\Demo\Downloads\Design_Kit_Pro.zip".into(),
            name: "Design_Kit_Pro.zip".into(),
            dir: r"C:\Users\Demo\Downloads".into(),
            size: 2 * GB + 640 * MB,
            kind: FileKind::Archive,
        },
        LargeFileItem {
            path: r"D:\Media\Studio\Launch_Trailer_Final.mov".into(),
            name: "Launch_Trailer_Final.mov".into(),
            dir: r"D:\Media\Studio".into(),
            size: 1 * GB + 960 * MB,
            kind: FileKind::Video,
        },
    ];

    let drive_summaries = vec![
        DriveSizeEntry {
            drive: r"D:\".into(),
            total_bytes: 348 * GB + 900 * MB,
            file_count: 142_300,
        },
        DriveSizeEntry {
            drive: r"C:\".into(),
            total_bytes: 182 * GB + 400 * MB,
            file_count: 88_600,
        },
        DriveSizeEntry {
            drive: r"E:\".into(),
            total_bytes: 124 * GB + 200 * MB,
            file_count: 26_400,
        },
    ];

    let mut folder_cache = HashMap::new();
    folder_cache.insert(
        r"D:\".to_string(),
        vec![
            FolderSizeEntry {
                path: r"D:\Media\Studio".into(),
                name: "Studio".into(),
                total_bytes: 112 * GB + 400 * MB,
                file_count: 12_480,
            },
            FolderSizeEntry {
                path: r"D:\Projects\SceneDemo".into(),
                name: "SceneDemo".into(),
                total_bytes: 78 * GB + 200 * MB,
                file_count: 24_110,
            },
            FolderSizeEntry {
                path: r"D:\Datasets\OpenMap".into(),
                name: "OpenMap".into(),
                total_bytes: 54 * GB + 600 * MB,
                file_count: 3_240,
            },
            FolderSizeEntry {
                path: r"D:\Projects\WebApps".into(),
                name: "WebApps".into(),
                total_bytes: 39 * GB + 100 * MB,
                file_count: 64_800,
            },
            FolderSizeEntry {
                path: r"D:\Media\Audio".into(),
                name: "Audio".into(),
                total_bytes: 28 * GB + 500 * MB,
                file_count: 4_120,
            },
            FolderSizeEntry {
                path: r"D:\Archives\2026".into(),
                name: "2026".into(),
                total_bytes: 22 * GB + 400 * MB,
                file_count: 1_890,
            },
            FolderSizeEntry {
                path: r"D:\Documents\Reports".into(),
                name: "Reports".into(),
                total_bytes: 13 * GB + 700 * MB,
                file_count: 31_660,
            },
        ],
    );

    let g1 = DuplicateGroup {
        hash_short: "a4f8c219d".into(),
        file_size: 2 * GB + 180 * MB,
        paths: vec![
            r"D:\Media\Studio\4K_Drone_Shot.mp4".into(),
            r"E:\Backups\2026\4K_Drone_Shot.mp4".into(),
            r"C:\Users\Demo\Downloads\4K_Drone_Shot_copy.mp4".into(),
        ],
        category: DuplicateCategory::UserSafe,
    };
    let g2 = DuplicateGroup {
        hash_short: "7b3e0f92a".into(),
        file_size: 840 * MB,
        paths: vec![
            r"D:\Projects\DesignSystem\Brand_Assets_Bundle.zip".into(),
            r"E:\Backups\2026\Brand_Assets_Bundle.zip".into(),
        ],
        category: DuplicateCategory::UserSafe,
    };
    let g3 = DuplicateGroup {
        hash_short: "3d91c4e80".into(),
        file_size: 512 * MB,
        paths: vec![
            r"D:\Projects\WebApps\.cache\sample_dataset.sqlite".into(),
            r"D:\Datasets\OpenMap\sample_dataset.sqlite".into(),
            r"C:\Users\Demo\Downloads\sample_dataset.sqlite".into(),
        ],
        category: DuplicateCategory::DevCache,
    };
    let total_wasted = g1.wasted_bytes() + g2.wasted_bytes() + g3.wasted_bytes();
    let mut dup_expanded = HashSet::new();
    dup_expanded.insert(g1.hash_short.clone());

    let dup_result = DuplicateScanResult {
        groups: vec![g1, g2, g3],
        total_wasted_bytes: total_wasted,
        scanned_candidates: 428,
        progress_done: 428,
        progress_total: 428,
        stage: 3,
        done: true,
        status: "Done".into(),
    };

    let clipboard = vec![
        ClipEntry {
            text: "https://github.com/MhDTam/BlinkFind".into(),
            preview: "https://github.com/MhDTam/BlinkFind".into(),
            timestamp: "10:42".into(),
        },
        ClipEntry {
            text: "type:video size:>100mb".into(),
            preview: "type:video size:>100mb".into(),
            timestamp: "10:18".into(),
        },
        ClipEntry {
            text: "cargo test && cargo build --release".into(),
            preview: "cargo test && cargo build --release".into(),
            timestamp: "09:54".into(),
        },
        ClipEntry {
            text: "Design review meeting — Thursday 10:00".into(),
            preview: "Design review meeting — Thursday 10:00".into(),
            timestamp: "09:20".into(),
        },
        ClipEntry {
            text: "Alt+Space".into(),
            preview: "Alt+Space".into(),
            timestamp: "08:45".into(),
        },
    ];

    DemoDataset {
        store,
        drives: vec![r"C:\".into(), r"D:\".into(), r"E:\".into()],
        kind_counts,
        recent_queries: vec!["quarterly report".into(), "studio hero".into()],
        clipboard,
        largest_files,
        drive_summaries,
        folder_cache,
        dup_result,
        dup_expanded,
    }
}
