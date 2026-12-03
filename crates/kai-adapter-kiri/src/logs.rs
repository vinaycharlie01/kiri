//! Reading `GET /containers/{id}/logs`: Docker's multiplexed stream (an
//! 8-byte header per frame: stream, three zero bytes, big-endian length), or
//! the raw bytes of a container with a TTY.

use kai_domain::{LogLine, LogStream};

/// The lines in a logs answer. `multiplexed` follows the response's
/// content type; `timestamps` splits the RFC 3339 prefix off each line.
pub fn lines(body: &[u8], multiplexed: bool, timestamps: bool) -> Vec<LogLine> {
    let mut out = Vec::new();
    let mut push = |stream, data: &[u8]| {
        for raw in String::from_utf8_lossy(data).split('\n') {
            let raw = raw.strip_suffix('\r').unwrap_or(raw);
            if raw.is_empty() {
                continue;
            }
            let (time, text) = match raw.split_once(' ').filter(|_| timestamps) {
                Some((t, rest)) if t.contains('T') && t.len() >= 20 => {
                    (Some(t.to_owned()), rest.to_owned())
                }
                _ => (None, raw.to_owned()),
            };
            out.push(LogLine { stream, time, text });
        }
    };
    if !multiplexed {
        push(LogStream::Stdout, body);
        return out;
    }
    let mut rest = body;
    while rest.len() >= 8 {
        let stream = if rest[0] == 2 {
            LogStream::Stderr
        } else {
            LogStream::Stdout
        };
        let len = u32::from_be_bytes([rest[4], rest[5], rest[6], rest[7]]) as usize;
        let end = (8 + len).min(rest.len());
        push(stream, &rest[8..end]);
        rest = &rest[end..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(stream: u8, data: &str) -> Vec<u8> {
        let mut f = vec![stream, 0, 0, 0];
        f.extend_from_slice(&(data.len() as u32).to_be_bytes());
        f.extend_from_slice(data.as_bytes());
        f
    }

    #[test]
    fn multiplexed_frames_keep_their_stream_and_order() {
        let mut body = frame(1, "2026-12-03T10:00:00.000000001Z listening on :80\n");
        body.extend(frame(2, "2026-12-03T10:00:01.000000001Z error: no db\n"));
        let got = lines(&body, true, true);
        assert_eq!(got.len(), 2);
        assert_eq!(
            (got[0].stream, got[0].text.as_str()),
            (LogStream::Stdout, "listening on :80")
        );
        assert_eq!(got[1].stream, LogStream::Stderr);
        assert_eq!(
            got[1].time.as_deref(),
            Some("2026-12-03T10:00:01.000000001Z")
        );
    }

    #[test]
    fn a_tty_stream_is_plain_lines() {
        let got = lines(b"one\r\ntwo\n\n", false, false);
        assert_eq!(
            got.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            ["one", "two"]
        );
    }

    #[test]
    fn a_cut_frame_is_read_as_far_as_it_goes() {
        let mut body = frame(1, "whole\n");
        body.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 50, b'p', b'a']);
        assert_eq!(
            lines(&body, true, false)
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>(),
            ["whole", "pa"]
        );
    }
}
