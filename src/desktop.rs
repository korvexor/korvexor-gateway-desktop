use crate::configuration::{
    apply_codex, atomic_write, checked_path, claude_profile, codex_is_configured, restore_codex,
};
use crate::gateway::{GATEWAY_ROOT, Protocol, choose_model, validate_key};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
mod credentials;
#[cfg(all(feature = "live", target_os = "macos", not(debug_assertions)))]
#[path = "desktop/macos.rs"]
mod platform;
#[cfg(all(feature = "live", windows, not(debug_assertions)))]
#[path = "desktop/windows.rs"]
mod platform;
#[cfg(all(feature = "live", windows, not(debug_assertions)))]
mod windows_policy;

const CLAUDE_PROFILE: &str = "Korvexor-Claude-3P.json";

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Client {
    Codex,
    Claude,
}

impl Client {
    pub fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
        }
    }

    pub fn download(self) -> &'static str {
        match self {
            Self::Codex => "https://chatgpt.com/download/",
            Self::Claude => "https://claude.com/download",
        }
    }

    fn protocol(self) -> Protocol {
        match self {
            Self::Codex => Protocol::Responses,
            Self::Claude => Protocol::Messages,
        }
    }
}

#[derive(Serialize)]
pub struct Action {
    pub state: &'static str,
    pub message: String,
    pub profile_path: Option<String>,
}

#[derive(Serialize)]
pub struct ClientState {
    pub client: Client,
    pub installed: bool,
    pub configured: bool,
    pub automatic: bool,
    pub profile_path: Option<String>,
    pub error: Option<String>,
}

#[derive(Serialize)]
pub struct Status {
    pub sandbox: bool,
    pub clients: Vec<ClientState>,
}

enum Location {
    Sandbox(tempfile::TempDir),
    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    Live {
        home: PathBuf,
        data: PathBuf,
    },
}

pub struct Desktop {
    location: Location,
    helper: PathBuf,
}

