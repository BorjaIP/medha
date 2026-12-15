use std::path::Path;

#[must_use]
pub fn line(project_dir: &Path) -> String {
    match crate::taste::read(project_dir).and_then(|taste| taste.bar) {
        Some(bar) => format!("taste: {}\n", bar.text),
        None => "taste: none\n".to_owned(),
    }
}
