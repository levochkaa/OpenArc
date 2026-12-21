//! The two directions can be separate pipes. The caller owns the platform handles and sandbox.
use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::mpsc;

use super::LINE_LIMIT;

pub(super) fn read_messages(reader: impl Read, lines_in: mpsc::SyncSender<Option<String>>) {
    let mut reader = BufReader::new(reader);
    while let Ok(Some(line)) = next_message(&mut reader) {
        if lines_in.send(Some(line)).is_err() {
            return;
        }
    }
    let _ = lines_in.send(None);
}

pub(super) fn write_message(writer: &mut impl Write, line: &str) -> io::Result<()> {
    // The receiver counts the final newline against its limit.
    if line.len() >= LINE_LIMIT {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    writer.write_all(line.as_bytes())?;
    writer.write_all(b"\n")
}

/// Count the newline against the limit. Discard the rest of an oversized line without buffering
/// it or treating its tail as the next command. As with read_line, EOF may end the last message.
pub(super) fn next_message(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    loop {
        let mut bytes = Vec::new();
        // Vec may double its capacity on a short socket read. Above half the limit, reserve
        // the remainder exactly so even a fragmented message never requests a larger buffer.
        let half = (LINE_LIMIT / 2) as u64;
        if reader.take(half).read_until(b'\n', &mut bytes)? == 0 {
            return Ok(None);
        }
        if bytes.len() == LINE_LIMIT / 2 && !bytes.ends_with(b"\n") {
            bytes.reserve_exact(LINE_LIMIT - bytes.len());
            reader.take(half).read_until(b'\n', &mut bytes)?;
            if bytes.len() == LINE_LIMIT && !bytes.ends_with(b"\n") && reader.skip_until(b'\n')? != 0 {
                continue;
            }
        }
        let line = std::str::from_utf8(&bytes).map_err(|_| io::ErrorKind::InvalidData)?;
        return Ok(Some(line.trim_end().to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_counts_bytes_including_lf_and_preserves_the_last_line_at_eof() {
        for ending in ["", "\n"] {
            let mut bytes = vec![b'x'; LINE_LIMIT - ending.len()];
            bytes.extend_from_slice(ending.as_bytes());
            let mut input = bytes.as_slice();
            assert_eq!(next_message(&mut input).unwrap().unwrap().len(), LINE_LIMIT - ending.len());
            assert_eq!(next_message(&mut input).unwrap(), None);
        }
        let mut invalid = b"\xff\n".as_slice();
        assert_eq!(next_message(&mut invalid).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(next_message(&mut vec![b'x'; LINE_LIMIT + 1].as_slice()).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn oversized_messages_are_discarded_through_the_delimiter_on_a_socket() {
        use std::fs::File;
        use std::os::fd::OwnedFd;
        use std::os::unix::net::UnixStream;
        use std::time::Duration;
        let (mut sender, peer) = UnixStream::pair().unwrap();
        let timeout = Some(Duration::from_secs(5));
        sender.set_write_timeout(timeout).unwrap();
        peer.set_read_timeout(timeout).unwrap();
        let writer = std::thread::spawn(move || {
            sender.write_all(&vec![b' '; LINE_LIMIT]).unwrap();
            sender.write_all(b"\n").unwrap();
            // Splitting at the limit bisects a UTF-8 character. The next command starts after LF.
            sender.write_all(&vec![b'x'; LINE_LIMIT - 1]).unwrap();
            sender.write_all("é{}\n{\"call\":7}\r\n{}".as_bytes()).unwrap();
        });
        let mut reader = BufReader::new(File::from(OwnedFd::from(peer)));
        assert_eq!(next_message(&mut reader).unwrap().as_deref(), Some(r#"{"call":7}"#));
        assert_eq!(next_message(&mut reader).unwrap().as_deref(), Some("{}"));
        assert_eq!(next_message(&mut reader).unwrap(), None);
        writer.join().unwrap();
    }

    #[test]
    fn two_independent_pipes_need_no_well_known_descriptor() {
        let (input, mut request) = io::pipe().unwrap();
        let (output, mut response) = io::pipe().unwrap();
        let question = r#"{"call":7,"command":"sum"}"#;
        let answer = r#"{"reply":7,"result":42}"#;
        write_message(&mut request, question).unwrap();
        drop(request);
        let (sender, receiver) = mpsc::sync_channel(2);
        read_messages(input, sender);
        assert_eq!(receiver.recv().unwrap().as_deref(), Some(question));
        assert_eq!(receiver.recv().unwrap(), None);
        write_message(&mut response, answer).unwrap();
        drop(response);
        let mut reader = BufReader::with_capacity(2, output);
        assert_eq!(next_message(&mut reader).unwrap().as_deref(), Some(answer));
        assert_eq!(next_message(&mut reader).unwrap(), None);
        let mut untouched = Vec::new();
        assert!(write_message(&mut untouched, &"x".repeat(LINE_LIMIT)).is_err());
        assert!(write_message(&mut io::sink(), &"x".repeat(LINE_LIMIT - 1)).is_ok());
        assert!(untouched.is_empty());
    }
}
