//! MCP 集成测试公共夹具：内存双工 stdio mock 与最小 Streamable HTTP mock。
//!
//! 这里只模拟协议对端，不复制生产实现：stdio mock 使用换行分隔 JSON-RPC，
//! HTTP mock 只支持单次请求-响应并显式 `Connection: close`，足够覆盖
//! `rmcp` 的 stdio 与 Streamable HTTP 客户端行为。

#![allow(unused_imports)]

mod catalog_mock;
mod config;
mod constants;
mod controllable;
mod factories;
mod http;
mod mock_session;

pub use catalog_mock::{
    CatalogMockControl, LEGACY_VERSION as CATALOG_LEGACY_VERSION,
    MODERN_VERSION as CATALOG_MODERN_VERSION, MockCatalog, MockMode, SUBSCRIPTION_ACK_METHOD,
    spawn_catalog_mock,
};
pub use config::{cancel_channel, http_config, session_options, stdio_config};
pub use constants::{
    RPC_INVALID_PARAMS, RPC_METHOD_NOT_FOUND, TEST_CLIENT_VERSION, TEST_TIMEOUT_MS,
};
pub use controllable::{
    ControllableFactory, ControllableSession, RecordingSink, full_capabilities, tool_descriptor,
};
pub use factories::{NoopChangeSink, StaticSessionFactory, UnreachableSessionFactory, noop_sink};
pub use http::{HttpMockServer, HttpRequestRecord, MockHttpResponse};
pub use mock_session::{MockLog, MockReply, spawn_stdio_mock};
