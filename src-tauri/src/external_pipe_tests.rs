use super::*;
use std::time::Instant;
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

struct Fixture {
    _root: tempfile::TempDir,
    store: Arc<Mutex<Store>>,
    library: String,
    first: String,
    second: String,
}

fn project(store: &mut Store, name: &str) -> String {
    store
        .projects_mutate("projects.create", &json!({"name":name}))
        .unwrap()["project"]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let mut store = Store::open(&root.path().join("library")).unwrap();
        let library = store
            .conn
            .query_row("SELECT value FROM library_meta WHERE key='id'", [], |r| {
                r.get(0)
            })
            .unwrap();
        let first = project(&mut store, "授权项目");
        let second = project(&mut store, "另一项目");
        Self {
            _root: root,
            store: Arc::new(Mutex::new(store)),
            library,
            first,
            second,
        }
    }
    fn grant(&self, control: &Control, project_id: &str) -> ConnectionInfo {
        control
            .grant(
                self.store.clone(),
                self.library.clone(),
                project_id.to_owned(),
            )
            .unwrap()
    }
}

async fn open(path: &str) -> io::Result<NamedPipeClient> {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let result = ClientOptions::new().open(path);
        match &result {
            Err(error) if error.raw_os_error() == Some(231) && Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            _ => return result,
        }
    }
}

async fn read_reply(client: &mut NamedPipeClient) -> Value {
    timeout(Duration::from_secs(6), async {
        let length = client.read_u32_le().await.unwrap();
        assert!(length < 66 * 1024);
        let mut raw = vec![0; length as usize];
        client.read_exact(&mut raw).await.unwrap();
        let parsed = serde_json::from_slice(&raw).unwrap();
        let _ = client.write_u8(0).await;
        parsed
    })
    .await
    .unwrap()
}

async fn request(pipe: &str, token: &str, project: &str, tool: &str) -> Value {
    let mut client = open(pipe).await.unwrap();
    let body = serde_json::to_vec(&json!({"token":token,"request":{"tool":tool,
        "arguments":{"projectId":project,"limit":5,"maxBytes":2000}
    }}))
    .unwrap();
    client.write_u32_le(body.len() as u32).await.unwrap();
    client.write_all(&body).await.unwrap();
    read_reply(&mut client).await
}

async fn closed(path: &str) {
    timeout(Duration::from_secs(2), async {
        loop {
            match ClientOptions::new().open(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => return,
                _ => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    })
    .await
    .unwrap();
}

#[test]
fn authenticates_before_serving_scoped_reads_and_keeps_secrets_out_of_status() {
    runtime().block_on(async {
        let fixture = Fixture::new();
        let control = Control::default();
        assert_eq!(
            control.status(&fixture.first).unwrap(),
            json!({"supported":true,"active":false,"otherActive":false})
        );
        let info = fixture.grant(&control, &fixture.first);
        assert_eq!(info.protocol_version, 1);
        assert_eq!(info.token.len(), 64);
        assert_eq!(
            control.status(&fixture.first).unwrap(),
            json!({"supported":true,"active":true,"otherActive":false})
        );
        assert_eq!(
            control.status(&fixture.second).unwrap()["otherActive"],
            true
        );
        let good = request(
            &info.pipe,
            &info.token,
            &fixture.first,
            "get_project_context",
        )
        .await;
        assert_eq!(good["result"]["project"]["projectId"], fixture.first);
        assert_eq!(good["result"]["project"]["name"], "授权项目");
        let wrong_token = request(
            &info.pipe,
            &"0".repeat(64),
            &fixture.first,
            "get_project_context",
        )
        .await;
        assert_eq!(wrong_token["error"]["code"], "MCP_SCOPE_DENIED");
        let wrong_project = request(
            &info.pipe,
            &info.token,
            &fixture.second,
            "get_project_context",
        )
        .await;
        assert_eq!(wrong_project["error"]["code"], "MCP_SCOPE_DENIED");
        let wrong_tool = request(&info.pipe, &info.token, &fixture.first, "projects.create").await;
        assert_eq!(wrong_tool["error"]["code"], "MCP_INVALID_INPUT");
    });
}

#[test]
fn replacement_revocation_and_shutdown_close_their_pipes() {
    runtime().block_on(async {
        let fixture = Fixture::new();
        let control = Control::default();
        let first = fixture.grant(&control, &fixture.first);
        let second = fixture.grant(&control, &fixture.second);
        closed(&first.pipe).await;
        control.revoke(&fixture.first).unwrap();
        assert_eq!(control.status(&fixture.second).unwrap()["active"], true);
        assert_eq!(
            request(
                &second.pipe,
                &second.token,
                &fixture.second,
                "get_project_context"
            )
            .await["ok"],
            true
        );
        // Revocation also closes a connected client that is waiting to send.
        let mut connected = open(&second.pipe).await.unwrap();
        control.revoke(&fixture.second).unwrap();
        assert!(timeout(Duration::from_secs(2), connected.read_u32_le())
            .await
            .unwrap()
            .is_err());
        closed(&second.pipe).await;
        let third = fixture.grant(&control, &fixture.first);
        control.shutdown();
        closed(&third.pipe).await;
        assert_eq!(control.status(&fixture.first).unwrap()["active"], false);
    });
}

#[test]
fn oversized_and_unfinished_frames_do_not_prevent_later_requests() {
    runtime().block_on(async {
        let fixture = Fixture::new();
        let control = Control::default();
        let info = fixture.grant(&control, &fixture.first);
        {
            let mut client = open(&info.pipe).await.unwrap();
            client.write_u32_le(MAX_FRAME + 1).await.unwrap();
            assert_eq!(
                read_reply(&mut client).await["error"]["code"],
                "MCP_INVALID_INPUT"
            );
        }
        let mut stalled = open(&info.pipe).await.unwrap();
        stalled.write_u32_le(256).await.unwrap();
        let result = timeout(Duration::from_secs(6), stalled.read_u32_le())
            .await
            .unwrap();
        assert!(result.is_err());
        drop(open(&info.pipe).await.unwrap());
        assert_eq!(
            request(
                &info.pipe,
                &info.token,
                &fixture.first,
                "get_project_context"
            )
            .await["ok"],
            true
        );
    });
}
