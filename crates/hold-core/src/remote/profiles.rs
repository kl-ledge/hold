//! The AWS profiles of « Profil AWS » (spec, S3 form): their names only, read in the sections
//! of `%USERPROFILE%\.aws\config` (`[default]`, `[profile name]`) and of `.aws\credentials`
//! (`[name]`). Hold reads no key: the program that signs in reads them itself (choice 3).

use std::path::{Path, PathBuf};

/// The names of the profiles in `config` and `credentials` (each may be absent), `default`
/// first, the others in order without case, each once. A `[sso-session …]` or `[services …]`
/// section is not a profile.
pub fn aws_profiles(config: Option<&str>, credentials: Option<&str>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        let name = name.trim();
        if !name.is_empty() && !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    };
    for header in sections(config.unwrap_or("")) {
        if header == "default" {
            add(header);
        } else if let Some(name) = header.strip_prefix("profile ") {
            add(name);
        }
    }
    for header in sections(credentials.unwrap_or("")) {
        add(header);
    }
    names.sort_by(|a, b| {
        (a != "default")
            .cmp(&(b != "default"))
            .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
    });
    names
}

/// The headers of an INI text's sections, without their brackets.
fn sections(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter_map(|line| {
        let line = line.trim();
        line.strip_prefix('[')?.strip_suffix(']').map(str::trim)
    })
}

/// Where the AWS files are: `AWS_CONFIG_FILE` and `AWS_SHARED_CREDENTIALS_FILE` when set, as
/// the SDK reads them, else `.aws\config` and `.aws\credentials` under `home`.
pub fn aws_files(
    home: Option<&Path>,
    var: impl Fn(&str) -> Option<String>,
) -> (Option<PathBuf>, Option<PathBuf>) {
    let at = |key: &str, file: &str| {
        (var(key).filter(|v| !v.is_empty()).map(PathBuf::from))
            .or_else(|| home.map(|h| h.join(".aws").join(file)))
    };
    (
        at("AWS_CONFIG_FILE", "config"),
        at("AWS_SHARED_CREDENTIALS_FILE", "credentials"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profiles_of_both_files_are_named_once_default_first() {
        let config = "[default]\nregion = eu-west-3\n\n[profile photos]\nregion = eu-west-1\n\
                      [sso-session societe]\nsso_region = eu-west-1\n[ profile Archives ]\n";
        let credentials = "[photos]\naws_access_key_id = AKIAEXEMPLE\n[backup]\n[default]\n";
        assert_eq!(
            aws_profiles(Some(config), Some(credentials)),
            ["default", "Archives", "backup", "photos"]
        );
    }

    #[test]
    fn no_file_no_profile() {
        assert!(aws_profiles(None, None).is_empty());
        assert!(aws_profiles(Some("region = x\n"), Some("")).is_empty());
    }

    #[test]
    fn the_files_follow_the_sdk_s_variables_else_the_home() {
        let home = Path::new("/home/alice");
        let (config, credentials) = aws_files(Some(home), |k| {
            (k == "AWS_CONFIG_FILE").then(|| "/srv/aws/config".to_string())
        });
        assert_eq!(config, Some(PathBuf::from("/srv/aws/config")));
        assert_eq!(credentials, Some(home.join(".aws").join("credentials")));
        assert_eq!(aws_files(None, |_| None), (None, None));
    }
}
