//! WebSocket 只读帧解析（RFC 6455）：在字节透传过程中旁路记录帧元数据。
//! 只解析与记录，不修改、不注入任何字节，转发内容始终原样透传。
//!
//! @author duanwei

use crate::store::WsFrame;

/// 单帧声明负载超过该值时不再缓冲整帧，帧仍被记录但无文本预览，
/// 防止恶意/超大帧把解析缓冲撑爆。
const MAX_BUFFERED_PAYLOAD: u64 = 1024 * 1024;
/// 文本预览截取的最大字节数。
const PREVIEW_BYTES: usize = 512;
/// 解析缓冲的硬上限：与 MAX_BUFFERED_PAYLOAD + 最大帧头对齐，防御长度字段异常。
const MAX_PARSE_BUFFER: usize = (MAX_BUFFERED_PAYLOAD as usize) + 14;

/// 单方向增量帧解析器：跨 TCP 分片拼帧，输出完整帧的元数据。
pub struct WsFrameParser {
    buf: Vec<u8>,
    direction: &'static str,
    /// 超大帧剩余待跳过字节数（不缓冲其负载）。
    skip_remaining: u64,
}

impl WsFrameParser {
    pub fn new(direction: &'static str) -> Self {
        Self {
            buf: Vec::with_capacity(16 * 1024),
            direction,
            skip_remaining: 0,
        }
    }

    /// 喂入一段原样透传的字节，返回其中完整解析到的帧。
    pub fn feed(&mut self, mut chunk: &[u8]) -> Vec<WsFrame> {
        let mut frames = Vec::new();

        // 先跳过上一个超大帧尚未越过的负载字节
        if self.skip_remaining > 0 {
            let skipped = self.skip_remaining.min(chunk.len() as u64);
            self.skip_remaining -= skipped;
            chunk = &chunk[skipped as usize..];
            if chunk.is_empty() {
                return frames;
            }
        }

        self.buf.extend_from_slice(chunk);
        if self.buf.len() > MAX_PARSE_BUFFER {
            // 长度字段异常导致缓冲失控：丢弃缓冲并重新同步，转发不受影响
            self.buf.clear();
            return frames;
        }

        while let Some((header_len, masked, opcode, payload_len)) = self.parse_header() {
            if payload_len > MAX_BUFFERED_PAYLOAD {
                self.record(&mut frames, opcode, payload_len, None);
                self.buf.drain(..header_len);
                let skipped = payload_len.min(self.buf.len() as u64);
                self.buf.drain(..skipped as usize);
                self.skip_remaining = payload_len - skipped;
                continue;
            }
            let frame_len = header_len + payload_len as usize;
            if self.buf.len() < frame_len {
                break;
            }

            let mut payload = self.buf[header_len..frame_len].to_vec();
            if masked {
                let mask: [u8; 4] = self.buf[header_len - 4..header_len].try_into().unwrap_or([0; 4]);
                for (index, byte) in payload.iter_mut().enumerate() {
                    *byte ^= mask[index % 4];
                }
            }
            self.buf.drain(..frame_len);

            let preview = if matches!(opcode, 0x0 | 0x1) {
                let end = payload.len().min(PREVIEW_BYTES);
                let mut text = String::from_utf8_lossy(&payload[..end]).into_owned();
                if payload.len() > PREVIEW_BYTES {
                    text.push('…');
                }
                Some(text)
            } else {
                None
            };
            self.record(&mut frames, opcode, payload_len, preview);
        }
        frames
    }

    /// 从缓冲头部解析帧头；字节不足时返回 None 等待更多数据。
    fn parse_header(&self) -> Option<(usize, bool, u8, u64)> {
        if self.buf.len() < 2 {
            return None;
        }
        let opcode = self.buf[0] & 0x0f;
        let masked = self.buf[1] & 0x80 != 0;
        let len7 = u64::from(self.buf[1] & 0x7f);
        let ext_len = match len7 {
            126 => 2,
            127 => 8,
            _ => 0,
        };
        let header_len = 2 + ext_len + usize::from(masked) * 4;
        if self.buf.len() < header_len {
            return None;
        }
        let payload_len = match ext_len {
            2 => u64::from(u16::from_be_bytes([self.buf[2], self.buf[3]])),
            8 => u64::from_be_bytes(self.buf[2..10].try_into().ok()?),
            _ => len7,
        };
        Some((header_len, masked, opcode, payload_len))
    }

    fn record(&self, frames: &mut Vec<WsFrame>, opcode: u8, payload_len: u64, preview: Option<String>) {
        frames.push(WsFrame {
            direction: self.direction.to_string(),
            opcode,
            payload_len,
            preview,
            timestamp_ms: crate::store::now_ms(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn masked_text(payload: &[u8]) -> Vec<u8> {
        let mask = [0x11u8, 0x22, 0x33, 0x44];
        let mut frame = vec![0x81, 0x80 | payload.len() as u8];
        frame.extend_from_slice(&mask);
        frame.extend(payload.iter().enumerate().map(|(index, b)| b ^ mask[index % 4]));
        frame
    }

    #[test]
    fn parses_masked_text_frame() {
        let mut parser = WsFrameParser::new("send");
        let frames = parser.feed(&masked_text(b"hello"));
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].opcode, 0x1);
        assert_eq!(frames[0].payload_len, 5);
        assert_eq!(frames[0].preview.as_deref(), Some("hello"));
    }

    #[test]
    fn parses_frame_split_across_chunks() {
        let mut parser = WsFrameParser::new("recv");
        let raw = [0x81, 0x05, b'h', b'e', b'l', b'l', b'o'];
        assert!(parser.feed(&raw[..3]).is_empty());
        let frames = parser.feed(&raw[3..]);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].preview.as_deref(), Some("hello"));
    }

    #[test]
    fn skips_oversized_payload_without_buffering() {
        let mut parser = WsFrameParser::new("recv");
        let declared = MAX_BUFFERED_PAYLOAD + 4096;
        let mut head = vec![0x82, 127];
        head.extend_from_slice(&declared.to_be_bytes());
        let frames = parser.feed(&head);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].opcode, 0x2);
        assert_eq!(frames[0].payload_len, declared);
        assert!(frames[0].preview.is_none());
        // 后续负载字节被跳过，下一个帧仍可解析
        let mut rest = vec![0u8; declared as usize];
        rest.extend_from_slice(&[0x81, 0x01, b'x']);
        let frames = parser.feed(&rest);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].preview.as_deref(), Some("x"));
    }

    #[test]
    fn parses_multiple_frames_in_one_chunk() {
        let mut parser = WsFrameParser::new("recv");
        let mut chunk = vec![0x89, 0x00]; // ping
        chunk.extend_from_slice(&[0x81, 0x02, b'o', b'k']); // text
        let frames = parser.feed(&chunk);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].opcode, 0x9);
        assert_eq!(frames[1].preview.as_deref(), Some("ok"));
    }
}
