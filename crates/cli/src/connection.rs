use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use clap::Args;
use prince_inventory_client::{ClientError, InventoryClient};
use serde::Deserialize;

use crate::error::CliError;

const DEFAULT_URL: &str = "http://127.0.0.1:8080";

/// Where the server is and which token to send, as far as the arguments say.
#[derive(Debug, Default, Args)]
pub struct ConnectionOptions {
    /// Server URL, else PINV_URL, the config file's `url` or http://127.0.0.1:8080
    #[arg(long, global = true)]
    pub url: Option<String>,

    /// File with the bearer token, else PINV_TOKEN or the config file's `token_file`
    #[arg(long, global = true)]
    pub token_file: Option<PathBuf>,
}

/// The server to talk to and the token to send it.
pub struct Connection {
    pub url: String,
    pub token: Option<String>,
    /// The variable or file that set the URL, as errors call it.
    url_source: Option<String>,
}

/// The config file, its `token_file` resolved against its folder.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    url: Option<String>,
    token_file: Option<PathBuf>,
    update_check: Option<bool>,
    /// The file the settings were read from.
    #[serde(skip)]
    path: PathBuf,
}

/// A client for the server that the arguments, the environment and the config file name.
pub fn client(options: &ConnectionOptions) -> Result<InventoryClient, CliError> {
    let env = |name: &str| std::env::var_os(name);
    let connection = resolve(options, env, load_config(env)?)?;
    connect(connection)
}

fn connect(connection: Connection) -> Result<InventoryClient, CliError> {
    InventoryClient::new(connection.url, connection.token).map_err(|error| {
        match (&error, connection.url_source) {
            (ClientError::InvalidBaseUrl(_), Some(source)) => {
                CliError::config(format!("{source}: {error}"))
            }
            _ => error.into(),
        }
    })
}

/// Whether the config file leaves the check for a newer version on. A file that cannot be used
/// turns it off.
pub fn update_check_enabled(env: impl Fn(&str) -> Option<OsString>) -> bool {
    load_config(env).is_ok_and(|config| config.and_then(|c| c.update_check) != Some(false))
}

/// Takes the URL and the token each from the first source that has one. The config file's token
/// belongs to its `url`, and is only used with it.
pub fn resolve(
    options: &ConnectionOptions,
    env: impl Fn(&str) -> Option<OsString>,
    config: Option<Config>,
) -> Result<Connection, CliError> {
    let config = config.unwrap_or_default();
    if config.token_file.is_some() && config.url.is_none() {
        return Err(CliError::config(format!(
            "config file '{}' sets token_file without the url it belongs to",
            config.path.display()
        )));
    }
    let config_file = format!("config file '{}'", config.path.display());
    let (url, url_source, config_token_file) = if let Some(url) = &options.url {
        (url.clone(), None, None)
    } else if let Some(url) = variable(&env, "PINV_URL")? {
        (url, Some("PINV_URL".to_owned()), None)
    } else if let Some(url) = config.url {
        (url, Some(config_file.clone()), config.token_file)
    } else {
        (DEFAULT_URL.to_owned(), None, None)
    };
    let token = if let Some(path) = &options.token_file {
        Some(read_token(
            path,
            &format!("token file '{}'", path.display()),
        )?)
    } else if let Some(token) = variable(&env, "PINV_TOKEN")? {
        Some(checked_token(&token, "PINV_TOKEN")?)
    } else if let Some(token_file) = &config_token_file {
        // The value may be a token put there by mistake, so it is not quoted.
        let source = format!("the token_file set in {config_file}");
        Some(read_token(token_file, &source)?)
    } else {
        None
    };
    Ok(Connection {
        url,
        token,
        url_source,
    })
}

/// The value of an environment variable, trimmed. A blank one counts as unset.
fn variable(
    env: impl Fn(&str) -> Option<OsString>,
    name: &str,
) -> Result<Option<String>, CliError> {
    let Some(value) = env(name) else {
        return Ok(None);
    };
    let value = value
        .into_string()
        .map_err(|_| CliError::config(format!("{name} contains invalid UTF-8")))?;
    Ok(Some(value.trim().to_owned()).filter(|value| !value.is_empty()))
}

