//! PTY 终端查询应答模型测试：DA1/DSR/CPR/DECRQM/Kitty/OSC 与跨块解析。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::mpsc;

use crate::harness::TerminalSize;
use crate::harness::execution::TerminalQueryModel;

fn model(capacity: usize) -> (TerminalQueryModel, mpsc::Receiver<Vec<u8>>, Arc<AtomicBool>) {
    let (tx, rx) = mpsc::channel(capacity);
    let stopped = Arc::new(AtomicBool::new(false));
    let model = TerminalQueryModel::new(
        TerminalSize::new(80, 24).expect("合法尺寸"),
        tx,
        Arc::clone(&stopped),
    );
    (model, rx, stopped)
}

fn replies(
    model: &mut TerminalQueryModel,
    rx: &mut mpsc::Receiver<Vec<u8>>,
    input: &[u8],
) -> Vec<Vec<u8>> {
    model.process(input);
    let mut collected = Vec::new();
    while let Ok(reply) = rx.try_recv() {
        collected.push(reply);
    }
    collected
}

#[test]
fn responds_to_da1_dsr_and_cpr() {
    let (mut model, mut rx, _) = model(16);
    let result = replies(&mut model, &mut rx, b"\x1b[c\x1b[0c\x1b[5n\x1b[6n");
    assert_eq!(
        result,
        vec![
            b"\x1b[?1;2c".to_vec(),
            b"\x1b[?1;2c".to_vec(),
            b"\x1b[0n".to_vec(),
            b"\x1b[1;1R".to_vec(),
        ]
    );
}

#[test]
fn cursor_position_tracks_output_and_resize() {
    let (mut model, mut rx, _) = model(16);
    let result = replies(&mut model, &mut rx, b"\x1b[5;7H\x1b[6n");
    assert_eq!(result, vec![b"\x1b[5;7R".to_vec()]);
    model.resize(TerminalSize::new(120, 40).expect("合法尺寸"));
    let result = replies(&mut model, &mut rx, b"\x1b[18t\x1b[?6n");
    assert_eq!(
        result,
        vec![b"\x1b[8;40;120t".to_vec(), b"\x1b[?5;7R".to_vec()]
    );
}

#[test]
fn handles_split_sequences_and_sync_mode_query() {
    let (mut model, mut rx, _) = model(16);
    assert!(replies(&mut model, &mut rx, b"\x1b").is_empty());
    assert!(replies(&mut model, &mut rx, b"[6").is_empty());
    assert_eq!(
        replies(&mut model, &mut rx, b"n"),
        vec![b"\x1b[1;1R".to_vec()]
    );
    let result = replies(
        &mut model,
        &mut rx,
        b"\x1b[?2026$p\x1b[?2026h\x1b[?2026$p\x1b[?2026l\x1b[?u",
    );
    assert_eq!(
        result,
        vec![
            b"\x1b[?2026;2$y".to_vec(),
            b"\x1b[?2026;1$y".to_vec(),
            b"\x1b[?0u".to_vec(),
        ]
    );
}

#[test]
fn answers_osc_color_queries_and_tracks_updates() {
    let (mut model, mut rx, _) = model(16);
    let result = replies(&mut model, &mut rx, b"\x1b]11;?\x07");
    assert_eq!(result, vec![b"\x1b]11;rgb:0000/0000/0000\x07".to_vec()]);
    let result = replies(
        &mut model,
        &mut rx,
        b"\x1b]10;#1a2b3c\x07\x1b]10;?\x07\x1b]12;rgb:f/0/8\x07\x1b]12;?\x07",
    );
    assert_eq!(
        result,
        vec![
            b"\x1b]10;rgb:1a1a/2b2b/3c3c\x07".to_vec(),
            b"\x1b]12;rgb:ffff/0000/8888\x07".to_vec(),
        ]
    );
}

#[test]
fn stopped_or_full_queue_never_blocks_or_replies() {
    let (mut model, mut rx, stopped) = model(1);
    let result = replies(&mut model, &mut rx, b"\x1b[5n\x1b[5n");
    assert_eq!(result, vec![b"\x1b[0n".to_vec()]);
    assert!(rx.try_recv().is_err());

    stopped.store(true, Ordering::Release);
    assert!(replies(&mut model, &mut rx, b"\x1b[6n").is_empty());
}
