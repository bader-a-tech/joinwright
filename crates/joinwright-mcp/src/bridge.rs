//! The stdio bridge. Some MCP clients only start servers as programs that speak over
//! stdin and stdout; the Joinwright server runs inside FreeCAD and speaks HTTP. The
//! bridge is the program such a client starts: it passes every request on to FreeCAD
//! and every answer back, unchanged, images and structured content included.
//!
//! FreeCAD may not be running yet, or may stop and start again while the client keeps
//! the bridge open. The bridge connects when it is first needed and again after FreeCAD
//! went away, so it never has to be restarted. While FreeCAD isn't running, the tools
//! and the catalog are still listed, from the same router the server uses, and each
//! call says to start FreeCAD.

use crate::{
    JoinwrightServer, Settings, prompt, prompts, read_resource, resources, server_info, views,
};
use joinwright_core::catalog::Catalog;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, ErrorCode, GetPromptRequestParams, GetPromptResponse,
    ListPromptsResult, ListResourcesResult, ListToolsResult, PaginatedRequestParams,
    ReadResourceRequestParams, ReadResourceResponse, ServerConfig,
};
use rmcp::service::{Peer, RequestContext, RunningService, ServiceError};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{ErrorData as McpError, RoleClient, RoleServer, ServerHandler, ServiceExt};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

/// The address FreeCAD serves agents at unless the user changed `JOINWRIGHT_PORT`.
pub const DEFAULT_URL: &str = "http://127.0.0.1:47652/mcp";

/// How long connecting to FreeCAD may take. It answers at once when it is running, and
/// a refused connection fails at once when it isn't; this only guards against a hang.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The bridge: an MCP server on one side, a client of FreeCAD's server on the other.
pub struct Bridge {
    url: Arc<str>,
    settings: Settings,
    catalog: Arc<Catalog>,
    upstream: Arc<Mutex<Upstream>>,
}

/// The connection to FreeCAD, if there is one.
#[derive(Default)]
struct Upstream {
    client: Option<RunningService<RoleClient, ()>>,
    /// Counts connections, so a failed call drops only the connection it used, never
    /// a newer one another call made meanwhile.
    generation: u64,
}

/// A connection to FreeCAD a call can use.
struct Connected {
    peer: Peer<RoleClient>,
    generation: u64,
}

impl Bridge {
    /// A bridge to the Joinwright server at `url`. `settings` decide which tools are
    /// listed while FreeCAD isn't running; once it is, FreeCAD's own list is passed on.
    pub fn new(url: impl Into<String>, settings: Settings) -> Bridge {
        Bridge {
            url: url.into().into(),
            settings,
            catalog: Arc::new(Catalog::builtin()),
            upstream: Arc::default(),
        }
    }

    /// The connection to FreeCAD, connecting first if there is none or it closed.
    async fn connect(&self) -> Result<Connected, String> {
        let mut upstream = self.upstream.lock().await;
        if let Some(client) = &upstream.client
            && !client.is_closed()
            && !client.peer().is_transport_closed()
        {
            return Ok(Connected {
                peer: client.peer().clone(),
                generation: upstream.generation,
            });
        }
        if let Some(old) = upstream.client.take() {
            let _ = old.cancel().await;
        }
        let transport = StreamableHttpClientTransport::from_uri(self.url.to_string());
        let client = tokio::time::timeout(CONNECT_TIMEOUT, ().serve(transport))
            .await
            .map_err(|_| "FreeCAD didn't answer in time".to_string())?
            .map_err(|error| error.to_string())?;
        upstream.generation += 1;
        let connected = Connected {
            peer: client.peer().clone(),
            generation: upstream.generation,
        };
        upstream.client = Some(client);
        Ok(connected)
    }

    /// Drops the connection a failed call used, so the next call connects again.
    async fn forget(&self, generation: u64) {
        let mut upstream = self.upstream.lock().await;
        if upstream.generation == generation
            && let Some(client) = upstream.client.take()
        {
            let _ = client.cancel().await;
        }
    }
}

