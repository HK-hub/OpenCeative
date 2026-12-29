//! 慢消费者回归：单连接写回背压不得阻塞其他 IPC 连接。

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};

use crate::ipc::handle_connection;
use crate::{CoreService, SqliteDatabase};

const TOKEN: &str = "ipc-backpressure-token";
const SLOW_BUFFER_BYTES: usize = 64;
const FAST_BUFFER_BYTES: usize = 8 * 1024;
const GUARD_TIMEOUT_MS: u64 = 2_000;

fn initialize_request() -> String {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": oc_protocol::methods::INITIALIZE,
        "params": {
            "protocol_version": oc_protocol::PROTOCOL_VERSION,
            "client": {"name": "slow-consumer-test", "version": "0.1.0"},
            "capabilities": [],
            "auth_token": TOKEN,
        }
    })
    .to_string()
        + "\n"
}

async fn read_response_line(stream: &mut DuplexStream) -> String {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let read = stream.read(&mut byte).await.expect("读取响应失败");
        assert!(read > 0, "连接在响应完成前关闭");
        if byte[0] == b'\n' {
            break;
        }
        line.push(byte[0]);
    }
    String::from_utf8(line).expect("响应必须是 UTF-8")
}

#[tokio::test]
async fn slow_ipc_connection_backpressure_does_not_block_other_connections() {
    let database = SqliteDatabase::open_in_memory()
        .await
        .expect("打开内存数据库");
    let service = Arc::new(
        CoreService::new(
            database.repositories(),
            TOKEN.to_owned(),
            "0.1.0".to_owned(),
        )
        .expect("创建 Core 服务"),
    );

    // 64 字节双工缓冲：服务端写回握手响应（数百字节）时会被客户端不读取所阻塞。
    let (mut slow_client, slow_server) = duplex(SLOW_BUFFER_BYTES);
    let slow_task = tokio::spawn(handle_connection(slow_server, Arc::clone(&service)));
    slow_client
        .write_all(initialize_request().as_bytes())
        .await
        .expect("慢客户端写入握手请求");

    let (mut fast_client, fast_server) = duplex(FAST_BUFFER_BYTES);
    let fast_task = tokio::spawn(handle_connection(fast_server, Arc::clone(&service)));
    fast_client
        .write_all(initialize_request().as_bytes())
        .await
        .expect("快速客户端写入握手请求");
    let line = tokio::time::timeout(
        Duration::from_millis(GUARD_TIMEOUT_MS),
        read_response_line(&mut fast_client),
    )
    .await
    .expect("快速连接不应被慢连接阻塞");
    let response: serde_json::Value = serde_json::from_str(&line).expect("响应为 JSON");
    assert_eq!(response["id"], 1);
    assert!(
        response.get("result").is_some(),
        "快速连接应完成握手：{response}"
    );
    drop(fast_client);
    let fast_result = tokio::time::timeout(Duration::from_millis(GUARD_TIMEOUT_MS), fast_task)
        .await
        .expect("快速连接任务应结束")
        .expect("快速连接任务不应 panic");
    assert!(fast_result.is_ok(), "快速连接应正常结束：{fast_result:?}");

    // 关闭慢客户端后，被背压阻塞的写回失败并结束连接任务，不遗留孤儿任务。
    drop(slow_client);
    let slow_result = tokio::time::timeout(Duration::from_millis(GUARD_TIMEOUT_MS), slow_task)
        .await
        .expect("慢连接任务应结束")
        .expect("慢连接任务不应 panic");
    assert!(
        slow_result.is_err(),
        "慢客户端断开后写回应失败：{slow_result:?}"
    );
}
