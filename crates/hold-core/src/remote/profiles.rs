//! The AWS profiles of « Profil AWS » (spec, S3 form): their names and regions, read in the
//! sections of `%USERPROFILE%\.aws\config` (`[default]`, `[profile name]`) and of
//! `.aws\credentials` (`[name]`). Hold reads no key: the program that signs in reads them
//! itself (choice 3).

use std::path::{Path, PathBuf};

use serde::Serialize;

/// A profile of « Profil AWS », as the form lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AwsProfile {
    /// Its name: `default`, `photos`.
    pub name: String,
    /// The region the SDK takes with it (`region` in its section; the credentials' over the
    /// config's, as the SDK merges them: `aws-runtime`, files read config then credentials),
    /// shown in « Région » (design-ux, 2026-12-28); `None` without one: the S3
    /// session then takes `us-east-1`.
    pub region: Option<String>,
}

/// The profiles in `config` and `credentials` (each may be absent), `default` first, the others
/// in order without case, each once. A `[sso-session …]` or `[services …]` section is not a
/// profile.
pub fn aws_profiles(config: Option<&str>, credentials: Option<&str>) -> Vec<AwsProfile> {
    let mut profiles: Vec<AwsProfile> = Vec::new();
    // (`over`: the credentials' file, whose region the SDK reads over the config's)
    let mut add = |name: &str, region: Option<&str>, over: bool| {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let region = region.map(str::trim).filter(|r| !r.is_empty());
        match profiles.iter_mut().find(|p| p.name == name) {
            Some(p) => {
                if let Some(region) = region
                    && (over || p.region.is_none())
                {
                    p.region = Some(region.to_string());
                }
            }
            None => profiles.push(AwsProfile {
                name: name.to_string(),
                region: region.map(str::to_string),
            }),
        }
    };
    for (header, region) in sections(config.unwrap_or("")) {
        if header == "default" {
            add(header, region, false);
        } else if let Some(name) = header.strip_prefix("profile ") {
            add(name, region, false);
        }
    }
    for (header, region) in sections(credentials.unwrap_or("")) {
        add(header, region, true);
    }
    profiles.sort_by(|a, b| {
        (a.name != "default")
            .cmp(&(b.name != "default"))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    profiles
}

/// The sections of an INI text: each header without its brackets, with its `region`.
fn sections(text: &str) -> Vec<(&str, Option<&str>)> {
    let mut out: Vec<(&str, Option<&str>)> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            out.push((header.trim(), None));
        } else if let Some((key, value)) = line.split_once('=')
            && key.trim() == "region"
            && let Some((_, region)) = out.last_mut()
        {
            *region = Some(value.trim());
        }
    }
    out
}

/// Where the key of a profile is written, as the SDK reads it: the credentials' file over the
/// config's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyPlace {
    /// `aws_access_key_id` in its section of `.aws\credentials`.
    Credentials,
    /// `aws_access_key_id` in its section of `.aws\config`.
    Config,
    /// In neither: SSO, `credential_process`, a role… the profile says where, in the config.
    Elsewhere,
}

/// Where `profile`'s key is, in `config` and `credentials` (each may be absent). Reads the
/// sections' names and whether they have `aws_access_key_id`, never the key.
pub fn key_place(profile: &str, config: Option<&str>, credentials: Option<&str>) -> KeyPlace {
    let has_key = |text: Option<&str>, header: &str| {
        let mut inside = false;
        for line in text.unwrap_or("").lines().map(str::trim) {
            if let Some(h) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let h = h.trim();
                inside =
                    h == header || h.strip_prefix("profile ").map(str::trim) == Some(header.trim());
                continue;
            }
            if inside
                && let Some((key, _)) = line.split_once('=')
                && key.trim() == "aws_access_key_id"
            {
                return true;
            }
        }
        false
    };
    if has_key(credentials, profile) {
        KeyPlace::Credentials
    } else if has_key(config, profile) {
        KeyPlace::Config
    } else {
        KeyPlace::Elsewhere
    }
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
        let profiles = aws_profiles(Some(config), Some(credentials));
        let names: Vec<&str> = profiles.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["default", "Archives", "backup", "photos"]);
        let regions: Vec<Option<&str>> = profiles.iter().map(|p| p.region.as_deref()).collect();
        assert_eq!(
            regions,
            [Some("eu-west-3"), None, None, Some("eu-west-1")],
            "a profile's region, none for one without"
        );
    }

    #[test]
    fn the_credentials_region_comes_over_the_config_s_as_the_sdk_reads_them() {
        let config = "[profile photos]\nregion = eu-west-1\n";
        let credentials = "[photos]\nregion = us-west-2\n[backup]\nregion = ap-south-1\n";
        let profiles = aws_profiles(Some(config), Some(credentials));
        assert_eq!(
            profiles,
            [
                AwsProfile {
                    name: "backup".into(),
                    region: Some("ap-south-1".into()),
                },
                AwsProfile {
                    name: "photos".into(),
                    region: Some("us-west-2".into()),
                },
            ]
        );
    }

    #[test]
    fn no_file_no_profile() {
        assert!(aws_profiles(None, None).is_empty());
        assert!(aws_profiles(Some("region = x\n"), Some("")).is_empty());
    }

    #[test]
    fn a_profile_s_key_is_found_in_credentials_then_config_else_elsewhere() {
        let credentials = "[photos]\naws_access_key_id = AKIAEXEMPLE\n[backup]\nregion = x\n";
        let config = "[profile backup]\naws_access_key_id = AKIAEXEMPLE\n\
                      [profile sso]\nsso_session = exemple\n[default]\nregion = eu-west-3\n";
        let at = |p: &str| key_place(p, Some(config), Some(credentials));
        assert_eq!(at("photos"), KeyPlace::Credentials);
        assert_eq!(
            at("backup"),
            KeyPlace::Config,
            "its section in credentials has no key"
        );
        assert_eq!(at("sso"), KeyPlace::Elsewhere);
        assert_eq!(at("default"), KeyPlace::Elsewhere);
        assert_eq!(key_place("photos", None, None), KeyPlace::Elsewhere);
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
