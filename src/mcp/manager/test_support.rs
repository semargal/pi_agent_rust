//! An in-memory MCP server for tests, here and in the terminal front-end.

use super::*;
use async_trait::async_trait;
use serde_json::json;
use std::sync::atomic::AtomicUsize;

#[derive(Default)]
pub struct CatalogState {
    pub catalog: Mutex<Value>,
    pub lists: AtomicUsize,
    pub starts: AtomicUsize,
    pub calls: Mutex<Vec<Value>>,
    pub hold_list: AtomicBool,
    pub list_started: Mutex<Option<futures::channel::oneshot::Sender<()>>>,
}

pub struct CatalogTransport {
    state: Arc<CatalogState>,
    closed: AtomicBool,
}

#[async_trait]
impl McpTransport for CatalogTransport {
    // Guard scope is deliberate; tightening drops would change lock-hold semantics.
    #[allow(clippy::significant_drop_in_scrutinee)]
    async fn request(&self, method: &str, params: Value, _timeout: Duration) -> Result<Value> {
        match method {
            "initialize" => Ok(json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "serverInfo": {"name": "catalog-fixture", "version": "1"}
            })),
            "tools/list" => {
                self.state.lists.fetch_add(1, Ordering::SeqCst);
                if self.state.hold_list.load(Ordering::SeqCst) {
                    if let Some(started) = McpManager::lock(&self.state.list_started).take() {
                        let _ = started.send(());
                    }
                    return futures::future::pending().await;
                }
                Ok(McpManager::lock(&self.state.catalog).clone())
            }
            "tools/call" => {
                McpManager::lock(&self.state.calls).push(params);
                Ok(json!({"content":[{"type":"text","text":"called current catalog"}]}))
            }
            _ => Err(tool_err("MCP_PROTOCOL", "unexpected fixture method")),
        }
    }

    async fn notify(&self, _method: &str, _params: Value) -> Result<()> {
        Ok(())
    }

    fn is_alive(&self) -> bool {
        !self.closed.load(Ordering::Acquire)
    }

    fn abort(&self) {
        self.closed.store(true, Ordering::Release);
    }

    async fn close(&self) {
        self.abort();
    }

    fn diagnostics_tail(&self) -> String {
        String::new()
    }
}

pub fn meta(name: &str, argument: &str) -> Value {
    json!({"name":name,"description":format!("uses {argument}"),"inputSchema":{
        "type":"object","properties":{argument:{"type":"string"}},
        "required":[argument],"additionalProperties":false
    }})
}

pub fn fixture(
    temp: &tempfile::TempDir,
    catalog: Value,
) -> (Arc<McpManager>, Arc<ServerEntry>, Arc<CatalogState>) {
    let (manager, entry) = trusted_fixture_manager(temp);
    let state = Arc::new(CatalogState {
        catalog: Mutex::new(catalog),
        ..Default::default()
    });
    let factory_state = Arc::clone(&state);
    *McpManager::lock(&manager.inner.transport_factory) =
        Some(Arc::new(move || -> Box<dyn McpTransport> {
            factory_state.starts.fetch_add(1, Ordering::SeqCst);
            Box::new(CatalogTransport {
                state: Arc::clone(&factory_state),
                closed: AtomicBool::new(false),
            })
        }));
    (Arc::new(manager), entry, state)
}

pub fn runtime() -> asupersync::runtime::Runtime {
    asupersync::runtime::RuntimeBuilder::current_thread()
        .build()
        .expect("runtime")
}

pub fn injected_transport_command(temp: &tempfile::TempDir) -> String {
    let command = temp.path().join("injected-mcp-transport");
    std::fs::write(&command, b"injected transport fixture")
        .expect("write injected transport fixture");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let mut permissions = std::fs::metadata(&command)
            .expect("injected transport metadata")
            .permissions();
        permissions.set_mode(0o700);
        std::fs::set_permissions(&command, permissions)
            .expect("make injected transport executable");
    }
    command
        .to_str()
        .expect("injected transport path must be UTF-8")
        .to_string()
}

pub fn acknowledge_test_stdio_server(manager: &McpManager, entry: &Arc<ServerEntry>) {
    let fingerprint = manager.trust_fingerprint_for(entry);
    let execution = entry
        .config
        .execution_identity(&entry.effective_cwd(&manager.inner.cwd))
        .expect("resolve injected transport executable")
        .expect("stdio fixture must have an execution identity");
    TrustStore::load(&manager.inner.trust_path)
        .expect("load trust")
        .acknowledge_execution(&entry.config.name, &fingerprint, "operator", execution)
        .expect("acknowledge fixture execution");
}

pub fn trusted_fixture_manager(temp: &tempfile::TempDir) -> (McpManager, Arc<ServerEntry>) {
    let cwd = temp.path().join("project");
    let global = temp.path().join("global");
    std::fs::create_dir_all(&cwd).expect("project directory");
    std::fs::create_dir_all(&global).expect("global directory");
    let config = ConfiguredServer {
        name: "fixture".to_string(),
        command: Some(injected_transport_command(temp)),
        args: Vec::new(),
        env: Vec::new(),
        url: None,
        headers: Vec::new(),
        oauth: None,
        transport_hint: Some("stdio".to_string()),
        enabled: true,
        cwd: None,
        timeout_ms: None,
        provenance: Provenance::ProjectPi,
        source_file: cwd.join(".pi/mcp.json"),
    };
    let manager = McpManager::new(
        &cwd,
        &global,
        McpDiscovery {
            servers: vec![config],
            warnings: Vec::new(),
        },
    );
    let entry = manager.entry("fixture").expect("fixture entry");
    acknowledge_test_stdio_server(&manager, &entry);
    (manager, entry)
}