/// The token in the file at `path`, which errors call `source`.
fn read_token(path: &Path, source: &str) -> Result<String, CliError> {
    let contents = fs::read_to_string(path)
        .map_err(|error| CliError::config(format!("cannot read {source}: {error}")))?;
    match contents.trim() {
        "" => Err(CliError::config(format!("{source} is empty"))),
        token => checked_token(token, source),
    }
}

fn checked_token(token: &str, source: &str) -> Result<String, CliError> {
    if token.bytes().any(|byte| !byte.is_ascii_graphic()) {
        return Err(CliError::config(format!(
            "{source} must contain a single-line token of visible ASCII characters"
        )));
    }
    Ok(token.to_owned())
}

/// The folder the XDG variable `name` gives, by default `fallback` under `$HOME`.
pub fn xdg_folder(
    env: impl Fn(&str) -> Option<OsString>,
    name: &str,
    fallback: &str,
) -> Option<PathBuf> {
    env(name)
        .map(PathBuf::from)
        // The XDG specification has an empty or relative path ignored.
        .filter(|folder| folder.is_absolute())
        .or_else(|| {
            let home = env("HOME").filter(|home| !home.is_empty())?;
            Some(PathBuf::from(home).join(fallback))
        })
}

/// `$XDG_CONFIG_HOME/pinv/config.toml`, by default under `$HOME/.config`.
fn config_path(env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let folder = xdg_folder(env, "XDG_CONFIG_HOME", ".config")?;
    Some(folder.join("pinv").join("config.toml"))
}