/// FreeCAD runs an older Joinwright that doesn't offer what was asked, such as the
/// prompts or the design guide. The bridge then answers from its own copy.
fn older(error: &McpError) -> bool {
    error.code == ErrorCode::METHOD_NOT_FOUND
}

/// FreeCAD's server no longer knows the bridge's session, because FreeCAD restarted.
/// rmcp starts a new session by itself when it sees this; if it couldn't, the request
/// was never run, so it is safe to connect again and send it once more.
fn session_expired(error: &McpError) -> bool {
    error.message.contains("Session expired")
}

impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        server_info()
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        for attempt in 0..2 {
            let Ok(connected) = self.connect().await else {
                return Ok(views::not_running(&self.url).into());
            };
            match connected.peer.call_tool(request.clone()).await {
                Ok(result) => return Ok(result.into()),
                Err(ServiceError::McpError(error)) if session_expired(&error) && attempt == 0 => {
                    self.forget(connected.generation).await;
                }
                Err(ServiceError::McpError(error)) => return Err(error),
                Err(error) => {
                    self.forget(connected.generation).await;
                    return Ok(views::lost(&self.url, &error.to_string()).into());
                }
            }
        }
        Ok(views::not_running(&self.url).into())
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        if let Ok(connected) = self.connect().await {
            match connected.peer.list_tools(request).await {
                Ok(listed) => return Ok(listed),
                Err(ServiceError::McpError(error)) if session_expired(&error) => {
                    self.forget(connected.generation).await;
                }
                Err(ServiceError::McpError(error)) if older(&error) => {}
                Err(ServiceError::McpError(error)) => return Err(error),
                Err(_) => self.forget(connected.generation).await,
            }
        }
        Ok(ListToolsResult::with_all_items(JoinwrightServer::tools(
            self.settings,
        )))
    }

    async fn list_resources(
        &self,
        request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        if let Ok(connected) = self.connect().await {
            match connected.peer.list_resources(request).await {
                Ok(listed) => return Ok(listed),
                Err(ServiceError::McpError(error)) if session_expired(&error) => {
                    self.forget(connected.generation).await;
                }
                Err(ServiceError::McpError(error)) if older(&error) => {}
                Err(ServiceError::McpError(error)) => return Err(error),
                Err(_) => self.forget(connected.generation).await,
            }
        }
        Ok(resources())
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        if let Ok(connected) = self.connect().await {
            match connected.peer.read_resource(request.clone()).await {
                Ok(read) => return Ok(read.into()),
                Err(ServiceError::McpError(error)) if session_expired(&error) => {
                    self.forget(connected.generation).await;
                }
                // An older Joinwright may have resources but not this one, such as the guide.
                Err(ServiceError::McpError(error))
                    if older(&error) || error.code == ErrorCode::RESOURCE_NOT_FOUND => {}
                Err(ServiceError::McpError(error)) => return Err(error),
                Err(_) => self.forget(connected.generation).await,
            }
        }
        read_resource(&self.catalog, &request.uri).map(Into::into)
    }

    async fn list_prompts(
        &self,
        request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, McpError> {
        if let Ok(connected) = self.connect().await {
            match connected.peer.list_prompts(request).await {
                Ok(listed) => return Ok(listed),
                Err(ServiceError::McpError(error)) if session_expired(&error) => {
                    self.forget(connected.generation).await;
                }
                Err(ServiceError::McpError(error)) if older(&error) => {}
                Err(ServiceError::McpError(error)) => return Err(error),
                Err(_) => self.forget(connected.generation).await,
            }
        }
        Ok(prompts())
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, McpError> {
        if let Ok(connected) = self.connect().await {
            match connected.peer.get_prompt(request.clone()).await {
                Ok(got) => return Ok(got.into()),
                Err(ServiceError::McpError(error)) if session_expired(&error) => {
                    self.forget(connected.generation).await;
                }
                Err(ServiceError::McpError(error)) if older(&error) => {}
                Err(ServiceError::McpError(error)) => return Err(error),
                Err(_) => self.forget(connected.generation).await,
            }
        }
        prompt(&request).map(Into::into)
    }
}
