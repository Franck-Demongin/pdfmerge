use std::path::{Path, PathBuf};

use natord;

use crate::{PageSpec, SourceEntry, SourceError};

/// Type d'une source supportée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Pdf,
    Image,
}

impl SourceKind {
    /// Déduit le type de source depuis l'extension, insensible à la casse.
    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension().and_then(|extension| extension.to_str())?;
        if extension.eq_ignore_ascii_case("pdf") {
            Some(Self::Pdf)
        } else if is_image_extension(extension) {
            Some(Self::Image)
        } else {
            None
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Image => "IMAGE",
        }
    }
}

/// Extensions image supportées en v1.
pub const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp"];

fn is_image_extension(extension: &str) -> bool {
    IMAGE_EXTENSIONS
        .iter()
        .any(|candidate| extension.eq_ignore_ascii_case(candidate))
}

/// Vrai si le chemin possède une extension image supportée.
pub fn is_supported_image(path: &Path) -> bool {
    matches!(SourceKind::from_path(path), Some(SourceKind::Image))
}

/// Développe un chemin source en entrées PDF et images.
///
/// Un fichier supporté devient une seule entrée. Un répertoire est développé en
/// une entrée par fichier supporté, sans récursivité (`read_dir` seulement), en
/// acceptant les extensions sans tenir compte de la casse. Les entrées sont
/// triées par ordre alphabétique naturel.
pub fn expand_input(path: &Path) -> Result<Vec<SourceEntry>, SourceError> {
    if path.is_file() {
        if SourceKind::from_path(path).is_some() {
            return Ok(vec![SourceEntry {
                path: path.to_path_buf(),
                spec: PageSpec::all(),
            }]);
        }
        return Err(SourceError::Unsupported {
            path: path.to_path_buf(),
        });
    }

    if !path.is_dir() {
        return Err(SourceError::ReadFile {
            path: path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "source does not exist or is not a directory",
            ),
        });
    }

    let read_dir = std::fs::read_dir(path).map_err(|source| SourceError::ReadDirectory {
        path: path.to_path_buf(),
        source,
    })?;

    let mut entries = Vec::new();
    for item in read_dir {
        let item = item.map_err(|source| SourceError::ReadDirectory {
            path: path.to_path_buf(),
            source,
        })?;
        let entry_path = item.path();
        let file_type = item
            .file_type()
            .map_err(|source| SourceError::ReadDirectory {
                path: path.to_path_buf(),
                source,
            })?;

        // Les sous-dossiers sont ignorés en v1.
        if !file_type.is_file() {
            continue;
        }
        if SourceKind::from_path(&entry_path).is_none() {
            continue;
        }

        entries.push(SourceEntry {
            path: entry_path,
            spec: PageSpec::all(),
        });
    }

    entries.sort_by(|left, right| {
        natord::compare(
            left.path.to_string_lossy().as_ref(),
            right.path.to_string_lossy().as_ref(),
        )
    });

    Ok(entries)
}

/// Alias conservant le type normalisé attendu à l'extérieur.
pub fn normalize_source_path(path: &Path) -> PathBuf {
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn touch_files(dir: &TempDir, names: &[&str]) {
        for name in names {
            fs::write(dir.path().join(name), b"".as_ref()).expect("test PDF placeholder");
        }
    }

    #[test]
    fn file_input_becomes_one_entry() {
        let temp = TempDir::new().expect("temp dir");
        let file = temp.path().join("example.pdf");
        fs::write(&file, []).expect("create source");

        let entries = expand_input(&file).expect("single source");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, file);
        assert!(entries[0].spec.is_all());
    }

    #[test]
    fn directory_is_expanded_non_recursively_and_sorted_naturally() {
        let temp = TempDir::new().expect("temp dir");
        touch_files(&temp, &["a.pdf", "doc2.pdf", "doc10.pdf", "readme.txt"]);
        fs::create_dir(temp.path().join("nested")).expect("nested directory");
        fs::write(temp.path().join("nested").join("nested.pdf"), []).expect("nested PDF");

        let entries = expand_input(temp.path()).expect("directory source");
        let names: Vec<_> = entries
            .iter()
            .map(|entry| entry.path.file_name().unwrap().to_string_lossy())
            .collect();
        assert_eq!(names, vec!["a.pdf", "doc2.pdf", "doc10.pdf"]);
    }

    #[test]
    fn pdf_extension_is_case_insensitive() {
        let temp = TempDir::new().expect("temp dir");
        fs::write(temp.path().join("SCAN.PDF"), []).expect("uppercase extension");

        let entries = expand_input(temp.path()).expect("directory");
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn image_extensions_are_supported() {
        let temp = TempDir::new().expect("temp dir");
        touch_files(
            &temp,
            &[
                "photo.JPG",
                "scan.jpeg",
                "logo.png",
                "asset.webp",
                "notes.txt",
            ],
        );

        let entries = expand_input(temp.path()).expect("directory");
        let names: Vec<_> = entries
            .iter()
            .map(|entry| entry.path.file_name().unwrap().to_string_lossy())
            .collect();
        assert_eq!(
            names,
            vec!["asset.webp", "logo.png", "photo.JPG", "scan.jpeg"]
        );
    }

    #[test]
    fn source_kind_is_detected_from_extension() {
        assert_eq!(
            SourceKind::from_path(Path::new("a.pdf")),
            Some(SourceKind::Pdf)
        );
        assert_eq!(
            SourceKind::from_path(Path::new("a.WEBP")),
            Some(SourceKind::Image)
        );
        assert_eq!(SourceKind::from_path(Path::new("a.gif")), None);
    }

    #[test]
    fn unsupported_file_is_rejected() {
        let temp = TempDir::new().expect("temp dir");
        let file = temp.path().join("note.txt");
        fs::write(&file, []).expect("file");
        assert!(matches!(
            expand_input(&file),
            Err(SourceError::Unsupported { .. })
        ));
    }

    #[test]
    fn missing_source_is_an_error() {
        let path = std::env::temp_dir().join("this-pdfmerge-source-should-not-exist.pdf");
        assert!(matches!(
            expand_input(&path),
            Err(SourceError::ReadFile { .. })
        ));
    }
}
