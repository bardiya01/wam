use std::{error::Error, path::PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::TableState;
use ratatui_image::{picker::Picker, protocol::StatefulProtocol};

use crate::{
    cli::Cli,
    command::standardize_url,
    config::{
        AppStatus, BROWSER_PRESETS, Config, Settings, resolve_browser_command, resolve_desktop_dir,
        resolve_icon_dir, save_config,
    },
    files::{
        add_app_entry, regenerate_desktop_files, remove_all_desktop_files, remove_app_entry,
        sync_all_apps, toggle_desktop_file, update_app_entry,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Main,
    Add,
    Edit,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone)]
pub struct StatusMessage {
    pub text: String,
    pub kind: StatusKind,
}

#[derive(Debug, Clone, Default)]
pub struct TextInput {
    pub value: String,
    pub cursor: usize,
}

impl TextInput {
    pub fn from_string(value: impl Into<String>) -> Self {
        let value = value.into();
        let cursor = value.chars().count();
        Self { value, cursor }
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.insert_char(c);
            }
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete(),
            KeyCode::Left => {
                self.cursor = self.cursor.saturating_sub(1);
            }
            KeyCode::Right => {
                let len = self.value.chars().count();
                if self.cursor < len {
                    self.cursor += 1;
                }
            }
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.value.chars().count(),
            _ => {}
        }
    }

    fn byte_index(&self, char_idx: usize) -> usize {
        self.value
            .char_indices()
            .nth(char_idx)
            .map(|(i, _)| i)
            .unwrap_or(self.value.len())
    }

    fn insert_char(&mut self, c: char) {
        let idx = self.byte_index(self.cursor);
        self.value.insert(idx, c);
        self.cursor += 1;
    }

    fn backspace(&mut self) {
        if self.cursor > 0 {
            let end = self.byte_index(self.cursor);
            let start = self.byte_index(self.cursor - 1);
            self.value.replace_range(start..end, "");
            self.cursor -= 1;
        }
    }

    fn delete(&mut self) {
        let len = self.value.chars().count();
        if self.cursor < len {
            let start = self.byte_index(self.cursor);
            let end = self.byte_index(self.cursor + 1);
            self.value.replace_range(start..end, "");
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AddForm {
    pub name: TextInput,
    pub url: TextInput,
    pub focused_field: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct EditForm {
    pub original_name: String,
    pub name: TextInput,
    pub url: TextInput,
    pub status: AppStatus,
    pub focused_field: usize,
    pub error: Option<String>,
}

impl Default for EditForm {
    fn default() -> Self {
        Self {
            original_name: String::new(),
            name: TextInput::default(),
            url: TextInput::default(),
            status: AppStatus::Enabled,
            focused_field: 0,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SettingsForm {
    pub preset_index: usize,
    pub custom_command: TextInput,
    pub desktop_file_dir: TextInput,
    pub icon_file_dir: TextInput,
    pub focused_field: usize,
    pub error: Option<String>,
}

impl SettingsForm {
    pub fn preset_label(&self) -> &str {
        if self.preset_index < BROWSER_PRESETS.len() {
            BROWSER_PRESETS[self.preset_index].0
        } else {
            "custom"
        }
    }
}

pub struct IconPreview {
    pub app_name: String,
    pub state: Option<StatefulProtocol>,
    pub error: Option<String>,
}

pub struct App<'a> {
    pub config: &'a mut Config,
    pub cli: &'a Cli,
    pub screen: Screen,
    pub table_state: TableState,
    pub sorted_apps: Vec<String>,
    pub confirm_delete: Option<String>,
    pub add_form: AddForm,
    pub edit_form: EditForm,
    pub settings_form: SettingsForm,
    pub status: Option<StatusMessage>,
    pub picker: Picker,
    pub preview_cache: Option<IconPreview>,
    pub should_quit: bool,
}

impl<'a> App<'a> {
    pub fn new(config: &'a mut Config, cli: &'a Cli, picker: Picker) -> Self {
        let mut app = Self {
            config,
            cli,
            screen: Screen::Main,
            table_state: TableState::default(),
            sorted_apps: Vec::new(),
            confirm_delete: None,
            add_form: AddForm::default(),
            edit_form: EditForm::default(),
            settings_form: SettingsForm::default(),
            status: None,
            picker,
            preview_cache: None,
            should_quit: false,
        };
        app.refresh_apps(None);
        app
    }

    pub fn refresh_apps(&mut self, select_name: Option<&str>) {
        let previous = select_name
            .map(str::to_string)
            .or_else(|| self.selected_app_name().map(str::to_string));

        let mut names: Vec<String> = self.config.apps.keys().cloned().collect();
        names.sort_by_key(|a| a.to_lowercase());
        self.sorted_apps = names;

        if self.sorted_apps.is_empty() {
            self.table_state.select(None);
        } else if let Some(target) = previous
            && let Some(idx) = self.sorted_apps.iter().position(|n| n == &target)
        {
            self.table_state.select(Some(idx));
        } else {
            let current = self.table_state.selected().unwrap_or(0);
            let clamped = current.min(self.sorted_apps.len() - 1);
            self.table_state.select(Some(clamped));
        }
        self.preview_cache = None;
        self.update_icon_preview();
    }

    pub fn update_icon_preview(&mut self) {
        let Some(name) = self.selected_app_name().map(str::to_string) else {
            self.preview_cache = None;
            return;
        };

        if self
            .preview_cache
            .as_ref()
            .is_some_and(|p| p.app_name == name)
        {
            return;
        }

        let Some(icon_dir) = self.config.settings.icon_file_dir.as_deref() else {
            self.preview_cache = Some(IconPreview {
                app_name: name,
                state: None,
                error: Some("Icon directory not configured".to_string()),
            });
            return;
        };

        let icon_path = icon_dir.join(format!("{name}.png"));
        if !icon_path.exists() {
            self.preview_cache = Some(IconPreview {
                app_name: name,
                state: None,
                error: Some("No icon cached (press 'r' to sync)".to_string()),
            });
            return;
        }

        match image::open(&icon_path) {
            Ok(img) => {
                let protocol = self.picker.new_resize_protocol(img);
                self.preview_cache = Some(IconPreview {
                    app_name: name,
                    state: Some(protocol),
                    error: None,
                });
            }
            Err(e) => {
                self.preview_cache = Some(IconPreview {
                    app_name: name,
                    state: None,
                    error: Some(format!("Failed to load icon: {e}")),
                });
            }
        }
    }

    pub fn selected_app_name(&self) -> Option<&str> {
        let idx = self.table_state.selected()?;
        self.sorted_apps.get(idx).map(String::as_str)
    }

    pub fn set_status(&mut self, text: impl Into<String>, kind: StatusKind) {
        self.status = Some(StatusMessage {
            text: text.into(),
            kind,
        });
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }

        match self.screen {
            Screen::Main => self.handle_main_key(key),
            Screen::Add => self.handle_add_key(key),
            Screen::Edit => self.handle_edit_key(key),
            Screen::Settings => self.handle_settings_key(key),
        }
    }

    fn handle_main_key(&mut self, key: KeyEvent) {
        if let Some(target) = self.confirm_delete.clone() {
            match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                    self.confirm_delete = None;
                    match remove_app_entry(self.config, &target, self.cli) {
                        Ok(()) => {
                            self.refresh_apps(None);
                            self.set_status(format!("Removed '{target}'."), StatusKind::Success);
                        }
                        Err(e) => {
                            self.set_status(
                                format!("Failed to remove '{target}': {e}"),
                                StatusKind::Error,
                            );
                        }
                    }
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    self.confirm_delete = None;
                    self.set_status("Deletion cancelled.", StatusKind::Info);
                }
                _ => {}
            }
            return;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::Char('j') | KeyCode::Down => self.select_next(),
            KeyCode::Char('k') | KeyCode::Up => self.select_prev(),
            KeyCode::Char('g') | KeyCode::Home => {
                if !self.sorted_apps.is_empty() {
                    self.table_state.select(Some(0));
                    self.update_icon_preview();
                }
            }
            KeyCode::Char('G') | KeyCode::End => {
                if !self.sorted_apps.is_empty() {
                    self.table_state.select(Some(self.sorted_apps.len() - 1));
                    self.update_icon_preview();
                }
            }
            KeyCode::Char('a') => self.open_add(),
            KeyCode::Char('e') | KeyCode::Enter => self.open_edit(),
            KeyCode::Char(' ') | KeyCode::Char('t') => self.toggle_selected(),
            KeyCode::Char('d') | KeyCode::Delete => {
                if let Some(name) = self.selected_app_name() {
                    self.confirm_delete = Some(name.to_string());
                } else {
                    self.set_status("No app selected.", StatusKind::Info);
                }
            }
            KeyCode::Char('r') => self.sync_apps(),
            KeyCode::Char('s') => self.open_settings(),
            _ => {}
        }
    }

    fn select_next(&mut self) {
        if self.sorted_apps.is_empty() {
            return;
        }
        let next = match self.table_state.selected() {
            Some(i) => (i + 1) % self.sorted_apps.len(),
            None => 0,
        };
        self.table_state.select(Some(next));
        self.update_icon_preview();
    }

    fn select_prev(&mut self) {
        if self.sorted_apps.is_empty() {
            return;
        }
        let prev = match self.table_state.selected() {
            Some(0) | None => self.sorted_apps.len() - 1,
            Some(i) => i - 1,
        };
        self.table_state.select(Some(prev));
        self.update_icon_preview();
    }

    fn toggle_selected(&mut self) {
        let Some(name) = self.selected_app_name().map(str::to_string) else {
            self.set_status("No app selected.", StatusKind::Info);
            return;
        };

        match toggle_desktop_file(&name, self.config, self.cli) {
            Ok(AppStatus::Enabled) => {
                self.set_status(format!("Enabled '{name}'."), StatusKind::Success);
            }
            Ok(AppStatus::Disabled) => {
                self.set_status(format!("Disabled '{name}'."), StatusKind::Success);
            }
            Err(e) => {
                self.set_status(format!("Failed to toggle '{name}': {e}"), StatusKind::Error);
            }
        }
    }

    fn sync_apps(&mut self) {
        match sync_all_apps(self.config) {
            Ok(warnings) if warnings.is_empty() => {
                self.preview_cache = None;
                self.update_icon_preview();
                self.set_status("Synced all enabled apps.", StatusKind::Success);
            }
            Ok(warnings) => {
                self.preview_cache = None;
                self.update_icon_preview();
                self.set_status(
                    format!("Synced with {} warning(s): {}", warnings.len(), warnings[0]),
                    StatusKind::Info,
                );
            }
            Err(e) => {
                self.set_status(format!("Sync failed: {e}"), StatusKind::Error);
            }
        }
    }

    fn open_add(&mut self) {
        self.add_form = AddForm::default();
        self.screen = Screen::Add;
    }

    fn open_edit(&mut self) {
        let Some(name) = self.selected_app_name().map(str::to_string) else {
            self.set_status("No app selected.", StatusKind::Info);
            return;
        };

        if let Some(app) = self.config.apps.get(&name) {
            self.edit_form = EditForm {
                original_name: name.clone(),
                name: TextInput::from_string(name),
                url: TextInput::from_string(app.url.clone()),
                status: app.status,
                focused_field: 0,
                error: None,
            };
            self.screen = Screen::Edit;
        }
    }

    fn open_settings(&mut self) {
        let browser = self
            .config
            .settings
            .browser
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_lowercase();

        let preset_index = BROWSER_PRESETS
            .iter()
            .position(|(name, _)| *name == browser)
            .unwrap_or(BROWSER_PRESETS.len());

        let custom_command = self
            .config
            .settings
            .custom_command
            .clone()
            .unwrap_or_default();

        let desktop_file_dir = self
            .config
            .settings
            .desktop_file_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();

        let icon_file_dir = self
            .config
            .settings
            .icon_file_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();

        self.settings_form = SettingsForm {
            preset_index,
            custom_command: TextInput::from_string(custom_command),
            desktop_file_dir: TextInput::from_string(desktop_file_dir),
            icon_file_dir: TextInput::from_string(icon_file_dir),
            focused_field: 0,
            error: None,
        };
        self.screen = Screen::Settings;
    }

    fn handle_add_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.screen = Screen::Main;
            }
            KeyCode::Tab | KeyCode::Down | KeyCode::BackTab | KeyCode::Up => {
                self.add_form.focused_field = 1 - self.add_form.focused_field;
            }
            KeyCode::Enter => self.submit_add(),
            _ => {
                self.add_form.error = None;
                match self.add_form.focused_field {
                    0 => self.add_form.name.handle_key(key),
                    1 => self.add_form.url.handle_key(key),
                    _ => {}
                }
            }
        }
    }

    fn submit_add(&mut self) {
        let name = self.add_form.name.value.trim().to_string();
        let raw_url = self.add_form.url.value.trim().to_string();

        if name.is_empty() {
            self.add_form.error = Some("App name cannot be empty.".to_string());
            self.add_form.focused_field = 0;
            return;
        }
        if self.config.apps.contains_key(&name) {
            self.add_form.error = Some(format!("An app named '{name}' already exists."));
            self.add_form.focused_field = 0;
            return;
        }
        if raw_url.is_empty() {
            self.add_form.error = Some("URL cannot be empty.".to_string());
            self.add_form.focused_field = 1;
            return;
        }

        let url = match standardize_url(&raw_url) {
            Ok(parsed) => parsed.to_string(),
            Err(e) => {
                self.add_form.error = Some(format!("Invalid URL: {e}"));
                self.add_form.focused_field = 1;
                return;
            }
        };

        match add_app_entry(self.config, &name, url, AppStatus::Enabled, self.cli) {
            Ok(Some(warning)) => {
                self.refresh_apps(Some(&name));
                self.screen = Screen::Main;
                self.set_status(format!("Added '{name}'. {warning}"), StatusKind::Info);
            }
            Ok(None) => {
                self.refresh_apps(Some(&name));
                self.screen = Screen::Main;
                self.set_status(format!("Added '{name}'."), StatusKind::Success);
            }
            Err(e) => {
                self.add_form.error = Some(format!("Failed to add app: {e}"));
            }
        }
    }

    fn handle_edit_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.screen = Screen::Main;
            }
            KeyCode::Tab | KeyCode::Down => {
                self.edit_form.focused_field = (self.edit_form.focused_field + 1) % 3;
            }
            KeyCode::BackTab | KeyCode::Up => {
                self.edit_form.focused_field = (self.edit_form.focused_field + 2) % 3;
            }
            KeyCode::Enter => self.submit_edit(),
            _ => {
                self.edit_form.error = None;
                match self.edit_form.focused_field {
                    0 => self.edit_form.name.handle_key(key),
                    1 => self.edit_form.url.handle_key(key),
                    2 => {
                        if matches!(
                            key.code,
                            KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right
                        ) {
                            self.edit_form.status = match self.edit_form.status {
                                AppStatus::Enabled => AppStatus::Disabled,
                                AppStatus::Disabled => AppStatus::Enabled,
                            };
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn submit_edit(&mut self) {
        let new_name = self.edit_form.name.value.trim().to_string();
        let raw_url = self.edit_form.url.value.trim().to_string();
        let old_name = self.edit_form.original_name.clone();

        if new_name.is_empty() {
            self.edit_form.error = Some("App name cannot be empty.".to_string());
            self.edit_form.focused_field = 0;
            return;
        }
        if new_name != old_name && self.config.apps.contains_key(&new_name) {
            self.edit_form.error = Some(format!("An app named '{new_name}' already exists."));
            self.edit_form.focused_field = 0;
            return;
        }
        if raw_url.is_empty() {
            self.edit_form.error = Some("URL cannot be empty.".to_string());
            self.edit_form.focused_field = 1;
            return;
        }

        let new_url = match standardize_url(&raw_url) {
            Ok(parsed) => parsed.to_string(),
            Err(e) => {
                self.edit_form.error = Some(format!("Invalid URL: {e}"));
                self.edit_form.focused_field = 1;
                return;
            }
        };

        match update_app_entry(
            self.config,
            &old_name,
            &new_name,
            new_url,
            self.edit_form.status,
            self.cli,
        ) {
            Ok(Some(warning)) => {
                self.refresh_apps(Some(&new_name));
                self.screen = Screen::Main;
                self.set_status(format!("Updated '{new_name}'. {warning}"), StatusKind::Info);
            }
            Ok(None) => {
                self.refresh_apps(Some(&new_name));
                self.screen = Screen::Main;
                self.set_status(format!("Updated '{new_name}'."), StatusKind::Success);
            }
            Err(e) => {
                self.edit_form.error = Some(format!("Failed to update app: {e}"));
            }
        }
    }

    fn handle_settings_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.screen = Screen::Main;
            }
            KeyCode::Tab | KeyCode::Down => {
                self.settings_form.focused_field = (self.settings_form.focused_field + 1) % 4;
            }
            KeyCode::BackTab | KeyCode::Up => {
                self.settings_form.focused_field = (self.settings_form.focused_field + 3) % 4;
            }
            KeyCode::Enter => self.submit_settings(),
            _ => {
                self.settings_form.error = None;
                match self.settings_form.focused_field {
                    0 => {
                        let total = BROWSER_PRESETS.len() + 1;
                        match key.code {
                            KeyCode::Right | KeyCode::Char(' ') => {
                                self.settings_form.preset_index =
                                    (self.settings_form.preset_index + 1) % total;
                                self.sync_preset_command();
                            }
                            KeyCode::Left => {
                                self.settings_form.preset_index =
                                    (self.settings_form.preset_index + total - 1) % total;
                                self.sync_preset_command();
                            }
                            _ => {}
                        }
                    }
                    1 => {
                        self.settings_form.custom_command.handle_key(key);
                        if self.settings_form.preset_index < BROWSER_PRESETS.len()
                            && self.settings_form.custom_command.value
                                != BROWSER_PRESETS[self.settings_form.preset_index].1
                        {
                            self.settings_form.preset_index = BROWSER_PRESETS.len();
                        }
                    }
                    2 => self.settings_form.desktop_file_dir.handle_key(key),
                    3 => self.settings_form.icon_file_dir.handle_key(key),
                    _ => {}
                }
            }
        }
    }

    fn sync_preset_command(&mut self) {
        if let Some((_, cmd)) = BROWSER_PRESETS.get(self.settings_form.preset_index) {
            self.settings_form.custom_command = TextInput::from_string(*cmd);
        }
    }

    fn submit_settings(&mut self) {
        match self.try_save_settings() {
            Ok(updated_count) => {
                self.preview_cache = None;
                self.update_icon_preview();
                self.screen = Screen::Main;
                let msg = if updated_count > 0 {
                    format!("Settings saved (updated {updated_count} .desktop file(s)).")
                } else {
                    "Settings saved.".to_string()
                };
                self.set_status(msg, StatusKind::Success);
            }
            Err(e) => {
                self.settings_form.error = Some(e.to_string());
            }
        }
    }

    fn try_save_settings(&mut self) -> Result<usize, Box<dyn Error>> {
        let browser = if self.settings_form.preset_index < BROWSER_PRESETS.len() {
            Some(
                BROWSER_PRESETS[self.settings_form.preset_index]
                    .0
                    .to_string(),
            )
        } else {
            None
        };

        let custom_cmd_trimmed = self.settings_form.custom_command.value.trim();
        let custom_command = if custom_cmd_trimmed.is_empty() {
            None
        } else {
            Some(custom_cmd_trimmed.to_string())
        };

        let desktop_trimmed = self.settings_form.desktop_file_dir.value.trim();
        let desktop_arg = if desktop_trimmed.is_empty() {
            None
        } else {
            Some(PathBuf::from(desktop_trimmed))
        };

        let icon_trimmed = self.settings_form.icon_file_dir.value.trim();
        let icon_arg = if icon_trimmed.is_empty() {
            None
        } else {
            Some(PathBuf::from(icon_trimmed))
        };

        let mut new_settings = Settings {
            browser,
            custom_command,
            desktop_file_dir: None,
            icon_file_dir: None,
        };

        resolve_browser_command(&mut new_settings)?;
        new_settings.desktop_file_dir = Some(resolve_desktop_dir(desktop_arg.as_ref())?);
        new_settings.icon_file_dir = Some(resolve_icon_dir(icon_arg.as_ref())?);

        let cmd_changed = self.config.settings.custom_command != new_settings.custom_command;
        let desktop_dir_changed =
            self.config.settings.desktop_file_dir != new_settings.desktop_file_dir;
        let icon_dir_changed = self.config.settings.icon_file_dir != new_settings.icon_file_dir;

        if desktop_dir_changed {
            remove_all_desktop_files(self.config)?;
        }

        self.config.settings = new_settings;
        save_config(self.config, self.cli)?;

        let updated_count = if cmd_changed || desktop_dir_changed || icon_dir_changed {
            regenerate_desktop_files(self.config)?
        } else {
            0
        };

        Ok(updated_count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use std::collections::HashMap;

    fn test_config() -> Config {
        let mut apps = HashMap::new();
        apps.insert(
            "Github".to_string(),
            AppConfig {
                url: "https://github.com/".to_string(),
                status: AppStatus::Enabled,
            },
        );
        apps.insert(
            "monkeytype".to_string(),
            AppConfig {
                url: "https://monkeytype.com/".to_string(),
                status: AppStatus::Disabled,
            },
        );

        Config {
            settings: Settings {
                browser: Some("helium".to_string()),
                custom_command: Some(
                    "helium --app={app} --no-first-run --no-default-browser-check".to_string(),
                ),
                desktop_file_dir: Some(PathBuf::from("/tmp/wam-test-desktop")),
                icon_file_dir: Some(PathBuf::from("/tmp/wam-test-icons")),
            },
            apps,
        }
    }

    fn test_cli() -> Cli {
        Cli {
            config: None,
            command: None,
        }
    }

    #[test]
    fn text_input_utf8_editing() {
        let mut input = TextInput::from_string("ab");
        input.handle_key(KeyEvent::from(KeyCode::Left));
        input.handle_key(KeyEvent::from(KeyCode::Char('é')));
        assert_eq!(input.value, "aéb");
        input.handle_key(KeyEvent::from(KeyCode::Backspace));
        assert_eq!(input.value, "ab");
    }

    #[test]
    fn main_navigation_and_screens() {
        let mut config = test_config();
        let cli = test_cli();
        let mut app = App::new(&mut config, &cli, Picker::halfblocks());

        assert_eq!(app.sorted_apps, vec!["Github", "monkeytype"]);
        assert_eq!(app.selected_app_name(), Some("Github"));

        app.handle_key(KeyEvent::from(KeyCode::Char('j')));
        assert_eq!(app.selected_app_name(), Some("monkeytype"));

        app.handle_key(KeyEvent::from(KeyCode::Char('e')));
        assert_eq!(app.screen, Screen::Edit);
        assert_eq!(app.edit_form.original_name, "monkeytype");
        assert_eq!(app.edit_form.status, AppStatus::Disabled);

        app.handle_key(KeyEvent::from(KeyCode::Esc));
        assert_eq!(app.screen, Screen::Main);

        app.handle_key(KeyEvent::from(KeyCode::Char('a')));
        assert_eq!(app.screen, Screen::Add);
        app.handle_key(KeyEvent::from(KeyCode::Enter));
        assert!(app.add_form.error.is_some());

        app.handle_key(KeyEvent::from(KeyCode::Esc));
        app.handle_key(KeyEvent::from(KeyCode::Char('s')));
        assert_eq!(app.screen, Screen::Settings);
        assert_eq!(app.settings_form.preset_label(), "helium");
        app.handle_key(KeyEvent::from(KeyCode::Right));
        assert_eq!(app.settings_form.preset_label(), "chrome");
        assert_eq!(
            app.settings_form.custom_command.value,
            "google-chrome --app={app}"
        );
    }
}
