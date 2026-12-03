//! Bundled attribution is loaded only when its About details page is opened.
use std::io::Read;
#[derive(Default)]
pub struct Notices {
    pub text: String,
}
impl Notices {
    pub fn open(&mut self) {
        if !self.text.is_empty() {
            return;
        }
        let Some(root) = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
        else {
            return;
        };
        let mut files = vec![root.join("LICENSE.txt")];
        if let Ok(entries) = std::fs::read_dir(root.join("third-party-notices")) {
            let mut notices: Vec<_> = entries
                .take(1024)
                .filter_map(Result::ok)
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .map(|e| e.path())
                .collect();
            notices.sort();
            files.extend(notices);
        }
        for path in files {
            let mut bytes = Vec::new();
            if std::fs::File::open(&path)
                .and_then(|file| file.take(131073).read_to_end(&mut bytes))
                .is_err()
                || bytes.len() > 131072
            {
                continue;
            }
            if self.text.len() + bytes.len() > 4 * 1024 * 1024 {
                break;
            }
            self.text
                .push_str(&path.file_name().unwrap_or_default().to_string_lossy());
            self.text.push_str("\n\n");
            self.text.push_str(&String::from_utf8_lossy(&bytes));
            self.text.push_str("\n\n");
        }
        if self.text.is_empty() {
            self.text =
                "Bundled license files are missing. Repair the complete installation.".into();
        }
    }
}
