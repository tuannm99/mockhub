//! Lớp mạng: DNS cổ điển trên UDP và TCP.
use std::{net::SocketAddr, sync::Arc, time::Duration};

use hickory_proto::op::{Message, MessageType, ResponseCode};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
};

use crate::{Engine, Outcome, Source};

/// Kết nối TCP im lặng quá lâu thì đóng.
const TCP_IDLE: Duration = Duration::from_secs(30);
/// Cỡ gói UDP khi client không khai EDNS (RFC 1035).
const CLASSIC_UDP: usize = 512;

/// Thứ gửi lại cho client.
pub enum Wire {
    /// Câu trả lời; `truncate`: qua UDP chỉ gửi gói có cờ TC (fault `truncate`).
    Message { message: Message, truncate: bool },
    /// Gói hỏng cú pháp (fault `malformed`).
    Garbage(Vec<u8>),
}

/// Một gói trả lời hỏng: đúng ID và cờ trả lời để client nhận nó là câu trả lời, khai một câu hỏi và
/// một câu trả lời nhưng tên trong câu hỏi bị cắt giữa chừng.
pub fn garbage(id: u16) -> Vec<u8> {
    let [hi, lo] = id.to_be_bytes();
    vec![
        hi, lo, 0x81, 0x80, 0, 1, 0, 1, 0, 0, 0, 0, 7, b'b', b'r', b'o',
    ]
}

/// Trả lời một gói hỏi đã parse (dùng chung cho UDP, TCP và DoH RFC 8484).
/// `None` = không gửi gì (không phải câu hỏi, hoặc fault `timeout`).
pub async fn answer_message(engine: &Engine, proto: &str, query: &Message) -> Option<Wire> {
    if query.metadata.message_type != MessageType::Query {
        return None;
    }
    let mut response = Message::response(query.metadata.id, query.metadata.op_code);
    response.metadata.recursion_desired = query.metadata.recursion_desired;
    response.metadata.recursion_available = true;
    response.edns = query.edns.clone();
    let [question] = query.queries.as_slice() else {
        response.metadata.response_code = ResponseCode::FormErr;
        return Some(Wire::Message {
            message: response,
            truncate: false,
        });
    };
    response.add_query(question.clone());
    let name = question.name.to_ascii();
    let (answer, truncate) = match engine.lookup(proto, &name, question.query_type).await {
        Outcome::Drop => return None,
        Outcome::Garbled => return Some(Wire::Garbage(garbage(query.metadata.id))),
        Outcome::Reply(answer) => (answer, false),
        Outcome::Truncated(answer) => (answer, true),
    };
    response.metadata.authoritative = answer.source == Source::Mock;
    response.metadata.response_code = answer.code;
    response.add_answers(answer.records);
    Some(Wire::Message {
        message: response,
        truncate,
    })
}

/// Gói trả lời cùng cỡ UDP tối đa mà client nhận được.
async fn reply(engine: &Engine, proto: &str, packet: &[u8]) -> Option<(Wire, usize)> {
    let query = Message::from_vec(packet).ok()?;
    let max_udp = query
        .edns
        .as_ref()
        .map_or(CLASSIC_UDP, |_| usize::from(query.max_payload()));
    Some((answer_message(engine, proto, &query).await?, max_udp))
}

/// Byte gửi qua UDP: quá cỡ, hoặc fault `truncate`, thì gói có cờ TC để client hỏi lại bằng TCP.
fn udp_bytes(wire: Wire, max: usize) -> Option<Vec<u8>> {
    match wire {
        Wire::Garbage(bytes) => Some(bytes),
        Wire::Message {
            message,
            truncate: true,
        } => message.truncate().to_vec().ok(),
        Wire::Message { message, .. } => match message.to_vec() {
            Ok(bytes) if bytes.len() > max => message.truncate().to_vec().ok(),
            Ok(bytes) => Some(bytes),
            Err(e) => {
                tracing::warn!("dns encode: {e}");
                None
            }
        },
    }
}

/// Byte gửi qua TCP và DoH: câu trả lời đủ (TC chỉ có nghĩa với UDP).
pub fn stream_bytes(wire: Wire) -> Option<Vec<u8>> {
    match wire {
        Wire::Garbage(bytes) => Some(bytes),
        Wire::Message { message, .. } => message.to_vec().ok(),
    }
}

pub async fn serve_udp(socket: UdpSocket, engine: Engine) -> std::io::Result<()> {
    let socket = Arc::new(socket);
    let mut buf = vec![0u8; 4096];
    loop {
        // Lỗi nhận một gói (vd ICMP port unreachable) không được làm chết service.
        let (len, peer): (usize, SocketAddr) = match socket.recv_from(&mut buf).await {
            Ok(got) => got,
            Err(e) => {
                tracing::warn!("dns udp recv: {e}");
                continue;
            }
        };
        let (socket, engine, packet) = (socket.clone(), engine.clone(), buf[..len].to_vec());
        // Mỗi gói một task: fault `delay` không được chặn các câu hỏi khác.
        tokio::spawn(async move {
            let Some((wire, max)) = reply(&engine, "udp", &packet).await else {
                return;
            };
            if let Some(bytes) = udp_bytes(wire, max)
                && let Err(e) = socket.send_to(&bytes, peer).await
            {
                tracing::warn!("dns udp send to {peer}: {e}");
            }
        });
    }
}

async fn serve_connection(mut stream: TcpStream, engine: Engine) -> std::io::Result<()> {
    loop {
        let Ok(len) = tokio::time::timeout(TCP_IDLE, stream.read_u16()).await else {
            return Ok(());
        };
        let mut packet = vec![0u8; usize::from(len?)];
        match tokio::time::timeout(TCP_IDLE, stream.read_exact(&mut packet)).await {
            Ok(read) => read?,
            Err(_) => return Ok(()),
        };
        let Some((wire, _)) = reply(&engine, "tcp", &packet).await else {
            continue;
        };
        let Some(bytes) = stream_bytes(wire) else {
            return Ok(());
        };
        let Ok(len) = u16::try_from(bytes.len()) else {
            return Ok(());
        };
        stream.write_u16(len).await?;
        stream.write_all(&bytes).await?;
    }
}

pub async fn serve_tcp(listener: TcpListener, engine: Engine) -> std::io::Result<()> {
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(got) => got,
            Err(e) => {
                tracing::warn!("dns tcp accept: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let engine = engine.clone();
        tokio::spawn(async move {
            if let Err(e) = serve_connection(stream, engine).await {
                tracing::debug!("dns tcp {peer}: {e}");
            }
        });
    }
}
