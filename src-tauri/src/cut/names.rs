//! Names for the files of a cut, known before writing any of them.

use super::container::Container;
use super::files::numbered_names;
use super::probe::SourceInfo;
use crate::path_util::shorten_stem;
use crate::rename::sanitize_base_name;
use crate::video::FfmpegTools;
use serde::Serialize;
use std::collections::HashSet;
use std::path::Path;

/// Room for what may follow the name of the video: `_cut (9999).webm`.
pub(super) const NAME_ENDING: usize = 20;

/// Why a file will not have the name that was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NameProblem {
    /// Windows does not allow it.
    Invalid,
    /// Another one of the list has it.
    Repeated,
    /// A file of the folder has it.
    Taken,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChosenName {
    pub wanted: String,
    /// Without the extension.
    pub name: String,
    pub file: String,
    pub problem: Option<NameProblem>,
}

/// The names that `wanted` will end up with in `folder`, or beside the video.
/// Nothing is reserved: if a file appears later, the cut takes another name.
pub fn check_names(
    source: &Path,
    folder: Option<&Path>,
    exact: bool,
    wanted: &[String],
) -> Result<Vec<ChosenName>, String> {
    let info = SourceInfo::read(&FfmpegTools::locate()?, source)?;
    let container = if exact {
        Container::for_encode(&info)
    } else {
        Container::for_copy(&info)
    };
    let folder = folder.or(source.parent()).unwrap_or(Path::new("."));
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    Ok(choose(folder, &stem, container.extension(), wanted))
}

fn choose(folder: &Path, source: &str, extension: &str, wanted: &[String]) -> Vec<ChosenName> {
    let mut used = HashSet::new();
    let mut choose = |(index, wanted): (usize, &String)| {
        let mut name = valid_stem(wanted);
        let mut problem = (name != wanted.trim()).then_some(NameProblem::Invalid);
        if name.is_empty() {
            name = format!("{}_{:02}", shorten_stem(source, NAME_ENDING), index + 1);
        }
        let first = numbered_names(folder, &name, extension).find(|path| {
            // Windows takes both spellings for the same file.
            let is_used = used.contains(&key(path));
            let is_taken = !is_used && path.exists();
            if is_used || is_taken {
                problem = Some(match problem {
                    Some(NameProblem::Taken) => NameProblem::Taken,
                    _ if is_taken => NameProblem::Taken,
                    _ => NameProblem::Repeated,
                });
            }
            !is_used && !is_taken
        });
        if let Some(path) = first {
            used.insert(key(&path));
            name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
        }
        ChosenName {
            wanted: wanted.trim().to_string(),
            file: format!("{name}.{extension}"),
            name,
            problem,
        }
    };
    wanted.iter().enumerate().map(&mut choose).collect()
}

fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// `name` as a file can have it, with room for a number and the extension.
/// Empty if nothing is left of it.
pub(super) fn valid_stem(name: &str) -> String {
    /// Devices, with any extension.
    const RESERVED: [&str; 4] = ["con", "prn", "aux", "nul"];
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = sanitize_base_name(&name);
    let device = name.split('.').next().unwrap_or_default();
    let device = device.trim_end().to_lowercase();
    let is_port = ["com", "lpt"].iter().any(|port| {
        let number = device.strip_prefix(port).unwrap_or_default();
        number.chars().count() == 1 && number.chars().all(|c| "0123456789¹²³".contains(c))
    });
    let name = if is_port || RESERVED.contains(&device.as_str()) {
        format!("_{name}")
    } else {
        name
    };
    let name = shorten_stem(&name, NAME_ENDING);
    name.trim_end_matches(['.', ' ']).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn chosen(folder: &Path, wanted: &[&str]) -> Vec<(String, Option<NameProblem>)> {
        let wanted: Vec<String> = wanted.iter().map(ToString::to_string).collect();
        choose(folder, "match", "mp4", &wanted)
            .into_iter()
            .map(|chosen| {
                assert_eq!(chosen.file, format!("{}.mp4", chosen.name));
                (chosen.name, chosen.problem)
            })
            .collect()
    }

    #[test]
    fn names_never_repeat_nor_land_on_a_file() {
        let dir = tempfile::tempdir().unwrap();
        for file in ["goal.mp4", "goal (2).mp4", "save.jpg"] {
            fs::write(dir.path().join(file), b"mine").unwrap();
        }
        let expected = [
            ("goal (3)", Some(NameProblem::Taken)),
            ("save", None),
            // The same file for Windows.
            ("SAVE (2)", Some(NameProblem::Repeated)),
            ("save (2) (2)", Some(NameProblem::Repeated)),
            ("goal (4)", Some(NameProblem::Taken)),
        ];
        let expected = expected.map(|(name, problem)| (name.to_string(), problem));
        let names = chosen(dir.path(), &["goal", "save", "SAVE", "save (2)", "goal"]);
        assert_eq!(names, expected);
    }

    #[test]
    fn names_that_windows_does_not_allow_are_changed() {
        let dir = tempfile::tempdir().unwrap();
        let long = "a".repeat(300);
        let names = chosen(
            dir.path(),
            &[
                "half 1/2",
                "con",
                "LPT1.old",
                "end. ",
                "tab\there",
                "???",
                &long,
                " goal ",
            ],
        );
        let expected = [
            "half 12",
            "_con",
            "_LPT1.old",
            "end",
            "tabhere",
            "match_06",
            &long[..235],
        ];
        for (index, name) in expected.iter().enumerate() {
            let invalid = Some(NameProblem::Invalid);
            assert_eq!(names[index], (name.to_string(), invalid));
        }
        // Spaces around it are a slip, not a problem.
        assert_eq!(names[7], ("goal".to_string(), None));
    }

    #[test]
    fn a_folder_that_does_not_exist_yet_has_every_name_free() {
        let dir = tempfile::tempdir().unwrap();
        let names = chosen(&dir.path().join("clips"), &["match_01", "match_02"]);
        assert_eq!(names[1], ("match_02".to_string(), None));
    }
}
