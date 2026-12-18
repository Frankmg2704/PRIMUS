//! Local text-generation adapter for PRIMUS.
//! Split into focused implementation units while preserving the run_chat API.
use anyhow::{anyhow, Context, Result};
use primus::{add_record, search_answerable_records, search_records};
use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufRead, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

const DEFAULT_STARTUP_TIMEOUT_SECS: u64 = 240;
include!("llm/01_server.rs");
include!("llm/02_http_protocol.rs");
include!("llm/03_retrieval_and_chat.rs");
include!("llm/05_memory_retrieval.rs");
include!("llm/06_delivery.rs");
include!("llm/04_chat_loop.rs");

#[cfg(test)]
mod tests {
    use super::*;
    include!("llm/tests.rs");
    include!("llm/delivery_tests.rs");
    include!("llm/memory_retrieval_tests.rs");
}
