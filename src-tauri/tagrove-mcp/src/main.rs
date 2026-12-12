mod desktop;

use desktop::{Credential, Failure};
use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, Implementation, ProtocolVersion, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
    transport::{async_rw::AsyncRwTransport, stdio},
    ServerHandler, ServiceExt,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::process::ExitCode;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Search {
    /// The project ID from the desktop connection credential.
    project_id: String,
    /// Metadata search terms. An empty string lists project members.
    #[schemars(length(max = 512))]
    text: String,
    #[schemars(range(min = 1, max = 50))]
    limit: u32,
    #[serde(default)]
    #[schemars(range(max = 10000))]
    offset: u32,
    /// Maximum UTF-8 bytes in the desktop JSON result.
    #[schemars(range(min = 128, max = 65536))]
    max_bytes: usize,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct File {
    project_id: String,
    file_id: String,
    #[schemars(range(min = 128, max = 65536))]
    max_bytes: usize,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reference {
    project_id: String,
    reference_id: String,
    #[schemars(range(min = 128, max = 65536))]
    max_bytes: usize,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Project {
    project_id: String,
    #[schemars(range(min = 1, max = 50))]
    limit: u32,
    #[serde(default)]
    #[schemars(range(max = 10000))]
    offset: u32,
    #[schemars(range(min = 128, max = 65536))]
    max_bytes: usize,
}

struct Shiqian {
    credential: Option<Credential>,
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl Shiqian {
    fn new() -> Self {
        Self {
            credential: Credential::from_env(),
            tool_router: Self::tool_router(),
        }
    }

    async fn forward<T: Serialize>(
        &self,
        tool: &str,
        project_id: &str,
        max_bytes: usize,
        args: &T,
    ) -> CallToolResult {
        match desktop::read(self.credential.as_ref(), tool, project_id, max_bytes, args).await {
            Ok(value) => CallToolResult::structured(value),
            Err(error) => tool_failure(error),
        }
    }

    #[tool(
        description = "Search file metadata within the granted Shiqian project.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn search_library(&self, Parameters(args): Parameters<Search>) -> CallToolResult {
        if !(1..=50).contains(&args.limit)
            || args.offset > 10_000
            || args.text.len() > 512
            || args.text.contains('\0')
            || args.text.split_whitespace().count() > 24
        {
            return tool_failure(Failure::InvalidInput);
        }
        self.forward("search_library", &args.project_id, args.max_bytes, &args)
            .await
    }

    #[tool(
        description = "Read metadata and availability for a file ID in the granted Shiqian project.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_file_summary(&self, Parameters(args): Parameters<File>) -> CallToolResult {
        self.forward("get_file_summary", &args.project_id, args.max_bytes, &args)
            .await
    }

    #[tool(
        description = "Read a saved citation, its location and source validity within the granted Shiqian project.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_evidence_ref(&self, Parameters(args): Parameters<Reference>) -> CallToolResult {
        self.forward("get_evidence_ref", &args.project_id, args.max_bytes, &args)
            .await
    }

    #[tool(
        description = "Read the granted Shiqian project's name, goal, status and a page of reference IDs.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_project_context(&self, Parameters(args): Parameters<Project>) -> CallToolResult {
        if !(1..=50).contains(&args.limit) || args.offset > 10_000 {
            return tool_failure(Failure::InvalidInput);
        }
        self.forward(
            "get_project_context",
            &args.project_id,
            args.max_bytes,
            &args,
        )
        .await
    }
}

fn tool_failure(error: Failure) -> CallToolResult {
    CallToolResult::structured_error(json!({"code":error.code(),"message":error.message()}))
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Shiqian {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_protocol_version(ProtocolVersion::V_2025_11_25)
            .with_server_info(Implementation::new("tagrove-mcp", env!("CARGO_PKG_VERSION")))
            .with_instructions("Read-only access to one authorized local Shiqian project. Use its projectId and supply an explicit byte budget.")
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let (stdin, stdout) = stdio();
    let transport = AsyncRwTransport::new(stdin, stdout).with_max_line_length(16 * 1024);
    if let Ok(server) = Shiqian::new().serve(transport).await {
        if server.waiting().await.is_ok() {
            return ExitCode::SUCCESS;
        }
    }
    eprintln!("tagrove-mcp: stdio session could not complete");
    ExitCode::FAILURE
}