impl Desktop {
    pub fn sandbox() -> Result<Self, String> {
        let dir = tempfile::Builder::new()
            .prefix("korvexor-desktop-test-")
            .tempdir()
            .map_err(|_| "无法创建隔离开发目录")?;
        let helper = dir.path().join("credential-helper");
        Ok(Self {
            location: Location::Sandbox(dir),
            helper,
        })
    }

    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    pub fn installed(home: PathBuf, data: PathBuf, helper: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&data).map_err(|_| "无法创建应用数据目录")?;
        Ok(Self {
            location: Location::Live { home, data },
            helper,
        })
    }

    pub fn status(&self) -> Status {
        let clients = [Client::Codex, Client::Claude]
            .into_iter()
            .map(|client| {
                let installed = self.require_installed(client).is_ok();
                let mut state = ClientState {
                    client,
                    installed,
                    configured: false,
                    automatic: matches!(client, Client::Codex),
                    profile_path: None,
                    error: None,
                };
                let result = match client {
                    Client::Codex => self.codex_directory(false).and_then(|path| {
                        if path.exists() {
                            state.configured = codex_is_configured(&path)?;
                        }
                        Ok(())
                    }),
                    Client::Claude => self.claude_status(&mut state),
                };
                state.error = result.err();
                state
            })
            .collect();
        Status {
            sandbox: self.is_sandbox(),
            clients,
        }
    }

    pub fn apply(&mut self, client: Client, key: &str) -> Result<Action, String> {
        let key = key.trim();
        validate_key(key)?;
        self.require_installed(client)?;
        let model = self.probe(client, key)?;
        match client {
            Client::Codex => {
                let config = self.codex_directory(true)?;
                self.with_key(client, key, || {
                    apply_codex(&config, GATEWAY_ROOT, &model, &self.helper)
                })?;
                Ok(self.after_restart(client, "Codex 配置已应用"))
            }
            Client::Claude => {
                #[cfg(all(feature = "live", windows, not(debug_assertions)))]
                if let Location::Live { ref data, .. } = self.location {
                    self.with_key(client, key, || windows_policy::apply(data, &self.helper))?;
                    return Ok(self.after_restart(client, "Claude Desktop 配置已应用"));
                }
                let path = self.profile_path()?;
                let profile = claude_profile(GATEWAY_ROOT, &self.helper);
                self.with_key(client, key, || atomic_write(&path, profile.as_bytes()))?;
                Ok(Action {
                    state: "import",
                    message: format!(
                        "已检查模型 {model}。请在 Claude Desktop 导入配置，并选择「应用更改」与「保存并重启」。"
                    ),
                    profile_path: Some(path.to_string_lossy().into_owned()),
                })
            }
        }
    }

    pub fn restart(&self, client: Client) -> Action {
        self.after_restart(client, "客户端")
    }

    pub fn restore(&mut self, client: Client) -> Result<Action, String> {
        match client {
            Client::Codex => {
                let dir = self.codex_directory(false)?;
                if dir.exists() {
                    restore_codex(&dir)?;
                }
                self.set_key(client, None)?;
                let action = self.after_restart(client, "Codex 原配置已恢复");
                Ok(Action {
                    state: if action.state == "restart_pending" {
                        action.state
                    } else {
                        "restored"
                    },
                    ..action
                })
            }
            Client::Claude => {
                #[cfg(all(feature = "live", windows, not(debug_assertions)))]
                if let Location::Live { ref data, .. } = self.location {
                    windows_policy::restore(data)?;
                    self.set_key(client, None)?;
                    return Ok(self.after_restart(client, "Claude Desktop 原配置已恢复"));
                }
                let path = self.profile_path()?;
                if path.exists() {
                    fs::remove_file(path).map_err(|_| "无法移除 Claude 导入文件")?;
                }
                self.set_key(client, None)?;
                Ok(Action {
                    state: "restored",
                    message: "已移除工具生成的 Claude 导入文件和对应凭据。".into(),
                    profile_path: None,
                })
            }
        }
    }

    fn is_sandbox(&self) -> bool {
        matches!(self.location, Location::Sandbox(_))
    }

    fn claude_status(&self, state: &mut ClientState) -> Result<(), String> {
        #[cfg(all(feature = "live", windows, not(debug_assertions)))]
        if let Location::Live { ref data, .. } = self.location {
            state.automatic = true;
            state.configured = windows_policy::is_configured(data)?;
            return Ok(());
        }
        let path = self.profile_path()?;
        if path.is_file() {
            state.profile_path = Some(path.to_string_lossy().into_owned());
        }
        Ok(())
    }

    fn profile_path(&self) -> Result<PathBuf, String> {
        let directory = match &self.location {
            Location::Sandbox(dir) => dir.path(),
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { data, .. } => data.as_path(),
        };
        checked_path(directory, CLAUDE_PROFILE)
    }

    fn codex_directory(&self, create: bool) -> Result<PathBuf, String> {
        let path = match &self.location {
            Location::Sandbox(dir) => dir.path().join("codex"),
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { home, .. } => home.join(".codex"),
        };
        if create && !path.exists() {
            fs::create_dir(&path).map_err(|_| "无法创建 Codex 配置目录")?;
        }
        Ok(path)
    }

    fn require_installed(&self, _client: Client) -> Result<(), String> {
        match &self.location {
            Location::Sandbox(_) => Ok(()),
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { home, .. } => platform::detect(home, _client),
        }
    }

    fn probe(&self, client: Client, _key: &str) -> Result<String, String> {
        match &self.location {
            Location::Sandbox(_) => {
                choose_model(client.protocol(), &["gpt-5.4", "claude-sonnet-4-6"])
            }
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { .. } => crate::gateway::probe(client.protocol(), _key),
        }
    }

    fn after_restart(&self, _client: Client, message: &str) -> Action {
        match &self.location {
            Location::Sandbox(_) => Action {
                state: "simulated",
                message: format!("{message}。已模拟重启。"),
                profile_path: None,
            },
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { home, .. } => match platform::reopen(home, _client) {
                Ok(()) => Action {
                    state: "restarted",
                    message: format!("{message}，已发起重新打开。请在客户端发起一次新会话确认。"),
                    profile_path: None,
                },
                Err(error) => Action {
                    state: "restart_pending",
                    message: format!("{message}。{error}"),
                    profile_path: None,
                },
            },
        }
    }

    fn with_key(
        &self,
        client: Client,
        key: &str,
        operation: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let original = self.read_key(client)?;
        self.set_key(client, Some(key))?;
        if let Err(error) = operation() {
            self.set_key(client, original.as_deref())?;
            return Err(error);
        }
        Ok(())
    }

    fn read_key(&self, _client: Client) -> Result<Option<String>, String> {
        match self.location {
            Location::Sandbox(_) => Ok(None),
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { .. } => credentials::read_key(_client),
        }
    }

    fn set_key(&self, _client: Client, _key: Option<&str>) -> Result<(), String> {
        match self.location {
            Location::Sandbox(_) => Ok(()),
            #[cfg(all(
                feature = "live",
                any(windows, target_os = "macos"),
                not(debug_assertions)
            ))]
            Location::Live { .. } => credentials::set_key(_client, _key),
        }
    }
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub fn emit_credential(client: Client) -> Result<(), String> {
    let key = credentials::read_key(client)?.ok_or("未配置 Gateway API Key")?;
    validate_key(&key)?;
    println!("{key}");
    Ok(())
}
