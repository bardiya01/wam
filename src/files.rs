use url::Url;

use crate::{
    cli::Cli,
    config::{AppConfig, AppStatus, Config, save_config},
};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

pub fn validate_app_name(name: &str) -> Result<(), Box<dyn Error>> {
    if name.is_empty() {
        return Err("App name cannot be empty.".into());
    }
    if name == "." || name == ".." || name.contains(['/', '\\', '\0', '\r', '\n']) {
        return Err("App name cannot contain path separators or control characters.".into());
    }
    Ok(())
}

pub fn add_app_entry(
    config: &mut Config,
    name: &str,
    url: String,
    status: AppStatus,
    cli: &Cli,
) -> Result<Option<String>, Box<dyn Error>> {
    validate_app_name(name)?;
    config.apps.insert(
        name.to_string(),
        AppConfig {
            url: url.clone(),
            status,
        },
    );

    let warning = get_metadata(config, name, &url)?;

    save_config(config, cli)?;

    Ok(warning)
}

pub fn update_app_entry(
    config: &mut Config,
    old_name: &str,
    new_name: &str,
    new_url: String,
    new_status: AppStatus,
    cli: &Cli,
) -> Result<Option<String>, Box<dyn Error>> {
    validate_app_name(new_name)?;
    let old_app = config
        .apps
        .remove(old_name)
        .ok_or_else(|| format!("App '{old_name}' not found in configuration"))?;

    let url_changed = old_app.url != new_url;
    let name_changed = old_name != new_name;

    if name_changed {
        remove_desktop_file(old_name, config)?;
        if let Some(icon_dir) = config.settings.icon_file_dir.as_deref() {
            let old_icon = icon_dir.join(format!("{old_name}.png"));
            let new_icon = icon_dir.join(format!("{new_name}.png"));
            if old_icon.exists() && !url_changed {
                let _ = fs::rename(old_icon, new_icon);
            } else if old_icon.exists() {
                let _ = fs::remove_file(old_icon);
            }
        }
    }

    config.apps.insert(
        new_name.to_string(),
        AppConfig {
            url: new_url.clone(),
            status: new_status,
        },
    );

    let mut warning = None;
    match new_status {
        AppStatus::Enabled => {
            let icon_missing = config
                .settings
                .icon_file_dir
                .as_deref()
                .is_some_and(|dir| !dir.join(format!("{new_name}.png")).exists());

            if url_changed || icon_missing {
                warning = get_metadata(config, new_name, &new_url)?;
            } else {
                create_desktop_file(new_name, config)?;
            }
        }
        AppStatus::Disabled => {
            remove_desktop_file(new_name, config)?;
        }
    }

    save_config(config, cli)?;
    Ok(warning)
}

pub fn get_metadata(
    config: &Config,
    name: &str,
    url: &str,
) -> Result<Option<String>, Box<dyn Error>> {
    let icon_dir = config
        .settings
        .icon_file_dir
        .as_deref()
        .ok_or("Icon directory is not configured")?;

    let warning = match save_icon(url, name, icon_dir) {
        Ok(_) => None,
        Err(e) => Some(format!(
            "Warning: Could not download icon for {name} ({e}). A default icon will be used. Run 'wam sync' later to try again."
        )),
    };

    create_desktop_file(name, config)?;
    Ok(warning)
}

pub fn sync_all_apps(config: &Config) -> Result<Vec<String>, Box<dyn Error>> {
    let mut warnings = Vec::new();
    for (name, app) in &config.apps {
        if app.status == AppStatus::Enabled
            && let Some(warning) = get_metadata(config, name, &app.url)?
        {
            warnings.push(warning);
        }
    }
    Ok(warnings)
}

pub fn regenerate_desktop_files(config: &Config) -> Result<usize, Box<dyn Error>> {
    let mut count = 0;
    for (name, app) in &config.apps {
        if app.status == AppStatus::Enabled {
            create_desktop_file(name, config)?;
            count += 1;
        }
    }
    Ok(count)
}

pub fn remove_all_desktop_files(config: &Config) -> Result<(), Box<dyn Error>> {
    for name in config.apps.keys() {
        remove_desktop_file(name, config)?;
    }
    Ok(())
}

pub fn remove_app_entry(
    config: &mut Config,
    name: &String,
    cli: &Cli,
) -> Result<(), Box<dyn Error>> {
    config.apps.remove(name);

    remove_desktop_file(name, config)?;

    save_config(config, cli)?;

    Ok(())
}

fn save_icon(target_url: &str, name: &str, icon_dir: &Path) -> Result<PathBuf, Box<dyn Error>> {
    // 1. Ensure target directory exists
    fs::create_dir_all(icon_dir)?;

    // 2. Extract domain from the URL
    let parsed = Url::parse(target_url)?;
    let domain = parsed.host_str().ok_or("Invalid domain in URL")?;

    // 3. Fetch icon bytes
    let icon_endpoint = format!("https://www.google.com/s2/favicons?domain={domain}&sz=128");
    let image_bytes = reqwest::blocking::get(&icon_endpoint)?.bytes()?;

    // 4. Save to destination path: icon_dir / <name>.png
    let output_path = icon_dir.join(format!("{name}.png"));
    fs::write(&output_path, image_bytes)?;

    Ok(output_path)
}

pub fn toggle_desktop_file(
    name: &str,
    config: &mut Config,
    cli: &Cli,
) -> Result<AppStatus, Box<dyn Error>> {
    let new_status = match config.apps[name].status {
        AppStatus::Enabled => {
            remove_desktop_file(name, config)?;
            AppStatus::Disabled
        }
        AppStatus::Disabled => {
            create_desktop_file(name, config)?;
            AppStatus::Enabled
        }
    };

    if let Some(app) = config.apps.get_mut(name) {
        app.status = new_status;
    }

    save_config(config, cli)?;

    Ok(new_status)
}

fn remove_desktop_file(name: &str, config: &Config) -> Result<(), Box<dyn Error>> {
    let desktop_dir = config
        .settings
        .desktop_file_dir
        .as_deref()
        .ok_or("Desktop directory is not configured")?;

    let desktop_file_path = desktop_dir.join(format!("{name}.desktop"));

    if desktop_file_path.as_path().exists() {
        fs::remove_file(desktop_file_path)?;
    }

    Ok(())
}

fn create_desktop_file(name: &str, config: &Config) -> Result<(), Box<dyn Error>> {
    let app = config
        .apps
        .get(name)
        .ok_or_else(|| format!("App '{name}' not found in configuration"))?;

    let icon_dir = config
        .settings
        .icon_file_dir
        .as_deref()
        .ok_or("Icon directory is not configured")?;

    let desktop_dir = config
        .settings
        .desktop_file_dir
        .as_deref()
        .ok_or("Desktop directory is not configured")?;

    let command_template = config
        .settings
        .custom_command
        .as_deref()
        .ok_or("No browser command template configured")?;

    // Replace {app} placeholder with target URL
    let exec = command_template.replace("{app}", &app.url);
    let icon_path = icon_dir.join(format!("{name}.png"));
    let desktop_file_path = desktop_dir.join(format!("{name}.desktop"));

    let icon_value = if icon_path.exists() {
        icon_path.display().to_string()
    } else {
        "web-browser".to_string()
    };

    let content = format!(
        "[Desktop Entry]
Version=1.0
Name={name}
Exec={exec}
Icon={icon_value}
Terminal=false
Type=Application
Categories=Network;WebBrowser;
"
    );

    fs::write(&desktop_file_path, content)?;
    Ok(())
}