fn load_config(env: impl Fn(&str) -> Option<OsString>) -> Result<Option<Config>, CliError> {
    let Some(path) = config_path(env) else {
        return Ok(None);
    };
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(CliError::config(format!(
                "cannot read config file '{}': {error}",
                path.display()
            )));
        }
    };
    let mut config: Config = toml::from_str(&text).map_err(|error| {
        // The error's own display quotes the line, which may hold a token put there by mistake.
        let start = error.span().map_or(0, |span| span.start);
        let line = 1 + text[..start].matches('\n').count();
        CliError::config(format!(
            "config file '{}', line {line}: {}",
            path.display(),
            error.message()
        ))
    })?;
    config.token_file = config
        .token_file
        .and_then(|token_file| Some(path.parent()?.join(token_file)));
    config.path = path;
    Ok(Some(config))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use tempfile::TempDir;

    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> + Clone + use<> {
        let pairs: Vec<(String, OsString)> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), OsString::from(value)))
            .collect();
        move |name| {
            let found = pairs.iter().find(|(known, _)| known == name);
            found.map(|(_, value)| value.clone())
        }
    }

    fn options(url: Option<&str>, token_file: Option<&Path>) -> ConnectionOptions {
        ConnectionOptions {
            url: url.map(str::to_owned),
            token_file: token_file.map(Path::to_owned),
        }
    }

    fn config(url: Option<&str>, token_file: Option<&Path>) -> Option<Config> {
        Some(Config {
            url: url.map(str::to_owned),
            token_file: token_file.map(Path::to_owned),
            update_check: None,
            path: PathBuf::from("config.toml"),
        })
    }

    /// A file named `name` in `dir` that holds `contents`.
    fn file(dir: &TempDir, name: &str, contents: &str) -> PathBuf {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        path
    }

    fn refused<T>(result: Result<T, CliError>) -> String {
        let error = result.err().expect("an error");
        assert_eq!((error.exit, error.code.as_str()), (2, "config"));
        error.detail
    }

    #[test]
    fn the_url_comes_from_the_first_source_that_has_one() {
        let url = |flag, variable: &str, config| {
            resolve(&options(flag, None), env(&[("PINV_URL", variable)]), config)
                .unwrap()
                .url
        };
        let file = || config(Some("http://file"), None);

        assert_eq!(
            url(Some("http://flag"), "http://env", file()),
            "http://flag"
        );
        assert_eq!(url(None, "http://env", file()), "http://env");
        assert_eq!(url(None, "  ", file()), "http://file");
        assert_eq!(url(None, "", None), "http://127.0.0.1:8080");
        assert_eq!(url(None, "", config(None, None)), "http://127.0.0.1:8080");
    }

    #[test]
    fn the_token_comes_from_the_first_source_that_has_one() {
        let dir = tempfile::tempdir().unwrap();
        let flag = file(&dir, "flag", "  pinv_flag\n");
        let configured = file(&dir, "configured", "pinv_config\n");
        let token = |flag: Option<&Path>, variable: &str, configured: Option<&Path>| {
            let env = env(&[("PINV_TOKEN", variable)]);
            resolve(
                &options(None, flag),
                env,
                config(Some("http://file"), configured),
            )
            .unwrap()
            .token
        };

        let all = token(Some(&flag), "pinv_env", Some(&configured));
        assert_eq!(all.as_deref(), Some("pinv_flag"));
        let env_wins = token(None, "  pinv_env  ", Some(&configured));
        assert_eq!(env_wins.as_deref(), Some("pinv_env"));
        let blank = token(None, "   ", Some(&configured));
        assert_eq!(blank.as_deref(), Some("pinv_config"));
        assert_eq!(token(None, "", None), None);
    }

    #[test]
    fn a_token_that_cannot_be_used_is_refused_without_quoting_it() {
        let dir = tempfile::tempdir().unwrap();
        let none = env(&[]);
        let from_file =
            |path: &Path| refused(resolve(&options(None, Some(path)), none.clone(), None));

        assert!(from_file(&file(&dir, "empty", "  \n")).contains("empty"));
        let two_lines = from_file(&file(&dir, "two", "pinv_abc\nsecond_line\n"));
        assert!(!two_lines.contains("pinv_abc") && !two_lines.contains("second_line"));
        from_file(&dir.path().join("missing"));
        let spaced = env(&[("PINV_TOKEN", "pinv_a pinv_b")]);
        let detail = refused(resolve(&options(None, None), spaced, None));
        assert!(!detail.contains("pinv_a"), "{detail}");
    }

    #[cfg(unix)]
    #[test]
    fn a_variable_that_is_not_unicode_is_refused() {
        use std::os::unix::ffi::OsStringExt;

        for name in ["PINV_URL", "PINV_TOKEN"] {
            let env = |asked: &str| (asked == name).then(|| OsString::from_vec(vec![0xff]));

            let detail = refused(resolve(&options(None, None), env, None));

            assert!(detail.contains(name), "{detail}");
        }
    }

    #[test]
    fn the_config_token_is_not_used_with_another_url() {
        // Reading this file would fail, so it is not even looked at.
        let missing = Path::new("/nonexistent/pinv-token");
        let configured = || config(Some("http://file"), Some(missing));

        for (flag, variable) in [
            (Some("http://other"), ""),
            (None, "http://other"),
            (Some("http://file"), ""),
        ] {
            let env = env(&[("PINV_URL", variable)]);
            let connection = resolve(&options(flag, None), env, configured()).unwrap();

            assert_eq!(connection.token, None, "{flag:?} {variable}");
        }
    }

    #[test]
    fn a_config_token_file_without_url_is_refused() {
        let lone = config(None, Some(Path::new("token")));
        let env = env(&[("PINV_URL", "http://env"), ("PINV_TOKEN", "pinv_env")]);

        let detail = refused(resolve(&options(None, None), env, lone));

        assert!(
            detail.contains("config.toml") && detail.contains("url"),
            "{detail}"
        );
    }

    #[test]
    fn a_config_value_that_cannot_be_used_is_refused_without_quoting_it() {
        let token = "pinv_misplaced";
        let no_env = || env(&[]);

        let as_url = resolve(&options(None, None), no_env(), config(Some(token), None));
        let bad_url = refused(as_url.and_then(connect));
        let as_file = config(Some("http://file"), Some(Path::new(token)));
        let bad_file = refused(resolve(&options(None, None), no_env(), as_file));

        for detail in [bad_url, bad_file] {
            assert!(detail.contains("config.toml"), "{detail}");
            assert!(!detail.contains(token), "{detail}");
        }
        let variable = resolve(&options(None, None), env(&[("PINV_URL", token)]), None);
        let detail = refused(variable.and_then(connect));
        assert!(
            detail.contains("PINV_URL") && !detail.contains(token),
            "{detail}"
        );
        let flag = resolve(&options(Some(token), None), no_env(), None).unwrap();
        let error = connect(flag).unwrap_err();
        assert_eq!(error.code, "validation");
        assert!(!error.detail.contains(token), "{}", error.detail);
    }

    #[test]
    fn the_config_file_is_looked_for_under_xdg_config_home_or_home() {
        let xdg = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        file(&xdg, "pinv/config.toml", "url = 'http://xdg'");
        file(&home, ".config/pinv/config.toml", "url = 'http://home'");
        let url = |xdg_config_home: &str| {
            let env = env(&[
                ("XDG_CONFIG_HOME", xdg_config_home),
                ("HOME", home.path().to_str().unwrap()),
            ]);
            load_config(env).unwrap().and_then(|config| config.url)
        };

        assert_eq!(
            url(xdg.path().to_str().unwrap()).as_deref(),
            Some("http://xdg")
        );
        assert_eq!(url("").as_deref(), Some("http://home"));
        assert_eq!(url("relative").as_deref(), Some("http://home"));
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(url(empty.path().to_str().unwrap()), None);
        assert!(load_config(env(&[])).unwrap().is_none());
    }

    #[test]
    fn a_relative_token_file_is_found_beside_the_config_file() {
        let dir = tempfile::tempdir().unwrap();
        let elsewhere = file(&dir, "elsewhere", "pinv_absolute");
        file(&dir, "pinv/key", "pinv_beside");
        let env = env(&[("XDG_CONFIG_HOME", dir.path().to_str().unwrap())]);
        let token = |token_file: &str| {
            let settings = format!("url = 'http://file'\ntoken_file = '{token_file}'");
            file(&dir, "pinv/config.toml", &settings);
            let config = load_config(env.clone()).unwrap();
            resolve(&options(None, None), env.clone(), config)
                .unwrap()
                .token
        };

        assert_eq!(token("key").as_deref(), Some("pinv_beside"));
        let absolute = token(elsewhere.to_str().unwrap());
        assert_eq!(absolute.as_deref(), Some("pinv_absolute"));
    }

    #[test]
    fn the_config_file_can_turn_the_update_check_off() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(&[("XDG_CONFIG_HOME", dir.path().to_str().unwrap())]);
        let enabled = |settings: &str| {
            file(&dir, "pinv/config.toml", settings);
            update_check_enabled(env.clone())
        };

        assert!(update_check_enabled(env.clone()));
        assert!(enabled(""));
        assert!(enabled("update_check = true"));
        assert!(!enabled("update_check = false"));
        assert!(!enabled("update_check = 'no'"));
    }

    #[test]
    fn an_unknown_setting_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(&[("XDG_CONFIG_HOME", dir.path().to_str().unwrap())]);
        file(
            &dir,
            "pinv/config.toml",
            "url = 'http://a'\ntoken = 'pinv_secret'\n",
        );

        let detail = refused(load_config(env.clone()));

        assert!(
            detail.contains("line 2") && detail.contains("`token`"),
            "{detail}"
        );
        assert!(!detail.contains("pinv_secret"), "{detail}");

        file(&dir, "pinv/config.toml", "url = \n");
        assert!(refused(load_config(env)).contains("config.toml"));
    }

    #[test]
    fn a_config_file_that_cannot_be_read_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("pinv/config.toml")).unwrap();
        let env = env(&[("XDG_CONFIG_HOME", dir.path().to_str().unwrap())]);

        assert!(refused(load_config(env)).contains("config.toml"));
    }
}
