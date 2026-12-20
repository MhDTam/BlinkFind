fn main() {
    #[cfg(windows)]
    {
        use std::path::PathBuf;
        use std::process::Command;

        println!("cargo:rerun-if-changed=assets/blinkfind.ico");
        println!("cargo:rerun-if-changed=assets/blinkfind.rc");

        let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let res_path = out_dir.join("blinkfind.res");

        // Locate Windows SDK rc.exe
        let rc_candidates = [
            r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.19041.0\x64\rc.exe",
            r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.22621.0\x64\rc.exe",
            r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\rc.exe",
        ];
        let rc_exe = rc_candidates
            .iter()
            .find(|p| std::path::Path::new(p).exists())
            .copied()
            .unwrap_or("rc.exe");

        let status = Command::new(rc_exe)
            .args([
                "/nologo",
                "/c65001",
                "/fo",
                res_path.to_str().unwrap(),
                "assets/blinkfind.rc",
            ])
            .status();

        if let Ok(s) = status {
            if s.success() && res_path.exists() {
                println!("cargo:rustc-link-arg-bins={}", res_path.display());
            }
        }
    }
}
