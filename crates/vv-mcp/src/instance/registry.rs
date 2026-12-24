//! 从状态目录读取实例，并通过真实 RPC 探测清理失效注册文件

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};

use super::{Instance, InstanceList};
use crate::nvim::NvimClient;

#[derive(Clone, Debug)]
pub struct Registry {
    dir: PathBuf,
}

impl Registry {
    pub fn new(dir: Option<PathBuf>) -> Result<Self> {
        let dir = match dir.filter(|path| !path.as_os_str().is_empty()) {
            Some(dir) => dir,
            None => default_registry_dir()?,
        };

        Ok(Self { dir })
    }

    pub async fn list(&self) -> Result<InstanceList> {
        let entries = self.load()?;
        let mut instances = Vec::new();

        for (path, instance) in entries {
            match NvimClient::probe(&instance.socket).await {
                Ok(probe) if probe.pid == instance.pid => instances.push(instance),
                Ok(_) => {
                    let _ = fs::remove_file(path);
                }
                Err(error) if error.proves_instance_is_stale() => {
                    let _ = fs::remove_file(path);
                }
                // 超时只能证明当前不可探测，不能证明实例不存在
                // 保留路由候选，由实际请求报告忙碌/超时，避免重复启动与歧义
                Err(_) => instances.push(instance),
            }
        }

        sort_instances(&mut instances);
        Ok(InstanceList { instances })
    }

    fn load(&self) -> Result<Vec<(PathBuf, Instance)>> {
        if !self.dir.exists() {
            return Ok(Vec::new());
        }

        let mut entries = Vec::new();
        for entry in fs::read_dir(&self.dir)
            .with_context(|| format!("failed to read registry: {}", self.dir.display()))?
        {
            let path = entry?.path();
            if path.extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }

            let raw = match fs::read_to_string(&path) {
                Ok(raw) => raw,
                Err(_) => continue,
            };
            if let Ok(instance) = serde_json::from_str::<Instance>(&raw) {
                entries.push((path, instance))
            }
        }

        Ok(entries)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

fn sort_instances(instances: &mut [Instance]) {
    instances.sort_by(|left, right| {
        right
            .updated_at
            .cmp(&left.updated_at)
            .then_with(|| left.instance_id.cmp(&right.instance_id))
    });
}

fn default_registry_dir() -> Result<PathBuf> {
    registry_dir(cfg!(windows), |name| std::env::var_os(name))
}

// 与 Neovim stdpath('state') 一致，Windows 的 -data 后缀也适用于自定义 XDG_STATE_HOME
fn registry_dir(
    windows: bool,
    env: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Result<PathBuf> {
    let get = |name| env(name).filter(|value| !value.is_empty());
    let base = if let Some(state) = get("XDG_STATE_HOME") {
        PathBuf::from(state)
    } else if windows {
        get("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| get("USERPROFILE").map(|home| PathBuf::from(home).join("AppData/Local")))
            .context("VV_MCP_REGISTRY or LOCALAPPDATA is required")?
    } else {
        PathBuf::from(get("HOME").context("VV_MCP_REGISTRY or HOME is required")?)
            .join(".local/state")
    };
    let mut app = get("NVIM_APPNAME").unwrap_or_else(|| "nvim".into());
    if !Path::new(&app)
        .components()
        .all(|item| matches!(item, std::path::Component::Normal(_)))
    {
        anyhow::bail!("NVIM_APPNAME must be a relative application name");
    }
    if windows {
        app.push("-data");
    }
    Ok(base.join(app).join("vv-mcp/instances"))
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;

    #[test]
    fn matches_nvim_state_directory() {
        let custom = registry_dir(true, |key| match key {
            "XDG_STATE_HOME" => Some("state".into()),
            "NVIM_APPNAME" => Some("test".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(custom, Path::new("state/test-data/vv-mcp/instances"));
        let default = registry_dir(false, |key| {
            Some(if key == "HOME" { "home" } else { "" }.into())
        })
        .unwrap();
        assert_eq!(
            default,
            Path::new("home/.local/state/nvim/vv-mcp/instances")
        );
    }

    #[test]
    fn loads_and_sorts_valid_instances() {
        let dir = std::env::temp_dir().join(format!(
            "vv-mcp-registry-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("old.json"), fixture("old:1", 1)).unwrap();
        fs::write(dir.join("new.json"), fixture("new:2", 2)).unwrap();
        fs::write(dir.join("broken.json"), "{").unwrap();

        let registry = Registry::new(Some(dir.clone())).unwrap();
        let mut instances = registry
            .load()
            .unwrap()
            .into_iter()
            .map(|(_, instance)| instance)
            .collect::<Vec<_>>();
        sort_instances(&mut instances);

        assert_eq!(instances.len(), 2);
        assert_eq!(instances[0].instance_id, "new:2");
        assert_eq!(instances[1].instance_id, "old:1");

        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn keeps_registered_instance_when_rpc_probe_times_out() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let socket = listener.local_addr().unwrap().to_string();
        let peer = tokio::spawn(async move {
            let (_stream, _) = listener.accept().await.unwrap();
            std::future::pending::<()>().await;
        });
        let dir = std::env::temp_dir().join(format!("vv-mcp-busy-registry-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut record: serde_json::Value = serde_json::from_str(&fixture("busy", 1)).unwrap();
        record["socket"] = socket.into();
        fs::write(dir.join("busy.json"), record.to_string()).unwrap();
        let result = Registry::new(Some(dir.clone())).unwrap().list().await;
        peer.abort();
        fs::remove_dir_all(dir).unwrap();
        let instances = result.unwrap().instances;

        assert_eq!(instances.len(), 1, "探测超时不能把注册实例变成 NotFound");
        assert_eq!(instances[0].instance_id, "busy");
    }

    fn fixture(instance_id: &str, updated_at: u64) -> String {
        serde_json::json!({
          "instanceId": instance_id,
          "projectId": "project",
          "pid": 1,
          "socket": "/tmp/nvim.sock",
          "cwd": "/tmp/project",
          "roots": ["/tmp/project"],
          "lspClients": ["test-lsp"],
          "kind": "interactive",
          "updatedAt": updated_at,
        })
        .to_string()
    }
}
