use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const OUTPUT: &str = "plugin/main.js";

pub const SOURCE_DIR: &str = "plugin/src";

pub fn sources(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut pieces = Vec::new();
    for entry in fs::read_dir(root.join(SOURCE_DIR))? {
        let path = entry?.path();
        if path.is_file() && path.extension().is_some_and(|ext| ext == "js") {
            pieces.push(path);
        }
    }
    pieces.sort();
    Ok(pieces)
}

pub fn render(root: &Path) -> io::Result<String> {
    let mut bundle = String::new();
    for piece in sources(root)? {
        let text = fs::read_to_string(&piece)?;
        let body = text.trim_end_matches('\n');
        if body.is_empty() {
            continue;
        }
        bundle.push_str(body);
        bundle.push('\n');
    }
    Ok(bundle)
}

pub fn current(root: &Path) -> io::Result<bool> {
    let expected = render(root)?;
    Ok(on_disk(root) == expected)
}

pub fn write(root: &Path) -> io::Result<bool> {
    let expected = render(root)?;
    if on_disk(root) == expected {
        return Ok(false);
    }
    fs::write(root.join(OUTPUT), expected)?;
    Ok(true)
}

fn on_disk(root: &Path) -> String {
    fs::read_to_string(root.join(OUTPUT)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tree(PathBuf);

    impl Tree {
        fn new(tag: &str) -> Tree {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.subsec_nanos())
                .unwrap_or_default();
            let root = std::env::temp_dir()
                .join(format!("medha-bundle-{tag}-{}-{nanos}", std::process::id()));
            fs::create_dir_all(root.join(SOURCE_DIR)).unwrap_or_default();
            Tree(root)
        }

        fn piece(&self, name: &str, body: &str) {
            fs::write(self.0.join(SOURCE_DIR).join(name), body).unwrap_or_default();
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap_or_default();
        }
    }

    #[test]
    fn pieces_come_in_file_name_order_not_creation_order() {
        let tree = Tree::new("order");
        tree.piece("20-render.js", "two\n");
        tree.piece("10-parse.js", "one\n");
        let names: Vec<String> = sources(&tree.0)
            .unwrap_or_default()
            .iter()
            .map(|path| {
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into()
            })
            .collect();
        assert_eq!(names, ["10-parse.js", "20-render.js"]);
        assert_eq!(render(&tree.0).unwrap_or_default(), "one\ntwo\n");
    }

    #[test]
    fn a_piece_without_a_final_newline_still_ends_its_line() {
        let tree = Tree::new("newline");
        tree.piece("10-parse.js", "one");
        assert_eq!(render(&tree.0).unwrap_or_default(), "one\n");
    }

    #[test]
    fn check_compares_bytes_and_write_repairs_them() {
        let tree = Tree::new("check");
        tree.piece("10-parse.js", "one\n");
        assert!(!current(&tree.0).unwrap_or(true));
        assert!(write(&tree.0).unwrap_or(false));
        assert!(current(&tree.0).unwrap_or(false));
        assert!(!write(&tree.0).unwrap_or(true));
        fs::write(tree.0.join(OUTPUT), "hand edit\n").unwrap_or_default();
        assert!(!current(&tree.0).unwrap_or(true));
    }
}
